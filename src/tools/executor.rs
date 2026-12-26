use crate::analytics;
use crate::audit::{self, AuditEvent, AuditEventKind, AuditOutcome};
use crate::context::RequestContext;
use crate::domain::{DomainLimits, validate_domain_security};
use crate::lifecycle::approval::{self, ApprovalId, ApprovalPolicy, ApprovalState};
use crate::lifecycle::idempotency::{
    IdempotencyKey, IdempotencyRecord, IdempotencyState, IdempotencyStorage,
    InMemoryIdempotencyStorage,
};
use crate::lifecycle::operation::{
    Operation, OperationClass, OperationExecutor, OperationKind, OperationPayload,
};
use crate::lifecycle::preview;
use crate::lifecycle::verification::{self, VerificationStatus};
use crate::metadata;
use crate::odoo::OdooClient;
use crate::planner;
use crate::risk::{RiskEvaluator, RiskPolicy};
use crate::tools::arguments::{
    AggregateArgs, BusinessReportArgs, CheckAccessArgs, CopyArgs, CreateArgs, CreateBatchArgs,
    DeleteArgs, DeleteBatchArgs, EnumValuesArgs, GetViewsArgs, ListModelsArgs, ListReportsArgs,
    ModelFieldsArgs, ModelOnlyArgs, ModelSchemaArgs, NameSearchArgs, OnchangeArgs, PlanQueryArgs,
    PreviewArgs, ReadArgs, ReadGroupArgs, RefreshMetadataArgs, RelationPathArgs, RelationsArgs,
    RenderReportArgs, SearchArgs, SearchDomainArgs, SearchReadArgs, UpdateArgs, UpdateBatchArgs,
    WorkflowArgs,
};
use crate::tools::catalog::ToolName;
use crate::tools::context::validate_context;
use crate::tools::fields::{validate_field_count, validate_field_names};
use crate::tools::pagination::{add_total_count, fetch_limit, paginated_result, resolve_limit};
use crate::tools::protection::{QueryLimits, validate_order, validate_response_record_count};
use crate::tools::records::validate_read_id_count;
use crate::tools::result::ToolExecutionResult;
use crate::workflows;
use serde_json::{Map, Value, json};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
pub(crate) struct MutationPolicy<'a> {
    pub(crate) approval: &'a ApprovalPolicy,
    pub(crate) risk: &'a RiskPolicy,
}

fn validate_idempotency_key(key: Option<&str>) -> Result<(), String> {
    key.map(IdempotencyKey::new)
        .transpose()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn idempotency_storage() -> &'static Mutex<InMemoryIdempotencyStorage> {
    static STORAGE: OnceLock<Mutex<InMemoryIdempotencyStorage>> = OnceLock::new();
    STORAGE.get_or_init(|| Mutex::new(InMemoryIdempotencyStorage::default()))
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64)
}

async fn execute_idempotent(
    odoo: &OdooClient,
    operation: &Operation,
    context: &RequestContext,
    key: Option<String>,
) -> Result<Value, AppError> {
    let Some(key) = key else {
        return execute_verified(odoo, operation, context).await;
    };
    let key = IdempotencyKey::new(key)?;
    {
        let mut storage = idempotency_storage()
            .lock()
            .map_err(|_| AppError::internal("Idempotency storage lock is poisoned"))?;
        if let Some(existing) = storage.get(&key)? {
            existing.ensure_reuse_allowed(operation, context)?;
            match existing.state {
                IdempotencyState::Succeeded => {
                    return existing
                        .stored_result()
                        .cloned()
                        .ok_or_else(|| AppError::internal("Stored idempotency result is missing"));
                }
                IdempotencyState::Pending => {
                    return Err(AppError::authorization(
                        "An identical idempotent request is already in progress",
                    ));
                }
                IdempotencyState::Failed | IdempotencyState::Unknown => {
                    return Err(AppError::internal(
                        "Idempotent request has an unresolved state",
                    ));
                }
                IdempotencyState::Expired => {}
            }
        }
        let record =
            IdempotencyRecord::for_operation(key.clone(), operation, context, now_seconds(), 900)?;
        storage.insert(record)?;
    }
    let result = execute_verified(odoo, operation, context).await;
    let mut storage = idempotency_storage()
        .lock()
        .map_err(|_| AppError::internal("Idempotency storage lock is poisoned"))?;
    let mut record = storage
        .get(&key)?
        .ok_or_else(|| AppError::internal("Idempotency record disappeared during execution"))?;
    match &result {
        Ok(value) => record.succeed(value.clone())?,
        Err(error) => record.fail(json!({"error": error.to_string()}))?,
    }
    storage.update(record)?;
    result
}

async fn execute_verified(
    odoo: &OdooClient,
    operation: &Operation,
    context: &RequestContext,
) -> Result<Value, AppError> {
    let response = OperationExecutor::new(odoo).execute(operation).await?;
    let verification = match operation.kind {
        OperationKind::Create | OperationKind::Copy => {
            let id = response.as_i64().ok_or_else(|| {
                AppError::protocol("Mutation did not return a record ID for verification")
            })?;
            verification::verify_create(odoo, operation, id).await?
        }
        OperationKind::Update => verification::verify_update(odoo, operation).await?,
        OperationKind::Delete => verification::verify_delete(odoo, operation).await?,
    };
    let verified = verification.status == VerificationStatus::Verified;
    let _ = audit::record(
        AuditEvent::new(
            if verified {
                AuditEventKind::VerificationSucceeded
            } else {
                AuditEventKind::VerificationFailed
            },
            if verified {
                AuditOutcome::Success
            } else {
                AuditOutcome::Failure
            },
        )
        .with_context(context)
        .with_operation(operation)
        .with_details(json!({
            "status": verification.status,
            "checked_records": verification.checked_records,
            "mismatches": verification.mismatches
        })),
    );
    if !verified {
        let detail = if verification.mismatches.is_empty() {
            "no verification details".to_string()
        } else {
            verification.mismatches.join("; ")
        };
        let status = match verification.status {
            VerificationStatus::Verified => "verified",
            VerificationStatus::Mismatch => "mismatch",
            VerificationStatus::Partial => "partial",
            VerificationStatus::Unknown => "unknown",
        };
        return Err(AppError::verification(format!(
            "Mutation executed but verification ended with status {status}: {detail}. Do not retry this mutation blindly; read the affected records to confirm the final state."
        )));
    }
    Ok(response)
}

fn authorize_mutation(
    operation: &Operation,
    context: &RequestContext,
    approval_id: Option<String>,
    approval_ttl_secs: u64,
    policy: MutationPolicy<'_>,
) -> Result<(), ToolExecutionResult> {
    if let Some(approval_id) = approval_id {
        let approval_id =
            ApprovalId::try_parse(&approval_id).map_err(ToolExecutionResult::Failure)?;
        approval::consume_approval(approval_id, operation, context)
            .map_err(ToolExecutionResult::Failure)?;
        return Ok(());
    }
    let assessment = RiskEvaluator::new(policy.risk.clone()).assess(operation);
    if policy.approval.bypasses_default_gate(assessment.level) {
        let _ = audit::record(
            AuditEvent::new(AuditEventKind::ApprovalBypassed, AuditOutcome::Allowed)
                .with_context(context)
                .with_operation(operation)
                .with_risk(assessment.level)
                .with_details(json!({
                    "mode": "disabled",
                    "min_risk": policy.approval.min_risk,
                    "reason": assessment.reason
                })),
        );
        return Ok(());
    }
    if !policy.approval.requires_approval(assessment.level) {
        return Ok(());
    }
    match approval::consume_matching_approved(operation, context) {
        Ok(Some(_)) => return Ok(()),
        Ok(None) => {}
        Err(error) => return Err(ToolExecutionResult::Failure(error)),
    }
    let ttl = i64::try_from(approval_ttl_secs).unwrap_or(i64::MAX);
    let request = approval::request_approval(
        operation,
        context,
        Some(assessment.level),
        ttl,
        now_seconds(),
    )
    .map_err(ToolExecutionResult::Failure)?;
    let instructions = if request.state == ApprovalState::Approved {
        "Approval already granted. Retry the same tool call with identical arguments and approval_id from retry_with."
    } else {
        "Human approval is required. Approve this request in the approval inbox or with odoo-approve, then retry the same tool call with identical arguments and approval_id from retry_with. Do not change arguments or create a new request."
    };
    Err(ToolExecutionResult::ApprovalRequired(json!({
        "status": "approval_required",
        "approval": request,
        "risk": assessment,
        "retry_with": {"approval_id": request.id.to_string()},
        "instructions": instructions
    })))
}

async fn execute_mutation(
    odoo: &OdooClient,
    operation: &Operation,
    context: &RequestContext,
    key: Option<String>,
    approval_id: Option<String>,
    approval_ttl_secs: u64,
    policy: MutationPolicy<'_>,
) -> ToolExecutionResult {
    if let Err(result) =
        authorize_mutation(operation, context, approval_id, approval_ttl_secs, policy)
    {
        return result;
    }
    ToolExecutionResult::from_app_error(execute_idempotent(odoo, operation, context, key).await)
}

fn derive_batch_key(key: &Option<String>, index: usize) -> Option<String> {
    key.as_ref().map(|key| format!("{key}:{index}"))
}

fn batch_item_result(index: usize, result: &ToolExecutionResult) -> Value {
    match result {
        ToolExecutionResult::Success(value) => json!({
            "index": index,
            "status": "succeeded",
            "result": value
        }),
        ToolExecutionResult::ApprovalRequired(value) => json!({
            "index": index,
            "status": "approval_required",
            "detail": value
        }),
        ToolExecutionResult::Failure(error) => json!({
            "index": index,
            "status": "failed",
            "error": error.structured_response()
        }),
    }
}

fn batch_result(operation: &str, items: Vec<Value>) -> ToolExecutionResult {
    let succeeded = items
        .iter()
        .filter(|item| item["status"] == "succeeded")
        .count();
    let failed = items.len().saturating_sub(succeeded);
    ToolExecutionResult::Success(json!({
        "batch": {
            "operation": operation,
            "requested": items.len(),
            "succeeded": succeeded,
            "failed": failed,
            "items": items
        }
    }))
}

async fn execute_create_batch(
    odoo: &OdooClient,
    args: CreateBatchArgs,
    context: &RequestContext,
    limits: QueryLimits,
    approval_ttl_secs: u64,
    policy: MutationPolicy<'_>,
) -> ToolExecutionResult {
    if args.vals_list.is_empty() {
        return ToolExecutionResult::Failure(AppError::input_validation(
            "vals_list must contain at least one record",
        ));
    }
    if args.vals_list.len() > limits.max_batch_size {
        return ToolExecutionResult::Failure(AppError::input_validation(format!(
            "batch size {} exceeds the configured maximum of {}",
            args.vals_list.len(),
            limits.max_batch_size
        )));
    }
    let batch_payload = OperationPayload::new(json!({"vals_list": args.vals_list}))
        .expect("batch create payload is an object");
    let batch_operation = Operation::new(OperationKind::Create, args.model.clone(), batch_payload);
    if let Err(result) = authorize_mutation(
        &batch_operation,
        context,
        args.approval_id,
        approval_ttl_secs,
        policy,
    ) {
        return result;
    }
    let mut items = Vec::with_capacity(args.vals_list.len());
    for (index, vals) in args.vals_list.into_iter().enumerate() {
        let payload = OperationPayload::new(json!({"vals": vals}))
            .expect("single create payload is an object");
        let operation = Operation::new(OperationKind::Create, args.model.clone(), payload);
        let result = execute_idempotent(
            odoo,
            &operation,
            context,
            derive_batch_key(&args.idempotency_key, index),
        )
        .await;
        items.push(batch_item_result(
            index,
            &ToolExecutionResult::from_app_error(result),
        ));
    }
    batch_result("create", items)
}

async fn execute_update_batch(
    odoo: &OdooClient,
    args: UpdateBatchArgs,
    context: &RequestContext,
    limits: QueryLimits,
    approval_ttl_secs: u64,
    policy: MutationPolicy<'_>,
) -> ToolExecutionResult {
    if args.records.is_empty() {
        return ToolExecutionResult::Failure(AppError::input_validation(
            "records must contain at least one entry",
        ));
    }
    if args.records.len() > limits.max_batch_size {
        return ToolExecutionResult::Failure(AppError::input_validation(format!(
            "batch size {} exceeds the configured maximum of {}",
            args.records.len(),
            limits.max_batch_size
        )));
    }
    let ids = args
        .records
        .iter()
        .map(|record| record.id)
        .collect::<Vec<_>>();
    let records = args
        .records
        .iter()
        .map(|record| json!({"id": record.id, "vals": record.vals}))
        .collect::<Vec<_>>();
    let batch_payload = OperationPayload::new(json!({"ids": ids, "records": records}))
        .expect("batch update payload is an object");
    let batch_operation = Operation::new(OperationKind::Update, args.model.clone(), batch_payload);
    if let Err(result) = authorize_mutation(
        &batch_operation,
        context,
        args.approval_id,
        approval_ttl_secs,
        policy,
    ) {
        return result;
    }
    let mut items = Vec::with_capacity(args.records.len());
    for (index, record) in args.records.into_iter().enumerate() {
        let payload = OperationPayload::new(json!({"ids": [record.id], "vals": record.vals}))
            .expect("single update payload is an object");
        let operation = Operation::new(OperationKind::Update, args.model.clone(), payload);
        let result = execute_idempotent(
            odoo,
            &operation,
            context,
            derive_batch_key(&args.idempotency_key, index),
        )
        .await;
        items.push(batch_item_result(
            index,
            &ToolExecutionResult::from_app_error(result),
        ));
    }
    batch_result("update", items)
}

async fn execute_delete_batch(
    odoo: &OdooClient,
    args: DeleteBatchArgs,
    context: &RequestContext,
    limits: QueryLimits,
    approval_ttl_secs: u64,
    policy: MutationPolicy<'_>,
) -> ToolExecutionResult {
    if args.ids.is_empty() {
        return ToolExecutionResult::Failure(AppError::input_validation(
            "ids must contain at least one record",
        ));
    }
    if args.ids.len() > limits.max_batch_size {
        return ToolExecutionResult::Failure(AppError::input_validation(format!(
            "batch size {} exceeds the configured maximum of {}",
            args.ids.len(),
            limits.max_batch_size
        )));
    }
    let batch_payload =
        OperationPayload::new(json!({"ids": args.ids})).expect("batch delete payload is an object");
    let batch_operation = Operation::new(OperationKind::Delete, args.model.clone(), batch_payload);
    if let Err(result) = authorize_mutation(
        &batch_operation,
        context,
        args.approval_id,
        approval_ttl_secs,
        policy,
    ) {
        return result;
    }
    let mut items = Vec::with_capacity(args.ids.len());
    for (index, id) in args.ids.into_iter().enumerate() {
        let payload = OperationPayload::new(json!({"ids": [id]}))
            .expect("single delete payload is an object");
        let operation = Operation::new(OperationKind::Delete, args.model.clone(), payload);
        let result = execute_idempotent(
            odoo,
            &operation,
            context,
            derive_batch_key(&args.idempotency_key, index),
        )
        .await;
        items.push(batch_item_result(
            index,
            &ToolExecutionResult::from_app_error(result),
        ));
    }
    batch_result("delete", items)
}

async fn execute_workflow(
    odoo: &OdooClient,
    workflow: &workflows::WorkflowDefinition,
    ids: Vec<i64>,
    kwargs: Map<String, Value>,
    operation: &Operation,
    context: &RequestContext,
    key: Option<String>,
) -> Result<Value, AppError> {
    let Some(key) = key else {
        return odoo
            .call_method(workflow.model, workflow.method, ids, kwargs)
            .await;
    };
    let key = IdempotencyKey::new(key)?;
    {
        let mut storage = idempotency_storage()
            .lock()
            .map_err(|_| AppError::internal("Idempotency storage lock is poisoned"))?;
        if let Some(existing) = storage.get(&key)? {
            existing.ensure_reuse_allowed(operation, context)?;
            match existing.state {
                IdempotencyState::Succeeded => {
                    return existing
                        .stored_result()
                        .cloned()
                        .ok_or_else(|| AppError::internal("Stored idempotency result is missing"));
                }
                IdempotencyState::Pending => {
                    return Err(AppError::authorization(
                        "An identical idempotent request is already in progress",
                    ));
                }
                IdempotencyState::Failed | IdempotencyState::Unknown => {
                    return Err(AppError::internal(
                        "Idempotent request has an unresolved state",
                    ));
                }
                IdempotencyState::Expired => {}
            }
        }
        let record =
            IdempotencyRecord::for_operation(key.clone(), operation, context, now_seconds(), 900)?;
        storage.insert(record)?;
    }
    let result = odoo
        .call_method(workflow.model, workflow.method, ids, kwargs)
        .await;
    let mut storage = idempotency_storage()
        .lock()
        .map_err(|_| AppError::internal("Idempotency storage lock is poisoned"))?;
    let mut record = storage
        .get(&key)?
        .ok_or_else(|| AppError::internal("Idempotency record disappeared during execution"))?;
    match &result {
        Ok(value) => record.succeed(value.clone())?,
        Err(error) => record.fail(json!({"error": error.to_string()}))?,
    }
    storage.update(record)?;
    result
}

fn validate_query_domain(domain: &Value, limits: QueryLimits) -> Result<(), String> {
    validate_domain_security(
        domain,
        DomainLimits {
            max_depth: limits.max_domain_depth,
            max_terms: limits.max_domain_terms,
            max_in_values: limits.max_domain_in_values,
        },
    )
}

#[cfg(test)]
pub(crate) async fn execute_tool(
    name: ToolName,
    arguments: Value,
    context: &RequestContext,
    odoo: &OdooClient,
    limits: QueryLimits,
    approval_ttl_secs: u64,
) -> ToolExecutionResult {
    let approval_policy = ApprovalPolicy::default();
    let risk_policy = RiskPolicy::default();
    execute_tool_with_policy(
        name,
        arguments,
        context,
        odoo,
        limits,
        approval_ttl_secs,
        MutationPolicy {
            approval: &approval_policy,
            risk: &risk_policy,
        },
    )
    .await
}

pub(crate) async fn execute_tool_with_policy(
    name: ToolName,
    arguments: Value,
    context: &RequestContext,
    odoo: &OdooClient,
    limits: QueryLimits,
    approval_ttl_secs: u64,
    policy: MutationPolicy<'_>,
) -> ToolExecutionResult {
    let model = arguments
        .get("model")
        .and_then(|m| m.as_str())
        .unwrap_or("");
    if name.requires_model() && model.is_empty() {
        return ToolExecutionResult::Failure(AppError::input_validation(
            "Error: Missing required parameter 'model'",
        ));
    }
    let mut odoo_context = arguments.get("context").and_then(Value::as_object).cloned();
    if let Some(company) = arguments.get("company_id") {
        let company_id = match company.as_i64() {
            Some(company_id) if company_id > 0 => company_id,
            _ => {
                return ToolExecutionResult::Failure(AppError::input_validation(
                    "company_id must be a positive integer",
                ));
            }
        };
        odoo_context
            .get_or_insert_with(Map::new)
            .entry("company_id".to_string())
            .or_insert_with(|| json!(company_id));
    }
    if let Err(error) = validate_context(odoo_context.as_ref(), limits) {
        return ToolExecutionResult::Failure(AppError::input_validation(format!(
            "Error: Invalid context: {error}"
        )));
    }
    let scoped_odoo = odoo.with_context(odoo_context);
    let odoo = &scoped_odoo;

    match name {
        ToolName::SearchRead => {
            let args: SearchReadArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("search-read", error),
            };
            if let Err(error) = validate_query_domain(&args.domain, limits) {
                return ToolExecutionResult::invalid_arguments("search-read domain", error);
            }
            if let Err(error) = validate_field_count(&args.fields, limits.max_requested_fields) {
                return ToolExecutionResult::invalid_arguments("search-read fields", error);
            }
            if let Err(error) = validate_field_names(&args.fields) {
                return ToolExecutionResult::invalid_arguments("search-read fields", error);
            }
            let limit = match resolve_limit(args.limit, limits.max_query_limit) {
                Ok(limit) => limit,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("search-read limit", error);
                }
            };
            if let Some(order) = args.order.as_deref()
                && let Err(error) = validate_order(order)
            {
                return ToolExecutionResult::invalid_arguments("search-read order", error);
            }
            let count_domain = args.include_total.then(|| args.domain.clone());
            let result = odoo
                .search_read(
                    &args.model,
                    args.domain,
                    args.fields,
                    args.offset,
                    fetch_limit(limit),
                    args.order.as_deref(),
                )
                .await;
            let mut page = validate_response_record_count(
                paginated_result(result, args.offset, limit),
                limits.max_response_records,
            );
            if page.is_ok()
                && let Some(domain) = count_domain
            {
                page = add_total_count(page, odoo.search_count(&args.model, domain).await);
            }
            ToolExecutionResult::from_app_error(page)
        }
        ToolName::SearchCount => {
            let args: SearchDomainArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("search-count", error);
                }
            };
            if let Err(error) = validate_query_domain(&args.domain, limits) {
                return ToolExecutionResult::invalid_arguments("search-count domain", error);
            }
            ToolExecutionResult::from_app_error(odoo.search_count(&args.model, args.domain).await)
        }
        ToolName::ReadGroup => {
            let args: ReadGroupArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("read-group", error),
            };
            if let Err(error) = validate_query_domain(&args.domain, limits) {
                return ToolExecutionResult::invalid_arguments("read-group domain", error);
            }
            if let Err(error) = validate_field_count(&args.fields, limits.max_requested_fields) {
                return ToolExecutionResult::invalid_arguments("read-group fields", error);
            }
            if let Err(error) = validate_field_names(&args.fields) {
                return ToolExecutionResult::invalid_arguments("read-group fields", error);
            }
            let limit = match resolve_limit(args.limit, limits.max_query_limit) {
                Ok(limit) => limit,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("read-group limit", error);
                }
            };
            if let Some(orderby) = args.orderby.as_deref()
                && let Err(error) = validate_order(orderby)
            {
                return ToolExecutionResult::invalid_arguments("read-group orderby", error);
            }
            let result = odoo
                .read_group(
                    &args.model,
                    args.domain,
                    args.fields,
                    args.groupby,
                    args.offset,
                    limit,
                    args.orderby.as_deref(),
                )
                .await;
            ToolExecutionResult::from_app_error(validate_response_record_count(
                result,
                limits.max_response_records,
            ))
        }
        ToolName::Create => {
            let args: CreateArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("create", error),
            };
            if let Err(error) = validate_idempotency_key(args.idempotency_key.as_deref()) {
                return ToolExecutionResult::invalid_arguments("create", error);
            }
            let payload = OperationPayload::new(json!({ "vals": args.vals }))
                .expect("create arguments always form an object payload");
            let operation = Operation::new(OperationKind::Create, args.model, payload);
            execute_mutation(
                odoo,
                &operation,
                context,
                args.idempotency_key,
                args.approval_id,
                approval_ttl_secs,
                policy,
            )
            .await
        }
        ToolName::Copy => {
            let args: CopyArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("copy", error),
            };
            if let Err(error) = validate_idempotency_key(args.idempotency_key.as_deref()) {
                return ToolExecutionResult::invalid_arguments("copy", error);
            }
            let payload = OperationPayload::new(json!({
                "id": args.id,
                "vals": args.vals,
            }))
            .expect("copy arguments always form an object payload");
            let operation = Operation::new(OperationKind::Copy, args.model, payload);
            execute_mutation(
                odoo,
                &operation,
                context,
                args.idempotency_key,
                args.approval_id,
                approval_ttl_secs,
                policy,
            )
            .await
        }
        ToolName::Update => {
            let args: UpdateArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("update", error),
            };
            if let Err(error) = validate_idempotency_key(args.idempotency_key.as_deref()) {
                return ToolExecutionResult::invalid_arguments("update", error);
            }
            let payload = OperationPayload::new(json!({
                "ids": args.ids,
                "vals": args.vals,
            }))
            .expect("update arguments always form an object payload");
            let operation = Operation::new(OperationKind::Update, args.model, payload);
            execute_mutation(
                odoo,
                &operation,
                context,
                args.idempotency_key,
                args.approval_id,
                approval_ttl_secs,
                policy,
            )
            .await
        }
        ToolName::Delete => {
            let args: DeleteArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("delete", error),
            };
            if let Err(error) = validate_idempotency_key(args.idempotency_key.as_deref()) {
                return ToolExecutionResult::invalid_arguments("delete", error);
            }
            let payload = OperationPayload::new(json!({ "ids": args.ids }))
                .expect("delete arguments always form an object payload");
            let operation = Operation::new(OperationKind::Delete, args.model, payload);
            execute_mutation(
                odoo,
                &operation,
                context,
                args.idempotency_key,
                args.approval_id,
                approval_ttl_secs,
                policy,
            )
            .await
        }
        ToolName::GetMetadata => {
            let args: ModelFieldsArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("metadata", error),
            };
            if let Err(error) = validate_field_count(&args.fields, limits.max_requested_fields) {
                return ToolExecutionResult::invalid_arguments("metadata fields", error);
            }
            if let Err(error) = validate_field_names(&args.fields) {
                return ToolExecutionResult::invalid_arguments("metadata fields", error);
            }
            ToolExecutionResult::from_app_error(odoo.get_metadata(&args.model, args.fields).await)
        }
        ToolName::Search => {
            let args: SearchArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("search", error),
            };
            if let Err(error) = validate_query_domain(&args.domain, limits) {
                return ToolExecutionResult::invalid_arguments("search domain", error);
            }
            let limit = match resolve_limit(args.limit, limits.max_query_limit) {
                Ok(limit) => limit,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("search limit", error);
                }
            };
            if let Some(order) = args.order.as_deref()
                && let Err(error) = validate_order(order)
            {
                return ToolExecutionResult::invalid_arguments("search order", error);
            }
            let count_domain = args.include_total.then(|| args.domain.clone());
            let result = odoo
                .search(
                    &args.model,
                    args.domain,
                    args.offset,
                    fetch_limit(limit),
                    args.order.as_deref(),
                )
                .await;
            let mut page = validate_response_record_count(
                paginated_result(result, args.offset, limit),
                limits.max_response_records,
            );
            if page.is_ok()
                && let Some(domain) = count_domain
            {
                page = add_total_count(page, odoo.search_count(&args.model, domain).await);
            }
            ToolExecutionResult::from_app_error(page)
        }
        ToolName::Read => {
            let args: ReadArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("read", error),
            };
            if let Err(error) = validate_read_id_count(&args.ids, limits.max_read_ids) {
                return ToolExecutionResult::invalid_arguments("read IDs", error);
            }
            if let Err(error) = validate_field_count(&args.fields, limits.max_requested_fields) {
                return ToolExecutionResult::invalid_arguments("read fields", error);
            }
            if let Err(error) = validate_field_names(&args.fields) {
                return ToolExecutionResult::invalid_arguments("read fields", error);
            }
            let result = odoo.read(&args.model, args.ids, args.fields).await;
            ToolExecutionResult::from_app_error(validate_response_record_count(
                result,
                limits.max_response_records,
            ))
        }
        ToolName::GetServerInfo => ToolExecutionResult::from_app_error(odoo.server_info().await),
        ToolName::ListModels => {
            let args: ListModelsArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("list-models", error),
            };
            if let Err(error) = validate_query_domain(&args.domain, limits) {
                return ToolExecutionResult::invalid_arguments("list-models domain", error);
            }
            let limit = match resolve_limit(args.limit, limits.max_query_limit) {
                Ok(limit) => limit,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("list-models limit", error);
                }
            };
            let count_domain = args.include_total.then(|| args.domain.clone());
            let result = odoo
                .list_models(args.domain, args.offset, fetch_limit(limit))
                .await;
            let mut page = validate_response_record_count(
                paginated_result(result, args.offset, limit),
                limits.max_response_records,
            );
            if page.is_ok()
                && let Some(domain) = count_domain
            {
                page = add_total_count(page, odoo.search_count("ir.model", domain).await);
            }
            ToolExecutionResult::from_app_error(page)
        }
        ToolName::CheckAccess => {
            let args: CheckAccessArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("check-access", error),
            };
            if !matches!(
                args.operation.as_str(),
                "read" | "write" | "create" | "unlink"
            ) {
                return ToolExecutionResult::Failure(AppError::input_validation(
                    "operation must be one of read, write, create, or unlink",
                ));
            }
            let ids = args.ids.unwrap_or_default();
            if let Err(error) = validate_read_id_count(&ids, limits.max_read_ids) {
                return ToolExecutionResult::invalid_arguments("check-access IDs", error);
            }
            let result = odoo
                .check_access(&args.model, &args.operation, ids.clone())
                .await;
            match result {
                Ok(mut value) => {
                    value["model"] = Value::String(args.model);
                    value["operation"] = Value::String(args.operation);
                    value["checked_ids"] = json!(ids);
                    ToolExecutionResult::Success(value)
                }
                Err(error) => ToolExecutionResult::Failure(error),
            }
        }
        ToolName::Onchange => {
            let args: OnchangeArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("onchange", error),
            };
            ToolExecutionResult::from_app_error(
                odoo.onchange(
                    &args.model,
                    Value::Object(args.values),
                    json!(args.field_names),
                    Value::Object(args.fields_spec),
                )
                .await,
            )
        }
        ToolName::NameSearch => {
            let args: NameSearchArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("name-search", error),
            };
            if args.name.trim().is_empty() {
                return ToolExecutionResult::Failure(AppError::input_validation(
                    "name must not be empty",
                ));
            }
            if let Err(error) = validate_query_domain(&args.domain, limits) {
                return ToolExecutionResult::invalid_arguments("name-search domain", error);
            }
            let limit = match resolve_limit(args.limit, limits.max_query_limit) {
                Ok(limit) => limit,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("name-search limit", error);
                }
            };
            ToolExecutionResult::from_app_error(
                odoo.name_search(
                    &args.model,
                    &args.name,
                    args.domain,
                    args.operator.as_deref(),
                    limit,
                )
                .await,
            )
        }
        ToolName::GetViews => {
            let args: GetViewsArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("get-views", error),
            };
            if args.views.as_array().is_none_or(|views| views.is_empty()) {
                return ToolExecutionResult::Failure(AppError::input_validation(
                    "views must contain at least one view description",
                ));
            }
            ToolExecutionResult::from_app_error(
                odoo.get_views(&args.model, args.views, args.options).await,
            )
        }
        ToolName::ListReports => {
            let args: ListReportsArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("list-reports", error);
                }
            };
            let mut domain = args.domain;
            if let Some(model) = args.model {
                let clause = json!(["model", "=", model]);
                if let Some(clauses) = domain.as_array_mut() {
                    clauses.push(clause);
                } else {
                    domain = json!([clause]);
                }
            }
            if let Err(error) = validate_query_domain(&domain, limits) {
                return ToolExecutionResult::invalid_arguments("list-reports domain", error);
            }
            let limit = match resolve_limit(args.limit, limits.max_query_limit) {
                Ok(limit) => limit,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("list-reports limit", error);
                }
            };
            let count_domain = args.include_total.then(|| domain.clone());
            let result = odoo
                .list_reports(domain, args.offset, fetch_limit(limit))
                .await;
            let mut page = validate_response_record_count(
                paginated_result(result, args.offset, limit),
                limits.max_response_records,
            );
            if page.is_ok()
                && let Some(domain) = count_domain
            {
                page = add_total_count(page, odoo.search_count("ir.actions.report", domain).await);
            }
            ToolExecutionResult::from_app_error(page)
        }
        ToolName::RenderReport => {
            let args: RenderReportArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("render-report", error);
                }
            };
            if let Err(error) = validate_read_id_count(&args.ids, limits.max_read_ids) {
                return ToolExecutionResult::invalid_arguments("render-report IDs", error);
            }
            ToolExecutionResult::from_app_error(
                odoo.render_report(
                    &args.report_name,
                    &args.ids,
                    &args.format.to_lowercase(),
                    args.data.as_ref(),
                    limits.max_report_bytes,
                )
                .await,
            )
        }
        ToolName::CreateBatch => {
            let args: CreateBatchArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("create-batch", error);
                }
            };
            execute_create_batch(odoo, args, context, limits, approval_ttl_secs, policy).await
        }
        ToolName::UpdateBatch => {
            let args: UpdateBatchArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("update-batch", error);
                }
            };
            execute_update_batch(odoo, args, context, limits, approval_ttl_secs, policy).await
        }
        ToolName::DeleteBatch => {
            let args: DeleteBatchArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("delete-batch", error);
                }
            };
            execute_delete_batch(odoo, args, context, limits, approval_ttl_secs, policy).await
        }
        ToolName::Preview => {
            let args: PreviewArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("preview", error),
            };
            let kind = match args.kind.as_str() {
                "create" => OperationKind::Create,
                "update" => OperationKind::Update,
                "delete" => OperationKind::Delete,
                _ => {
                    return ToolExecutionResult::Failure(AppError::input_validation(
                        "kind must be one of create, update, or delete",
                    ));
                }
            };
            let ids = args.ids.unwrap_or_default();
            if kind != OperationKind::Create {
                if ids.is_empty() {
                    return ToolExecutionResult::Failure(AppError::input_validation(
                        "ids are required for update and delete previews",
                    ));
                }
                if let Err(error) = validate_read_id_count(&ids, limits.max_read_ids) {
                    return ToolExecutionResult::invalid_arguments("preview IDs", error);
                }
            }
            let payload = match kind {
                OperationKind::Create => {
                    let Some(vals) = args.vals else {
                        return ToolExecutionResult::Failure(AppError::input_validation(
                            "vals are required for create previews",
                        ));
                    };
                    json!({"vals": vals})
                }
                OperationKind::Update => {
                    let Some(vals) = args.vals else {
                        return ToolExecutionResult::Failure(AppError::input_validation(
                            "vals are required for update previews",
                        ));
                    };
                    json!({"ids": ids, "vals": vals})
                }
                OperationKind::Delete => json!({"ids": ids}),
                OperationKind::Copy => unreachable!("preview does not support copy"),
            };
            let payload = match OperationPayload::new(payload) {
                Ok(payload) => payload,
                Err(error) => {
                    return ToolExecutionResult::Failure(AppError::input_validation(error));
                }
            };
            let operation = Operation::new(kind, args.model, payload);
            let preview = match kind {
                OperationKind::Create => preview::preview_create(odoo, &operation).await,
                OperationKind::Update => preview::preview_update(odoo, &operation).await,
                OperationKind::Delete => preview::preview_delete(odoo, &operation).await,
                OperationKind::Copy => unreachable!("preview does not support copy"),
            };
            match preview {
                Ok(preview) => {
                    let _ = audit::record(
                        AuditEvent::new(AuditEventKind::PreviewGenerated, AuditOutcome::Success)
                            .with_context(context)
                            .with_operation(&operation)
                            .with_details(json!({
                                "kind": args.kind,
                                "affected": preview.summary.affected_count
                            })),
                    );
                    ToolExecutionResult::Success(
                        serde_json::to_value(preview)
                            .expect("preview responses must be serializable"),
                    )
                }
                Err(error) => ToolExecutionResult::Failure(error),
            }
        }
        ToolName::GetModelSchema => {
            let args: ModelSchemaArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("model-schema", error),
            };
            match metadata::schema(
                odoo,
                &args.model,
                limits.metadata_cache_ttl_secs,
                limits.max_metadata_fields,
                args.include_access,
            )
            .await
            {
                Ok(schema) => ToolExecutionResult::Success(
                    serde_json::to_value(schema).expect("model schemas must serialize"),
                ),
                Err(error) => ToolExecutionResult::Failure(error),
            }
        }
        ToolName::GetRelations => {
            let args: RelationsArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("relations", error),
            };
            let schema = match metadata::schema(
                odoo,
                &args.model,
                limits.metadata_cache_ttl_secs,
                limits.max_metadata_fields,
                false,
            )
            .await
            {
                Ok(schema) => schema,
                Err(error) => return ToolExecutionResult::Failure(error),
            };
            let mut result = json!({
                "model": args.model,
                "outgoing": schema.relations
            });
            if args.include_incoming {
                let limit = match resolve_limit(args.limit, limits.max_query_limit) {
                    Ok(limit) => limit,
                    Err(error) => {
                        return ToolExecutionResult::invalid_arguments("relations limit", error);
                    }
                };
                let incoming = odoo
                    .get_field_relations(&args.model, args.offset, limit)
                    .await;
                let incoming =
                    match validate_response_record_count(incoming, limits.max_response_records) {
                        Ok(incoming) => incoming,
                        Err(error) => return ToolExecutionResult::Failure(error),
                    };
                result["incoming"] = incoming;
            }
            ToolExecutionResult::Success(result)
        }
        ToolName::GetEnumValues => {
            let args: EnumValuesArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("enum-values", error),
            };
            match metadata::enum_values(
                odoo,
                &args.model,
                args.field.as_deref(),
                limits.metadata_cache_ttl_secs,
                limits.max_metadata_fields,
            )
            .await
            {
                Ok(value) => ToolExecutionResult::Success(value),
                Err(error) => ToolExecutionResult::Failure(error),
            }
        }
        ToolName::GetRequiredFields => {
            let args: ModelOnlyArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("required-fields", error);
                }
            };
            match metadata::required_fields(
                odoo,
                &args.model,
                limits.metadata_cache_ttl_secs,
                limits.max_metadata_fields,
            )
            .await
            {
                Ok(value) => ToolExecutionResult::Success(value),
                Err(error) => ToolExecutionResult::Failure(error),
            }
        }
        ToolName::RefreshMetadata => {
            let args: RefreshMetadataArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("refresh-metadata", error);
                }
            };
            match args.model {
                Some(model) => {
                    metadata::invalidate_model(odoo, &model);
                    ToolExecutionResult::Success(json!({"invalidated": model}))
                }
                None => {
                    metadata::invalidate_all();
                    ToolExecutionResult::Success(json!({"invalidated": "all"}))
                }
            }
        }
        ToolName::FindRelationPath => {
            let args: RelationPathArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("relation-path", error);
                }
            };
            let max_depth = args.max_depth.unwrap_or(4).clamp(1, 8);
            match metadata::relation_path(
                odoo,
                &args.from_model,
                &args.to_model,
                max_depth,
                limits.metadata_cache_ttl_secs,
                limits.max_metadata_fields,
            )
            .await
            {
                Ok(value) => ToolExecutionResult::Success(value),
                Err(error) => ToolExecutionResult::Failure(error),
            }
        }
        ToolName::Workflow => {
            let args: WorkflowArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("workflow", error),
            };
            let workflow = match workflows::find(&args.workflow) {
                Some(workflow) => workflow,
                None => {
                    return ToolExecutionResult::Failure(AppError::input_validation(format!(
                        "unknown workflow {:?}",
                        args.workflow
                    )));
                }
            };
            if let Err(error) = workflows::validate_target(workflow, &args.model, &args.method) {
                return ToolExecutionResult::Failure(error);
            }
            if let Err(error) = validate_read_id_count(&args.ids, limits.max_read_ids) {
                return ToolExecutionResult::invalid_arguments("workflow IDs", error);
            }
            if let Err(error) = validate_idempotency_key(args.idempotency_key.as_deref()) {
                return ToolExecutionResult::invalid_arguments("workflow", error);
            }
            let kwargs = match workflows::validate_kwargs(workflow, args.kwargs.as_ref()) {
                Ok(kwargs) => kwargs,
                Err(error) => return ToolExecutionResult::Failure(error),
            };
            let payload = OperationPayload::new(json!({
                "ids": args.ids,
                "workflow": args.workflow,
                "method": args.method,
                "kwargs": kwargs
            }))
            .expect("workflow payload is an object");
            let operation = Operation::new(OperationKind::Update, args.model.clone(), payload)
                .classified(OperationClass::Workflow);
            if let Err(result) = authorize_mutation(
                &operation,
                context,
                args.approval_id,
                approval_ttl_secs,
                policy,
            ) {
                return result;
            }
            let ids = args.ids.clone();
            match execute_workflow(
                odoo,
                workflow,
                ids,
                kwargs,
                &operation,
                context,
                args.idempotency_key,
            )
            .await
            {
                Ok(value) => {
                    let _ = audit::record(
                        AuditEvent::new(AuditEventKind::ExecutionSucceeded, AuditOutcome::Success)
                            .with_context(context)
                            .with_operation(&operation)
                            .with_details(
                                json!({"workflow": args.workflow, "method": args.method}),
                            ),
                    );
                    ToolExecutionResult::Success(value)
                }
                Err(error) => ToolExecutionResult::Failure(error),
            }
        }
        ToolName::Aggregate => {
            let args: AggregateArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("aggregate", error),
            };
            if let Err(error) = validate_query_domain(&args.domain, limits) {
                return ToolExecutionResult::invalid_arguments("aggregate domain", error);
            }
            let raw_fields = match args.fields.as_array() {
                Some(fields) => fields,
                None => {
                    return ToolExecutionResult::Failure(AppError::input_validation(
                        "aggregate fields must be an array",
                    ));
                }
            };
            if raw_fields.is_empty() || raw_fields.len() > limits.max_requested_fields {
                return ToolExecutionResult::Failure(AppError::input_validation(format!(
                    "aggregate fields must contain between 1 and {} entries",
                    limits.max_requested_fields
                )));
            }
            let mut fields = Vec::with_capacity(raw_fields.len());
            for field in raw_fields {
                let Some(field) = field.as_str() else {
                    return ToolExecutionResult::Failure(AppError::input_validation(
                        "aggregate fields must be strings",
                    ));
                };
                match analytics::parse_metric(field) {
                    Ok(metric) => fields.push(Value::String(metric.canonical())),
                    Err(error) => return ToolExecutionResult::Failure(error),
                }
            }
            let raw_groupby = args.groupby.as_array().cloned().unwrap_or_default();
            if raw_groupby.len() > 3 {
                return ToolExecutionResult::Failure(AppError::input_validation(
                    "aggregate groupby supports at most 3 fields",
                ));
            }
            let mut groupby = Vec::with_capacity(raw_groupby.len());
            for field in raw_groupby {
                let Some(field) = field.as_str() else {
                    return ToolExecutionResult::Failure(AppError::input_validation(
                        "aggregate groupby must be strings",
                    ));
                };
                match analytics::parse_groupby(field) {
                    Ok(groupby_value) => {
                        groupby.push(Value::String(groupby_value.canonical()));
                    }
                    Err(error) => return ToolExecutionResult::Failure(error),
                }
            }
            if let Some(orderby) = args.orderby.as_deref()
                && let Err(error) = validate_order(orderby)
            {
                return ToolExecutionResult::invalid_arguments("aggregate orderby", error);
            }
            let limit = match resolve_limit(args.limit, limits.max_query_limit) {
                Ok(limit) => limit,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("aggregate limit", error);
                }
            };
            let result = odoo
                .read_group(
                    &args.model,
                    args.domain,
                    Value::Array(fields),
                    Value::Array(groupby),
                    args.offset,
                    limit,
                    args.orderby.as_deref(),
                )
                .await;
            ToolExecutionResult::from_app_error(validate_response_record_count(
                result,
                limits.max_response_records,
            ))
        }
        ToolName::PlanQuery => {
            let args: PlanQueryArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => return ToolExecutionResult::invalid_arguments("plan-query", error),
            };
            ToolExecutionResult::from_app_error(planner::plan(odoo, &args.intent, limits).await)
        }
        ToolName::BusinessReport => {
            let args: BusinessReportArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("business-report", error);
                }
            };
            ToolExecutionResult::from_app_error(
                analytics::run(
                    odoo,
                    &args.report,
                    args.date_from.as_deref(),
                    args.date_to.as_deref(),
                    args.limit,
                    limits.max_query_limit,
                    args.company_id,
                )
                .await,
            )
        }
        ToolName::ExplainRelation => {
            let args: RelationPathArgs = match serde_json::from_value(arguments) {
                Ok(args) => args,
                Err(error) => {
                    return ToolExecutionResult::invalid_arguments("explain-relation", error);
                }
            };
            let max_depth = args.max_depth.unwrap_or(4).clamp(1, 8);
            match metadata::relation_path(
                odoo,
                &args.from_model,
                &args.to_model,
                max_depth,
                limits.metadata_cache_ttl_secs,
                limits.max_metadata_fields,
            )
            .await
            {
                Ok(mut value) => {
                    let explanation = metadata::explain_relation_path(
                        &args.from_model,
                        &args.to_model,
                        &value["path"],
                    );
                    value["explanation"] = Value::String(explanation);
                    ToolExecutionResult::Success(value)
                }
                Err(error) => ToolExecutionResult::Failure(error),
            }
        }
        ToolName::ListInstances
        | ToolName::ListWorkflows
        | ToolName::ListBusinessReports
        | ToolName::ListApprovals
        | ToolName::Approve
        | ToolName::Reject => ToolExecutionResult::Failure(AppError::internal(
            "local tool must be handled before the Odoo client is resolved",
        )),
    }
}
use crate::error::AppError;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{MockOdooServer, authentication_success, json_rpc_success};
    use serde_json::json;
    use uuid::Uuid;

    const TEST_QUERY_LIMITS: QueryLimits = QueryLimits {
        max_query_limit: 1_000,
        max_requested_fields: 100,
        max_read_ids: 100,
        max_domain_depth: 8,
        max_domain_terms: 100,
        max_response_records: 1_000,
        max_domain_in_values: 1_000,
        max_context_keys: 32,
        max_context_bytes: 8_192,
        max_batch_size: 100,
        max_report_bytes: 10_485_760,
        metadata_cache_ttl_secs: 300,
        max_metadata_fields: 500,
    };

    #[tokio::test]
    async fn search_pagination_contract_includes_has_more_without_count() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!([10, 11, 12])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Search,
            json!({"model": "res.partner", "limit": 2}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        let ToolExecutionResult::Success(response) = result else {
            panic!("search should return a paginated response");
        };

        assert_eq!(response["items"], json!([10, 11]));
        assert_eq!(response["pagination"]["has_more"], true);
        assert!(response["pagination"].get("total").is_none());
        let requests = server.requests().await;
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1]["params"]["args"][6]["limit"], 3);
    }

    #[tokio::test]
    async fn total_count_is_opt_in_and_uses_the_same_domain() {
        let domain = json!([["active", "=", true]]);
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!([10])),
            json_rpc_success(json!(25)),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Search,
            json!({
                "model": "res.partner",
                "domain": domain,
                "include_total": true
            }),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        let ToolExecutionResult::Success(response) = result else {
            panic!("search should return a paginated response");
        };

        assert_eq!(response["pagination"]["total"], 25);
        let requests = server.requests().await;
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[1]["params"]["args"][5][0], domain);
        assert_eq!(requests[2]["params"]["args"][5][0], domain);
    }

    #[tokio::test]
    async fn list_models_uses_ir_model_with_pagination() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!([{"id": 1, "model": "res.partner"}])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::ListModels,
            json!({"limit": 2}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(
            matches!(result, ToolExecutionResult::Success(_)),
            "{result:?}"
        );
        let requests = server.requests().await;
        assert_eq!(requests[1]["params"]["args"][3], "ir.model");
        assert_eq!(requests[1]["params"]["args"][4], "search_read");
        assert_eq!(requests[1]["params"]["args"][6]["limit"], 3);
    }

    #[tokio::test]
    async fn onchange_and_access_checks_use_public_odoo_methods() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!({"value": {"name": "A"}})),
            json_rpc_success(json!(true)),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let onchange = execute_tool(
            ToolName::Onchange,
            json!({
                "model": "res.partner",
                "values": {"name": "A"},
                "field_names": ["name"],
                "fields_spec": {"name": {}}
            }),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        assert!(matches!(onchange, ToolExecutionResult::Success(_)));

        let access = execute_tool(
            ToolName::CheckAccess,
            json!({"model": "res.partner", "operation": "read"}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        assert!(matches!(access, ToolExecutionResult::Success(value) if value["allowed"] == true));

        let requests = server.requests().await;
        assert_eq!(requests[1]["params"]["args"][4], "onchange");
        assert_eq!(requests[2]["params"]["args"][4], "has_access");
    }

    #[test]
    fn batch_results_report_per_item_status() {
        let result = batch_result(
            "update",
            vec![
                json!({"index": 0, "status": "succeeded", "result": true}),
                json!({"index": 1, "status": "failed", "error": {"code": "ODOO_VALIDATION_ERROR"}}),
            ],
        );

        let ToolExecutionResult::Success(value) = result else {
            panic!("batch results are successful envelopes");
        };
        assert_eq!(value["batch"]["requested"], 2);
        assert_eq!(value["batch"]["succeeded"], 1);
        assert_eq!(value["batch"]["failed"], 1);
        assert_eq!(value["batch"]["items"][1]["status"], "failed");
    }

    #[tokio::test]
    async fn delete_batch_requires_approval_then_reports_each_record() {
        use crate::lifecycle::approval::{ApprovalId, approve_approval};

        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!(true)),
            json_rpc_success(json!([])),
            json_rpc_success(json!(true)),
            json_rpc_success(json!([])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
        let arguments = json!({"model": "res.partner", "ids": [9301, 9302]});
        let pending = execute_tool(
            ToolName::DeleteBatch,
            arguments.clone(),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        let ToolExecutionResult::ApprovalRequired(value) = pending else {
            panic!("delete batch must require approval");
        };
        assert_eq!(server.requests().await.len(), 1);
        let approval_id = value["approval"]["id"].as_str().unwrap().to_string();
        approve_approval(ApprovalId::try_parse(&approval_id).unwrap()).unwrap();
        let mut approved = arguments;
        approved["approval_id"] = json!(approval_id);

        let result = execute_tool(
            ToolName::DeleteBatch,
            approved,
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        let ToolExecutionResult::Success(value) = result else {
            panic!("approved batch must execute");
        };
        assert_eq!(value["batch"]["requested"], 2);
        assert_eq!(value["batch"]["succeeded"], 2);
        assert_eq!(value["batch"]["failed"], 0);
    }

    #[tokio::test]
    async fn unsafe_order_clauses_are_rejected_before_rpc() {
        let server = MockOdooServer::start(authentication_success(7)).await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Search,
            json!({"model": "res.partner", "order": "name; drop table"}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(
            result,
            ToolExecutionResult::Failure(AppError::InputValidation { .. })
        ));
        assert_eq!(server.requests().await.len(), 1);
    }

    #[tokio::test]
    async fn read_group_forwards_pagination_and_order() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!([])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::ReadGroup,
            json!({
                "model": "res.partner",
                "domain": [],
                "fields": ["country_id"],
                "groupby": ["country_id"],
                "offset": 10,
                "limit": 5,
                "orderby": "country_id desc"
            }),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(result, ToolExecutionResult::Success(_)));
        let requests = server.requests().await;
        assert_eq!(requests[1]["params"]["args"][6]["offset"], 10);
        assert_eq!(requests[1]["params"]["args"][6]["limit"], 5);
        assert_eq!(
            requests[1]["params"]["args"][6]["orderby"],
            "country_id desc"
        );
    }

    #[tokio::test]
    async fn aggregate_rejects_untyped_metrics_before_rpc() {
        let server = MockOdooServer::start(authentication_success(7)).await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Aggregate,
            json!({"model": "res.partner", "fields": ["amount_total"]}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(
            result,
            ToolExecutionResult::Failure(AppError::InputValidation { .. })
        ));
        assert_eq!(server.requests().await.len(), 1);
    }

    #[tokio::test]
    async fn aggregate_forwards_company_context_and_canonicalizes_expressions() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!([])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Aggregate,
            json!({
                "model": "res.partner",
                "fields": ["id:count"],
                "groupby": ["create_date:month"],
                "company_id": 2
            }),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(result, ToolExecutionResult::Success(_)));
        let requests = server.requests().await;
        assert_eq!(
            requests[1]["params"]["args"][6]["fields"],
            json!(["id:count"])
        );
        assert_eq!(
            requests[1]["params"]["args"][6]["groupby"],
            json!(["create_date:month"])
        );
        assert_eq!(requests[1]["params"]["args"][6]["context"]["company_id"], 2);
    }

    #[tokio::test]
    async fn aggregate_rejects_non_positive_company_id_before_rpc() {
        let server = MockOdooServer::start(authentication_success(7)).await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Aggregate,
            json!({"model": "res.partner", "fields": ["id:count"], "company_id": 0}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(
            result,
            ToolExecutionResult::Failure(AppError::InputValidation { .. })
        ));
        assert_eq!(server.requests().await.len(), 1);
    }

    #[tokio::test]
    async fn business_report_resolves_company_currency() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!([{"state": "sale", "amount_total": 10}])),
            json_rpc_success(json!([{"id": 2, "currency_id": [1, "USD"]}])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::BusinessReport,
            json!({
                "report": "sales_summary",
                "date_from": "2026-01-01",
                "date_to": "2026-01-31",
                "company_id": 2,
                "context": {"tz": "UTC"}
            }),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        let ToolExecutionResult::Success(value) = result else {
            panic!("expected success");
        };
        assert_eq!(value["company_id"], 2);
        assert_eq!(value["currency"], json!([1, "USD"]));
        assert_eq!(value["date_from"], "2026-01-01");
        assert_eq!(value["date_to"], "2026-01-31");
        assert_eq!(value["timezone"], "UTC");
        let requests = server.requests().await;
        assert_eq!(requests[1]["params"]["args"][6]["context"]["company_id"], 2);
        assert_eq!(requests[2]["params"]["args"][3], "res.company");
        assert_eq!(requests[2]["params"]["args"][4], "read");
        assert_eq!(requests[2]["params"]["args"][5], json!([[2]]));
        assert_eq!(
            requests[2]["params"]["args"][6]["fields"],
            json!(["currency_id"])
        );
    }

    #[tokio::test]
    async fn workflows_validate_registry_and_require_approval() {
        let server = MockOdooServer::start(authentication_success(7)).await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let mismatched = execute_tool(
            ToolName::Workflow,
            json!({
                "workflow": "sale_order_confirm",
                "model": "res.partner",
                "method": "action_confirm",
                "ids": [1]
            }),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        assert!(matches!(
            mismatched,
            ToolExecutionResult::Failure(AppError::InputValidation { .. })
        ));

        let pending = execute_tool(
            ToolName::Workflow,
            json!({
                "workflow": "sale_order_confirm",
                "model": "sale.order",
                "method": "action_confirm",
                "ids": [1]
            }),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        assert!(matches!(pending, ToolExecutionResult::ApprovalRequired(_)));
        assert_eq!(server.requests().await.len(), 1);
    }

    #[tokio::test]
    async fn model_schema_parses_fields_relations_and_access() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!({
                "name": {"type": "char", "string": "Name", "required": true},
                "partner_id": {"type": "many2one", "relation": "res.partner"},
                "state": {
                    "type": "selection",
                    "selection": [["draft", "Draft"], ["done", "Done"]]
                }
            })),
            json_rpc_success(json!(true)),
            json_rpc_success(json!(true)),
            json_rpc_success(json!(true)),
            json_rpc_success(json!(true)),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::GetModelSchema,
            json!({"model": "res.partner", "include_access": true}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        let ToolExecutionResult::Success(value) = result else {
            panic!("schema should be returned");
        };
        assert_eq!(value["required_fields"], json!(["name"]));
        assert_eq!(value["relations"][0]["relation"], "res.partner");
        assert_eq!(value["enums"]["state"][1]["value"], "done");
        assert_eq!(value["access"]["read"], true);
    }

    #[tokio::test]
    async fn preview_delete_reads_records_without_writing() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!([{"id": 1, "display_name": "Alpha"}])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Preview,
            json!({"model": "res.partner", "kind": "delete", "ids": [1]}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        let ToolExecutionResult::Success(value) = result else {
            panic!("preview should succeed");
        };
        assert_eq!(value["summary"]["affected_count"], 1);
        assert_eq!(server.requests().await.len(), 2);
    }

    #[tokio::test]
    async fn malformed_domains_never_reach_odoo() {
        let server = MockOdooServer::start(authentication_success(7)).await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
        let calls = [
            (
                ToolName::SearchRead,
                json!({"model": "res.partner", "domain": ["name", "=", "Alpha"], "fields": ["id"]}),
            ),
            (
                ToolName::SearchCount,
                json!({"model": "res.partner", "domain": ["name", "=", "Alpha"]}),
            ),
            (
                ToolName::ReadGroup,
                json!({"model": "res.partner", "domain": ["name", "=", "Alpha"], "fields": ["id"], "groupby": []}),
            ),
            (
                ToolName::Search,
                json!({"model": "res.partner", "domain": ["name", "=", "Alpha"]}),
            ),
        ];

        for (tool, arguments) in calls {
            let result = execute_tool(
                tool,
                arguments,
                &RequestContext::new(),
                &client,
                TEST_QUERY_LIMITS,
                900,
            )
            .await;
            let ToolExecutionResult::Failure(AppError::InputValidation { .. }) = result else {
                panic!("malformed domain must be rejected as invalid input");
            };
        }

        assert_eq!(server.requests().await.len(), 1);
    }

    #[tokio::test]
    async fn create_runs_through_the_operation_executor() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!({"name": {"readonly": false}})),
            json_rpc_success(json!(42)),
            json_rpc_success(json!([{"id": 42}])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Create,
            json!({"model": "res.partner", "vals": {"name": "Alpha"}}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(result, ToolExecutionResult::Success(value) if value == json!(42)));
        let requests = server.requests().await;
        assert_eq!(requests[2]["params"]["args"][3], "res.partner");
        assert_eq!(requests[2]["params"]["args"][4], "create");
        assert_eq!(
            requests[2]["params"]["args"][5][0],
            json!({"name": "Alpha"})
        );
    }

    #[tokio::test]
    async fn rejected_approval_never_executes_the_mutation() {
        use crate::lifecycle::approval::{ApprovalId, reject_approval};

        let server = MockOdooServer::start(authentication_success(7)).await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
        let arguments = json!({"model": "res.partner", "ids": [9101, 9102]});
        let pending = execute_tool(
            ToolName::Delete,
            arguments.clone(),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        let ToolExecutionResult::ApprovalRequired(value) = pending else {
            panic!("delete must require approval");
        };
        let approval_id = value["approval"]["id"].as_str().unwrap().to_string();
        reject_approval(ApprovalId::try_parse(&approval_id).unwrap()).unwrap();
        let mut approved_arguments = arguments;
        approved_arguments["approval_id"] = json!(approval_id);

        let result = execute_tool(
            ToolName::Delete,
            approved_arguments,
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(
            result,
            ToolExecutionResult::Failure(AppError::Authorization { .. })
        ));
        assert_eq!(server.requests().await.len(), 1);
    }

    #[tokio::test]
    async fn approval_is_bound_to_the_requesting_actor() {
        use crate::context::{ActorIdentity, AgentIdentity, ClientIdentity, IdentitySource};
        use crate::lifecycle::approval::{ApprovalId, approve_approval};

        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!(true)),
            json_rpc_success(json!([])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
        let owner = RequestContext::identified(
            ClientIdentity::default(),
            AgentIdentity::default(),
            ActorIdentity::claimed(
                Some("owner".to_string()),
                None,
                IdentitySource::RequestMetadata,
            ),
            "test-instance".to_string(),
        );
        let other = RequestContext::identified(
            ClientIdentity::default(),
            AgentIdentity::default(),
            ActorIdentity::claimed(
                Some("other".to_string()),
                None,
                IdentitySource::RequestMetadata,
            ),
            "test-instance".to_string(),
        );
        let arguments = json!({"model": "res.partner", "ids": [9201, 9202]});
        let pending = execute_tool(
            ToolName::Delete,
            arguments.clone(),
            &owner,
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        let ToolExecutionResult::ApprovalRequired(value) = pending else {
            panic!("delete must require approval");
        };
        let approval_id = value["approval"]["id"].as_str().unwrap().to_string();
        approve_approval(ApprovalId::try_parse(&approval_id).unwrap()).unwrap();
        let mut approved_arguments = arguments;
        approved_arguments["approval_id"] = json!(approval_id);

        let denied = execute_tool(
            ToolName::Delete,
            approved_arguments.clone(),
            &other,
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        assert!(matches!(
            denied,
            ToolExecutionResult::Failure(AppError::Authorization { .. })
        ));
        assert_eq!(server.requests().await.len(), 1);

        let allowed = execute_tool(
            ToolName::Delete,
            approved_arguments,
            &owner,
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        assert!(matches!(allowed, ToolExecutionResult::Success(value) if value == json!(true)));
    }

    #[tokio::test]
    async fn update_runs_through_the_operation_executor() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!({"active": {"readonly": false}})),
            json_rpc_success(json!(true)),
            json_rpc_success(json!([{"id": 7, "active": false}, {"id": 8, "active": false}])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Update,
            json!({"model": "res.partner", "ids": [7, 8], "vals": {"active": false}}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(result, ToolExecutionResult::Success(value) if value == json!(true)));
        let requests = server.requests().await;
        assert_eq!(requests[2]["params"]["args"][3], "res.partner");
        assert_eq!(requests[2]["params"]["args"][4], "write");
        assert_eq!(requests[2]["params"]["args"][5][0], json!([7, 8]));
        assert_eq!(
            requests[2]["params"]["args"][5][1],
            json!({"active": false})
        );
    }

    #[tokio::test]
    async fn high_risk_delete_requires_single_use_approval_before_rpc() {
        use crate::lifecycle::approval::{ApprovalId, approve_approval};

        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!(true)),
            json_rpc_success(json!([])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
        let arguments = json!({"model": "res.partner", "ids": [9001, 9002]});

        let pending = execute_tool(
            ToolName::Delete,
            arguments.clone(),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        let ToolExecutionResult::ApprovalRequired(value) = pending else {
            panic!("delete must require approval");
        };
        assert_eq!(value["status"], "approval_required");
        assert_eq!(server.requests().await.len(), 1, "no mutation RPC may run");

        let approval_id = value["approval"]["id"].as_str().unwrap().to_string();
        approve_approval(ApprovalId::try_parse(&approval_id).unwrap()).unwrap();
        let mut approved_arguments = arguments.clone();
        approved_arguments["approval_id"] = json!(approval_id);

        let result = execute_tool(
            ToolName::Delete,
            approved_arguments.clone(),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        assert!(matches!(result, ToolExecutionResult::Success(value) if value == json!(true)));
        let requests = server.requests().await;
        assert_eq!(requests[1]["params"]["args"][3], "res.partner");
        assert_eq!(requests[1]["params"]["args"][4], "unlink");
        assert_eq!(requests[1]["params"]["args"][5][0], json!([9001, 9002]));

        let replay = execute_tool(
            ToolName::Delete,
            approved_arguments,
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        assert!(matches!(
            replay,
            ToolExecutionResult::Failure(AppError::Authorization { .. })
        ));
    }

    #[tokio::test]
    async fn high_risk_update_resumes_after_approval_without_repeating_approval_id() {
        use crate::lifecycle::approval::{ApprovalId, ApprovalState, approve_approval};

        let ids = (50_000_i64..50_100).collect::<Vec<_>>();
        let records = ids
            .iter()
            .map(|id| json!({"id": id, "name": "Updated"}))
            .collect::<Vec<_>>();
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!({"name": {"readonly": false}})),
            json_rpc_success(json!(true)),
            json_rpc_success(Value::Array(records)),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
        let arguments = json!({
            "model": "res.partner",
            "ids": ids,
            "vals": {"name": "Updated"}
        });

        let pending = execute_tool(
            ToolName::Update,
            arguments.clone(),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;
        let ToolExecutionResult::ApprovalRequired(value) = pending else {
            panic!("bulk update must require approval");
        };
        assert_eq!(value["status"], "approval_required");
        assert_eq!(value["risk"]["level"], "high");
        assert!(
            value["instructions"]
                .as_str()
                .unwrap()
                .contains("approval_id")
        );
        let approval_id = value["approval"]["id"].as_str().unwrap().to_string();
        approve_approval(ApprovalId::try_parse(&approval_id).unwrap()).unwrap();

        let result = execute_tool(
            ToolName::Update,
            arguments,
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(result, ToolExecutionResult::Success(value) if value == json!(true)));
        let requests = server.requests().await;
        assert_eq!(requests.len(), 4);
        assert_eq!(requests[2]["params"]["args"][4], "write");
        let decided = approval::list_approvals()
            .unwrap()
            .into_iter()
            .find(|request| request.id.to_string() == approval_id)
            .unwrap();
        assert_eq!(decided.state, ApprovalState::Consumed);
    }

    #[tokio::test]
    async fn disabled_approval_policy_skips_approval_and_audits_bypass() {
        use crate::context::{ActorIdentity, ClientIdentity, IdentitySource};
        use crate::lifecycle::approval::{ApprovalMode, ApprovalPolicy};

        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!(true)),
            json_rpc_success(json!([])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
        let context = RequestContext::identified(
            ClientIdentity::default(),
            Default::default(),
            ActorIdentity::claimed(
                Some(format!("bypass-actor-{}", Uuid::new_v4())),
                None,
                IdentitySource::RequestMetadata,
            ),
            "bypass-instance".to_string(),
        );
        let approval_policy = ApprovalPolicy {
            mode: ApprovalMode::Disabled,
            min_risk: crate::risk::RiskLevel::High,
        };

        let result = execute_tool_with_policy(
            ToolName::Delete,
            json!({"model": "res.partner", "ids": [61_001]}),
            &context,
            &client,
            TEST_QUERY_LIMITS,
            900,
            MutationPolicy {
                approval: &approval_policy,
                risk: &RiskPolicy::default(),
            },
        )
        .await;

        assert!(matches!(result, ToolExecutionResult::Success(value) if value == json!(true)));
        assert_eq!(server.requests().await.len(), 3);
        let bypass = audit::query(1_000)
            .unwrap()
            .into_iter()
            .find(|event| {
                event.kind == AuditEventKind::ApprovalBypassed
                    && event.instance.as_deref() == Some("bypass-instance")
            })
            .expect("bypassed approval must be audited");
        assert_eq!(bypass.risk, Some(crate::risk::RiskLevel::High));
        assert_eq!(bypass.details["mode"], "disabled");
    }

    #[tokio::test]
    async fn configured_risk_policy_and_threshold_control_update_gates() {
        use crate::lifecycle::approval::ApprovalMode;

        let server = MockOdooServer::start(authentication_success(7)).await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
        let marker = Uuid::new_v4().to_string();
        let risk_policy: RiskPolicy = serde_json::from_value(json!({
            "models": {"res.partner": "high"}
        }))
        .unwrap();

        let gated = execute_tool_with_policy(
            ToolName::Update,
            json!({
                "model": "res.partner",
                "ids": [61_002],
                "vals": {"name": format!("risk-{marker}")}
            }),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
            MutationPolicy {
                approval: &ApprovalPolicy::default(),
                risk: &risk_policy,
            },
        )
        .await;
        let ToolExecutionResult::ApprovalRequired(value) = gated else {
            panic!("model risk override must require approval");
        };
        assert_eq!(value["risk"]["level"], "high");
        assert_eq!(value["risk"]["source"], "model_override");

        let threshold_policy = ApprovalPolicy {
            mode: ApprovalMode::Required,
            min_risk: crate::risk::RiskLevel::Medium,
        };
        let gated = execute_tool_with_policy(
            ToolName::Update,
            json!({
                "model": "res.partner",
                "ids": [61_003],
                "vals": {"name": format!("threshold-{marker}")}
            }),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
            MutationPolicy {
                approval: &threshold_policy,
                risk: &RiskPolicy::default(),
            },
        )
        .await;
        let ToolExecutionResult::ApprovalRequired(value) = gated else {
            panic!("lowered min_risk must require approval for updates");
        };
        assert_eq!(value["risk"]["level"], "medium");
        assert_eq!(value["risk"]["source"], "operation_type");
        assert_eq!(server.requests().await.len(), 1);
    }

    #[tokio::test]
    async fn update_verification_accepts_odoo_many2one_read_shape() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!({"partner_id": {"readonly": false}})),
            json_rpc_success(json!(true)),
            json_rpc_success(json!([{"id": 41, "partner_id": [7, "Azure Interior"]}])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Update,
            json!({"model": "res.partner", "ids": [41], "vals": {"partner_id": 7}}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(result, ToolExecutionResult::Success(value) if value == json!(true)));
    }

    #[tokio::test]
    async fn update_verification_mismatch_reports_executed_mutation() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!({"name": {"readonly": false}})),
            json_rpc_success(json!(true)),
            json_rpc_success(json!([{"id": 42, "name": "Other"}])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Update,
            json!({"model": "res.partner", "ids": [42], "vals": {"name": "Expected"}}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        let ToolExecutionResult::Failure(error) = result else {
            panic!("verification mismatch must not report success");
        };
        assert!(matches!(error, AppError::Verification { .. }));
        let structured = serde_json::to_value(error.structured_response()).unwrap();
        assert_eq!(structured["error"]["code"], "VERIFICATION_FAILED");
        assert_eq!(structured["error"]["retryable"], false);
        assert!(error.to_string().contains("Mutation executed"));
        assert!(error.to_string().contains("Do not retry"));
        assert!(error.to_string().contains("name"));
        assert_eq!(server.requests().await.len(), 4);
    }

    #[tokio::test]
    async fn copy_runs_through_the_operation_executor() {
        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!({"name": {"readonly": false}})),
            json_rpc_success(json!(84)),
            json_rpc_success(json!([{"id": 84}])),
        ])
        .await;
        let client = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();

        let result = execute_tool(
            ToolName::Copy,
            json!({"model": "res.partner", "id": 42, "vals": {"name": "Alpha copy"}}),
            &RequestContext::new(),
            &client,
            TEST_QUERY_LIMITS,
            900,
        )
        .await;

        assert!(matches!(result, ToolExecutionResult::Success(value) if value == json!(84)));
        let requests = server.requests().await;
        assert_eq!(requests[2]["params"]["args"][3], "res.partner");
        assert_eq!(requests[2]["params"]["args"][4], "copy");
        assert_eq!(requests[2]["params"]["args"][5][0], 42);
        assert_eq!(
            requests[2]["params"]["args"][5][1],
            json!({"name": "Alpha copy"})
        );
    }
}
