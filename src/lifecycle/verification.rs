#![allow(dead_code)] // Verification is integrated incrementally through Section 4.6.

use crate::error::AppError;
use crate::lifecycle::operation::{Operation, OperationKind};
use crate::odoo::OdooClient;
use chrono::{DateTime, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum VerificationStatus {
    Verified,
    Mismatch,
    Partial,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct VerificationResult {
    pub(crate) operation_id: String,
    pub(crate) status: VerificationStatus,
    pub(crate) checked_records: usize,
    pub(crate) mismatches: Vec<String>,
}

impl VerificationResult {
    pub(crate) fn new(operation: &Operation, status: VerificationStatus) -> Self {
        Self {
            operation_id: operation.id.to_string(),
            status,
            checked_records: 0,
            mismatches: Vec::new(),
        }
    }

    pub(crate) fn is_success(&self) -> bool {
        self.status == VerificationStatus::Verified
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ExecutionStatus {
    Succeeded,
    Failed,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct LifecycleOutcome {
    pub(crate) execution: ExecutionStatus,
    pub(crate) verification: VerificationResult,
}

impl LifecycleOutcome {
    pub(crate) fn new(execution: ExecutionStatus, verification: VerificationResult) -> Self {
        Self {
            execution,
            verification,
        }
    }
}

pub(crate) async fn verify_create(
    odoo: &OdooClient,
    operation: &Operation,
    created_id: i64,
) -> Result<VerificationResult, AppError> {
    let mut result = VerificationResult::new(operation, VerificationStatus::Verified);
    let records = odoo
        .read(&operation.model, vec![created_id], json!(["id"]))
        .await?;
    result.checked_records = 1;
    if !record_exists(&records) {
        result.status = VerificationStatus::Mismatch;
        result
            .mismatches
            .push(format!("Created record {created_id} was not found"));
    }
    Ok(result)
}

fn record_exists(records: &Value) -> bool {
    records.as_array().is_some_and(|items| !items.is_empty())
}

pub(crate) async fn verify_update(
    odoo: &OdooClient,
    operation: &Operation,
) -> Result<VerificationResult, AppError> {
    let payload = operation.payload.as_value();
    let ids = payload["ids"].as_array().cloned().unwrap_or_default();
    let vals = payload["vals"].as_object().cloned().unwrap_or_default();
    let fields = Value::Array(vals.keys().cloned().map(Value::String).collect());
    let records = odoo
        .read(
            &operation.model,
            ids.clone()
                .into_iter()
                .filter_map(|id| id.as_i64())
                .collect(),
            fields,
        )
        .await?;
    let mut result = VerificationResult::new(operation, VerificationStatus::Verified);
    result.checked_records = records.as_array().map_or(0, Vec::len);
    let mut mismatched_fields = BTreeSet::new();
    let mut unverifiable_fields = BTreeSet::new();
    if let Some(records) = records.as_array() {
        for record in records {
            let (mismatched, unverifiable) = compare_record_values(record, &vals);
            mismatched_fields.extend(mismatched);
            unverifiable_fields.extend(unverifiable);
        }
    }
    if let Some(status) = classify_coverage(result.checked_records, ids.len()) {
        result.status = status;
        result
            .mismatches
            .push("Not all updated records could be verified".to_string());
    } else if !mismatched_fields.is_empty() {
        result.status = VerificationStatus::Mismatch;
        result.mismatches.push(format!(
            "Updated fields do not match the requested values: {}",
            mismatched_fields.into_iter().collect::<Vec<_>>().join(", ")
        ));
    } else if !unverifiable_fields.is_empty() {
        result.status = VerificationStatus::Partial;
        result.mismatches.push(format!(
            "Updated fields could not be verified: {}",
            unverifiable_fields
                .into_iter()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(result)
}

fn classify_coverage(checked: usize, expected: usize) -> Option<VerificationStatus> {
    (checked < expected).then_some(VerificationStatus::Partial)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FieldComparison {
    Equal,
    Different,
    Unverifiable,
}

fn is_empty_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(false) => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

fn parse_temporal(value: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S")
        .ok()
        .or_else(|| NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S").ok())
        .or_else(|| {
            DateTime::parse_from_rfc3339(value)
                .ok()
                .map(|parsed| parsed.naive_utc())
        })
        .or_else(|| {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()
                .and_then(|date| date.and_hms_opt(0, 0, 0))
        })
}

fn same_number(left: &Value, right: &Value) -> bool {
    if let (Some(left), Some(right)) = (left.as_i64(), right.as_i64()) {
        return left == right;
    }
    let (Some(left), Some(right)) = (left.as_f64(), right.as_f64()) else {
        return false;
    };
    if left == right {
        return true;
    }
    let scale = left.abs().max(right.abs()).max(1.0);
    (left - right).abs() <= 1e-6 * scale
}

fn id_set_from_read(value: &Value) -> Option<BTreeSet<i64>> {
    let items = value.as_array()?;
    let mut ids = BTreeSet::new();
    for item in items {
        let id = match item {
            Value::Number(number) => number.as_i64()?,
            Value::Array(entry) => entry.first().and_then(Value::as_i64)?,
            Value::Object(object) => object.get("id").and_then(Value::as_i64)?,
            _ => return None,
        };
        ids.insert(id);
    }
    Some(ids)
}

fn expected_id_set(value: &Value) -> Option<BTreeSet<i64>> {
    let items = value.as_array()?;
    if items.iter().all(Value::is_number) {
        return items
            .iter()
            .map(Value::as_i64)
            .collect::<Option<BTreeSet<_>>>();
    }
    if items.len() == 1 {
        let command = items[0].as_array()?;
        match command.first().and_then(Value::as_i64) {
            Some(5) => return Some(BTreeSet::new()),
            Some(6) => {
                let ids = command.get(2)?.as_array()?;
                return ids.iter().map(Value::as_i64).collect();
            }
            _ => return None,
        }
    }
    None
}

fn compare_sequence(expected: &Value, actual: &Value) -> FieldComparison {
    let Some(expected_ids) = expected_id_set(expected) else {
        return FieldComparison::Unverifiable;
    };
    let Some(actual_ids) = id_set_from_read(actual) else {
        return FieldComparison::Unverifiable;
    };
    if expected_ids == actual_ids {
        FieldComparison::Equal
    } else {
        FieldComparison::Different
    }
}

fn compare_field_value(expected: &Value, actual: &Value) -> FieldComparison {
    if expected == actual {
        return FieldComparison::Equal;
    }
    if is_empty_value(expected) && is_empty_value(actual) {
        return FieldComparison::Equal;
    }
    if expected.is_number() && actual.is_number() {
        return if same_number(expected, actual) {
            FieldComparison::Equal
        } else {
            FieldComparison::Different
        };
    }
    if let Some(expected_id) = expected.as_i64() {
        if let Some(items) = actual.as_array()
            && !items.is_empty()
            && items.len() <= 2
            && items.first().and_then(Value::as_i64) == Some(expected_id)
        {
            return FieldComparison::Equal;
        }
        return FieldComparison::Different;
    }
    if let (Some(expected), Some(actual)) = (expected.as_str(), actual.as_str()) {
        if let (Some(expected_time), Some(actual_time)) =
            (parse_temporal(expected), parse_temporal(actual))
        {
            return if expected_time == actual_time {
                FieldComparison::Equal
            } else {
                FieldComparison::Different
            };
        }
        return FieldComparison::Different;
    }
    if expected.is_array() && actual.is_array() {
        return compare_sequence(expected, actual);
    }
    FieldComparison::Different
}

fn compare_record_values(
    record: &Value,
    values: &serde_json::Map<String, Value>,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut mismatched = BTreeSet::new();
    let mut unverifiable = BTreeSet::new();
    for (field, expected) in values {
        match record.get(field) {
            Some(actual) => match compare_field_value(expected, actual) {
                FieldComparison::Equal => {}
                FieldComparison::Different => {
                    mismatched.insert(field.clone());
                }
                FieldComparison::Unverifiable => {
                    unverifiable.insert(field.clone());
                }
            },
            None => {
                mismatched.insert(field.clone());
            }
        }
    }
    (mismatched, unverifiable)
}

fn record_matches_values(record: &Value, values: &serde_json::Map<String, Value>) -> bool {
    let (mismatched, unverifiable) = compare_record_values(record, values);
    mismatched.is_empty() && unverifiable.is_empty()
}

pub(crate) async fn verify_delete(
    odoo: &OdooClient,
    operation: &Operation,
) -> Result<VerificationResult, AppError> {
    let ids = operation.payload.as_value()["ids"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| id.as_i64())
        .collect::<Vec<_>>();
    let records = odoo
        .search_read(
            &operation.model,
            json!([["id", "in", ids]]),
            json!(["id"]),
            None,
            u64::try_from(ids.len()).unwrap_or(u64::MAX),
            None,
        )
        .await?;
    let mut result = VerificationResult::new(operation, VerificationStatus::Verified);
    result.checked_records = ids.len();
    if !deleted_records_absent(&records) {
        result.status = VerificationStatus::Mismatch;
        result
            .mismatches
            .push("Deleted records are still present".to_string());
    }
    Ok(result)
}

fn deleted_records_absent(records: &Value) -> bool {
    records.as_array().is_none_or(Vec::is_empty)
}

pub(crate) fn operation_requires_verification(operation: &Operation) -> bool {
    matches!(
        operation.kind,
        OperationKind::Create | OperationKind::Update | OperationKind::Delete
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::operation::{Operation, OperationPayload};

    #[test]
    fn verification_schema_exposes_operation_and_status() {
        let operation = Operation::new(
            OperationKind::Create,
            "res.partner",
            OperationPayload::new(json!({"vals": {"name": "A"}})).unwrap(),
        );
        let result = VerificationResult::new(&operation, VerificationStatus::Verified);
        assert!(result.is_success());
        assert_eq!(result.checked_records, 0);
        assert!(!result.operation_id.is_empty());
    }

    #[test]
    fn create_verification_requires_a_returned_record() {
        assert!(record_exists(&json!([{"id": 1}])));
        assert!(!record_exists(&json!([])));
    }

    #[test]
    fn update_verification_compares_requested_fields() {
        let values = serde_json::from_value(json!({"name": "Updated"})).unwrap();
        assert!(record_matches_values(&json!({"name": "Updated"}), &values));
        assert!(!record_matches_values(
            &json!({"name": "Original"}),
            &values
        ));
    }

    #[test]
    fn delete_verification_requires_record_absence() {
        assert!(deleted_records_absent(&json!([])));
        assert!(!deleted_records_absent(&json!([{"id": 1}])));
    }

    #[tokio::test]
    async fn delete_verification_uses_search_read_for_missing_records() {
        use crate::test_support::{MockOdooServer, authentication_success, json_rpc_success};

        let server = MockOdooServer::start_with_responses(vec![
            authentication_success(7),
            json_rpc_success(json!([])),
        ])
        .await;
        let odoo = OdooClient::new(
            server.base_url().to_string(),
            "test-db".to_string(),
            "admin".to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
        let operation = Operation::new(
            OperationKind::Delete,
            "res.partner",
            OperationPayload::new(json!({"ids": [7, 8]})).unwrap(),
        );

        let result = verify_delete(&odoo, &operation).await.unwrap();

        assert_eq!(result.status, VerificationStatus::Verified);
        assert_eq!(result.checked_records, 2);
        let requests = server.requests().await;
        assert_eq!(requests[1]["params"]["args"][4], "search_read");
        assert_eq!(
            requests[1]["params"]["args"][5],
            json!([[["id", "in", [7, 8]]]])
        );
    }

    #[test]
    fn verification_reports_partial_coverage() {
        assert_eq!(classify_coverage(1, 2), Some(VerificationStatus::Partial));
        assert_eq!(classify_coverage(2, 2), None);
    }

    #[test]
    fn lifecycle_outcome_keeps_execution_and_verification_separate() {
        let operation = Operation::new(
            OperationKind::Delete,
            "res.partner",
            OperationPayload::new(json!({"ids": [1]})).unwrap(),
        );
        let verification = VerificationResult::new(&operation, VerificationStatus::Mismatch);
        let outcome = LifecycleOutcome::new(ExecutionStatus::Succeeded, verification);
        assert_eq!(outcome.execution, ExecutionStatus::Succeeded);
        assert_eq!(outcome.verification.status, VerificationStatus::Mismatch);
    }

    #[test]
    fn mismatch_and_unknown_statuses_are_distinct() {
        assert_ne!(VerificationStatus::Mismatch, VerificationStatus::Unknown);
        let encoded = serde_json::to_value(VerificationStatus::Unknown).unwrap();
        assert_eq!(encoded, json!("unknown"));
    }

    #[test]
    fn many2one_read_shapes_match_requested_ids() {
        assert_eq!(
            compare_field_value(&json!(7), &json!([7, "Azure Interior"])),
            FieldComparison::Equal
        );
        assert_eq!(
            compare_field_value(&json!(7), &json!([8, "Other"])),
            FieldComparison::Different
        );
        assert_eq!(
            compare_field_value(&json!(false), &json!([])),
            FieldComparison::Equal
        );
    }

    #[test]
    fn temporal_and_numeric_values_are_compared_semantically() {
        assert_eq!(
            compare_field_value(&json!("2026-01-01 10:00:00"), &json!("2026-01-01T10:00:00")),
            FieldComparison::Equal
        );
        assert_eq!(
            compare_field_value(&json!("2026-01-01"), &json!("2026-01-01 00:00:00")),
            FieldComparison::Equal
        );
        assert_eq!(
            compare_field_value(&json!("2026-01-01"), &json!("2026-01-02")),
            FieldComparison::Different
        );
        assert_eq!(
            compare_field_value(&json!(10.0), &json!(10.0000000001)),
            FieldComparison::Equal
        );
        assert_eq!(
            compare_field_value(&json!(10.0), &json!(10.5)),
            FieldComparison::Different
        );
    }

    #[test]
    fn x2many_commands_are_verified_or_marked_unverifiable() {
        assert_eq!(
            compare_field_value(&json!([[6, 0, [1, 2]]]), &json!([2, 1])),
            FieldComparison::Equal
        );
        assert_eq!(
            compare_field_value(&json!([1, 2]), &json!([1, 2, 3])),
            FieldComparison::Different
        );
        assert_eq!(
            compare_field_value(&json!([[4, 1]]), &json!([1, 2])),
            FieldComparison::Unverifiable
        );
    }

    #[test]
    fn empty_odoo_values_are_equivalent() {
        assert_eq!(
            compare_field_value(&json!(null), &json!(false)),
            FieldComparison::Equal
        );
        assert_eq!(
            compare_field_value(&json!(""), &json!(false)),
            FieldComparison::Equal
        );
        assert_eq!(
            compare_field_value(&json!(true), &json!(false)),
            FieldComparison::Different
        );
    }
}
