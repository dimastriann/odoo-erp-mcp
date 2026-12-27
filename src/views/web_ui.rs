use crate::audit;
use crate::config::{Config, Folder, OdooInstance, OdooPrompt, RpcTransport, generate_id};
use crate::lifecycle::approval::{ApprovalId, approve_approval, list_approvals, reject_approval};
use crate::mcp::McpRuntime;
use crate::observability;
use crate::odoo::{ClientManager, OdooClient};
use crate::secret::{EnvironmentSecretProvider, SecretProvider, SecretReference, SecretString};
use crate::tools::catalog::{ToolName, tool_definitions};
use crate::ui_auth::{self, UiPassword};
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};
use uuid::Uuid;

type SharedConfig = Arc<RwLock<Config>>;

#[derive(Clone)]
struct AppState {
    config: SharedConfig,
    username: Arc<String>,
    password: Arc<RwLock<UiPassword>>,
    credential_path: Arc<PathBuf>,
    sessions: Arc<RwLock<HashSet<String>>>,
    runtime: McpRuntime,
    client_manager: ClientManager,
}

const SESSION_COOKIE: &str = "odoo_mcp_session";
const CLEAR_SESSION_COOKIE: &str =
    "odoo_mcp_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0";

fn session_cookie(token: &str) -> String {
    format!("{SESSION_COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/")
}

#[derive(Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct ChangePasswordRequest {
    current_password: String,
    new_password: String,
}

#[derive(Deserialize)]
struct AuditQuery {
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct ToolSettingsRequest {
    #[serde(default)]
    disabled: Vec<String>,
}

#[derive(Deserialize)]
struct TestConnectionRequest {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    url: String,
    #[serde(default)]
    db: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    password_env: Option<String>,
    #[serde(default)]
    rpc_transport: RpcTransport,
}

#[derive(Debug)]
struct ResolvedTestConnection {
    url: String,
    db: String,
    username: String,
    password: SecretString,
    rpc_transport: RpcTransport,
}

pub async fn start_ui(config: SharedConfig, runtime: McpRuntime, client_manager: ClientManager) {
    let username = std::env::var("ODOO_MCP_UI_USERNAME").unwrap_or_else(|_| "admin".into());
    let environment_password = std::env::var("ODOO_MCP_UI_PASSWORD").unwrap_or_else(|_| {
        let generated = Uuid::new_v4().to_string();
        eprintln!("ODOO_MCP_UI_PASSWORD is not set; generated one-time UI password: {generated}");
        generated
    });
    let credential_path = Config::get_path().with_file_name("ui_credentials.json");
    let password = match UiPassword::load_or_environment(
        &credential_path,
        environment_password.clone(),
    ) {
        Ok(password) => password,
        Err(error) => {
            eprintln!(
                "Warning: failed to load UI credentials from {:?}: {error}; falling back to ODOO_MCP_UI_PASSWORD",
                credential_path
            );
            UiPassword::Environment(environment_password)
        }
    };
    let state = AppState {
        config,
        username: Arc::new(username),
        password: Arc::new(RwLock::new(password)),
        credential_path: Arc::new(credential_path),
        sessions: Arc::new(RwLock::new(HashSet::new())),
        runtime,
        client_manager,
    };

    let protected = Router::new()
        .route("/api/config", get(get_config))
        .route("/api/approvals", get(get_approvals))
        .route("/api/audit", get(get_audit))
        .route("/api/audit/export", get(export_audit))
        .route("/api/approvals/{id}/approve", post(approve))
        .route("/api/approvals/{id}/reject", post(reject))
        .route("/api/global-settings", post(update_global_settings))
        .route("/api/metrics", get(metrics_endpoint))
        .route("/api/tools", get(get_tools))
        .route("/api/tools", post(update_tools))
        .route("/api/instances", post(add_instance))
        .route("/api/instances/test", post(test_instance_connection))
        .route("/api/instances/{id}", delete(delete_instance))
        .route("/api/instances/{id}/active", post(toggle_active))
        .route("/api/folders", post(add_folder))
        .route("/api/folders/{id}", delete(delete_folder))
        .route("/api/prompts", post(add_prompt))
        .route("/api/prompts/{id}", delete(delete_prompt))
        .route("/api/profile", get(get_profile))
        .route("/api/profile/password", post(change_password))
        .route("/api/profile/sessions", delete(revoke_sessions))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    let app = Router::new()
        .route("/", get(index))
        .route("/app.js", get(app_js))
        .route("/pagination.js", get(pagination_js))
        .route("/styles.css", get(styles_css))
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/api/version", get(version))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .merge(protected)
        .with_state(state);

    let bind = std::env::var("ODOO_MCP_UI_BIND").unwrap_or_else(|_| "127.0.0.1:3333".into());
    let listener = match bind_ui_listener(&bind, 10).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!(
                "Warning: Web UI disabled; failed to bind {bind}: {error}. MCP transports remain available."
            );
            return;
        }
    };
    eprintln!("Web UI started on http://{bind}");
    if let Err(error) = axum::serve(listener, app).await {
        eprintln!("Warning: Web UI server stopped: {error}");
    }
}

async fn bind_ui_listener(
    bind: &str,
    retries: u32,
) -> Result<tokio::net::TcpListener, std::io::Error> {
    let mut attempt = 0;
    loop {
        match tokio::net::TcpListener::bind(bind).await {
            Ok(listener) => return Ok(listener),
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse && attempt < retries => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            Err(error) => return Err(error),
        }
    }
}

fn session_token(request: &Request) -> Option<&str> {
    request
        .headers()
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .map(str::trim)
        .find_map(|cookie| cookie.strip_prefix("odoo_mcp_session="))
}

async fn require_auth(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let authenticated =
        session_token(&request).is_some_and(|token| state.sessions.read().unwrap().contains(token));
    if authenticated {
        next.run(request).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

async fn login(State(state): State<AppState>, Json(credentials): Json<LoginRequest>) -> Response {
    let username_valid =
        ui_auth::constant_time_eq(state.username.as_bytes(), credentials.username.as_bytes());
    let password_valid = state.password.read().unwrap().verify(&credentials.password);
    if !(username_valid & password_valid) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "Invalid credentials"})),
        )
            .into_response();
    }
    let token = Uuid::new_v4().to_string();
    state.sessions.write().unwrap().insert(token.clone());
    (
        StatusCode::OK,
        [(header::SET_COOKIE, session_cookie(&token))],
        Json(json!({"ok": true})),
    )
        .into_response()
}

async fn logout(State(state): State<AppState>, request: Request) -> Response {
    if let Some(token) = session_token(&request) {
        state.sessions.write().unwrap().remove(token);
    }
    (
        StatusCode::OK,
        [(header::SET_COOKIE, CLEAR_SESSION_COOKIE.to_string())],
    )
        .into_response()
}

fn profile_error(status: StatusCode, message: impl Into<String>) -> Response {
    let code = if status == StatusCode::INTERNAL_SERVER_ERROR {
        "INTERNAL_ERROR"
    } else {
        "INVALID_ARGUMENTS"
    };
    (
        status,
        Json(json!({
            "ok": false,
            "error": {"code": code, "message": message.into()}
        })),
    )
        .into_response()
}

async fn get_profile(State(state): State<AppState>) -> Json<Value> {
    let credential_source = state.password.read().unwrap().source();
    let active_sessions = state.sessions.read().unwrap().len();
    let ui_bind =
        std::env::var("ODOO_MCP_UI_BIND").unwrap_or_else(|_| "127.0.0.1:3333".to_string());
    Json(json!({
        "username": *state.username,
        "credential_source": credential_source,
        "active_sessions": active_sessions,
        "ui_bind": ui_bind,
        "version": env!("CARGO_PKG_VERSION")
    }))
}

async fn change_password(
    State(state): State<AppState>,
    Json(request): Json<ChangePasswordRequest>,
) -> Response {
    let current_valid = state
        .password
        .read()
        .unwrap()
        .verify(&request.current_password);
    if !current_valid {
        return profile_error(StatusCode::BAD_REQUEST, "Current password is incorrect");
    }
    if request.new_password == request.current_password {
        return profile_error(
            StatusCode::BAD_REQUEST,
            "New password must be different from the current password",
        );
    }
    if let Err(error) = ui_auth::validate_password(&request.new_password) {
        return profile_error(StatusCode::BAD_REQUEST, error.to_string());
    }
    let stored = match ui_auth::save_password(&state.credential_path, &request.new_password) {
        Ok(stored) => stored,
        Err(error) => {
            return profile_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
        }
    };
    *state.password.write().unwrap() = UiPassword::Stored(stored);
    let token = Uuid::new_v4().to_string();
    {
        let mut sessions = state.sessions.write().unwrap();
        sessions.clear();
        sessions.insert(token.clone());
    }
    observability::log_event(
        "info",
        "ui_password_changed",
        json!({"username": *state.username}),
    );
    (
        StatusCode::OK,
        [(header::SET_COOKIE, session_cookie(&token))],
        Json(json!({
            "ok": true,
            "message": "Password updated. Other sessions were signed out."
        })),
    )
        .into_response()
}

async fn revoke_sessions(State(state): State<AppState>) -> Response {
    state.sessions.write().unwrap().clear();
    (
        StatusCode::OK,
        [(header::SET_COOKIE, CLEAR_SESSION_COOKIE.to_string())],
        Json(json!({"ok": true, "message": "All sessions were signed out."})),
    )
        .into_response()
}

async fn update_global_settings(
    State(state): State<AppState>,
    Json(settings): Json<crate::config::GlobalSettings>,
) -> Response {
    if let Err(error) = settings.validate() {
        return (StatusCode::BAD_REQUEST, error).into_response();
    }
    let mut config = state.config.write().unwrap();
    let previous_settings = std::mem::replace(&mut config.global_settings, settings);
    if let Err(error) = config.validate() {
        config.global_settings = previous_settings;
        return (StatusCode::BAD_REQUEST, error).into_response();
    }
    let saved = config.save();
    drop(config);
    match saved {
        Ok(()) => {
            let manager = state.client_manager.clone();
            tokio::spawn(async move {
                manager.invalidate_all().await;
            });
            crate::metadata::invalidate_all();
            state.runtime.config_changed();
            StatusCode::OK.into_response()
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn toggle_active(State(state): State<AppState>, Path(id): Path<String>) -> StatusCode {
    {
        let mut config = state.config.write().unwrap();
        config.toggle_active_instance(&id);
        config.save().unwrap();
    }
    let manager = state.client_manager.clone();
    let invalidate_id = id.clone();
    tokio::spawn(async move {
        manager.invalidate(&invalidate_id).await;
    });
    crate::metadata::invalidate_all();
    state.runtime.config_changed();
    StatusCode::OK
}

async fn index() -> Html<&'static str> {
    Html(include_str!("index.html"))
}

async fn app_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("app.js"),
    )
}

async fn pagination_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("pagination.js"),
    )
}

async fn styles_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("styles.css"),
    )
}

async fn health() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION")
    }))
}

async fn ready(State(state): State<AppState>) -> Response {
    let ready = !state.config.read().unwrap().instances.is_empty();
    let body = json!({
        "status": if ready { "ready" } else { "not_ready" },
        "instances": state.config.read().unwrap().instances.len()
    });
    if ready {
        (StatusCode::OK, Json(body)).into_response()
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, Json(body)).into_response()
    }
}

async fn metrics_endpoint() -> Json<Value> {
    Json(observability::metrics().snapshot())
}

async fn version() -> Json<Value> {
    Json(json!({ "version": env!("CARGO_PKG_VERSION") }))
}

async fn get_config(State(state): State<AppState>) -> Json<Value> {
    let config = state.config.read().unwrap();
    Json(redacted_config_value(&config))
}

async fn get_tools(State(state): State<AppState>) -> Json<Value> {
    let config = state.config.read().unwrap();
    let definitions = tool_definitions();
    let tools = definitions
        .as_array()
        .into_iter()
        .flatten()
        .map(|definition| {
            let name = definition["name"].as_str().unwrap_or_default();
            let tool = name.parse::<ToolName>().ok();
            let enabled = !config
                .global_settings
                .disabled_tools
                .iter()
                .any(|disabled| disabled.eq_ignore_ascii_case(name));
            let instances = config
                .instances
                .iter()
                .map(|instance| {
                    (
                        instance.id.clone(),
                        Value::Bool(!instance.disabled_tools.as_ref().is_some_and(|disabled| {
                            disabled
                                .iter()
                                .any(|disabled| disabled.eq_ignore_ascii_case(name))
                        })),
                    )
                })
                .collect::<serde_json::Map<_, _>>();
            json!({
                "name": name,
                "description": definition["description"],
                "capability": tool.map(|tool| tool.capability().as_str()).unwrap_or("read"),
                "enabled": enabled,
                "instances": instances
            })
        })
        .collect::<Vec<_>>();
    Json(json!({"tools": tools}))
}

async fn update_tools(
    State(state): State<AppState>,
    Json(settings): Json<ToolSettingsRequest>,
) -> Response {
    let mut config = state.config.write().unwrap();
    let previous = std::mem::take(&mut config.global_settings.disabled_tools);
    config.global_settings.disabled_tools = settings.disabled;
    if let Err(error) = config.validate() {
        config.global_settings.disabled_tools = previous;
        return (StatusCode::BAD_REQUEST, error).into_response();
    }
    if config.save().is_err() {
        config.global_settings.disabled_tools = previous;
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    drop(config);
    crate::metadata::invalidate_all();
    state.runtime.config_changed();
    StatusCode::OK.into_response()
}

async fn get_audit(Query(query): Query<AuditQuery>) -> Json<Value> {
    let limit = query.limit.unwrap_or(100);
    match audit::query(limit) {
        Ok(events) => Json(json!({"events": events})),
        Err(error) => Json(json!({"events": [], "error": error.to_string()})),
    }
}

async fn export_audit() -> Response {
    match audit::export() {
        Ok(events) => Json(json!({"events": events})).into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": error.to_string()})),
        )
            .into_response(),
    }
}

async fn get_approvals() -> Json<Value> {
    match list_approvals() {
        Ok(approvals) => Json(json!({"approvals": approvals})),
        Err(error) => Json(json!({
            "approvals": [],
            "error": error.to_string()
        })),
    }
}

async fn approve(Path(id): Path<String>) -> Response {
    match ApprovalId::try_parse(&id).and_then(approve_approval) {
        Ok(approval) => (StatusCode::OK, Json(json!({"approval": approval}))).into_response(),
        Err(error) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": error.to_string()})),
        )
            .into_response(),
    }
}

async fn reject(Path(id): Path<String>) -> Response {
    match ApprovalId::try_parse(&id).and_then(reject_approval) {
        Ok(approval) => (StatusCode::OK, Json(json!({"approval": approval}))).into_response(),
        Err(error) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": error.to_string()})),
        )
            .into_response(),
    }
}

fn redacted_config_value(config: &Config) -> Value {
    let mut value = serde_json::to_value(config).unwrap();
    if let Some(instances) = value["instances"].as_array_mut() {
        for instance in instances {
            let has_password = instance["password_env"].is_string()
                || instance["password"]
                    .as_str()
                    .is_some_and(|value| !value.is_empty());
            instance["password"] = Value::String(String::new());
            instance["has_password"] = Value::Bool(has_password);
        }
    }
    value
}

async fn add_instance(
    State(state): State<AppState>,
    Json(instance): Json<OdooInstance>,
) -> StatusCode {
    let instance_id = {
        let mut config = state.config.write().unwrap();
        let existing = config
            .instances
            .iter()
            .find(|existing| existing.id == instance.id);
        let mut instance = match prepare_instance_for_save(instance, existing) {
            Ok(instance) => instance,
            Err(status) => return status,
        };

        if instance.id.is_empty() {
            instance.id = generate_id();
        }

        // If first instance, make it active
        if config.instances.is_empty() {
            instance.active = true;
        }

        // Update existing or add new
        let saved_id = instance.id.clone();
        if let Some(existing) = config.instances.iter_mut().find(|i| i.id == saved_id) {
            *existing = instance;
        } else {
            config.instances.push(instance);
        }

        config.save().unwrap();
        saved_id
    };
    let manager = state.client_manager.clone();
    tokio::spawn(async move {
        manager.invalidate(&instance_id).await;
    });
    crate::metadata::invalidate_all();
    state.runtime.config_changed();
    StatusCode::OK
}

fn prepare_instance_for_save(
    mut instance: OdooInstance,
    existing: Option<&OdooInstance>,
) -> Result<OdooInstance, StatusCode> {
    if instance
        .password_env
        .as_ref()
        .is_some_and(|variable| variable.trim().is_empty())
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    if instance.password.is_empty() {
        match (instance.password_env.is_some(), existing) {
            (true, Some(existing)) => instance.password = existing.password.clone(),
            (true, None) => {}
            (false, Some(existing)) if existing.password_env.is_none() => {
                instance.password = existing.password.clone();
            }
            (false, _) => return Err(StatusCode::BAD_REQUEST),
        }
    }
    Ok(instance)
}

fn resolve_test_connection(
    request: &TestConnectionRequest,
    existing: Option<&OdooInstance>,
) -> Result<ResolvedTestConnection, String> {
    let url = request.url.trim().trim_end_matches('/');
    if url.is_empty() {
        return Err("Odoo URL is required".to_string());
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Odoo URL must start with http:// or https://".to_string());
    }
    let db = request.db.trim();
    if db.is_empty() {
        return Err("Database is required".to_string());
    }
    let username = request.username.trim();
    if username.is_empty() {
        return Err("Username is required".to_string());
    }
    let password_env = request
        .password_env
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let password = if let Some(variable) = password_env {
        let existing = existing.filter(|instance| {
            instance.password_env.as_deref() == Some(variable) && !instance.password.is_empty()
        });
        match existing {
            Some(instance) => instance.password.clone(),
            None => match EnvironmentSecretProvider::new().resolve(&SecretReference::new(variable))
            {
                Ok(Some(secret)) => secret,
                Ok(None) => {
                    return Err(format!("Environment variable {variable:?} is not set"));
                }
                Err(error) => return Err(error.to_string()),
            },
        }
    } else if !request.password.is_empty() {
        SecretString::from(request.password.clone())
    } else if let Some(instance) =
        existing.filter(|instance| instance.password_env.is_none() && !instance.password.is_empty())
    {
        instance.password.clone()
    } else {
        return Err("Password or API key is required".to_string());
    };
    Ok(ResolvedTestConnection {
        url: url.to_string(),
        db: db.to_string(),
        username: username.to_string(),
        password,
        rpc_transport: request.rpc_transport,
    })
}

fn connection_test_error(error: crate::error::AppError) -> Response {
    let structured = error.structured_response();
    let value = serde_json::to_value(structured).unwrap_or_else(|_| {
        json!({
            "success": false,
            "error": {
                "code": "INTERNAL_ERROR",
                "message": error.to_string(),
                "retryable": false
            }
        })
    });
    let body = json!({
        "ok": false,
        "error": value.get("error").cloned().unwrap_or_else(|| json!({
            "code": error.code().as_str(),
            "message": error.to_string(),
            "retryable": error.is_retryable()
        }))
    });
    (StatusCode::BAD_GATEWAY, Json(body)).into_response()
}

async fn test_instance_connection(
    State(state): State<AppState>,
    Json(request): Json<TestConnectionRequest>,
) -> Response {
    let (connection, timeouts) = {
        let config = state.config.read().unwrap();
        let existing = request
            .id
            .as_deref()
            .and_then(|id| config.instances.iter().find(|instance| instance.id == id));
        let connection = match resolve_test_connection(&request, existing) {
            Ok(connection) => connection,
            Err(message) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "ok": false,
                        "error": {
                            "code": "INVALID_ARGUMENTS",
                            "message": message,
                            "retryable": false
                        }
                    })),
                )
                    .into_response();
            }
        };
        let timeouts = (
            Duration::from_secs(config.global_settings.rpc_connection_timeout_secs),
            Duration::from_secs(config.global_settings.rpc_request_timeout_secs),
            config.global_settings.rpc_max_response_bytes,
        );
        (connection, timeouts)
    };
    let started = Instant::now();
    let client = match OdooClient::new_with_transport(
        connection.url,
        connection.db,
        connection.username,
        connection.password.expose_secret().to_string(),
        timeouts.0,
        timeouts.1,
        timeouts.2,
        connection.rpc_transport,
    )
    .await
    {
        Ok(client) => client,
        Err(error) => return connection_test_error(error),
    };
    let server = match client.server_info().await {
        Ok(server) => server,
        Err(error) => return connection_test_error(error),
    };
    let version = server
        .get("server_version")
        .or_else(|| server.get("server_serie"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let message = version.as_ref().map_or_else(
        || "Connected successfully".to_string(),
        |version| format!("Connected to Odoo {version}"),
    );
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "message": message,
            "server_version": version,
            "server": server,
            "rpc_transport": connection.rpc_transport.as_str(),
            "latency_ms": latency_ms
        })),
    )
        .into_response()
}

async fn delete_instance(State(state): State<AppState>, Path(id): Path<String>) -> StatusCode {
    {
        let mut config = state.config.write().unwrap();
        config.instances.retain(|i| i.id != id);
        config.save().unwrap();
    }
    let manager = state.client_manager.clone();
    let invalidate_id = id.clone();
    tokio::spawn(async move {
        manager.invalidate(&invalidate_id).await;
    });
    crate::metadata::invalidate_all();
    state.runtime.config_changed();
    StatusCode::OK
}

async fn add_folder(State(state): State<AppState>, Json(mut folder): Json<Folder>) -> StatusCode {
    if folder.id.is_empty() {
        folder.id = generate_id();
    }
    {
        let mut config = state.config.write().unwrap();
        if let Some(existing) = config.folders.iter_mut().find(|item| item.id == folder.id) {
            *existing = folder;
        } else {
            config.folders.push(folder);
        }
        if config.validate().is_err() {
            return StatusCode::BAD_REQUEST;
        }
        config.save().unwrap();
    }
    crate::metadata::invalidate_all();
    state.runtime.config_changed();
    StatusCode::OK
}

async fn delete_folder(State(state): State<AppState>, Path(id): Path<String>) -> StatusCode {
    {
        let mut config = state.config.write().unwrap();
        config.folders.retain(|folder| folder.id != id);
        for instance in &mut config.instances {
            if instance.folder_id.as_deref() == Some(id.as_str()) {
                instance.folder_id = None;
            }
        }
        config.save().unwrap();
    }
    crate::metadata::invalidate_all();
    state.runtime.config_changed();
    StatusCode::OK
}

async fn add_prompt(
    State(state): State<AppState>,
    Json(mut prompt): Json<OdooPrompt>,
) -> StatusCode {
    if prompt.id.is_empty() {
        prompt.id = generate_id();
    }
    let mut config = state.config.write().unwrap();

    if let Some(existing) = config.prompts.iter_mut().find(|p| p.id == prompt.id) {
        *existing = prompt;
    } else {
        config.prompts.push(prompt);
    }

    config.save().unwrap();
    drop(config);
    crate::metadata::invalidate_all();
    state.runtime.config_changed();
    StatusCode::OK
}

async fn delete_prompt(State(state): State<AppState>, Path(id): Path<String>) -> StatusCode {
    let mut config = state.config.write().unwrap();
    config.prompts.retain(|p| p.id != id);
    config.save().unwrap();
    drop(config);
    crate::metadata::invalidate_all();
    state.runtime.config_changed();
    StatusCode::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_responses_never_expose_odoo_credentials() {
        let config: Config = serde_json::from_value(json!({
            "instances": [{
                "id": "prod",
                "name": "Production",
                "url": "https://odoo.test",
                "db": "prod",
                "username": "admin",
                "password": "response-canary",
                "active": true
            }],
            "prompts": []
        }))
        .unwrap();

        let response = redacted_config_value(&config);
        let serialized = serde_json::to_string(&response).unwrap();

        assert!(!serialized.contains("response-canary"));
        assert_eq!(response["instances"][0]["password"], "");
        assert_eq!(response["instances"][0]["has_password"], true);
    }

    #[test]
    fn environment_credentials_can_be_created_without_inline_secrets() {
        let instance: OdooInstance = serde_json::from_value(json!({
            "id": "environment", "name": "Environment", "url": "https://odoo.test",
            "db": "db", "username": "admin", "password_env": "ODOO_PASSWORD", "active": true
        }))
        .unwrap();

        let prepared = prepare_instance_for_save(instance, None).unwrap();
        assert!(prepared.password.is_empty());
        assert_eq!(prepared.password_env.as_deref(), Some("ODOO_PASSWORD"));
    }

    #[test]
    fn switching_from_environment_to_inline_requires_a_new_secret() {
        let existing: OdooInstance = serde_json::from_value(json!({
            "id": "environment", "name": "Environment", "url": "https://odoo.test",
            "db": "db", "username": "admin", "password_env": "ODOO_PASSWORD", "active": true
        }))
        .unwrap();
        let replacement: OdooInstance = serde_json::from_value(json!({
            "id": "environment", "name": "Environment", "url": "https://odoo.test",
            "db": "db", "username": "admin", "password": "", "active": true
        }))
        .unwrap();

        assert!(matches!(
            prepare_instance_for_save(replacement, Some(&existing)),
            Err(StatusCode::BAD_REQUEST)
        ));
    }

    #[test]
    fn configuration_ui_exposes_secret_and_policy_controls() {
        let html = include_str!("index.html");
        let javascript = include_str!("app.js");

        for control in [
            "Credential source",
            "Environment variable",
            "Instance capabilities",
            "Scoped policy",
            "Default deny is active",
            "Approve",
            "Reject",
            "Requested by",
            "MCP tools",
            "RPC transport",
            "Instance tool overrides",
            "Test connection",
            "Folders",
            "Workspace",
            "Rows per page",
            "All tools",
            "toggle-switch",
        ] {
            assert!(html.contains(control), "missing UI control: {control}");
        }
        for behavior in [
            "payload.password = ''",
            "delete payload.has_password",
            "payload.permissions",
            "confirm_empty_policy",
            "approvalSummaryLines",
            "testInstanceConnection",
            "testSavedInstance",
            "instanceTestResults",
            "/api/instances/test",
        ] {
            assert!(
                javascript.contains(behavior),
                "missing UI behavior: {behavior}"
            );
        }
    }

    #[test]
    fn configuration_ui_exposes_workspace_shell_and_profile_controls() {
        let html = include_str!("index.html");
        let javascript = include_str!("app.js");

        for control in [
            "admin-shell",
            "sidebar-collapsed",
            "mobile-bar",
            "Open navigation",
            "Collapse sidebar",
            "Workspace",
            "Change password",
            "Current password",
            "New password",
            "Confirm new password",
            "Update password",
            "Sign out all",
            "Requested by",
        ] {
            assert!(html.contains(control), "missing UI control: {control}");
        }
        assert!(
            javascript.contains("Administrator profile"),
            "missing UI view: Administrator profile"
        );
        for behavior in [
            "/api/profile",
            "/api/profile/password",
            "/api/profile/sessions",
            "changePassword",
            "revokeAllSessions",
            "profileInfo",
            "sidebarCollapsed",
            "mobileNavOpen",
            "toggleSidebar",
            "passwordStrength",
            "current_password",
            "new_password",
            "authGeneration",
        ] {
            assert!(
                javascript.contains(behavior),
                "missing UI behavior: {behavior}"
            );
        }
    }

    #[test]
    fn configuration_ui_uses_custom_dropdowns_for_every_selection() {
        let html = include_str!("index.html");
        let javascript = include_str!("app.js");

        assert!(
            !html.contains("<select"),
            "native select elements must not be used"
        );
        assert!(
            !html.contains("<option"),
            "native option elements must not be used"
        );
        assert!(
            html.contains("admin-select"),
            "custom select markup missing"
        );
        for label in [
            "All folders",
            "Ungrouped",
            "Default: Full access",
            "Default: Read only",
            "20 rows",
            "100 rows",
            "Max (1000)",
            "JSON-2 for Odoo 19+",
            "JSON-RPC",
            "All capabilities",
        ] {
            assert!(
                javascript.contains(label),
                "missing custom selection option: {label}"
            );
        }
        for behavior in [
            "AdminSelect",
            "role=\"combobox\"",
            "role=\"listbox\"",
            "custom-select-menu",
            "onMenuKeydown",
            "onTriggerKeydown",
            "aria-expanded",
            "aria-selected",
            "@mousedown.prevent",
        ] {
            assert!(
                javascript.contains(behavior),
                "missing custom selection behavior: {behavior}"
            );
        }
    }

    fn connection_test_request(password: &str) -> TestConnectionRequest {
        TestConnectionRequest {
            id: Some("prod".to_string()),
            url: " https://odoo.test/ ".to_string(),
            db: " prod ".to_string(),
            username: " admin ".to_string(),
            password: password.to_string(),
            password_env: None,
            rpc_transport: RpcTransport::JsonRpc,
        }
    }

    #[test]
    fn connection_test_resolves_existing_and_new_credentials() {
        let existing: OdooInstance = serde_json::from_value(json!({
            "id": "prod", "name": "Production", "url": "https://odoo.test",
            "db": "prod", "username": "admin", "password": "saved-secret", "active": true
        }))
        .unwrap();

        let resolved =
            resolve_test_connection(&connection_test_request(""), Some(&existing)).unwrap();
        assert_eq!(resolved.url, "https://odoo.test");
        assert_eq!(resolved.db, "prod");
        assert_eq!(resolved.username, "admin");
        assert_eq!(resolved.password.expose_secret(), "saved-secret");

        let replaced =
            resolve_test_connection(&connection_test_request("new-secret"), Some(&existing))
                .unwrap();
        assert_eq!(replaced.password.expose_secret(), "new-secret");
    }

    #[test]
    fn connection_test_validates_inputs_and_environment_credentials() {
        let mut missing_url = connection_test_request("secret");
        missing_url.url = "   ".to_string();
        assert_eq!(
            resolve_test_connection(&missing_url, None).unwrap_err(),
            "Odoo URL is required"
        );

        let mut missing_password = connection_test_request("");
        missing_password.id = None;
        assert_eq!(
            resolve_test_connection(&missing_password, None).unwrap_err(),
            "Password or API key is required"
        );

        let environment_existing: OdooInstance = serde_json::from_value(json!({
            "id": "prod", "name": "Production", "url": "https://odoo.test",
            "db": "prod", "username": "admin", "password": "resolved-secret",
            "password_env": "ODOO_PASSWORD", "active": true
        }))
        .unwrap();
        let mut environment = connection_test_request("");
        environment.password_env = Some("ODOO_PASSWORD".to_string());
        let resolved = resolve_test_connection(&environment, Some(&environment_existing)).unwrap();
        assert_eq!(resolved.password.expose_secret(), "resolved-secret");

        let mut switched_inline = connection_test_request("");
        switched_inline.password_env = None;
        assert!(resolve_test_connection(&switched_inline, Some(&environment_existing)).is_err());

        let variable = format!("ODOO_MCP_MISSING_TEST_{}", Uuid::new_v4());
        let mut missing_environment = connection_test_request("");
        missing_environment.id = None;
        missing_environment.password_env = Some(variable.clone());
        assert_eq!(
            resolve_test_connection(&missing_environment, None).unwrap_err(),
            format!("Environment variable {variable:?} is not set")
        );
    }

    fn test_state() -> AppState {
        let config: Config =
            serde_json::from_value(json!({"instances": [], "prompts": []})).unwrap();
        let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let credential_path =
            std::env::temp_dir().join(format!("odoo-ui-credentials-test-{}.json", Uuid::new_v4()));
        AppState {
            config: Arc::new(RwLock::new(config)),
            username: Arc::new("admin".to_string()),
            password: Arc::new(RwLock::new(UiPassword::Environment(
                "test-ui-password".to_string(),
            ))),
            credential_path: Arc::new(credential_path),
            sessions: Arc::new(RwLock::new(HashSet::new())),
            runtime: McpRuntime::new(sender),
            client_manager: ClientManager::new(),
        }
    }

    fn session_from_response(response: &Response) -> Option<String> {
        response
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|value| value.to_str().ok())
            .and_then(|cookie| {
                cookie
                    .split(';')
                    .next()
                    .and_then(|part| part.strip_prefix("odoo_mcp_session="))
            })
            .map(str::to_string)
    }

    async fn response_json(response: Response) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn profile_reports_identity_credential_source_and_sessions() {
        let state = test_state();
        state
            .sessions
            .write()
            .unwrap()
            .insert("session-1".to_string());

        let profile = get_profile(State(state)).await.0;

        assert_eq!(profile["username"], "admin");
        assert_eq!(profile["credential_source"], "environment");
        assert_eq!(profile["active_sessions"], 1);
        assert_eq!(profile["version"], env!("CARGO_PKG_VERSION"));
        assert!(profile["ui_bind"].as_str().is_some());
    }

    #[tokio::test]
    async fn password_change_rotates_hash_and_sessions_without_exposing_secret() {
        let state = test_state();
        state
            .sessions
            .write()
            .unwrap()
            .insert("other-session".to_string());
        let path = state.credential_path.clone();

        let response = change_password(
            State(state.clone()),
            Json(ChangePasswordRequest {
                current_password: "test-ui-password".to_string(),
                new_password: "a-new-long-password".to_string(),
            }),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let new_session = session_from_response(&response).unwrap();
        assert_ne!(new_session, "other-session");
        let body = response_json(response).await;
        assert_eq!(body["ok"], true);
        assert!(body["message"].as_str().unwrap().contains("signed out"));
        assert!(!body.to_string().contains("a-new-long-password"));
        {
            let sessions = state.sessions.read().unwrap();
            assert_eq!(sessions.len(), 1);
            assert!(sessions.contains(&new_session));
        }

        assert!(path.exists());
        let raw = std::fs::read_to_string(&*path).unwrap();
        assert!(!raw.contains("a-new-long-password"));
        assert!(state.password.read().unwrap().verify("a-new-long-password"));
        assert!(!state.password.read().unwrap().verify("test-ui-password"));

        let old_login = login(
            State(state.clone()),
            Json(LoginRequest {
                username: "admin".to_string(),
                password: "test-ui-password".to_string(),
            }),
        )
        .await;
        assert_eq!(old_login.status(), StatusCode::UNAUTHORIZED);
        let new_login = login(
            State(state.clone()),
            Json(LoginRequest {
                username: "admin".to_string(),
                password: "a-new-long-password".to_string(),
            }),
        )
        .await;
        assert_eq!(new_login.status(), StatusCode::OK);
        assert!(session_from_response(&new_login).is_some());
        let profile = get_profile(State(state)).await.0;
        assert_eq!(profile["credential_source"], "stored");
        let _ = std::fs::remove_file(&*path);
    }

    #[tokio::test]
    async fn password_change_rejects_wrong_current_short_and_reused_passwords() {
        let state = test_state();

        let wrong_current = change_password(
            State(state.clone()),
            Json(ChangePasswordRequest {
                current_password: "wrong".to_string(),
                new_password: "a-new-long-password".to_string(),
            }),
        )
        .await;
        assert_eq!(wrong_current.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            response_json(wrong_current).await["error"]["message"],
            "Current password is incorrect"
        );

        let short_new = change_password(
            State(state.clone()),
            Json(ChangePasswordRequest {
                current_password: "test-ui-password".to_string(),
                new_password: "short".to_string(),
            }),
        )
        .await;
        assert_eq!(short_new.status(), StatusCode::BAD_REQUEST);
        assert!(
            response_json(short_new).await["error"]["message"]
                .as_str()
                .unwrap()
                .contains("between 12 and 256")
        );

        let same = change_password(
            State(state.clone()),
            Json(ChangePasswordRequest {
                current_password: "test-ui-password".to_string(),
                new_password: "test-ui-password".to_string(),
            }),
        )
        .await;
        assert_eq!(same.status(), StatusCode::BAD_REQUEST);
        assert!(state.password.read().unwrap().verify("test-ui-password"));
        assert!(!state.credential_path.exists());
    }

    #[tokio::test]
    async fn revoke_sessions_signs_out_every_session() {
        let state = test_state();
        state.sessions.write().unwrap().insert("one".to_string());
        state.sessions.write().unwrap().insert("two".to_string());

        let response = revoke_sessions(State(state.clone())).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(header::SET_COOKIE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|cookie| cookie.contains("Max-Age=0"))
        );
        assert!(state.sessions.read().unwrap().is_empty());
        assert_eq!(response_json(response).await["ok"], true);
    }

    #[tokio::test]
    async fn connection_test_endpoint_connects_without_saving_or_exposing_secret() {
        use crate::test_support::{MockOdooServer, authentication_success, json_rpc_success};

        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(2),
            json_rpc_success(json!({
                "server_version": "16.0+e",
                "server_serie": "16.0"
            })),
        ])
        .await;
        let state = test_state();

        let response = test_instance_connection(
            State(state.clone()),
            Json(TestConnectionRequest {
                id: None,
                url: server.base_url().to_string(),
                db: "test-db".to_string(),
                username: "admin".to_string(),
                password: "test-password".to_string(),
                password_env: None,
                rpc_transport: RpcTransport::JsonRpc,
            }),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["ok"], true);
        assert_eq!(body["server_version"], "16.0+e");
        assert!(
            body["message"]
                .as_str()
                .unwrap()
                .contains("Connected to Odoo 16.0+e")
        );
        assert!(!body.to_string().contains("test-password"));
        assert!(state.config.read().unwrap().instances.is_empty());
    }

    #[tokio::test]
    async fn connection_test_endpoint_reports_authentication_failure_safely() {
        use crate::test_support::{MockOdooServer, json_rpc_success};

        let server = MockOdooServer::start(json_rpc_success(json!(false))).await;
        let state = test_state();

        let response = test_instance_connection(
            State(state),
            Json(TestConnectionRequest {
                id: None,
                url: server.base_url().to_string(),
                db: "test-db".to_string(),
                username: "admin".to_string(),
                password: "wrong-password".to_string(),
                password_env: None,
                rpc_transport: RpcTransport::JsonRpc,
            }),
        )
        .await;

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["ok"], false);
        assert_eq!(body["error"]["code"], "AUTHENTICATION_FAILED");
        assert!(!body.to_string().contains("wrong-password"));
    }

    #[tokio::test]
    async fn bind_ui_listener_retries_and_reports_addr_in_use() {
        let occupied = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = occupied.local_addr().unwrap().to_string();

        let error = match bind_ui_listener(&address, 0).await {
            Ok(_) => panic!("occupied port must not bind"),
            Err(error) => error,
        };

        assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
        assert!(bind_ui_listener("127.0.0.1:0", 0).await.is_ok());
    }

    #[tokio::test]
    async fn health_endpoint_reports_ok() {
        let body = health().await.0;

        assert_eq!(body["status"], "ok");
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn audit_listing_and_export_have_stable_shapes() {
        let listing = get_audit(Query(AuditQuery { limit: Some(5) })).await.0;
        let export = export_audit().await;

        assert!(listing["events"].is_array());
        assert_eq!(export.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn approval_listing_has_a_stable_response_shape() {
        let response = get_approvals().await.0;

        assert!(response["approvals"].is_array());
    }

    #[tokio::test]
    async fn approval_decisions_reject_malformed_ids() {
        let approve_response = approve(Path("not-a-uuid".to_string())).await;
        let reject_response = reject(Path("not-a-uuid".to_string())).await;

        assert_eq!(approve_response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(reject_response.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn environment_secret_values_remain_absent_from_ui_responses() {
        let config: Config = serde_json::from_value(json!({
            "instances": [{
                "id": "prod", "name": "Production", "url": "https://odoo.test",
                "db": "prod", "username": "admin", "password": "resolved-canary",
                "password_env": "ODOO_PASSWORD", "active": true
            }],
            "prompts": []
        }))
        .unwrap();

        let response = redacted_config_value(&config);
        let serialized = serde_json::to_string(&response).unwrap();

        assert!(!serialized.contains("resolved-canary"));
        assert_eq!(response["instances"][0]["password"], "");
        assert_eq!(response["instances"][0]["password_env"], "ODOO_PASSWORD");
        assert_eq!(response["instances"][0]["has_password"], true);
    }
}
