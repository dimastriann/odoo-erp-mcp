use crate::audit::{self, AuditEvent, AuditEventKind, AuditOutcome};
use crate::config::Config;
use crate::context::{
    ActorIdentity, AgentIdentity, ClientIdentity, IdentitySource, RequestContext,
};
use crate::error::AppError;
use crate::lifecycle::approval::{self, ApprovalId};
use crate::mcp::McpRuntime;
use crate::mcp::elicitation::{ElicitationBroker, ElicitationOutcome};
use crate::observability;
use crate::odoo::ClientManager;
use crate::tools::catalog::{ToolName, tool_definitions};
use crate::tools::executor::{MutationPolicy, execute_tool_with_policy};
use crate::tools::protection::QueryLimits;
use crate::tools::result::ToolExecutionResult;
use serde_json::{Value, json};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::io::{self, AsyncBufReadExt, BufReader};

fn tool_call_response(id: Value, result: ToolExecutionResult, revision: u64) -> Value {
    let mut result = result.into_mcp_result();
    result["_meta"] = json!({"configRevision": revision});
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

#[cfg(test)]
fn request_context(client: &ClientIdentity, params: &Value, instance: String) -> RequestContext {
    request_context_with_principal(client, params, instance, None)
}

fn request_context_with_principal(
    client: &ClientIdentity,
    params: &Value,
    instance: String,
    authenticated_actor: Option<&str>,
) -> RequestContext {
    let metadata = params.get("_meta");
    let agent = metadata
        .and_then(|meta| meta.get("agent"))
        .map(|identity| {
            AgentIdentity::claimed(
                identity
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                identity
                    .get("version")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                IdentitySource::RequestMetadata,
            )
        })
        .unwrap_or_default();
    let display_name = metadata
        .and_then(|meta| meta.get("actor"))
        .and_then(|identity| identity.get("displayName"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let actor = match authenticated_actor {
        Some(subject) => ActorIdentity::claimed(
            Some(subject.to_string()),
            display_name,
            IdentitySource::AuthenticatedTransport,
        ),
        None => metadata
            .and_then(|meta| meta.get("actor"))
            .map(|identity| {
                ActorIdentity::claimed(
                    identity
                        .get("subject")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    identity
                        .get("displayName")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    IdentitySource::RequestMetadata,
                )
            })
            .unwrap_or_default(),
    };

    RequestContext::identified(client.clone(), agent, actor, instance)
}

const APPROVAL_ELICITATION_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, Default)]
struct ClientCapabilities {
    elicitation: bool,
}

impl ClientCapabilities {
    fn from_initialize_request(request: &Value) -> Self {
        let elicitation = request
            .pointer("/params/capabilities/elicitation")
            .is_some_and(|value| !value.is_null());
        Self { elicitation }
    }
}

#[derive(Default)]
struct ClientSession {
    client_identity: ClientIdentity,
    capabilities: ClientCapabilities,
}

pub(crate) struct McpCore {
    config: Arc<RwLock<Config>>,
    client_manager: ClientManager,
    runtime: McpRuntime,
    session: ClientSession,
    authenticated_actor: Option<String>,
    elicitation: Option<ElicitationBroker>,
}

impl McpCore {
    pub(crate) fn new(
        config: Arc<RwLock<Config>>,
        client_manager: ClientManager,
        runtime: McpRuntime,
    ) -> Self {
        Self {
            config,
            client_manager,
            runtime,
            session: ClientSession::default(),
            authenticated_actor: None,
            elicitation: None,
        }
    }

    pub(crate) fn with_authenticated_actor(mut self, subject: Option<String>) -> Self {
        self.authenticated_actor = subject;
        self
    }

    pub(crate) fn with_elicitation(mut self, broker: ElicitationBroker) -> Self {
        self.elicitation = Some(broker);
        self
    }

    pub(crate) async fn handle_request(&mut self, req: Value) -> Option<Value> {
        handle_request_with_identity(
            req,
            &self.config,
            &self.client_manager,
            &self.runtime,
            self.authenticated_actor.as_deref(),
            self.elicitation.as_ref(),
            &mut self.session,
        )
        .await
    }
}

pub async fn run_server(
    config: Arc<RwLock<Config>>,
    client_manager: ClientManager,
    runtime: McpRuntime,
) {
    let stdin = io::stdin();
    let mut reader = BufReader::new(stdin).lines();
    let elicitation = ElicitationBroker::new(runtime.clone());
    let core = Arc::new(tokio::sync::Mutex::new(
        McpCore::new(config, client_manager, runtime.clone()).with_elicitation(elicitation.clone()),
    ));

    while let Some(line) = reader.next_line().await.unwrap_or(None) {
        if line.trim().is_empty() {
            continue;
        }

        if let Ok(message) = serde_json::from_str::<Value>(&line) {
            if message.get("method").is_none() && message.get("id").is_some() {
                if !elicitation.handle_response(&message) {
                    observability::log_event(
                        "warn",
                        "mcp_response_unmatched",
                        json!({"id": message.get("id").cloned().unwrap_or(Value::Null)}),
                    );
                }
                continue;
            }
            let method = message
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let tool = message
                .pointer("/params/name")
                .and_then(Value::as_str)
                .map(str::to_string);
            if method == "notifications/initialized" {
                runtime.mark_initialized();
            }
            let core = Arc::clone(&core);
            let runtime = runtime.clone();
            tokio::spawn(async move {
                let started = Instant::now();
                let response = {
                    let mut core = core.lock().await;
                    core.handle_request(message).await
                };
                let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                let failed = response
                    .as_ref()
                    .and_then(|response| response.pointer("/result/isError"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                observability::metrics().record_request(failed);
                if method == "tools/call" {
                    observability::metrics().record_tool_call(failed);
                }
                observability::log_event(
                    "info",
                    "mcp_request",
                    json!({
                        "method": method,
                        "tool": tool,
                        "duration_ms": duration_ms,
                        "failed": failed,
                        "config_revision": runtime.revision()
                    }),
                );
                if let Some(response) = response {
                    runtime.send(response);
                }
            });
        } else {
            runtime.send(json!({
                "jsonrpc": "2.0",
                "error": { "code": -32700, "message": "Parse error" },
                "id": Value::Null
            }));
        }
    }
}

async fn handle_request_with_identity(
    req: Value,
    config: &Arc<RwLock<Config>>,
    client_manager: &ClientManager,
    runtime: &McpRuntime,
    authenticated_actor: Option<&str>,
    elicitation: Option<&ElicitationBroker>,
    session: &mut ClientSession,
) -> Option<Value> {
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let revision = runtime.revision();

    match method {
        "initialize" => {
            let client_info = req
                .get("params")
                .and_then(|params| params.get("clientInfo"));
            session.client_identity = client_info
                .map(|info| {
                    ClientIdentity::claimed(
                        info.get("name").and_then(Value::as_str).map(str::to_owned),
                        info.get("version")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        IdentitySource::McpInitialize,
                    )
                })
                .unwrap_or_default();
            session.capabilities = ClientCapabilities::from_initialize_request(&req);
            Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2025-11-25",
                "serverInfo": {
                    "name": "odoo-erp-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "capabilities": {
                    "tools": {"listChanged": true}
                }
            }
            }))
        }
        "notifications/initialized" => None,
        "tools/list" => {
            let tools = {
                let conf = config.read().unwrap();
                filtered_tool_definitions(&conf)
            };
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "tools": tools,
                    "_meta": {"configRevision": revision}
                }
            }))
        }
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(json!({}));
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            let respond = |result| tool_call_response(id.clone(), result, revision);
            let tool_name = match ToolName::try_from(name) {
                Ok(tool_name) => tool_name,
                Err(()) => {
                    return Some(respond(ToolExecutionResult::Failure(
                        AppError::input_validation(format!("Error: Unknown tool {name}")),
                    )));
                }
            };
            let instance_target = arguments
                .get("instance")
                .and_then(|i| i.as_str())
                .unwrap_or("");
            let audit_context = request_context_with_principal(
                &session.client_identity,
                &params,
                instance_target.to_string(),
                authenticated_actor,
            );
            let globally_disabled = {
                let conf = config.read().unwrap();
                conf.global_settings
                    .disabled_tools
                    .iter()
                    .any(|disabled| disabled.eq_ignore_ascii_case(tool_name.as_str()))
            };
            if globally_disabled {
                let _ = audit::record(
                    AuditEvent::new(AuditEventKind::ToolDisabled, AuditOutcome::Denied)
                        .with_context(&audit_context)
                        .with_details(json!({
                            "tool": tool_name.as_str(),
                            "scope": "global"
                        })),
                );
                return Some(respond(ToolExecutionResult::Failure(
                    AppError::tool_disabled(format!(
                        "Tool '{}' is disabled in the server configuration",
                        tool_name.as_str()
                    )),
                )));
            }

            if !tool_name.requires_client() {
                let result = {
                    let conf = config.read().unwrap();
                    match tool_name {
                        ToolName::ListInstances => list_instances_result(&conf, revision),
                        ToolName::ListWorkflows => {
                            ToolExecutionResult::Success(crate::workflows::definitions())
                        }
                        ToolName::ListBusinessReports => {
                            ToolExecutionResult::Success(crate::analytics::definitions())
                        }
                        ToolName::ListApprovals | ToolName::Approve | ToolName::Reject => {
                            crate::tools::approvals::execute_approval_tool(
                                tool_name,
                                arguments.clone(),
                                &audit_context,
                                &conf,
                            )
                        }
                        _ => ToolExecutionResult::Failure(AppError::internal(
                            "local tool is not implemented",
                        )),
                    }
                };
                let outcome = audit_outcome(&result);
                let _ = audit::record(
                    AuditEvent::new(AuditEventKind::ToolCallCompleted, outcome)
                        .with_context(&audit_context)
                        .with_details(json!({"tool": tool_name.as_str()})),
                );
                return Some(respond(result));
            }

            let (
                target_instance,
                global_mode,
                connection_timeout,
                request_timeout,
                max_response_bytes,
                global_settings,
                approval_ttl_secs,
            ) = {
                let conf = config.read().unwrap();
                let inst = conf.find_instance(instance_target).cloned();
                let mode = conf.global_settings.default_mode.clone();
                let connection_timeout =
                    Duration::from_secs(conf.global_settings.rpc_connection_timeout_secs);
                let request_timeout =
                    Duration::from_secs(conf.global_settings.rpc_request_timeout_secs);
                let max_response_bytes = conf.global_settings.rpc_max_response_bytes;
                let approval_ttl_secs = conf.global_settings.approval_ttl_secs;
                let global_settings = conf.global_settings.clone();
                (
                    inst,
                    mode,
                    connection_timeout,
                    request_timeout,
                    max_response_bytes,
                    global_settings,
                    approval_ttl_secs,
                )
            };

            let instance_obj = match target_instance {
                Some(i) => i,
                None => {
                    let error = if instance_target.is_empty() {
                        AppError::configuration(
                            "Error: No active Odoo instance configured or selected.",
                        )
                    } else {
                        AppError::configuration(format!(
                            "Error: Specified Odoo instance '{}' not found.",
                            instance_target
                        ))
                    };
                    let _ = audit::record(
                        AuditEvent::new(AuditEventKind::ToolCallCompleted, AuditOutcome::Failure)
                            .with_context(&audit_context)
                            .with_details(json!({
                                "tool": tool_name.as_str(),
                                "reason": "instance_not_found"
                            })),
                    );
                    return Some(respond(ToolExecutionResult::Failure(error)));
                }
            };
            if instance_obj.tool_disabled(tool_name) {
                let _ = audit::record(
                    AuditEvent::new(AuditEventKind::ToolDisabled, AuditOutcome::Denied)
                        .with_context(&audit_context)
                        .with_instance(instance_obj.name.clone())
                        .with_details(json!({
                            "tool": tool_name.as_str(),
                            "scope": "instance"
                        })),
                );
                return Some(respond(ToolExecutionResult::Failure(
                    AppError::tool_disabled(format!(
                        "Tool '{}' is disabled for Odoo instance '{}'",
                        tool_name.as_str(),
                        instance_obj.name
                    )),
                )));
            }
            let effective_settings = instance_obj.effective_query_settings(&global_settings);
            let query_limits = QueryLimits {
                max_query_limit: effective_settings.max_query_limit,
                max_requested_fields: effective_settings.max_requested_fields,
                max_read_ids: effective_settings.max_read_ids,
                max_domain_depth: effective_settings.max_domain_depth,
                max_domain_terms: effective_settings.max_domain_terms,
                max_response_records: effective_settings.max_response_records,
                max_domain_in_values: effective_settings.max_domain_in_values,
                max_context_keys: effective_settings.max_context_keys,
                max_context_bytes: effective_settings.max_context_bytes,
                max_batch_size: effective_settings.max_batch_size,
                max_report_bytes: effective_settings.max_report_bytes,
                metadata_cache_ttl_secs: effective_settings.metadata_cache_ttl_secs,
                max_metadata_fields: effective_settings.max_metadata_fields,
            };

            // Enforce Instance Tool Permissions
            let model = arguments
                .get("model")
                .and_then(Value::as_str)
                .or_else(|| arguments.pointer("/intent/model").and_then(Value::as_str))
                .unwrap_or_default()
                .to_string();
            let requested_fields = requested_fields(&arguments);
            let method = arguments.get("method").and_then(Value::as_str);
            let policy_evaluation = instance_obj.policy_evaluation_for_request(
                tool_name,
                &model,
                method,
                &requested_fields,
                &global_mode,
            );
            let policy_outcome = if policy_evaluation.decision.is_denied() {
                AuditOutcome::Denied
            } else {
                AuditOutcome::Allowed
            };
            let _ = audit::record(
                AuditEvent::new(AuditEventKind::PolicyDecision, policy_outcome)
                    .with_context(&audit_context)
                    .with_instance(instance_obj.name.clone())
                    .with_details(json!({
                        "tool": tool_name.as_str(),
                        "model": model,
                        "explanation": policy_evaluation.explanation
                    })),
            );
            if policy_evaluation.decision.is_denied() {
                let mode_str = instance_obj.get_mode(&global_mode);
                let error = AppError::authorization(format!(
                    "Error: Tool '{}' requires '{}' capability, which is restricted for Odoo instance '{}' (Mode: '{}'). Permission denied: {}.",
                    tool_name.as_str(),
                    tool_name.capability(),
                    instance_obj.name,
                    mode_str,
                    policy_evaluation.explanation
                ));
                return Some(respond(ToolExecutionResult::Failure(error)));
            }

            // Get or create OdooClient dynamically
            let odoo_client = match client_manager
                .get_client(
                    &instance_obj,
                    connection_timeout,
                    request_timeout,
                    max_response_bytes,
                )
                .await
            {
                Ok(client) => client,
                Err(err) => {
                    let _ = audit::record(
                        AuditEvent::new(AuditEventKind::ToolCallCompleted, AuditOutcome::Failure)
                            .with_context(&audit_context)
                            .with_instance(instance_obj.name.clone())
                            .with_details(json!({
                                "tool": tool_name.as_str(),
                                "model": model,
                                "reason": "connection_failed"
                            })),
                    );
                    return Some(respond(ToolExecutionResult::Failure(err)));
                }
            };

            let request_context = request_context_with_principal(
                &session.client_identity,
                &params,
                instance_obj.name.clone(),
                authenticated_actor,
            )
            .with_tenant(instance_obj.tenant_id().to_string());
            let span = observability::Span::new(
                "tool_call",
                json!({
                    "request_id": request_context.request_id.to_string(),
                    "tool": tool_name.as_str(),
                    "model": model
                }),
            );
            let started = Instant::now();
            let _ = audit::record(
                AuditEvent::new(AuditEventKind::ExecutionStarted, AuditOutcome::Pending)
                    .with_context(&request_context)
                    .with_details(json!({
                        "tool": tool_name.as_str(),
                        "model": model
                    })),
            );
            let original_arguments = arguments.clone();
            let mut result = execute_tool_with_policy(
                tool_name,
                arguments,
                &request_context,
                &odoo_client,
                query_limits,
                approval_ttl_secs,
                MutationPolicy {
                    approval: &instance_obj.approval_policy,
                    risk: &instance_obj.risk_policy,
                },
            )
            .await;
            if let (Some(broker), true) = (elicitation, session.capabilities.elicitation) {
                let pending_approval = match &result {
                    ToolExecutionResult::ApprovalRequired(value) => Some(value.clone()),
                    ToolExecutionResult::Success(_) | ToolExecutionResult::Failure(_) => None,
                };
                if let Some(approval_value) = pending_approval
                    && let Some(approval_id) = approval_value
                        .pointer("/approval/id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                {
                    let outcome = broker
                        .elicit(
                            approval_elicitation_message(&approval_value),
                            approval_elicitation_schema(),
                            APPROVAL_ELICITATION_TIMEOUT,
                        )
                        .await;
                    match outcome {
                        ElicitationOutcome::Accepted(content)
                            if content.get("approve").and_then(Value::as_bool) == Some(true) =>
                        {
                            match ApprovalId::try_parse(&approval_id).and_then(|id| {
                                approval::approve_approval_with_context(id, &request_context)
                            }) {
                                Ok(_) => {
                                    let mut retry_arguments = original_arguments;
                                    retry_arguments["approval_id"] = json!(approval_id);
                                    result = execute_tool_with_policy(
                                        tool_name,
                                        retry_arguments,
                                        &request_context,
                                        &odoo_client,
                                        query_limits,
                                        approval_ttl_secs,
                                        MutationPolicy {
                                            approval: &instance_obj.approval_policy,
                                            risk: &instance_obj.risk_policy,
                                        },
                                    )
                                    .await;
                                }
                                Err(error) => result = ToolExecutionResult::Failure(error),
                            }
                        }
                        ElicitationOutcome::Accepted(_) | ElicitationOutcome::Declined => {
                            if let Ok(id) = ApprovalId::try_parse(&approval_id)
                                && approval::reject_approval_with_context(id, &request_context)
                                    .is_ok()
                            {
                                result = ToolExecutionResult::Failure(AppError::authorization(
                                    "Approval request was declined by the user",
                                ));
                            }
                        }
                        ElicitationOutcome::Cancelled | ElicitationOutcome::Unavailable => {}
                    }
                }
            }
            let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let outcome = audit_outcome(&result);
            let _ = audit::record(
                AuditEvent::new(AuditEventKind::ToolCallCompleted, outcome)
                    .with_context(&request_context)
                    .with_duration_ms(duration_ms)
                    .with_details(json!({
                        "tool": tool_name.as_str(),
                        "model": model
                    })),
            );
            let outcome_label = match outcome {
                AuditOutcome::Success => "success",
                AuditOutcome::Pending => "approval_required",
                AuditOutcome::Failure | AuditOutcome::Denied | AuditOutcome::Unknown => "failure",
                AuditOutcome::Allowed => "allowed",
            };
            span.finish(
                outcome_label,
                json!({
                    "request_id": request_context.request_id.to_string(),
                    "tool": tool_name.as_str(),
                    "model": model
                }),
            );

            Some(respond(result))
        }
        _ => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": "Method not found" }
        })),
    }
}

fn audit_outcome(result: &ToolExecutionResult) -> AuditOutcome {
    match result {
        ToolExecutionResult::Success(_) => AuditOutcome::Success,
        ToolExecutionResult::ApprovalRequired(_) => AuditOutcome::Pending,
        ToolExecutionResult::Failure(_) => AuditOutcome::Failure,
    }
}

fn approval_elicitation_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "approve": {
                "type": "boolean",
                "title": "Approve mutation",
                "description": "Set to true to approve and execute this high-risk mutation, or false to decline it."
            }
        },
        "required": ["approve"]
    })
}

fn approval_elicitation_message(approval: &Value) -> String {
    let kind = approval
        .pointer("/approval/operation_kind")
        .and_then(Value::as_str)
        .unwrap_or("mutation");
    let model = approval
        .pointer("/approval/model")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let instance = approval
        .pointer("/approval/instance")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let approval_id = approval
        .pointer("/approval/id")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let risk = approval
        .pointer("/risk/level")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let mut message = format!(
        "Approve high-risk Odoo {kind} on {model} for instance {instance} (risk: {risk}, approval: {approval_id})?"
    );
    if let Some(reason) = approval.pointer("/risk/reason").and_then(Value::as_str)
        && !reason.is_empty()
    {
        message.push_str(&format!(" Risk: {reason}."));
    }
    if let Some(summary) = summarize_approval(approval) {
        message.push(' ');
        message.push_str(&summary);
    }
    message
}

fn summarize_approval(approval: &Value) -> Option<String> {
    let summary = approval.pointer("/approval/summary")?;
    let mut parts = Vec::new();
    if let Some(workflow) = summary.get("workflow").and_then(Value::as_str) {
        let method = summary
            .get("method")
            .and_then(Value::as_str)
            .map(|method| format!(" ({method})"))
            .unwrap_or_default();
        parts.push(format!("workflow {workflow}{method}"));
    }
    if let Some(count) = summary
        .get("record_count")
        .and_then(Value::as_u64)
        .filter(|count| *count > 0)
    {
        let ids = summary
            .get("record_ids")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_i64)
                    .take(10)
                    .map(|id| id.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        if ids.is_empty() {
            parts.push(format!("records: {count}"));
        } else {
            parts.push(format!("records: {count} [{ids}]"));
        }
    }
    for (key, label) in [("values", "values"), ("kwargs", "arguments")] {
        if let Some(object) = summary
            .get(key)
            .and_then(Value::as_object)
            .filter(|object| !object.is_empty())
        {
            parts.push(format!("{label}: {}", Value::Object(object.clone())));
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut text = parts.join("; ");
    if text.chars().count() > 600 {
        text = text.chars().take(597).collect::<String>() + "...";
    }
    Some(text)
}

fn filtered_tool_definitions(config: &Config) -> Value {
    let definitions = tool_definitions();
    Value::Array(
        definitions
            .as_array()
            .into_iter()
            .flatten()
            .filter(|definition| {
                definition
                    .get("name")
                    .and_then(Value::as_str)
                    .is_none_or(|name| {
                        !config
                            .global_settings
                            .disabled_tools
                            .iter()
                            .any(|disabled| disabled.eq_ignore_ascii_case(name))
                    })
            })
            .cloned()
            .collect(),
    )
}

fn list_instances_result(config: &Config, revision: u64) -> ToolExecutionResult {
    let instances = config
        .instances
        .iter()
        .map(|instance| {
            let folder = instance
                .folder_id
                .as_ref()
                .and_then(|folder_id| config.folders.iter().find(|folder| folder.id == *folder_id))
                .map(|folder| json!({"id": folder.id, "name": folder.name}));
            json!({
                "id": instance.id,
                "name": instance.name,
                "active": instance.active,
                "mode": instance.get_mode(&config.global_settings.default_mode),
                "rpc_transport": instance.rpc_transport.as_str(),
                "folder": folder,
                "disabled_tools": instance.disabled_tools.clone().unwrap_or_default(),
                "has_credentials": !instance.password.is_empty()
                    || instance.password_env.is_some()
            })
        })
        .collect::<Vec<_>>();
    ToolExecutionResult::Success(json!({"revision": revision, "instances": instances}))
}

fn requested_fields(arguments: &Value) -> Vec<String> {
    let mut fields = arguments
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect::<Vec<_>>();
    if let Some(values) = arguments.get("vals").and_then(Value::as_object) {
        fields.extend(values.keys().cloned());
    }
    fields
}

#[cfg(test)]
async fn handle_request(
    req: Value,
    config: &Arc<RwLock<Config>>,
    client_manager: &ClientManager,
) -> Option<Value> {
    let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let runtime = McpRuntime::new(sender);
    handle_request_with_identity(
        req,
        config,
        client_manager,
        &runtime,
        None,
        None,
        &mut ClientSession::default(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::multi_instance_config;

    #[tokio::test]
    async fn test_initialize_request() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize"
        });

        let resp = handle_request(req, &config, &client_manager).await.unwrap();
        assert_eq!(resp["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(resp["result"]["serverInfo"]["name"], "odoo-erp-mcp");
        assert_eq!(
            resp["result"]["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
    }

    #[tokio::test]
    async fn initialize_captures_untrusted_client_identity_for_the_session() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let mut session = ClientSession::default();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": {"name": "codex", "version": "1.2.3"},
                "capabilities": {"elicitation": {}}
            }
        });

        let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let runtime = McpRuntime::new(sender);
        handle_request_with_identity(
            req,
            &config,
            &client_manager,
            &runtime,
            None,
            None,
            &mut session,
        )
        .await;

        let client = &session.client_identity;
        assert_eq!(client.name.as_deref(), Some("codex"));
        assert_eq!(client.version.as_deref(), Some("1.2.3"));
        assert_eq!(client.source, IdentitySource::McpInitialize);
        assert_eq!(
            client.source.trust(),
            crate::context::IdentityTrust::Untrusted
        );
        assert!(session.capabilities.elicitation);
    }

    #[tokio::test]
    async fn tool_call_elicitation_approves_and_retries_the_mutation() {
        use crate::test_support::{MockOdooServer, authentication_success, json_rpc_success};

        let odoo = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!(true)),
            json_rpc_success(json!([])),
        ])
        .await;
        let config: Arc<RwLock<Config>> = Arc::new(RwLock::new(
            serde_json::from_value(json!({
                "instances": [{
                    "id": "elicitation-instance",
                    "name": "Elicitation Instance",
                    "url": odoo.base_url().to_string(),
                    "db": "test-db",
                    "username": "admin",
                    "password": "secret",
                    "active": true,
                    "mode": "crud",
                    "rpc_transport": "jsonrpc"
                }],
                "prompts": []
            }))
            .unwrap(),
        ));
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let runtime = McpRuntime::new(sender);
        let broker = ElicitationBroker::new(runtime.clone());
        let core = Arc::new(tokio::sync::Mutex::new(
            McpCore::new(config, ClientManager::new(), runtime).with_elicitation(broker.clone()),
        ));
        core.lock()
            .await
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {"capabilities": {"elicitation": {}}}
            }))
            .await
            .unwrap();

        let tool_core = Arc::clone(&core);
        let pending = tokio::spawn(async move {
            tool_core
                .lock()
                .await
                .handle_request(json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "odoo-delete",
                        "arguments": {"model": "res.partner", "ids": [88_001]}
                    }
                }))
                .await
                .unwrap()
        });
        let request = tokio::time::timeout(Duration::from_secs(5), receiver.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(request["method"], "elicitation/create");
        assert!(
            request["params"]["message"]
                .as_str()
                .unwrap()
                .contains("res.partner")
        );
        assert!(broker.handle_response(&json!({
            "jsonrpc": "2.0",
            "id": request["id"],
            "result": {"action": "accept", "content": {"approve": true}}
        })));

        let response = tokio::time::timeout(Duration::from_secs(5), pending)
            .await
            .unwrap()
            .unwrap();

        assert_ne!(response["result"]["isError"], true);
        assert_eq!(response["result"]["content"][0]["text"], "true");
        assert_eq!(odoo.requests().await.len(), 3);
    }

    #[tokio::test]
    async fn tool_call_elicitation_decline_rejects_without_executing() {
        use crate::test_support::{MockOdooServer, authentication_success};

        let odoo = MockOdooServer::start(authentication_success(7)).await;
        let config: Arc<RwLock<Config>> = Arc::new(RwLock::new(
            serde_json::from_value(json!({
                "instances": [{
                    "id": "elicitation-instance",
                    "name": "Elicitation Instance",
                    "url": odoo.base_url().to_string(),
                    "db": "test-db",
                    "username": "admin",
                    "password": "secret",
                    "active": true,
                    "mode": "crud",
                    "rpc_transport": "jsonrpc"
                }],
                "prompts": []
            }))
            .unwrap(),
        ));
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let runtime = McpRuntime::new(sender);
        let broker = ElicitationBroker::new(runtime.clone());
        let core = Arc::new(tokio::sync::Mutex::new(
            McpCore::new(config, ClientManager::new(), runtime).with_elicitation(broker.clone()),
        ));
        core.lock()
            .await
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {"capabilities": {"elicitation": {}}}
            }))
            .await
            .unwrap();

        let tool_core = Arc::clone(&core);
        let pending = tokio::spawn(async move {
            tool_core
                .lock()
                .await
                .handle_request(json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "odoo-delete",
                        "arguments": {"model": "res.partner", "ids": [88_002]}
                    }
                }))
                .await
                .unwrap()
        });
        let request = tokio::time::timeout(Duration::from_secs(5), receiver.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(broker.handle_response(&json!({
            "jsonrpc": "2.0",
            "id": request["id"],
            "result": {"action": "decline"}
        })));

        let response = tokio::time::timeout(Duration::from_secs(5), pending)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(response["result"]["isError"], true);
        assert!(
            response["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("declined")
        );
        assert_eq!(odoo.requests().await.len(), 1);
        let request_state = crate::lifecycle::approval::list_approvals()
            .unwrap()
            .into_iter()
            .find(|request| request.summary.record_ids.contains(&88_002))
            .map(|request| request.state);
        assert_eq!(
            request_state,
            Some(crate::lifecycle::approval::ApprovalState::Rejected)
        );
    }

    #[test]
    fn approval_elicitation_message_includes_risk_and_target_summary() {
        let detail = json!({
            "approval": {
                "id": "approval-1",
                "operation_kind": "update",
                "model": "res.partner",
                "instance": "prod",
                "summary": {
                    "record_count": 2,
                    "record_ids": [1, 2],
                    "values": {"name": "Alpha"}
                }
            },
            "risk": {"level": "high", "reason": "bulk operation requires high risk"}
        });

        let message = approval_elicitation_message(&detail);

        assert!(message.contains("res.partner"));
        assert!(message.contains("approval: approval-1"));
        assert!(message.contains("bulk operation requires high risk"));
        assert!(message.contains("records: 2 [1, 2]"));
        assert!(message.contains("Alpha"));
    }

    #[test]
    fn initialize_detects_elicitation_capability_absence() {
        let without = json!({"params": {"capabilities": {}}});
        let with_null = json!({"params": {"capabilities": {"elicitation": null}}});
        let with = json!({"params": {"capabilities": {"elicitation": {}}}});

        assert!(!ClientCapabilities::from_initialize_request(&without).elicitation);
        assert!(!ClientCapabilities::from_initialize_request(&with_null).elicitation);
        assert!(ClientCapabilities::from_initialize_request(&with).elicitation);
    }

    #[tokio::test]
    async fn core_preserves_session_identity_across_requests() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let runtime = McpRuntime::new(sender);
        let mut core = McpCore::new(config, client_manager, runtime);
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": {"name": "codex", "version": "1.2.3"}
            }
        });

        core.handle_request(req).await;

        assert_eq!(core.session.client_identity.name.as_deref(), Some("codex"));
        assert_eq!(
            core.session.client_identity.version.as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            core.session.client_identity.source,
            IdentitySource::McpInitialize
        );
    }

    #[test]
    fn tool_request_context_propagates_all_identity_dimensions() {
        let client = ClientIdentity::claimed(
            Some("desktop-host".to_string()),
            Some("2.0".to_string()),
            IdentitySource::McpInitialize,
        );
        let params = json!({
            "_meta": {
                "agent": {"name": "finance-agent", "version": "4.1"},
                "actor": {"subject": "user-42", "displayName": "Ada"}
            }
        });

        let context = request_context(&client, &params, "production".to_string());

        assert_eq!(context.client, client);
        assert_eq!(context.agent.name.as_deref(), Some("finance-agent"));
        assert_eq!(context.agent.version.as_deref(), Some("4.1"));
        assert_eq!(context.agent.source, IdentitySource::RequestMetadata);
        assert_eq!(context.actor.subject.as_deref(), Some("user-42"));
        assert_eq!(context.actor.display_name.as_deref(), Some("Ada"));
        assert_eq!(context.actor.source, IdentitySource::RequestMetadata);
        assert_eq!(context.instance, "production");
    }

    #[test]
    fn authenticated_principal_overrides_request_metadata_actor() {
        let client = ClientIdentity::default();
        let params = json!({
            "_meta": {"actor": {"subject": "spoofed", "displayName": "Ada"}}
        });

        let context =
            request_context_with_principal(&client, &params, "prod".into(), Some("principal-1"));

        assert_eq!(context.actor.subject.as_deref(), Some("principal-1"));
        assert_eq!(context.actor.display_name.as_deref(), Some("Ada"));
        assert_eq!(context.actor.source, IdentitySource::AuthenticatedTransport);
        assert_eq!(
            context.actor.source.trust(),
            crate::context::IdentityTrust::Trusted
        );
    }

    #[tokio::test]
    async fn approval_tools_are_routed_without_an_odoo_connection() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {"name": "odoo-list-approvals", "arguments": {}}
        });

        let resp = handle_request(req, &config, &client_manager).await.unwrap();

        assert_ne!(resp["result"]["isError"], true);
        assert!(
            resp["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("\"approvals\"")
        );
    }

    #[test]
    fn absent_request_claims_remain_explicitly_unavailable() {
        let context = request_context(
            &ClientIdentity::default(),
            &json!({}),
            "sandbox".to_string(),
        );

        assert_eq!(context.client.source, IdentitySource::Unavailable);
        assert_eq!(context.agent.source, IdentitySource::Unavailable);
        assert_eq!(context.actor.source, IdentitySource::Unavailable);
        assert_eq!(context.instance, "sandbox");
    }

    #[tokio::test]
    async fn test_initialized_notification() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let req = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });

        let resp = handle_request(req, &config, &client_manager).await;
        assert!(resp.is_none());
    }

    #[tokio::test]
    async fn test_tools_list_request() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list"
        });

        let resp = handle_request(req, &config, &client_manager).await.unwrap();
        let tools = resp["result"]["tools"].as_array().unwrap();
        let expected_contracts = [
            ("odoo-search-read", &["model", "domain", "fields"][..]),
            ("odoo-search-count", &["model", "domain"][..]),
            (
                "odoo-read-group",
                &["model", "domain", "fields", "groupby"][..],
            ),
            ("odoo-create", &["model", "vals"][..]),
            ("odoo-copy", &["model", "id", "vals"][..]),
            ("odoo-update", &["model", "ids", "vals"][..]),
            ("odoo-delete", &["model", "ids"][..]),
            ("odoo-get-metadata", &["model", "fields"][..]),
            ("odoo-search", &["model", "domain"][..]),
            ("odoo-read", &["model", "ids", "fields"][..]),
            ("odoo-get-server-info", &[][..]),
            ("odoo-list-models", &[][..]),
            ("odoo-check-access", &["model", "operation"][..]),
            (
                "odoo-onchange",
                &["model", "values", "field_names", "fields_spec"][..],
            ),
            ("odoo-name-search", &["model", "name"][..]),
            ("odoo-get-views", &["model", "views"][..]),
            ("odoo-list-reports", &[][..]),
            ("odoo-render-report", &["report_name", "ids"][..]),
            ("odoo-create-batch", &["model", "vals_list"][..]),
            ("odoo-update-batch", &["model", "records"][..]),
            ("odoo-delete-batch", &["model", "ids"][..]),
            ("odoo-list-instances", &[][..]),
            ("odoo-preview", &["model", "kind"][..]),
            ("odoo-get-model-schema", &["model"][..]),
            ("odoo-get-relations", &["model"][..]),
            ("odoo-get-enum-values", &["model"][..]),
            ("odoo-get-required-fields", &["model"][..]),
            ("odoo-refresh-metadata", &[][..]),
            ("odoo-find-relation-path", &["from_model", "to_model"][..]),
            ("odoo-workflow", &["workflow", "model", "method", "ids"][..]),
            ("odoo-list-workflows", &[][..]),
            ("odoo-explain-relation", &["from_model", "to_model"][..]),
            ("odoo-aggregate", &["model", "fields"][..]),
            ("odoo-list-business-reports", &[][..]),
            ("odoo-business-report", &["report"][..]),
            ("odoo-plan-query", &["intent"][..]),
            ("odoo-list-approvals", &[][..]),
            ("odoo-approve", &["approval_id"][..]),
            ("odoo-reject", &["approval_id"][..]),
        ];

        assert_eq!(tools.len(), expected_contracts.len());
        for (name, required) in expected_contracts {
            let tool = tools
                .iter()
                .find(|tool| tool["name"] == name)
                .unwrap_or_else(|| panic!("missing tool contract: {name}"));

            assert!(
                tool["description"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty())
            );
            assert_eq!(tool["inputSchema"]["type"], "object");
            assert!(tool["inputSchema"]["properties"].is_object());
            assert_eq!(tool["inputSchema"]["required"], json!(required));
        }
    }

    #[tokio::test]
    async fn globally_disabled_tools_are_not_listed() {
        let config = multi_instance_config();
        config.write().unwrap().global_settings.disabled_tools = vec!["odoo-delete".to_string()];
        let client_manager = ClientManager::new();
        let req = json!({"jsonrpc": "2.0", "id": 20, "method": "tools/list"});

        let resp = handle_request(req, &config, &client_manager).await.unwrap();
        let tools = resp["result"]["tools"].as_array().unwrap();

        assert!(!tools.iter().any(|tool| tool["name"] == "odoo-delete"));
        assert!(tools.iter().any(|tool| tool["name"] == "odoo-search-read"));
    }

    #[tokio::test]
    async fn instance_disabled_tools_are_rejected_at_call_time() {
        let config = multi_instance_config();
        config.write().unwrap().instances[0].disabled_tools =
            Some(vec!["odoo-search-read".to_string()]);
        let client_manager = ClientManager::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "tools/call",
            "params": {
                "name": "odoo-search-read",
                "arguments": {
                    "instance": "1",
                    "model": "res.partner",
                    "domain": [],
                    "fields": ["id"]
                }
            }
        });

        let resp = handle_request(req, &config, &client_manager).await.unwrap();

        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(
            resp["result"]["structuredContent"]["error"]["code"],
            "TOOL_DISABLED"
        );
    }

    #[tokio::test]
    async fn test_tools_call_permission_denied_on_readonly() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "odoo-create",
                "arguments": {
                    "instance": "2",
                    "model": "res.partner",
                    "vals": { "name": "Test Partner" }
                }
            }
        });

        let resp = handle_request(req, &config, &client_manager).await.unwrap();
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("Permission denied"));
        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(
            resp["result"]["structuredContent"]["error"]["code"],
            "PERMISSION_DENIED"
        );
    }

    #[tokio::test]
    async fn test_tools_call_unknown_instance() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "odoo-search-read",
                "arguments": {
                    "instance": "nonexistent_instance",
                    "model": "res.partner"
                }
            }
        });

        let resp = handle_request(req, &config, &client_manager).await.unwrap();
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("not found"));
        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(
            resp["result"]["structuredContent"]["error"]["code"],
            "CONFIGURATION_ERROR"
        );
    }

    #[tokio::test]
    async fn test_unknown_tool_returns_structured_input_error() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "odoo-unknown",
                "arguments": {}
            }
        });

        let resp = handle_request(req, &config, &client_manager).await.unwrap();

        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(
            resp["result"]["structuredContent"]["error"]["code"],
            "INVALID_ARGUMENTS"
        );
    }

    #[tokio::test]
    async fn test_unknown_method() {
        let config = multi_instance_config();
        let client_manager = ClientManager::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "unknown/method"
        });

        let resp = handle_request(req, &config, &client_manager).await.unwrap();
        assert_eq!(resp["error"]["code"], -32601);
    }
}
