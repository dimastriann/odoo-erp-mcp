use serde_json::{Value, json};

use crate::policy::Capability;

fn domain_schema() -> Value {
    json!({
        "type": "array",
        "description": "Odoo domain as an array of nested [field, operator, value] clauses and optional prefix logical operators. Example: [[\"name\", \"=\", \"S00027\"]].",
        "items": {
            "oneOf": [
                {
                    "type": "array",
                    "prefixItems": [
                        { "type": "string" },
                        {
                            "type": "string",
                            "enum": ["=", "!=", ">", ">=", "<", "<=", "=?", "=like", "like", "not like", "=ilike", "ilike", "not ilike", "in", "not in", "child_of", "parent_of", "any", "not any", "any!"]
                        },
                        {}
                    ],
                    "minItems": 3,
                    "maxItems": 3
                },
                {
                    "type": "string",
                    "enum": ["&", "|", "!"]
                }
            ]
        }
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ToolName {
    SearchRead,
    SearchCount,
    ReadGroup,
    Create,
    Copy,
    Update,
    Delete,
    GetMetadata,
    Search,
    Read,
    GetServerInfo,
    ListModels,
    CheckAccess,
    Onchange,
    NameSearch,
    GetViews,
    ListReports,
    RenderReport,
    CreateBatch,
    UpdateBatch,
    DeleteBatch,
    ListInstances,
    Preview,
    GetModelSchema,
    GetRelations,
    GetEnumValues,
    GetRequiredFields,
    RefreshMetadata,
    FindRelationPath,
    Workflow,
    ListWorkflows,
    ExplainRelation,
    Aggregate,
    ListBusinessReports,
    BusinessReport,
    PlanQuery,
    ListApprovals,
    Approve,
    Reject,
}

impl ToolName {
    #[cfg(test)]
    pub(crate) const ALL: [Self; 39] = [
        Self::SearchRead,
        Self::SearchCount,
        Self::ReadGroup,
        Self::Create,
        Self::Copy,
        Self::Update,
        Self::Delete,
        Self::GetMetadata,
        Self::Search,
        Self::Read,
        Self::GetServerInfo,
        Self::ListModels,
        Self::CheckAccess,
        Self::Onchange,
        Self::NameSearch,
        Self::GetViews,
        Self::ListReports,
        Self::RenderReport,
        Self::CreateBatch,
        Self::UpdateBatch,
        Self::DeleteBatch,
        Self::ListInstances,
        Self::Preview,
        Self::GetModelSchema,
        Self::GetRelations,
        Self::GetEnumValues,
        Self::GetRequiredFields,
        Self::RefreshMetadata,
        Self::FindRelationPath,
        Self::Workflow,
        Self::ListWorkflows,
        Self::ExplainRelation,
        Self::Aggregate,
        Self::ListBusinessReports,
        Self::BusinessReport,
        Self::PlanQuery,
        Self::ListApprovals,
        Self::Approve,
        Self::Reject,
    ];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::SearchRead => "odoo-search-read",
            Self::SearchCount => "odoo-search-count",
            Self::ReadGroup => "odoo-read-group",
            Self::Create => "odoo-create",
            Self::Copy => "odoo-copy",
            Self::Update => "odoo-update",
            Self::Delete => "odoo-delete",
            Self::GetMetadata => "odoo-get-metadata",
            Self::Search => "odoo-search",
            Self::Read => "odoo-read",
            Self::GetServerInfo => "odoo-get-server-info",
            Self::ListModels => "odoo-list-models",
            Self::CheckAccess => "odoo-check-access",
            Self::Onchange => "odoo-onchange",
            Self::NameSearch => "odoo-name-search",
            Self::GetViews => "odoo-get-views",
            Self::ListReports => "odoo-list-reports",
            Self::RenderReport => "odoo-render-report",
            Self::CreateBatch => "odoo-create-batch",
            Self::UpdateBatch => "odoo-update-batch",
            Self::DeleteBatch => "odoo-delete-batch",
            Self::ListInstances => "odoo-list-instances",
            Self::Preview => "odoo-preview",
            Self::GetModelSchema => "odoo-get-model-schema",
            Self::GetRelations => "odoo-get-relations",
            Self::GetEnumValues => "odoo-get-enum-values",
            Self::GetRequiredFields => "odoo-get-required-fields",
            Self::RefreshMetadata => "odoo-refresh-metadata",
            Self::FindRelationPath => "odoo-find-relation-path",
            Self::Workflow => "odoo-workflow",
            Self::ListWorkflows => "odoo-list-workflows",
            Self::ExplainRelation => "odoo-explain-relation",
            Self::Aggregate => "odoo-aggregate",
            Self::ListBusinessReports => "odoo-list-business-reports",
            Self::BusinessReport => "odoo-business-report",
            Self::PlanQuery => "odoo-plan-query",
            Self::ListApprovals => "odoo-list-approvals",
            Self::Approve => "odoo-approve",
            Self::Reject => "odoo-reject",
        }
    }

    pub(crate) const fn capability(self) -> Capability {
        match self {
            Self::Create | Self::Copy | Self::CreateBatch => Capability::Create,
            Self::Update | Self::UpdateBatch => Capability::Update,
            Self::Delete | Self::DeleteBatch => Capability::Delete,
            Self::SearchRead
            | Self::SearchCount
            | Self::ReadGroup
            | Self::GetMetadata
            | Self::Search
            | Self::Read
            | Self::GetServerInfo
            | Self::ListModels
            | Self::CheckAccess
            | Self::Onchange
            | Self::NameSearch
            | Self::GetViews
            | Self::ListReports
            | Self::RenderReport
            | Self::ListInstances
            | Self::Preview
            | Self::GetModelSchema
            | Self::GetRelations
            | Self::GetEnumValues
            | Self::GetRequiredFields
            | Self::RefreshMetadata
            | Self::FindRelationPath => Capability::Read,
            Self::Workflow => Capability::Workflow,
            Self::ListWorkflows => Capability::Read,
            Self::ExplainRelation => Capability::Read,
            Self::Aggregate => Capability::Read,
            Self::ListBusinessReports => Capability::Read,
            Self::BusinessReport => Capability::Read,
            Self::PlanQuery => Capability::Read,
            Self::ListApprovals | Self::Approve | Self::Reject => Capability::Approve,
        }
    }

    pub(crate) const fn requires_model(self) -> bool {
        !matches!(
            self,
            Self::GetServerInfo
                | Self::ListModels
                | Self::ListReports
                | Self::ListInstances
                | Self::ListWorkflows
                | Self::ExplainRelation
                | Self::ListBusinessReports
                | Self::BusinessReport
                | Self::PlanQuery
                | Self::ListApprovals
                | Self::Approve
                | Self::Reject
        )
    }

    pub(crate) const fn requires_client(self) -> bool {
        !matches!(
            self,
            Self::ListInstances
                | Self::ListWorkflows
                | Self::ListBusinessReports
                | Self::ListApprovals
                | Self::Approve
                | Self::Reject
        )
    }
}

impl TryFrom<&str> for ToolName {
    type Error = ();

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "odoo-search-read" => Ok(Self::SearchRead),
            "odoo-search-count" => Ok(Self::SearchCount),
            "odoo-read-group" => Ok(Self::ReadGroup),
            "odoo-create" => Ok(Self::Create),
            "odoo-copy" => Ok(Self::Copy),
            "odoo-update" => Ok(Self::Update),
            "odoo-delete" => Ok(Self::Delete),
            "odoo-get-metadata" => Ok(Self::GetMetadata),
            "odoo-search" => Ok(Self::Search),
            "odoo-read" => Ok(Self::Read),
            "odoo-get-server-info" => Ok(Self::GetServerInfo),
            "odoo-list-models" => Ok(Self::ListModels),
            "odoo-check-access" => Ok(Self::CheckAccess),
            "odoo-onchange" => Ok(Self::Onchange),
            "odoo-name-search" => Ok(Self::NameSearch),
            "odoo-get-views" => Ok(Self::GetViews),
            "odoo-list-reports" => Ok(Self::ListReports),
            "odoo-render-report" => Ok(Self::RenderReport),
            "odoo-create-batch" => Ok(Self::CreateBatch),
            "odoo-update-batch" => Ok(Self::UpdateBatch),
            "odoo-delete-batch" => Ok(Self::DeleteBatch),
            "odoo-list-instances" => Ok(Self::ListInstances),
            "odoo-preview" => Ok(Self::Preview),
            "odoo-get-model-schema" => Ok(Self::GetModelSchema),
            "odoo-get-relations" => Ok(Self::GetRelations),
            "odoo-get-enum-values" => Ok(Self::GetEnumValues),
            "odoo-get-required-fields" => Ok(Self::GetRequiredFields),
            "odoo-refresh-metadata" => Ok(Self::RefreshMetadata),
            "odoo-find-relation-path" => Ok(Self::FindRelationPath),
            "odoo-workflow" => Ok(Self::Workflow),
            "odoo-list-workflows" => Ok(Self::ListWorkflows),
            "odoo-explain-relation" => Ok(Self::ExplainRelation),
            "odoo-aggregate" => Ok(Self::Aggregate),
            "odoo-list-business-reports" => Ok(Self::ListBusinessReports),
            "odoo-business-report" => Ok(Self::BusinessReport),
            "odoo-plan-query" => Ok(Self::PlanQuery),
            "odoo-list-approvals" => Ok(Self::ListApprovals),
            "odoo-approve" => Ok(Self::Approve),
            "odoo-reject" => Ok(Self::Reject),
            _ => Err(()),
        }
    }
}

pub(crate) fn tool_definitions() -> Value {
    let mut definitions = json!([
        {
            "name": "odoo-search-read",
            "description": "Search and retrieve records from Odoo.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string", "description": "The Odoo model name (e.g., res.partner)" },
                    "domain": domain_schema(),
                    "fields": { "type": "array", "minItems": 1, "items": { "type": "string" }, "description": "List of fields to return" },
                    "offset": { "type": "integer", "minimum": 0, "description": "Number of matching records to skip" },
                    "limit": { "type": "integer", "minimum": 1, "default": 100, "description": "Maximum number of records to return" },
                    "order": { "type": "string", "description": "Odoo order clause, for example 'name asc, id desc'" },
                    "include_total": { "type": "boolean", "default": false, "description": "Run an additional count query and include the total number of matches" }
                },
                "required": ["model", "domain", "fields"]
            }
        },
        {
            "name": "odoo-search-count",
            "description": "Get the count of records matching a domain.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "domain": domain_schema()
                },
                "required": ["model", "domain"]
            }
        },
        {
            "name": "odoo-read-group",
            "description": "Get aggregated data from Odoo.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "domain": domain_schema(),
                    "fields": { "type": "array", "minItems": 1, "items": { "type": "string" } },
                    "groupby": { "type": "array", "items": { "type": "string" } },
                    "offset": { "type": "integer", "minimum": 0 },
                    "limit": { "type": "integer", "minimum": 1, "default": 100 },
                    "orderby": { "type": "string", "description": "Odoo order clause for grouped results" }
                },
                "required": ["model", "domain", "fields", "groupby"]
            }
        },
        {
            "name": "odoo-create",
            "description": "Create a new record in Odoo (CRUD mode only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string", "description": "The Odoo model name" },
                    "vals": { "type": "object", "description": "Dictionary of fields to set" },
                    "idempotency_key": { "type": "string", "minLength": 1, "maxLength": 256, "description": "Client key used to safely retry this mutation" },
                    "approval_id": { "type": "string", "description": "Approval ID from a prior approval_required response" }
                },
                "required": ["model", "vals"]
            }
        },
        {
            "name": "odoo-copy",
            "description": "Duplicate an existing record (CRUD mode only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "id": { "type": "integer" },
                    "vals": { "type": "object", "description": "Fields to override in the copy" },
                    "idempotency_key": { "type": "string", "minLength": 1, "maxLength": 256, "description": "Client key used to safely retry this mutation" },
                    "approval_id": { "type": "string", "description": "Approval ID from a prior approval_required response" }
                },
                "required": ["model", "id", "vals"]
            }
        },
        {
            "name": "odoo-update",
            "description": "Update an existing record in Odoo (CRUD mode only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string", "description": "The Odoo model name" },
                    "ids": { "type": "array", "items": { "type": "integer" }, "description": "List of record IDs to update" },
                    "vals": { "type": "object", "description": "Dictionary of fields to update" },
                    "idempotency_key": { "type": "string", "minLength": 1, "maxLength": 256, "description": "Client key used to safely retry this mutation" },
                    "approval_id": { "type": "string", "description": "Approval ID from a prior approval_required response" }
                },
                "required": ["model", "ids", "vals"]
            }
        },
        {
            "name": "odoo-delete",
            "description": "Delete records from Odoo (CRUD mode only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "ids": { "type": "array", "items": { "type": "integer" } },
                    "idempotency_key": { "type": "string", "minLength": 1, "maxLength": 256, "description": "Client key used to safely retry this mutation" },
                    "approval_id": { "type": "string", "description": "Approval ID from a prior approval_required response" }
                },
                "required": ["model", "ids"]
            }
        },
        {
            "name": "odoo-get-metadata",
            "description": "Get field definitions and metadata for a model.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "fields": { "type": "array", "minItems": 1, "items": { "type": "string" }, "description": "Specific fields to inspect" }
                },
                "required": ["model", "fields"]
            }
        },
        {
            "name": "odoo-search",
            "description": "Search for records and return only their IDs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string", "description": "The Odoo model name (e.g., res.partner)" },
                    "domain": domain_schema(),
                    "offset": { "type": "integer", "minimum": 0, "description": "Number of matching records to skip" },
                    "limit": { "type": "integer", "minimum": 1, "default": 100, "description": "Maximum number of record IDs to return" },
                    "order": { "type": "string", "description": "Odoo order clause, for example 'name asc, id desc'" },
                    "include_total": { "type": "boolean", "default": false, "description": "Run an additional count query and include the total number of matches" }
                },
                "required": ["model", "domain"]
            }
        },
        {
            "name": "odoo-read",
            "description": "Read specific records by their IDs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string", "description": "The Odoo model name (e.g., res.partner)" },
                    "ids": { "type": "array", "items": { "type": "integer" }, "description": "List of record IDs to read" },
                    "fields": { "type": "array", "minItems": 1, "items": { "type": "string" }, "description": "List of fields to return" }
                },
                "required": ["model", "ids", "fields"]
            }
        },
        {
            "name": "odoo-get-server-info",
            "description": "Return the Odoo server version and selected RPC transport.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" }
                },
                "required": []
            }
        },
        {
            "name": "odoo-list-models",
            "description": "List Odoo models with pagination.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "domain": domain_schema(),
                    "offset": { "type": "integer", "minimum": 0 },
                    "limit": { "type": "integer", "minimum": 1, "default": 100 },
                    "include_total": { "type": "boolean", "default": false }
                },
                "required": []
            }
        },
        {
            "name": "odoo-check-access",
            "description": "Check model and record access for the current Odoo user.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "operation": { "type": "string", "enum": ["read", "write", "create", "unlink"] },
                    "ids": { "type": "array", "items": { "type": "integer" }, "description": "Optional record IDs for record-rule checks" }
                },
                "required": ["model", "operation"]
            }
        },
        {
            "name": "odoo-onchange",
            "description": "Evaluate Odoo onchange logic without writing records.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "values": { "type": "object" },
                    "field_names": { "type": "array", "items": { "type": "string" } },
                    "fields_spec": { "type": "object" }
                },
                "required": ["model", "values", "field_names", "fields_spec"]
            }
        },
        {
            "name": "odoo-name-search",
            "description": "Search record display names for relation pickers.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "name": { "type": "string" },
                    "domain": domain_schema(),
                    "operator": { "type": "string", "enum": ["ilike", "like", "=", "=ilike", "=like"] },
                    "limit": { "type": "integer", "minimum": 1, "default": 20 }
                },
                "required": ["model", "name"]
            }
        },
        {
            "name": "odoo-get-views",
            "description": "Read model view definitions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "views": { "type": "array", "items": { "type": "array", "prefixItems": [{ "type": "integer" }, { "type": "string", "enum": ["form", "tree", "list", "search", "kanban", "graph", "pivot", "calendar"] }], "minItems": 2, "maxItems": 2 } },
                    "options": { "type": "object" }
                },
                "required": ["model", "views"]
            }
        },
        {
            "name": "odoo-list-reports",
            "description": "List available Odoo reports.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string", "description": "Optional model filter" },
                    "domain": domain_schema(),
                    "offset": { "type": "integer", "minimum": 0 },
                    "limit": { "type": "integer", "minimum": 1, "default": 100 },
                    "include_total": { "type": "boolean", "default": false }
                },
                "required": []
            }
        },
        {
            "name": "odoo-render-report",
            "description": "Render an Odoo report as HTML or base64 PDF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "report_name": { "type": "string", "description": "Odoo report technical name, e.g. sale.report_saleorder" },
                    "ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1 },
                    "format": { "type": "string", "enum": ["pdf", "html"], "default": "pdf" },
                    "data": { "type": "object", "description": "Optional report data" }
                },
                "required": ["report_name", "ids"]
            }
        },
        {
            "name": "odoo-create-batch",
            "description": "Create multiple records with per-item verification (CRUD mode only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "vals_list": { "type": "array", "items": { "type": "object" }, "minItems": 1 },
                    "idempotency_key": { "type": "string", "minLength": 1, "maxLength": 256 },
                    "approval_id": { "type": "string" }
                },
                "required": ["model", "vals_list"]
            }
        },
        {
            "name": "odoo-update-batch",
            "description": "Update multiple records with per-record results (CRUD mode only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "records": { "type": "array", "items": { "type": "object", "properties": { "id": { "type": "integer" }, "vals": { "type": "object" } }, "required": ["id", "vals"] }, "minItems": 1 },
                    "idempotency_key": { "type": "string", "minLength": 1, "maxLength": 256 },
                    "approval_id": { "type": "string" }
                },
                "required": ["model", "records"]
            }
        },
        {
            "name": "odoo-delete-batch",
            "description": "Delete multiple records with per-id results (CRUD mode only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1 },
                    "idempotency_key": { "type": "string", "minLength": 1, "maxLength": 256 },
                    "approval_id": { "type": "string" }
                },
                "required": ["model", "ids"]
            }
        },
        {
            "name": "odoo-preview",
            "description": "Preview a create, update, or delete operation without writing to Odoo.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "kind": { "type": "string", "enum": ["create", "update", "delete"] },
                    "vals": { "type": "object" },
                    "ids": { "type": "array", "items": { "type": "integer" } }
                },
                "required": ["model", "kind"]
            }
        },
        {
            "name": "odoo-get-model-schema",
            "description": "Return typed field metadata, required fields, relations, enums, and access for a model.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "include_access": { "type": "boolean", "default": true }
                },
                "required": ["model"]
            }
        },
        {
            "name": "odoo-get-relations",
            "description": "List outgoing and optional incoming relational fields for a model.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "include_incoming": { "type": "boolean", "default": false },
                    "offset": { "type": "integer", "minimum": 0 },
                    "limit": { "type": "integer", "minimum": 1, "default": 100 }
                },
                "required": ["model"]
            }
        },
        {
            "name": "odoo-get-enum-values",
            "description": "Return selection values for one field or all enum fields on a model.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "field": { "type": "string" }
                },
                "required": ["model"]
            }
        },
        {
            "name": "odoo-get-required-fields",
            "description": "Return required fields for a model.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" }
                },
                "required": ["model"]
            }
        },
        {
            "name": "odoo-refresh-metadata",
            "description": "Invalidate cached model metadata for one model or all models.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" }
                },
                "required": []
            }
        },
        {
            "name": "odoo-find-relation-path",
            "description": "Find a relationship path between two models using the metadata graph.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "from_model": { "type": "string" },
                    "to_model": { "type": "string" },
                    "max_depth": { "type": "integer", "minimum": 1, "maximum": 8, "default": 4 }
                },
                "required": ["from_model", "to_model"]
            }
        },
        {
            "name": "odoo-workflow",
            "description": "Execute a curated Odoo workflow such as confirming a sales order or validating a transfer. High-risk; requires approval.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "workflow": {
                        "type": "string",
                        "enum": ["sale_order_confirm", "sale_order_cancel", "invoice_post", "account_move_cancel", "stock_picking_validate", "purchase_order_confirm", "purchase_order_cancel", "post_sale_order_message"]
                    },
                    "model": { "type": "string", "description": "Must match the workflow registry model" },
                    "method": { "type": "string", "description": "Must match the workflow registry method" },
                    "ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1 },
                    "kwargs": { "type": "object", "description": "Workflow-specific arguments; see odoo-list-workflows" },
                    "idempotency_key": { "type": "string", "minLength": 1, "maxLength": 256 },
                    "approval_id": { "type": "string" }
                },
                "required": ["workflow", "model", "method", "ids"]
            }
        },
        {
            "name": "odoo-list-workflows",
            "description": "List curated Odoo workflow names, target models, and methods.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
            }
        },
        {
            "name": "odoo-explain-relation",
            "description": "Explain the relationship path between two models in human-readable form.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "from_model": { "type": "string" },
                    "to_model": { "type": "string" },
                    "max_depth": { "type": "integer", "minimum": 1, "maximum": 8, "default": 4 }
                },
                "required": ["from_model", "to_model"]
            }
        },
        {
            "name": "odoo-aggregate",
            "description": "Run a protected Odoo read_group aggregation with typed group-by fields and metrics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "model": { "type": "string" },
                    "domain": domain_schema(),
                    "fields": { "type": "array", "minItems": 1, "items": { "type": "string" }, "description": "Aggregate expressions such as amount_total:sum" },
                    "groupby": { "type": "array", "items": { "type": "string" } },
                    "offset": { "type": "integer", "minimum": 0 },
                    "limit": { "type": "integer", "minimum": 1, "default": 100 },
                    "orderby": { "type": "string" },
                    "company_id": { "type": "integer", "description": "Optional company context" }
                },
                "required": ["model", "fields"]
            }
        },
        {
            "name": "odoo-list-business-reports",
            "description": "List curated business reports and their target models.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
            }
        },
        {
            "name": "odoo-business-report",
            "description": "Run a curated business report with an optional date range.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "report": { "type": "string", "description": "Report name from odoo-list-business-reports" },
                    "date_from": { "type": "string", "description": "Start date in YYYY-MM-DD format" },
                    "date_to": { "type": "string", "description": "End date in YYYY-MM-DD format" },
                    "limit": { "type": "integer", "minimum": 1 },
                    "company_id": { "type": "integer", "description": "Optional company context" }
                },
                "required": ["report"]
            }
        },
        {
            "name": "odoo-plan-query",
            "description": "Compile a typed, read-only natural-language query intent into a validated Odoo execution plan.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "instance": { "type": "string", "description": "Target Odoo instance ID or Name (optional, defaults to active instance)" },
                    "intent": {
                        "type": "object",
                        "properties": {
                            "model": { "type": "string", "description": "Odoo model name, for example res.partner" },
                            "operation": { "type": "string", "enum": ["search_read", "count", "aggregate"], "default": "search_read" },
                            "filters": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "field": { "type": "string" },
                                        "operator": { "type": "string" },
                                        "value": {}
                                    },
                                    "required": ["field", "operator", "value"]
                                }
                            },
                            "fields": { "type": "array", "items": { "type": "string" } },
                            "group_by": { "type": "array", "items": { "type": "string" } },
                            "metrics": { "type": "array", "items": { "type": "string" } },
                            "order": { "type": "string" },
                            "limit": { "type": "integer", "minimum": 1 }
                        },
                        "required": ["model"]
                    }
                },
                "required": ["intent"]
            }
        },
        {
            "name": "odoo-list-instances",
            "description": "List configured Odoo instances, folders, and active state without touching Odoo records.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
            }
        },
        {
            "name": "odoo-list-approvals",
            "description": "List approval requests owned by the current actor, optionally filtered by state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "state": {
                        "type": "string",
                        "enum": ["pending", "approved", "rejected", "expired", "consumed"],
                        "description": "Optional approval state filter"
                    }
                },
                "required": []
            }
        },
        {
            "name": "odoo-approve",
            "description": "Approve a pending high-risk mutation request owned by the current actor. Requires the approve capability.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "approval_id": { "type": "string", "description": "Approval ID from an approval_required result" }
                },
                "required": ["approval_id"]
            }
        },
        {
            "name": "odoo-reject",
            "description": "Reject a pending high-risk mutation request owned by the current actor. Requires the approve capability.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "approval_id": { "type": "string", "description": "Approval ID from an approval_required result" }
                },
                "required": ["approval_id"]
            }
        }
    ]);

    for definition in definitions
        .as_array_mut()
        .expect("tool definitions are always an array")
    {
        definition["inputSchema"]["properties"]["context"] = context_schema();
    }
    definitions
}

fn context_schema() -> Value {
    json!({
        "type": "object",
        "description": "Optional Odoo context. Supported keys: lang, tz, active_test, company_id, allowed_company_ids, and default_* values.",
        "additionalProperties": true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_name_round_trips_and_has_one_definition() {
        let definitions = tool_definitions();
        let definitions = definitions.as_array().unwrap();

        assert_eq!(definitions.len(), ToolName::ALL.len());
        for tool_name in ToolName::ALL {
            assert_eq!(ToolName::try_from(tool_name.as_str()), Ok(tool_name));
            assert_eq!(
                definitions
                    .iter()
                    .filter(|definition| definition["name"] == tool_name.as_str())
                    .count(),
                1
            );
        }
    }

    #[test]
    fn tools_map_to_typed_core_capabilities() {
        assert_eq!(ToolName::SearchRead.capability(), Capability::Read);
        assert_eq!(ToolName::Create.capability(), Capability::Create);
        assert_eq!(ToolName::Copy.capability(), Capability::Create);
        assert_eq!(ToolName::Update.capability(), Capability::Update);
        assert_eq!(ToolName::Delete.capability(), Capability::Delete);
        assert_eq!(ToolName::ListApprovals.capability(), Capability::Approve);
        assert_eq!(ToolName::Approve.capability(), Capability::Approve);
        assert_eq!(ToolName::Reject.capability(), Capability::Approve);
    }

    #[test]
    fn unknown_tool_name_is_rejected() {
        assert_eq!(ToolName::try_from("odoo-unknown"), Err(()));
    }

    #[test]
    fn search_tools_advertise_nested_domain_clauses() {
        let definitions = tool_definitions();
        let search_read = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == ToolName::SearchRead.as_str())
            .unwrap();
        let domain = &search_read["inputSchema"]["properties"]["domain"];

        assert_eq!(domain["type"], "array");
        assert!(domain["description"].as_str().unwrap().contains("nested"));
        assert!(domain["items"]["oneOf"].is_array());
        assert_eq!(domain["items"]["oneOf"][0]["minItems"], 3);
        assert_eq!(domain["items"]["oneOf"][0]["maxItems"], 3);
        assert!(domain["items"]["oneOf"][0]["prefixItems"][1]["enum"].is_array());
    }

    #[test]
    fn search_tools_advertise_consistent_pagination_contracts() {
        let definitions = tool_definitions();

        for tool_name in [ToolName::Search, ToolName::SearchRead] {
            let definition = definitions
                .as_array()
                .unwrap()
                .iter()
                .find(|definition| definition["name"] == tool_name.as_str())
                .unwrap();
            let properties = &definition["inputSchema"]["properties"];

            assert_eq!(properties["offset"]["minimum"], 0);
            assert_eq!(properties["limit"]["minimum"], 1);
            assert_eq!(properties["limit"]["default"], 100);
            assert_eq!(properties["include_total"]["default"], false);
        }
    }

    #[test]
    fn mutating_tools_advertise_retry_and_approval_fields() {
        let definitions = tool_definitions();
        let mutating = [
            ToolName::Create,
            ToolName::Copy,
            ToolName::Update,
            ToolName::Delete,
            ToolName::CreateBatch,
            ToolName::UpdateBatch,
            ToolName::DeleteBatch,
            ToolName::Workflow,
        ];

        for tool_name in mutating {
            let definition = definitions
                .as_array()
                .unwrap()
                .iter()
                .find(|definition| definition["name"] == tool_name.as_str())
                .unwrap();
            let properties = &definition["inputSchema"]["properties"];

            assert!(
                properties["approval_id"]["type"] == "string",
                "{} must advertise approval_id",
                tool_name.as_str()
            );
            assert!(
                properties["idempotency_key"]["type"] == "string",
                "{} must advertise idempotency_key",
                tool_name.as_str()
            );
        }
    }

    #[test]
    fn approval_tools_require_approval_ids_and_filter_state() {
        let definitions = tool_definitions();
        for tool_name in [ToolName::Approve, ToolName::Reject] {
            let definition = definitions
                .as_array()
                .unwrap()
                .iter()
                .find(|definition| definition["name"] == tool_name.as_str())
                .unwrap();
            assert_eq!(
                definition["inputSchema"]["required"],
                json!(["approval_id"])
            );
            assert!(!tool_name.requires_client());
            assert!(!tool_name.requires_model());
        }
        let list = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == ToolName::ListApprovals.as_str())
            .unwrap();
        assert!(list["inputSchema"]["properties"]["state"]["enum"].is_array());
        assert!(!ToolName::ListApprovals.requires_client());
        assert!(!ToolName::ListApprovals.requires_model());
    }

    #[test]
    fn approval_ids_are_optional_in_mutation_schemas() {
        let definitions = tool_definitions();

        for tool_name in [
            ToolName::Create,
            ToolName::Copy,
            ToolName::Update,
            ToolName::Delete,
        ] {
            let definition = definitions
                .as_array()
                .unwrap()
                .iter()
                .find(|definition| definition["name"] == tool_name.as_str())
                .unwrap();
            let required = definition["inputSchema"]["required"].as_array().unwrap();

            assert!(!required.iter().any(|field| field == "approval_id"));
        }
    }
}
