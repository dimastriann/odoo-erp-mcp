use crate::config::{Config, OdooInstance};
use crate::context::RequestContext;
use crate::error::AppError;
use crate::lifecycle::approval::{self, ApprovalId, ApprovalRequest, ApprovalState};
use crate::tools::arguments::{ApprovalDecisionArgs, ListApprovalsArgs};
use crate::tools::catalog::ToolName;
use crate::tools::result::ToolExecutionResult;
use serde_json::{Value, json};

pub(crate) fn execute_approval_tool(
    tool: ToolName,
    arguments: Value,
    context: &RequestContext,
    config: &Config,
) -> ToolExecutionResult {
    match tool {
        ToolName::ListApprovals => list_approvals(arguments, context, config),
        ToolName::Approve => decide(arguments, context, config, tool, true),
        ToolName::Reject => decide(arguments, context, config, tool, false),
        _ => ToolExecutionResult::Failure(AppError::internal(
            "approval handler received a non-approval tool",
        )),
    }
}

fn approval_instance<'a>(
    config: &'a Config,
    request: &ApprovalRequest,
) -> Option<&'a OdooInstance> {
    config
        .instances
        .iter()
        .find(|instance| instance.name == request.instance)
        .or_else(|| {
            config
                .instances
                .iter()
                .find(|instance| instance.id == request.instance)
        })
}

fn policy_denial(config: &Config, instance: &OdooInstance, tool: ToolName) -> Option<String> {
    let evaluation = instance.policy_evaluation_for_request(
        tool,
        "",
        None,
        &[],
        &config.global_settings.default_mode,
    );
    evaluation.decision.is_denied().then(|| {
        format!(
            "Error: Tool '{}' requires '{}' capability, which is restricted for Odoo instance '{}' (Mode: '{}'). Permission denied: {}.",
            tool.as_str(),
            tool.capability(),
            instance.name,
            instance.get_mode(&config.global_settings.default_mode),
            evaluation.explanation
        )
    })
}

fn list_approvals(
    arguments: Value,
    context: &RequestContext,
    config: &Config,
) -> ToolExecutionResult {
    let args: ListApprovalsArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(error) => return ToolExecutionResult::invalid_arguments("list-approvals", error),
    };
    let approvals = match approval::list_approvals() {
        Ok(approvals) => approvals,
        Err(error) => return ToolExecutionResult::Failure(error),
    };
    let filtered = approvals
        .into_iter()
        .filter(|request| {
            request.actor_subject == context.actor.subject
                && args.state.is_none_or(|state| request.state == state)
                && approval_instance(config, request).is_some_and(|instance| {
                    policy_denial(config, instance, ToolName::ListApprovals).is_none()
                })
        })
        .collect::<Vec<_>>();
    ToolExecutionResult::Success(json!({"approvals": filtered}))
}

fn decide(
    arguments: Value,
    context: &RequestContext,
    config: &Config,
    tool: ToolName,
    approve: bool,
) -> ToolExecutionResult {
    let args: ApprovalDecisionArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(error) => return ToolExecutionResult::invalid_arguments(tool.as_str(), error),
    };
    let id = match ApprovalId::try_parse(&args.approval_id) {
        Ok(id) => id,
        Err(error) => return ToolExecutionResult::Failure(error),
    };
    let request = match approval::get_approval(id) {
        Ok(request) => request,
        Err(error) => return ToolExecutionResult::Failure(error),
    };
    if request.actor_subject != context.actor.subject {
        return ToolExecutionResult::Failure(AppError::authorization(
            "Approval belongs to another actor",
        ));
    }
    let Some(instance) = approval_instance(config, &request) else {
        return ToolExecutionResult::Failure(AppError::authorization(format!(
            "Odoo instance {:?} for this approval is not configured",
            request.instance
        )));
    };
    if let Some(message) = policy_denial(config, instance, tool) {
        return ToolExecutionResult::Failure(AppError::authorization(message));
    }
    let decided = if approve {
        approval::approve_approval_with_context(id, context)
    } else {
        approval::reject_approval_with_context(id, context)
    };
    match decided {
        Ok(decided) => {
            let approved = decided.state == ApprovalState::Approved;
            let approval_id = decided.id.to_string();
            let mut response = json!({"approval": decided});
            if approved {
                response["retry_with"] = json!({"approval_id": approval_id});
                response["instructions"] = json!(
                    "Retry the original mutation call with identical arguments and the approval_id from retry_with."
                );
            } else {
                response["instructions"] = json!(
                    "The request was rejected. Do not retry the mutation unless the user asks."
                );
            }
            ToolExecutionResult::Success(response)
        }
        Err(error) => ToolExecutionResult::Failure(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{ActorIdentity, ClientIdentity, IdentitySource};
    use crate::lifecycle::operation::{Operation, OperationKind, OperationPayload};
    use crate::risk::RiskLevel;
    use std::time::{SystemTime, UNIX_EPOCH};
    use uuid::Uuid;

    fn now_seconds() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_secs() as i64)
    }

    fn context(subject: &str) -> RequestContext {
        RequestContext::identified(
            ClientIdentity::default(),
            Default::default(),
            ActorIdentity::claimed(
                Some(subject.to_string()),
                None,
                IdentitySource::RequestMetadata,
            ),
            "Instance One".to_string(),
        )
    }

    fn config(permissions: Option<Value>) -> Config {
        serde_json::from_value(json!({
            "instances": [{
                "id": "inst-1",
                "name": "Instance One",
                "url": "https://odoo.test",
                "db": "db",
                "username": "admin",
                "active": true,
                "mode": "crud",
                "permissions": permissions
            }],
            "prompts": []
        }))
        .unwrap()
    }

    fn pending_approval(actor: &str, marker: &str) -> (ApprovalId, RequestContext) {
        let owner = context(actor);
        let operation = Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({"ids": [1], "vals": {"name": marker}})).unwrap(),
        );
        let request = approval::request_approval(
            &operation,
            &owner,
            Some(RiskLevel::High),
            900,
            now_seconds(),
        )
        .unwrap();
        (request.id, owner)
    }

    #[test]
    fn approval_decision_requires_the_approve_capability() {
        let marker = Uuid::new_v4().to_string();
        let actor = format!("decision-actor-{marker}");
        let (approval_id, owner) = pending_approval(&actor, &marker);
        let config = config(None);

        let result = execute_approval_tool(
            ToolName::Approve,
            json!({"approval_id": approval_id.to_string()}),
            &owner,
            &config,
        );

        let ToolExecutionResult::Failure(error) = result else {
            panic!("legacy crud mode must not allow approvals");
        };
        assert!(matches!(error, AppError::Authorization { .. }));
        assert!(error.to_string().contains("approve"));
        assert_eq!(
            approval::get_approval(approval_id).unwrap().state,
            ApprovalState::Pending
        );
    }

    #[test]
    fn approval_tools_approve_list_and_reject_owned_requests() {
        let marker = Uuid::new_v4().to_string();
        let actor = format!("chat-actor-{marker}");
        let (approval_id, owner) = pending_approval(&actor, &marker);
        let config = config(Some(json!({"allow": ["read", "update", "approve"]})));

        let listed = execute_approval_tool(
            ToolName::ListApprovals,
            json!({"state": "pending"}),
            &owner,
            &config,
        );
        let ToolExecutionResult::Success(listed) = listed else {
            panic!("approval listing should succeed");
        };
        let approvals = listed["approvals"].as_array().unwrap();
        assert!(
            approvals
                .iter()
                .any(|approval| approval["id"] == approval_id.to_string())
        );

        let other = context(&format!("other-actor-{marker}"));
        let denied = execute_approval_tool(
            ToolName::Approve,
            json!({"approval_id": approval_id.to_string()}),
            &other,
            &config,
        );
        assert!(matches!(
            denied,
            ToolExecutionResult::Failure(AppError::Authorization { .. })
        ));

        let approved = execute_approval_tool(
            ToolName::Approve,
            json!({"approval_id": approval_id.to_string()}),
            &owner,
            &config,
        );
        let ToolExecutionResult::Success(approved) = approved else {
            panic!("approval should succeed");
        };
        assert_eq!(approved["approval"]["state"], "approved");
        assert_eq!(
            approved["retry_with"]["approval_id"],
            approval_id.to_string()
        );
        assert!(
            approved["instructions"]
                .as_str()
                .unwrap()
                .contains("identical arguments")
        );

        let (rejected_id, owner) = pending_approval(&actor, &format!("{marker}-reject"));
        let rejected = execute_approval_tool(
            ToolName::Reject,
            json!({"approval_id": rejected_id.to_string()}),
            &owner,
            &config,
        );
        let ToolExecutionResult::Success(rejected) = rejected else {
            panic!("rejection should succeed");
        };
        assert_eq!(rejected["approval"]["state"], "rejected");
        assert!(rejected.get("retry_with").is_none());
    }
}
