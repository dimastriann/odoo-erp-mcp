#![allow(dead_code)] // Approval persistence is integrated incrementally through Section 4.4.

use crate::audit::{self, AuditEvent, AuditEventKind, AuditOutcome};
#[cfg(not(test))]
use crate::config::Config;
use crate::context::RequestContext;
use crate::error::AppError;
use crate::lifecycle::operation::{Operation, OperationClass, OperationKind};
use crate::risk::{RiskAssessment, RiskLevel};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub(crate) struct ApprovalId(Uuid);

impl ApprovalId {
    pub(crate) fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub(crate) fn try_parse(value: &str) -> Result<Self, AppError> {
        Uuid::parse_str(value.trim())
            .map(Self)
            .map_err(|_| AppError::input_validation("Invalid approval ID"))
    }
}

impl std::fmt::Display for ApprovalId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApprovalState {
    Pending,
    Approved,
    Rejected,
    Expired,
    Consumed,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApprovalMode {
    #[default]
    Required,
    Disabled,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct ApprovalPolicy {
    pub(crate) mode: ApprovalMode,
    pub(crate) min_risk: RiskLevel,
}

impl Default for ApprovalPolicy {
    fn default() -> Self {
        Self {
            mode: ApprovalMode::Required,
            min_risk: RiskLevel::High,
        }
    }
}

impl ApprovalPolicy {
    pub(crate) fn requires_approval(&self, level: RiskLevel) -> bool {
        self.mode == ApprovalMode::Required && level >= self.min_risk
    }

    pub(crate) fn bypasses_default_gate(&self, level: RiskLevel) -> bool {
        self.mode == ApprovalMode::Disabled && level >= RiskLevel::High
    }
}

const MAX_SUMMARY_IDS: usize = 50;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ApprovalSummary {
    #[serde(default)]
    pub(crate) record_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) record_ids: Vec<i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) values: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) kwargs: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) workflow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) method: Option<String>,
}

impl ApprovalSummary {
    pub(crate) fn from_operation(operation: &Operation) -> Self {
        let payload = operation.payload.as_value();
        let mut ids = payload
            .get("ids")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_i64).collect::<Vec<_>>())
            .unwrap_or_default();
        if ids.is_empty()
            && let Some(id) = payload.get("id").and_then(Value::as_i64)
        {
            ids.push(id);
        }
        if ids.is_empty()
            && let Some(records) = payload.get("records").and_then(Value::as_array)
        {
            ids.extend(
                records
                    .iter()
                    .filter_map(|record| record.get("id").and_then(Value::as_i64)),
            );
        }
        let record_count = if !ids.is_empty() {
            ids.len()
        } else {
            payload
                .get("vals_list")
                .and_then(Value::as_array)
                .map_or(1, Vec::len)
        };
        let record_ids = ids.into_iter().take(MAX_SUMMARY_IDS).collect();
        let values = redacted_map(payload.get("vals"));
        let kwargs = redacted_map(payload.get("kwargs"));
        Self {
            record_count,
            record_ids,
            values,
            kwargs,
            workflow: payload
                .get("workflow")
                .and_then(Value::as_str)
                .map(str::to_string),
            method: payload
                .get("method")
                .and_then(Value::as_str)
                .map(str::to_string),
        }
    }
}

fn redacted_map(value: Option<&Value>) -> BTreeMap<String, Value> {
    let Some(object) = value.and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    let redacted = audit::redact_details(Value::Object(object.clone()));
    redacted
        .as_object()
        .map(|object| {
            object
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct ApprovalRequest {
    pub(crate) id: ApprovalId,
    pub(crate) operation_id: String,
    pub(crate) operation_kind: OperationKind,
    pub(crate) operation_class: OperationClass,
    pub(crate) model: String,
    pub(crate) payload_hash: String,
    pub(crate) actor_subject: Option<String>,
    pub(crate) instance: String,
    #[serde(default = "default_tenant")]
    pub(crate) tenant: String,
    #[serde(default)]
    pub(crate) summary: ApprovalSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) risk_level: Option<RiskLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) risk_reason: Option<String>,
    pub(crate) requested_at: i64,
    pub(crate) expires_at: i64,
    pub(crate) state: ApprovalState,
}

impl ApprovalRequest {
    pub(crate) fn for_operation(
        operation: &Operation,
        context: &RequestContext,
        now: i64,
        ttl_seconds: i64,
    ) -> Result<Self, AppError> {
        if ttl_seconds <= 0 {
            return Err(AppError::input_validation(
                "Approval expiration must be greater than zero",
            ));
        }
        Ok(Self {
            id: ApprovalId::new(),
            operation_id: operation.id.to_string(),
            operation_kind: operation.kind,
            operation_class: operation.class,
            model: operation.model.clone(),
            payload_hash: operation.payload_hash.to_string(),
            actor_subject: context.actor.subject.clone(),
            instance: context.instance.clone(),
            tenant: context.tenant_or_default().to_string(),
            summary: ApprovalSummary::from_operation(operation),
            risk_level: None,
            risk_reason: None,
            requested_at: now,
            expires_at: now.saturating_add(ttl_seconds),
            state: ApprovalState::Pending,
        })
    }

    pub(crate) fn is_expired(&self, now: i64) -> bool {
        now >= self.expires_at
    }

    pub(crate) fn expire_if_due(&mut self, now: i64) -> bool {
        if matches!(self.state, ApprovalState::Pending | ApprovalState::Approved)
            && self.is_expired(now)
        {
            self.state = ApprovalState::Expired;
            true
        } else {
            false
        }
    }

    pub(crate) fn ensure_matches(
        &self,
        operation: &Operation,
        context: &RequestContext,
    ) -> Result<(), AppError> {
        if self.operation_id != operation.id.to_string() {
            return Err(AppError::authorization(
                "Approval is bound to another operation",
            ));
        }
        self.ensure_stable_matches(operation, context)
    }

    /// A retry creates a fresh operation ID, so approval reuse is bound to the
    /// stable payload, actor, instance, model, kind, and operation class.
    pub(crate) fn ensure_matches_for_retry(
        &self,
        operation: &Operation,
        context: &RequestContext,
    ) -> Result<(), AppError> {
        self.ensure_stable_matches(operation, context)
    }

    fn ensure_stable_matches(
        &self,
        operation: &Operation,
        context: &RequestContext,
    ) -> Result<(), AppError> {
        if self.payload_hash != operation.payload.hash().to_string()
            || self.payload_hash != operation.payload_hash.to_string()
        {
            return Err(AppError::authorization(
                "Operation payload changed after approval",
            ));
        }
        if self.operation_kind != operation.kind
            || self.operation_class != operation.class
            || self.model != operation.model
        {
            return Err(AppError::authorization(
                "Approval operation target changed after approval",
            ));
        }
        if self.actor_subject != context.actor.subject
            || self.instance != context.instance
            || self.tenant != context.tenant_or_default()
        {
            return Err(AppError::authorization(
                "Approval actor, instance, or tenant does not match the request",
            ));
        }
        Ok(())
    }
}

pub(crate) trait ApprovalStorage {
    fn insert(&mut self, request: ApprovalRequest) -> Result<(), AppError>;
    fn get(&self, id: ApprovalId) -> Result<Option<ApprovalRequest>, AppError>;
    fn update(&mut self, request: ApprovalRequest) -> Result<(), AppError>;
    fn list(&self) -> Result<Vec<ApprovalRequest>, AppError>;
}

const APPROVAL_STORE_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS approvals (
    id TEXT PRIMARY KEY NOT NULL,
    requested_at INTEGER NOT NULL,
    record TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_approvals_requested_at
    ON approvals (requested_at DESC, id DESC);
";

#[derive(Debug)]
pub(crate) struct SqliteApprovalStorage {
    connection: Connection,
}

impl SqliteApprovalStorage {
    pub(crate) fn open(path: impl Into<PathBuf>) -> Result<Self, AppError> {
        Self::open_with_legacy(path, None)
    }

    fn open_with_legacy(
        path: impl Into<PathBuf>,
        legacy_path: Option<&Path>,
    ) -> Result<Self, AppError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(storage_error)?;
        }
        let connection = Connection::open(&path).map_err(storage_error)?;
        connection
            .busy_timeout(std::time::Duration::from_secs(5))
            .map_err(storage_error)?;
        connection
            .execute_batch(APPROVAL_STORE_SCHEMA)
            .map_err(storage_error)?;
        let mut storage = Self { connection };
        if let Some(legacy_path) = legacy_path {
            storage.import_legacy_json(legacy_path)?;
        }
        Ok(storage)
    }

    fn import_legacy_json(&mut self, legacy_path: &Path) -> Result<(), AppError> {
        let count: i64 = self
            .connection
            .query_row("SELECT COUNT(*) FROM approvals", [], |row| row.get(0))
            .map_err(storage_error)?;
        if count > 0 || !legacy_path.exists() {
            return Ok(());
        }
        let bytes = fs::read(legacy_path).map_err(storage_error)?;
        let records: BTreeMap<ApprovalId, ApprovalRequest> = serde_json::from_slice(&bytes)
            .map_err(|error| {
                AppError::internal(format!("Failed to parse legacy approvals file: {error}"))
            })?;
        let transaction = self.connection.transaction().map_err(storage_error)?;
        for request in records.into_values() {
            write_request(&transaction, &request)?;
        }
        transaction.commit().map_err(storage_error)?;
        let migrated = legacy_path.with_extension("json.migrated");
        let _ = fs::rename(legacy_path, migrated);
        Ok(())
    }
}

fn storage_error(error: impl std::fmt::Display) -> AppError {
    AppError::internal(format!("Approval storage error: {error}"))
}

fn write_request(connection: &Connection, request: &ApprovalRequest) -> Result<(), AppError> {
    let record = serde_json::to_string(request).map_err(storage_error)?;
    connection
        .execute(
            "INSERT INTO approvals (id, requested_at, record) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
                 requested_at = excluded.requested_at,
                 record = excluded.record",
            params![request.id.to_string(), request.requested_at, record],
        )
        .map_err(storage_error)?;
    Ok(())
}

impl ApprovalStorage for SqliteApprovalStorage {
    fn insert(&mut self, request: ApprovalRequest) -> Result<(), AppError> {
        write_request(&self.connection, &request)
    }

    fn get(&self, id: ApprovalId) -> Result<Option<ApprovalRequest>, AppError> {
        let record: Option<String> = self
            .connection
            .query_row(
                "SELECT record FROM approvals WHERE id = ?1",
                params![id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        record
            .map(|record| serde_json::from_str(&record).map_err(storage_error))
            .transpose()
    }

    fn update(&mut self, request: ApprovalRequest) -> Result<(), AppError> {
        let exists: Option<String> = self
            .connection
            .query_row(
                "SELECT id FROM approvals WHERE id = ?1",
                params![request.id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        if exists.is_none() {
            return Err(AppError::input_validation(
                "Approval request does not exist",
            ));
        }
        write_request(&self.connection, &request)
    }

    fn list(&self) -> Result<Vec<ApprovalRequest>, AppError> {
        let mut statement = self
            .connection
            .prepare("SELECT record FROM approvals ORDER BY requested_at DESC, id DESC")
            .map_err(storage_error)?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(storage_error)?;
        let mut requests = Vec::new();
        for row in rows {
            let record = row.map_err(storage_error)?;
            requests.push(serde_json::from_str(&record).map_err(storage_error)?);
        }
        Ok(requests)
    }
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64)
}

fn default_tenant() -> String {
    "default".to_string()
}

fn approval_storage_path() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("odoo-erp-mcp-test-approvals-{}.db", Uuid::new_v4()))
    }
    #[cfg(not(test))]
    {
        Config::get_path().with_file_name("approvals.db")
    }
}

#[cfg(not(test))]
fn legacy_approval_storage_path() -> PathBuf {
    Config::get_path().with_file_name("approvals.json")
}

fn open_default_storage(path: PathBuf) -> Result<SqliteApprovalStorage, AppError> {
    #[cfg(test)]
    {
        SqliteApprovalStorage::open(path)
    }
    #[cfg(not(test))]
    {
        SqliteApprovalStorage::open_with_legacy(path, Some(&legacy_approval_storage_path()))
    }
}

fn global_approval_storage() -> &'static Mutex<SqliteApprovalStorage> {
    static STORAGE: OnceLock<Mutex<SqliteApprovalStorage>> = OnceLock::new();
    STORAGE.get_or_init(|| {
        let path = approval_storage_path();
        let storage = open_default_storage(path.clone()).unwrap_or_else(|error| {
            let fallback = std::env::temp_dir()
                .join(format!("odoo-erp-mcp-approvals-{}.db", std::process::id()));
            eprintln!(
                "Warning: failed to open approval storage at {:?}: {error}; using {:?}",
                path, fallback
            );
            SqliteApprovalStorage::open(fallback)
                .expect("fallback approval storage must be available")
        });
        Mutex::new(storage)
    })
}

fn same_stable_target(
    request: &ApprovalRequest,
    operation: &Operation,
    context: &RequestContext,
) -> bool {
    request.payload_hash == operation.payload_hash.to_string()
        && request.operation_kind == operation.kind
        && request.operation_class == operation.class
        && request.model == operation.model
        && request.actor_subject == context.actor.subject
        && request.instance == context.instance
        && request.tenant == context.tenant_or_default()
}

fn same_pending_request(
    request: &ApprovalRequest,
    operation: &Operation,
    context: &RequestContext,
    now: i64,
) -> bool {
    request.state == ApprovalState::Pending
        && !request.is_expired(now)
        && same_stable_target(request, operation, context)
}

/// Returns an existing pending or already-approved request for the same stable
/// operation target or creates a new pending one. An approved request is
/// returned instead of minting a duplicate approval.
pub(crate) fn request_approval(
    operation: &Operation,
    context: &RequestContext,
    risk: Option<&RiskAssessment>,
    ttl_seconds: i64,
    now: i64,
) -> Result<ApprovalRequest, AppError> {
    let mut storage = global_approval_storage()
        .lock()
        .map_err(|_| AppError::internal("Approval storage lock is poisoned"))?;
    let requests = storage.list()?;
    for mut request in requests {
        if request.expire_if_due(now) {
            storage.update(request.clone())?;
            continue;
        }
        if matches!(
            request.state,
            ApprovalState::Pending | ApprovalState::Approved
        ) && same_stable_target(&request, operation, context)
        {
            return Ok(request);
        }
    }
    let mut request = ApprovalRequest::for_operation(operation, context, now, ttl_seconds)?;
    if let Some(risk) = risk {
        request.risk_level = Some(risk.level);
        request.risk_reason = Some(risk.reason.clone());
    }
    storage.insert(request.clone())?;
    let mut event = AuditEvent::new(AuditEventKind::ApprovalRequested, AuditOutcome::Pending)
        .with_context(context)
        .with_operation(operation)
        .with_details(json!({"approval_id": request.id.to_string()}));
    if let Some(risk) = risk {
        event = event.with_risk(risk.level);
    }
    let _ = audit::record(event);
    Ok(request)
}

/// Consumes an already-approved request that matches the stable operation
/// target. This lets an identical retry proceed after human approval even if
/// the client does not echo `approval_id`, while preserving single-use and
/// payload binding.
pub(crate) fn consume_matching_approved(
    operation: &Operation,
    context: &RequestContext,
) -> Result<Option<ApprovalRequest>, AppError> {
    let now = now_seconds();
    let mut storage = global_approval_storage()
        .lock()
        .map_err(|_| AppError::internal("Approval storage lock is poisoned"))?;
    let requests = storage.list()?;
    let mut candidate = None;
    for mut request in requests {
        if request.expire_if_due(now) {
            storage.update(request.clone())?;
            continue;
        }
        if request.state == ApprovalState::Approved
            && same_stable_target(&request, operation, context)
        {
            candidate = Some(request);
            break;
        }
    }
    let Some(mut request) = candidate else {
        return Ok(None);
    };
    request.ensure_matches_for_retry(operation, context)?;
    request.consume()?;
    storage.update(request.clone())?;
    Ok(Some(request))
}

/// Lists approvals and expires pending requests whose deadline has passed.
pub(crate) fn list_approvals() -> Result<Vec<ApprovalRequest>, AppError> {
    let now = now_seconds();
    let mut storage = global_approval_storage()
        .lock()
        .map_err(|_| AppError::internal("Approval storage lock is poisoned"))?;
    let requests = storage.list()?;
    for mut request in requests {
        if request.expire_if_due(now) {
            storage.update(request)?;
        }
    }
    storage.list()
}

fn record_approval_decision(
    request: &ApprovalRequest,
    outcome: AuditOutcome,
    context: Option<&RequestContext>,
) {
    let mut event = AuditEvent::new(AuditEventKind::ApprovalDecided, outcome)
        .with_instance(request.instance.clone())
        .with_tenant(request.tenant.clone())
        .with_details(json!({
            "approval_id": request.id.to_string(),
            "state": request.state,
            "source": if context.is_some() { "mcp" } else { "web_ui" }
        }));
    event.model = Some(request.model.clone());
    event.operation_id = Some(request.operation_id.clone());
    if let Some(context) = context {
        event.request_id = Some(context.request_id.to_string());
        event.actor = context.actor.subject.clone();
        event.agent = context.agent.name.clone();
        event.client = context.client.name.clone();
    }
    let _ = audit::record(event);
}

pub(crate) fn get_approval(id: ApprovalId) -> Result<ApprovalRequest, AppError> {
    let now = now_seconds();
    let mut storage = global_approval_storage()
        .lock()
        .map_err(|_| AppError::internal("Approval storage lock is poisoned"))?;
    let mut request = storage
        .get(id)?
        .ok_or_else(|| AppError::input_validation("Approval request does not exist"))?;
    if request.expire_if_due(now) {
        storage.update(request)?;
        return Err(AppError::authorization("Approval request has expired"));
    }
    Ok(request)
}

pub(crate) fn approve_approval(id: ApprovalId) -> Result<ApprovalRequest, AppError> {
    approve_approval_inner(id, None)
}

pub(crate) fn approve_approval_with_context(
    id: ApprovalId,
    context: &RequestContext,
) -> Result<ApprovalRequest, AppError> {
    approve_approval_inner(id, Some(context))
}

fn approve_approval_inner(
    id: ApprovalId,
    context: Option<&RequestContext>,
) -> Result<ApprovalRequest, AppError> {
    let now = now_seconds();
    let mut storage = global_approval_storage()
        .lock()
        .map_err(|_| AppError::internal("Approval storage lock is poisoned"))?;
    let mut request = storage
        .get(id)?
        .ok_or_else(|| AppError::input_validation("Approval request does not exist"))?;
    if request.expire_if_due(now) {
        storage.update(request)?;
        return Err(AppError::authorization("Approval request has expired"));
    }
    request.approve()?;
    storage.update(request.clone())?;
    record_approval_decision(&request, AuditOutcome::Allowed, context);
    Ok(request)
}

pub(crate) fn reject_approval(id: ApprovalId) -> Result<ApprovalRequest, AppError> {
    reject_approval_inner(id, None)
}

pub(crate) fn reject_approval_with_context(
    id: ApprovalId,
    context: &RequestContext,
) -> Result<ApprovalRequest, AppError> {
    reject_approval_inner(id, Some(context))
}

fn reject_approval_inner(
    id: ApprovalId,
    context: Option<&RequestContext>,
) -> Result<ApprovalRequest, AppError> {
    let now = now_seconds();
    let mut storage = global_approval_storage()
        .lock()
        .map_err(|_| AppError::internal("Approval storage lock is poisoned"))?;
    let mut request = storage
        .get(id)?
        .ok_or_else(|| AppError::input_validation("Approval request does not exist"))?;
    if request.expire_if_due(now) {
        storage.update(request)?;
        return Err(AppError::authorization("Approval request has expired"));
    }
    request.reject()?;
    storage.update(request.clone())?;
    record_approval_decision(&request, AuditOutcome::Denied, context);
    Ok(request)
}

/// Validates and consumes a single-use approval before a mutation executes.
pub(crate) fn consume_approval(
    id: ApprovalId,
    operation: &Operation,
    context: &RequestContext,
) -> Result<ApprovalRequest, AppError> {
    let now = now_seconds();
    let mut storage = global_approval_storage()
        .lock()
        .map_err(|_| AppError::internal("Approval storage lock is poisoned"))?;
    let mut request = storage
        .get(id)?
        .ok_or_else(|| AppError::input_validation("Approval request does not exist"))?;
    if request.expire_if_due(now) {
        storage.update(request)?;
        return Err(AppError::authorization("Approval request has expired"));
    }
    if request.state != ApprovalState::Approved {
        return Err(AppError::authorization(format!(
            "Approval request is not approved (state: {:?})",
            request.state
        )));
    }
    request.ensure_matches_for_retry(operation, context)?;
    request.consume()?;
    storage.update(request.clone())?;
    Ok(request)
}

impl ApprovalRequest {
    pub(crate) fn approve(&mut self) -> Result<(), AppError> {
        if self.state != ApprovalState::Pending {
            return Err(AppError::authorization(
                "Only pending approvals can be approved",
            ));
        }
        self.state = ApprovalState::Approved;
        Ok(())
    }

    pub(crate) fn reject(&mut self) -> Result<(), AppError> {
        if self.state != ApprovalState::Pending {
            return Err(AppError::authorization(
                "Only pending approvals can be rejected",
            ));
        }
        self.state = ApprovalState::Rejected;
        Ok(())
    }

    pub(crate) fn consume(&mut self) -> Result<(), AppError> {
        if self.state != ApprovalState::Approved {
            return Err(AppError::authorization(
                "Only approved approvals can be consumed",
            ));
        }
        self.state = ApprovalState::Consumed;
        Ok(())
    }
}

fn _path_is_supported(path: &Path) -> bool {
    path.extension().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{ActorIdentity, ClientIdentity, IdentitySource, RequestContext};
    use crate::lifecycle::operation::{Operation, OperationKind, OperationPayload};
    use serde_json::json;

    fn context(subject: Option<&str>, instance: &str) -> RequestContext {
        RequestContext::identified(
            ClientIdentity::default(),
            Default::default(),
            ActorIdentity::claimed(
                subject.map(str::to_string),
                None,
                IdentitySource::AuthenticatedTransport,
            ),
            instance.to_string(),
        )
    }

    fn operation() -> Operation {
        Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({"ids": [1], "vals": {"name": "A"}})).unwrap(),
        )
    }

    #[test]
    fn approval_schema_binds_operation_and_identity_with_expiration() {
        let request =
            ApprovalRequest::for_operation(&operation(), &context(Some("u1"), "prod"), 100, 60)
                .unwrap();
        assert_eq!(request.state, ApprovalState::Pending);
        assert_eq!(request.expires_at, 160);
        assert!(request.is_expired(160));
    }

    #[test]
    fn approval_is_scoped_to_tenant() {
        let op = operation();
        let owner = context(Some("u1"), "prod").with_tenant("tenant-a");
        let request = ApprovalRequest::for_operation(&op, &owner, 100, 60).unwrap();
        assert_eq!(request.tenant, "tenant-a");
        assert!(request.ensure_matches(&op, &owner).is_ok());
        let other = context(Some("u1"), "prod").with_tenant("tenant-b");
        assert!(request.ensure_matches(&op, &other).is_err());
    }

    #[test]
    fn approval_rejects_payload_actor_and_instance_changes() {
        let op = operation();
        let owner = context(Some("u1"), "prod");
        let request = ApprovalRequest::for_operation(&op, &owner, 100, 60).unwrap();
        assert!(request.ensure_matches(&op, &owner).is_ok());
        let mut changed = op.clone();
        changed.payload = OperationPayload::new(json!({
            "ids": [1],
            "vals": {"name": "B"}
        }))
        .unwrap();
        assert!(request.ensure_matches(&changed, &owner).is_err());
        assert!(
            request
                .ensure_matches(&op, &context(Some("u2"), "prod"))
                .is_err()
        );
        assert!(
            request
                .ensure_matches(&op, &context(Some("u1"), "test"))
                .is_err()
        );
    }

    #[test]
    fn sqlite_storage_survives_reopen() {
        let path = std::env::temp_dir().join(format!("odoo-approval-{}.db", Uuid::new_v4()));
        let request =
            ApprovalRequest::for_operation(&operation(), &context(None, "prod"), 1, 10).unwrap();
        let id = request.id;
        let mut storage = SqliteApprovalStorage::open(&path).unwrap();
        storage.insert(request.clone()).unwrap();
        drop(storage);
        let reopened = SqliteApprovalStorage::open(&path).unwrap();
        assert_eq!(reopened.get(id).unwrap(), Some(request));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn sqlite_storage_migrates_legacy_json_records_once() {
        let directory =
            std::env::temp_dir().join(format!("odoo-approval-migration-{}", Uuid::new_v4()));
        fs::create_dir_all(&directory).unwrap();
        let legacy_path = directory.join("approvals.json");
        let database_path = directory.join("approvals.db");
        let request =
            ApprovalRequest::for_operation(&operation(), &context(None, "prod"), 1, 10).unwrap();
        let legacy = BTreeMap::from([(request.id, request.clone())]);
        fs::write(&legacy_path, serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();

        let storage =
            SqliteApprovalStorage::open_with_legacy(&database_path, Some(&legacy_path)).unwrap();

        assert_eq!(storage.get(request.id).unwrap(), Some(request.clone()));
        assert!(!legacy_path.exists());
        assert!(directory.join("approvals.json.migrated").exists());
        drop(storage);
        let reopened =
            SqliteApprovalStorage::open_with_legacy(&database_path, Some(&legacy_path)).unwrap();
        assert_eq!(reopened.get(request.id).unwrap(), Some(request));
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn approval_state_transitions_are_guarded() {
        let mut request =
            ApprovalRequest::for_operation(&operation(), &context(None, "prod"), 1, 10).unwrap();
        request.approve().unwrap();
        assert_eq!(request.state, ApprovalState::Approved);
        assert!(request.reject().is_err());
        request.consume().unwrap();
        assert!(request.consume().is_err());
    }

    #[test]
    fn pending_approval_expires_once_deadline_is_reached() {
        let mut request =
            ApprovalRequest::for_operation(&operation(), &context(None, "prod"), 1, 10).unwrap();
        assert!(!request.expire_if_due(10));
        assert!(request.expire_if_due(11));
        assert_eq!(request.state, ApprovalState::Expired);
        assert!(!request.expire_if_due(11));
        assert!(request.approve().is_err());
    }

    #[test]
    fn retry_matching_accepts_a_new_operation_id_but_rejects_changed_targets() {
        let op = operation();
        let owner = context(Some("u1"), "prod");
        let request = ApprovalRequest::for_operation(&op, &owner, 100, 60).unwrap();
        let retry = Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({"ids": [1], "vals": {"name": "A"}})).unwrap(),
        );
        assert_ne!(request.operation_id, retry.id.to_string());
        assert!(request.ensure_matches_for_retry(&retry, &owner).is_ok());

        let other_model = Operation::new(
            OperationKind::Update,
            "res.users",
            OperationPayload::new(json!({"ids": [1], "vals": {"name": "A"}})).unwrap(),
        );
        assert!(
            request
                .ensure_matches_for_retry(&other_model, &owner)
                .is_err()
        );
    }

    #[test]
    fn pending_request_deduplication_matches_the_stable_operation_target() {
        let op = operation();
        let owner = context(Some("u1"), "prod");
        let request = ApprovalRequest::for_operation(&op, &owner, 100, 60).unwrap();
        let retry = Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({"ids": [1], "vals": {"name": "A"}})).unwrap(),
        );
        let different_payload = Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({"ids": [1], "vals": {"name": "B"}})).unwrap(),
        );

        assert!(same_pending_request(&request, &retry, &owner, 100));
        assert!(!same_pending_request(
            &request,
            &different_payload,
            &owner,
            100
        ));
        assert!(!same_pending_request(
            &request,
            &retry,
            &context(Some("u2"), "prod"),
            100
        ));
        assert!(!same_pending_request(&request, &retry, &owner, 160));
    }

    #[test]
    fn approved_requests_expire_at_the_deadline() {
        let mut request =
            ApprovalRequest::for_operation(&operation(), &context(None, "prod"), 100, 60).unwrap();
        assert!(!request.expire_if_due(159));
        request.approve().unwrap();
        assert!(request.expire_if_due(160));
        assert_eq!(request.state, ApprovalState::Expired);
        assert!(request.consume().is_err());
    }

    #[test]
    fn request_approval_reuses_an_existing_approved_request() {
        let marker = Uuid::new_v4().to_string();
        let op = Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({"ids": [991], "vals": {"name": marker}})).unwrap(),
        );
        let owner = context(Some(&format!("reuse-owner-{marker}")), "prod");
        let now = now_seconds();
        let first = request_approval(&op, &owner, None, 60, now).unwrap();
        approve_approval(first.id).unwrap();

        let second = request_approval(&op, &owner, None, 60, now + 1).unwrap();

        assert_eq!(second.id, first.id);
        assert_eq!(second.state, ApprovalState::Approved);
        let matching = list_approvals()
            .unwrap()
            .into_iter()
            .filter(|request| request.id == first.id)
            .count();
        assert_eq!(matching, 1);
    }

    #[test]
    fn matching_approved_requests_are_consumed_once() {
        let marker = Uuid::new_v4().to_string();
        let op = Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({"ids": [992], "vals": {"name": marker}})).unwrap(),
        );
        let owner = context(Some(&format!("consume-owner-{marker}")), "prod");
        let pending = request_approval(&op, &owner, None, 60, now_seconds()).unwrap();
        approve_approval(pending.id).unwrap();

        let retry = Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({"ids": [992], "vals": {"name": marker}})).unwrap(),
        );
        let consumed = consume_matching_approved(&retry, &owner).unwrap().unwrap();
        assert_eq!(consumed.state, ApprovalState::Consumed);
        assert!(consume_matching_approved(&retry, &owner).unwrap().is_none());
    }

    #[test]
    fn matching_approved_requests_do_not_cross_actors() {
        let marker = Uuid::new_v4().to_string();
        let op = Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({"ids": [993], "vals": {"name": marker}})).unwrap(),
        );
        let owner = context(Some(&format!("cross-owner-{marker}")), "prod");
        let pending = request_approval(&op, &owner, None, 60, now_seconds()).unwrap();
        approve_approval(pending.id).unwrap();

        let other = context(Some(&format!("cross-other-{marker}")), "prod");
        assert!(consume_matching_approved(&op, &other).unwrap().is_none());
    }

    #[test]
    fn approval_ttl_must_be_positive() {
        assert!(
            ApprovalRequest::for_operation(&operation(), &context(None, "prod"), 1, 0).is_err()
        );
    }

    #[test]
    fn approval_policy_defaults_to_requiring_high_risk_approval() {
        let policy = ApprovalPolicy::default();
        assert_eq!(policy.mode, ApprovalMode::Required);
        assert_eq!(policy.min_risk, RiskLevel::High);
        assert!(!policy.requires_approval(RiskLevel::Medium));
        assert!(policy.requires_approval(RiskLevel::High));
        assert!(policy.requires_approval(RiskLevel::Critical));
        assert!(!policy.bypasses_default_gate(RiskLevel::High));
    }

    #[test]
    fn approval_policy_can_raise_or_lower_the_threshold() {
        let critical_only = ApprovalPolicy {
            mode: ApprovalMode::Required,
            min_risk: RiskLevel::Critical,
        };
        assert!(!critical_only.requires_approval(RiskLevel::High));
        assert!(critical_only.requires_approval(RiskLevel::Critical));

        let all_updates = ApprovalPolicy {
            mode: ApprovalMode::Required,
            min_risk: RiskLevel::Medium,
        };
        assert!(all_updates.requires_approval(RiskLevel::Medium));
    }

    #[test]
    fn disabled_approval_policy_bypasses_only_the_default_gate() {
        let policy = ApprovalPolicy {
            mode: ApprovalMode::Disabled,
            min_risk: RiskLevel::High,
        };
        assert!(!policy.requires_approval(RiskLevel::High));
        assert!(policy.bypasses_default_gate(RiskLevel::High));
        assert!(!policy.bypasses_default_gate(RiskLevel::Medium));
    }

    #[test]
    fn approval_summary_captures_target_and_redacts_operation_values() {
        let operation = Operation::new(
            OperationKind::Update,
            "res.partner",
            OperationPayload::new(json!({
                "ids": [1, 2],
                "vals": {"name": "Alpha", "password": "secret-value"}
            }))
            .unwrap(),
        );

        let summary = ApprovalSummary::from_operation(&operation);

        assert_eq!(summary.record_count, 2);
        assert_eq!(summary.record_ids, vec![1, 2]);
        assert_eq!(summary.values["name"], json!("Alpha"));
        assert_eq!(summary.values["password"], json!("[REDACTED]"));
    }

    #[test]
    fn approval_summary_captures_workflows_and_batch_counts() {
        let workflow = Operation::new(
            OperationKind::Update,
            "sale.order",
            OperationPayload::new(json!({
                "ids": [9],
                "workflow": "sale_order_confirm",
                "method": "action_confirm",
                "kwargs": {"context": {"lang": "en_US"}}
            }))
            .unwrap(),
        )
        .classified(OperationClass::Workflow);
        let summary = ApprovalSummary::from_operation(&workflow);
        assert_eq!(summary.workflow.as_deref(), Some("sale_order_confirm"));
        assert_eq!(summary.method.as_deref(), Some("action_confirm"));
        assert_eq!(summary.record_count, 1);
        assert_eq!(summary.kwargs["context"], json!({"lang": "en_US"}));

        let batch = Operation::new(
            OperationKind::Create,
            "res.partner",
            OperationPayload::new(json!({"vals_list": [{"name": "A"}, {"name": "B"}]})).unwrap(),
        );
        let summary = ApprovalSummary::from_operation(&batch);
        assert_eq!(summary.record_count, 2);
        assert!(summary.record_ids.is_empty());

        let bulk = Operation::new(
            OperationKind::Delete,
            "res.partner",
            OperationPayload::new(json!({"ids": (1..=60).collect::<Vec<_>>()})).unwrap(),
        );
        let summary = ApprovalSummary::from_operation(&bulk);
        assert_eq!(summary.record_count, 60);
        assert_eq!(summary.record_ids.len(), MAX_SUMMARY_IDS);
    }

    #[test]
    fn approval_request_records_risk_assessment_details() {
        let operation = Operation::new(
            OperationKind::Delete,
            "res.partner",
            OperationPayload::new(json!({"ids": [7001]})).unwrap(),
        );
        let owner = context(Some(&format!("risk-owner-{}", Uuid::new_v4())), "prod");
        let assessment = RiskAssessment {
            level: RiskLevel::High,
            source: crate::risk::RiskSource::OperationType,
            reason: "delete risk".to_string(),
        };

        let request =
            request_approval(&operation, &owner, Some(&assessment), 60, now_seconds()).unwrap();

        assert_eq!(request.risk_level, Some(RiskLevel::High));
        assert_eq!(request.risk_reason.as_deref(), Some("delete risk"));
        assert_eq!(request.summary.record_ids, vec![7001]);
    }

    #[test]
    fn legacy_approval_json_loads_without_summary_or_risk_fields() {
        let id = ApprovalId::new();
        let legacy = json!({
            "id": id,
            "operation_id": "op-1",
            "operation_kind": "update",
            "operation_class": "write",
            "model": "res.partner",
            "payload_hash": "abc",
            "actor_subject": "u1",
            "instance": "prod",
            "tenant": "default",
            "requested_at": 100,
            "expires_at": 160,
            "state": "pending"
        });

        let request: ApprovalRequest = serde_json::from_value(legacy).unwrap();

        assert_legacy_summary_defaults(&request);
    }

    fn assert_legacy_summary_defaults(request: &ApprovalRequest) {
        assert_eq!(request.summary, ApprovalSummary::default());
        assert_eq!(request.risk_level, None);
        assert_eq!(request.risk_reason, None);
    }

    #[test]
    fn approval_ids_parse_from_strings_and_reject_malformed_values() {
        let id = ApprovalId::new();
        assert_eq!(ApprovalId::try_parse(&id.to_string()).unwrap(), id);
        assert!(ApprovalId::try_parse("not-a-uuid").is_err());
    }

    #[test]
    fn storage_lists_newest_requests_first() {
        let path = std::env::temp_dir().join(format!("odoo-approval-{}.db", Uuid::new_v4()));
        let mut storage = SqliteApprovalStorage::open(&path).unwrap();
        let older =
            ApprovalRequest::for_operation(&operation(), &context(None, "prod"), 100, 60).unwrap();
        let newer =
            ApprovalRequest::for_operation(&operation(), &context(None, "prod"), 200, 60).unwrap();
        storage.insert(older).unwrap();
        storage.insert(newer.clone()).unwrap();

        let listed = storage.list().unwrap();

        assert_eq!(listed.first().map(|request| request.id), Some(newer.id));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn concurrent_consumers_allow_only_one_replay() {
        use std::sync::{Arc, Mutex};
        let mut request =
            ApprovalRequest::for_operation(&operation(), &context(None, "prod"), 1, 10).unwrap();
        request.approve().unwrap();
        let shared = Arc::new(Mutex::new(request));
        let first = Arc::clone(&shared);
        let second = Arc::clone(&shared);
        let handles = [first, second].into_iter().map(|candidate| {
            std::thread::spawn(move || candidate.lock().unwrap().consume().is_ok())
        });
        let successes = handles
            .map(|handle| handle.join().unwrap())
            .filter(|success| *success)
            .count();
        assert_eq!(successes, 1);
        assert_eq!(shared.lock().unwrap().state, ApprovalState::Consumed);
    }
}
