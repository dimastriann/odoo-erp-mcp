use crate::intent::QueryIntent;
use crate::lifecycle::approval::ApprovalState;
use serde::Deserialize;
use serde_json::{Map, Value, json};

fn empty_array() -> Value {
    json!([])
}

#[derive(Debug, Deserialize)]
pub(crate) struct SearchReadArgs {
    pub(crate) model: String,
    #[serde(default = "empty_array")]
    pub(crate) domain: Value,
    #[serde(default = "empty_array")]
    pub(crate) fields: Value,
    pub(crate) offset: Option<u64>,
    pub(crate) limit: Option<u64>,
    pub(crate) order: Option<String>,
    #[serde(default)]
    pub(crate) include_total: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SearchDomainArgs {
    pub(crate) model: String,
    #[serde(default = "empty_array")]
    pub(crate) domain: Value,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SearchArgs {
    pub(crate) model: String,
    #[serde(default = "empty_array")]
    pub(crate) domain: Value,
    pub(crate) offset: Option<u64>,
    pub(crate) limit: Option<u64>,
    pub(crate) order: Option<String>,
    #[serde(default)]
    pub(crate) include_total: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReadGroupArgs {
    pub(crate) model: String,
    #[serde(default = "empty_array")]
    pub(crate) domain: Value,
    #[serde(default = "empty_array")]
    pub(crate) fields: Value,
    #[serde(default = "empty_array")]
    pub(crate) groupby: Value,
    pub(crate) offset: Option<u64>,
    pub(crate) limit: Option<u64>,
    pub(crate) orderby: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ModelFieldsArgs {
    pub(crate) model: String,
    #[serde(default = "empty_array")]
    pub(crate) fields: Value,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReadArgs {
    pub(crate) model: String,
    pub(crate) ids: Vec<i64>,
    #[serde(default = "empty_array")]
    pub(crate) fields: Value,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateArgs {
    pub(crate) model: String,
    pub(crate) vals: Map<String, Value>,
    #[serde(default)]
    pub(crate) idempotency_key: Option<String>,
    #[serde(default)]
    pub(crate) approval_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CopyArgs {
    pub(crate) model: String,
    pub(crate) id: i64,
    pub(crate) vals: Map<String, Value>,
    #[serde(default)]
    pub(crate) idempotency_key: Option<String>,
    #[serde(default)]
    pub(crate) approval_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdateArgs {
    pub(crate) model: String,
    pub(crate) ids: Vec<i64>,
    pub(crate) vals: Map<String, Value>,
    #[serde(default)]
    pub(crate) idempotency_key: Option<String>,
    #[serde(default)]
    pub(crate) approval_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DeleteArgs {
    pub(crate) model: String,
    pub(crate) ids: Vec<i64>,
    #[serde(default)]
    pub(crate) idempotency_key: Option<String>,
    #[serde(default)]
    pub(crate) approval_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ListModelsArgs {
    #[serde(default = "empty_array")]
    pub(crate) domain: Value,
    pub(crate) offset: Option<u64>,
    pub(crate) limit: Option<u64>,
    #[serde(default)]
    pub(crate) include_total: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CheckAccessArgs {
    pub(crate) model: String,
    pub(crate) operation: String,
    #[serde(default)]
    pub(crate) ids: Option<Vec<i64>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct OnchangeArgs {
    pub(crate) model: String,
    pub(crate) values: Map<String, Value>,
    pub(crate) field_names: Vec<String>,
    pub(crate) fields_spec: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NameSearchArgs {
    pub(crate) model: String,
    pub(crate) name: String,
    #[serde(default = "empty_array")]
    pub(crate) domain: Value,
    pub(crate) operator: Option<String>,
    pub(crate) limit: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct GetViewsArgs {
    pub(crate) model: String,
    pub(crate) views: Value,
    #[serde(default)]
    pub(crate) options: Option<Map<String, Value>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ListReportsArgs {
    pub(crate) model: Option<String>,
    #[serde(default = "empty_array")]
    pub(crate) domain: Value,
    pub(crate) offset: Option<u64>,
    pub(crate) limit: Option<u64>,
    #[serde(default)]
    pub(crate) include_total: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RenderReportArgs {
    pub(crate) report_name: String,
    pub(crate) ids: Vec<i64>,
    #[serde(default = "default_report_format")]
    pub(crate) format: String,
    #[serde(default)]
    pub(crate) data: Option<Map<String, Value>>,
}

fn default_report_format() -> String {
    "pdf".to_string()
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateBatchArgs {
    pub(crate) model: String,
    pub(crate) vals_list: Vec<Map<String, Value>>,
    #[serde(default)]
    pub(crate) idempotency_key: Option<String>,
    #[serde(default)]
    pub(crate) approval_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct BatchUpdateRecord {
    pub(crate) id: i64,
    pub(crate) vals: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdateBatchArgs {
    pub(crate) model: String,
    pub(crate) records: Vec<BatchUpdateRecord>,
    #[serde(default)]
    pub(crate) idempotency_key: Option<String>,
    #[serde(default)]
    pub(crate) approval_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ModelSchemaArgs {
    pub(crate) model: String,
    #[serde(default = "default_true")]
    pub(crate) include_access: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RelationsArgs {
    pub(crate) model: String,
    #[serde(default)]
    pub(crate) include_incoming: bool,
    pub(crate) offset: Option<u64>,
    pub(crate) limit: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct EnumValuesArgs {
    pub(crate) model: String,
    #[serde(default)]
    pub(crate) field: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ModelOnlyArgs {
    pub(crate) model: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RefreshMetadataArgs {
    #[serde(default)]
    pub(crate) model: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RelationPathArgs {
    pub(crate) from_model: String,
    pub(crate) to_model: String,
    pub(crate) max_depth: Option<usize>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub(crate) struct WorkflowArgs {
    pub(crate) workflow: String,
    pub(crate) model: String,
    pub(crate) method: String,
    pub(crate) ids: Vec<i64>,
    #[serde(default)]
    pub(crate) kwargs: Option<Map<String, Value>>,
    #[serde(default)]
    pub(crate) idempotency_key: Option<String>,
    #[serde(default)]
    pub(crate) approval_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ListApprovalsArgs {
    #[serde(default)]
    pub(crate) state: Option<ApprovalState>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ApprovalDecisionArgs {
    pub(crate) approval_id: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct AggregateArgs {
    pub(crate) model: String,
    #[serde(default = "empty_array")]
    pub(crate) domain: Value,
    pub(crate) fields: Value,
    #[serde(default = "empty_array")]
    pub(crate) groupby: Value,
    pub(crate) offset: Option<u64>,
    pub(crate) limit: Option<u64>,
    pub(crate) orderby: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct BusinessReportArgs {
    pub(crate) report: String,
    pub(crate) date_from: Option<String>,
    pub(crate) date_to: Option<String>,
    pub(crate) limit: Option<u64>,
    pub(crate) company_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PlanQueryArgs {
    pub(crate) intent: QueryIntent,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PreviewArgs {
    pub(crate) model: String,
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) vals: Option<Map<String, Value>>,
    #[serde(default)]
    pub(crate) ids: Option<Vec<i64>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DeleteBatchArgs {
    pub(crate) model: String,
    pub(crate) ids: Vec<i64>,
    #[serde(default)]
    pub(crate) idempotency_key: Option<String>,
    #[serde(default)]
    pub(crate) approval_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_read_arguments_default_to_empty_arrays() {
        let search: SearchReadArgs =
            serde_json::from_value(json!({"model": "res.partner"})).unwrap();

        assert_eq!(search.domain, json!([]));
        assert_eq!(search.fields, json!([]));
        assert_eq!(search.offset, None);
        assert_eq!(search.limit, None);
        assert!(!search.include_total);
    }

    #[test]
    fn search_accepts_optional_pagination() {
        let search: SearchArgs = serde_json::from_value(json!({
            "model": "res.partner",
            "offset": 20,
            "limit": 10
        }))
        .unwrap();

        assert_eq!(search.domain, json!([]));
        assert_eq!(search.offset, Some(20));
        assert_eq!(search.limit, Some(10));
    }

    #[test]
    fn search_rejects_negative_pagination_values() {
        let negative_offset = serde_json::from_value::<SearchArgs>(json!({
            "model": "res.partner",
            "offset": -1
        }));
        let negative_limit = serde_json::from_value::<SearchReadArgs>(json!({
            "model": "res.partner",
            "limit": -1
        }));

        assert!(negative_offset.is_err());
        assert!(negative_limit.is_err());
    }

    #[test]
    fn read_ids_must_be_an_integer_array() {
        let result = serde_json::from_value::<ReadArgs>(json!({
            "model": "res.partner",
            "ids": [1, "invalid"]
        }));

        assert!(result.is_err());
    }

    #[test]
    fn write_values_must_be_an_object() {
        let result = serde_json::from_value::<CreateArgs>(json!({
            "model": "res.partner",
            "vals": ["not", "an", "object"]
        }));

        assert!(result.is_err());
    }

    #[test]
    fn required_write_arguments_cannot_be_omitted() {
        let result = serde_json::from_value::<UpdateArgs>(json!({
            "model": "res.partner",
            "vals": {"name": "Updated"}
        }));

        assert!(result.is_err());
    }

    #[test]
    fn mutation_arguments_accept_optional_idempotency_keys() {
        let create: CreateArgs = serde_json::from_value(json!({
            "model": "res.partner",
            "vals": {"name": "A"},
            "idempotency_key": "retry-1"
        }))
        .unwrap();
        assert_eq!(create.idempotency_key.as_deref(), Some("retry-1"));
        let delete: DeleteArgs = serde_json::from_value(json!({
            "model": "res.partner",
            "ids": [1]
        }))
        .unwrap();
        assert_eq!(delete.idempotency_key, None);
        assert_eq!(delete.approval_id, None);
    }

    #[test]
    fn approval_decision_arguments_require_an_id() {
        let args: ApprovalDecisionArgs = serde_json::from_value(json!({
            "approval_id": "00000000-0000-0000-0000-000000000000"
        }))
        .unwrap();
        assert_eq!(args.approval_id, "00000000-0000-0000-0000-000000000000");
        assert!(serde_json::from_value::<ApprovalDecisionArgs>(json!({})).is_err());
    }

    #[test]
    fn approval_list_arguments_validate_state_names() {
        let pending: ListApprovalsArgs =
            serde_json::from_value(json!({"state": "pending"})).unwrap();
        assert_eq!(pending.state, Some(ApprovalState::Pending));
        let all: ListApprovalsArgs = serde_json::from_value(json!({})).unwrap();
        assert_eq!(all.state, None);
        assert!(serde_json::from_value::<ListApprovalsArgs>(json!({"state": "unknown"})).is_err());
    }

    #[test]
    fn mutation_arguments_accept_optional_approval_ids() {
        let update: UpdateArgs = serde_json::from_value(json!({
            "model": "res.partner",
            "ids": [1],
            "vals": {"name": "A"},
            "approval_id": "00000000-0000-0000-0000-000000000000"
        }))
        .unwrap();

        assert_eq!(
            update.approval_id.as_deref(),
            Some("00000000-0000-0000-0000-000000000000")
        );
    }
}
