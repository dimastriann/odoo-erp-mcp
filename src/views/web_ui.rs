use crate::audit;
use crate::config::{Config, Folder, OdooInstance, OdooPrompt, generate_id};
use crate::lifecycle::approval::{ApprovalId, approve_approval, list_approvals, reject_approval};
use crate::mcp::McpRuntime;
use crate::observability;
use crate::odoo::ClientManager;
use crate::tools::catalog::{ToolName, tool_definitions};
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
    sync::{Arc, RwLock},
};
use uuid::Uuid;

type SharedConfig = Arc<RwLock<Config>>;

#[derive(Clone)]
struct AppState {
    config: SharedConfig,
    username: Arc<String>,
    password: Arc<String>,
    sessions: Arc<RwLock<HashSet<String>>>,
    runtime: McpRuntime,
    client_manager: ClientManager,
}

#[derive(Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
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

pub async fn start_ui(config: SharedConfig, runtime: McpRuntime, client_manager: ClientManager) {
    let username = std::env::var("ODOO_MCP_UI_USERNAME").unwrap_or_else(|_| "admin".into());
    let password = std::env::var("ODOO_MCP_UI_PASSWORD").unwrap_or_else(|_| {
        let generated = Uuid::new_v4().to_string();
        eprintln!("ODOO_MCP_UI_PASSWORD is not set; generated one-time UI password: {generated}");
        generated
    });
    let state = AppState {
        config,
        username: Arc::new(username),
        password: Arc::new(password),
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
        .route("/api/instances/{id}", delete(delete_instance))
        .route("/api/instances/{id}/active", post(toggle_active))
        .route("/api/folders", post(add_folder))
        .route("/api/folders/{id}", delete(delete_folder))
        .route("/api/prompts", post(add_prompt))
        .route("/api/prompts/{id}", delete(delete_prompt))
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
    let listener = tokio::net::TcpListener::bind(&bind).await.unwrap();
    eprintln!("Web UI started on http://localhost:3333");
    axum::serve(listener, app).await.unwrap();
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
    if credentials.username != *state.username || credentials.password != *state.password {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "Invalid credentials"})),
        )
            .into_response();
    }
    let token = Uuid::new_v4().to_string();
    state.sessions.write().unwrap().insert(token.clone());
    let cookie = format!("odoo_mcp_session={token}; HttpOnly; SameSite=Strict; Path=/");
    (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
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
        [(
            header::SET_COOKIE,
            "odoo_mcp_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0",
        )],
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
            let tool = ToolName::try_from(name).ok();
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
            "Folders",
            "Workspace",
            "Rows per page",
            "Max (1000)",
            "All tools",
            "Ungrouped",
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
        ] {
            assert!(
                javascript.contains(behavior),
                "missing UI behavior: {behavior}"
            );
        }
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
