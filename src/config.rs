use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::net::SocketAddr;
use std::str::FromStr;
// use std::path::Path;
use anyhow::Result;
use uuid::Uuid;

use crate::lifecycle::approval::ApprovalPolicy;
use crate::policy::{
    Capability, CapabilityPermissions, PolicyDecision, PolicyEvaluation, evaluate_legacy_mode,
};
use crate::risk::RiskPolicy;
use crate::secret::{EnvironmentSecretProvider, SecretProvider, SecretReference, SecretString};
use crate::tools::catalog::ToolName;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RpcTransport {
    #[default]
    Auto,
    #[serde(rename = "jsonrpc", alias = "json_rpc")]
    JsonRpc,
    #[serde(rename = "json2", alias = "json_2")]
    Json2,
}

impl RpcTransport {
    #[allow(dead_code)] // Exposed by the admin UI once the transport control lands.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::JsonRpc => "jsonrpc",
            Self::Json2 => "json2",
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OdooInstance {
    pub id: String,
    pub name: String,
    pub url: String,
    pub db: String,
    pub username: String,
    #[serde(default)]
    pub password: SecretString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_env: Option<String>,
    pub active: bool,
    #[serde(default)]
    pub rpc_transport: RpcTransport,
    #[serde(default)]
    pub disabled_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub allowed_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<CapabilityPermissions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_limits: Option<QueryProtectionOverrides>,
    #[serde(default)]
    pub approval_policy: ApprovalPolicy,
    #[serde(default)]
    pub risk_policy: RiskPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct QueryProtectionOverrides {
    pub max_query_limit: Option<u64>,
    pub max_requested_fields: Option<usize>,
    pub max_read_ids: Option<usize>,
    pub max_domain_depth: Option<usize>,
    pub max_domain_terms: Option<usize>,
    pub max_response_records: Option<usize>,
    pub max_domain_in_values: Option<usize>,
}

impl OdooInstance {
    pub(crate) fn tenant_id(&self) -> &str {
        self.tenant_id.as_deref().unwrap_or("default")
    }

    pub(crate) fn effective_query_settings(&self, global: &GlobalSettings) -> GlobalSettings {
        let mut effective = global.clone();
        if let Some(overrides) = &self.query_limits {
            effective.max_query_limit = overrides
                .max_query_limit
                .unwrap_or(effective.max_query_limit);
            effective.max_requested_fields = overrides
                .max_requested_fields
                .unwrap_or(effective.max_requested_fields);
            effective.max_read_ids = overrides.max_read_ids.unwrap_or(effective.max_read_ids);
            effective.max_domain_depth = overrides
                .max_domain_depth
                .unwrap_or(effective.max_domain_depth);
            effective.max_domain_terms = overrides
                .max_domain_terms
                .unwrap_or(effective.max_domain_terms);
            effective.max_response_records = overrides
                .max_response_records
                .unwrap_or(effective.max_response_records);
            effective.max_domain_in_values = overrides
                .max_domain_in_values
                .unwrap_or(effective.max_domain_in_values);
        }
        effective
    }

    pub(crate) fn tool_disabled(&self, tool: ToolName) -> bool {
        self.disabled_tools.as_ref().is_some_and(|tools| {
            tools
                .iter()
                .any(|name| name.eq_ignore_ascii_case(tool.as_str()))
        })
    }

    pub fn get_mode<'a>(&'a self, global_default: &'a str) -> &'a str {
        match &self.mode {
            Some(m) if !m.trim().is_empty() && m != "inherit" => m.as_str(),
            _ => global_default,
        }
    }

    #[allow(dead_code)] // Retained as the legacy string-based compatibility API.
    pub fn is_tool_allowed(&self, tool_name: &str, global_default_mode: &str) -> bool {
        tool_name
            .parse::<ToolName>()
            .map(|tool| !self.policy_decision(tool, global_default_mode).is_denied())
            .unwrap_or(false)
    }

    pub(crate) fn policy_decision(
        &self,
        tool: ToolName,
        global_default_mode: &str,
    ) -> PolicyDecision {
        self.policy_decision_for_model(tool, "", global_default_mode)
    }

    pub(crate) fn policy_decision_for_model(
        &self,
        tool: ToolName,
        model: &str,
        global_default_mode: &str,
    ) -> PolicyDecision {
        self.policy_decision_for_request(tool, model, None, &[], global_default_mode)
    }

    pub(crate) fn policy_decision_for_request(
        &self,
        tool: ToolName,
        model: &str,
        method: Option<&str>,
        fields: &[String],
        global_default_mode: &str,
    ) -> PolicyDecision {
        self.policy_evaluation_for_request(tool, model, method, fields, global_default_mode)
            .decision
    }

    pub(crate) fn policy_evaluation_for_request(
        &self,
        tool: ToolName,
        model: &str,
        method: Option<&str>,
        fields: &[String],
        global_default_mode: &str,
    ) -> PolicyEvaluation {
        if let Some(permissions) = &self.permissions {
            return permissions
                .evaluate_request(tool.as_str(), model, method, tool.capability(), fields)
                .unwrap_or_else(|| {
                    PolicyEvaluation::new(
                        PolicyDecision::Deny,
                        "no matching rule; new policies default to deny",
                    )
                });
        }

        if let Some(ref allowed) = self.allowed_tools
            && !allowed.is_empty()
        {
            return PolicyEvaluation::new(
                PolicyDecision::from_allowed(allowed.iter().any(|name| name == tool.as_str())),
                "legacy allowed_tools compatibility rule",
            );
        }

        let mode = self.get_mode(global_default_mode);
        PolicyEvaluation::new(
            evaluate_legacy_mode(mode, tool.capability()),
            format!("legacy mode {mode:?} compatibility rule"),
        )
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GlobalSettings {
    #[serde(default = "default_global_mode")]
    pub default_mode: String,
    #[serde(default = "default_rpc_connection_timeout_secs")]
    pub rpc_connection_timeout_secs: u64,
    #[serde(default = "default_rpc_request_timeout_secs")]
    pub rpc_request_timeout_secs: u64,
    #[serde(default = "default_rpc_max_response_bytes")]
    pub rpc_max_response_bytes: usize,
    #[serde(default = "default_max_query_limit")]
    pub max_query_limit: u64,
    #[serde(default = "default_max_requested_fields")]
    pub max_requested_fields: usize,
    #[serde(default = "default_max_read_ids")]
    pub max_read_ids: usize,
    #[serde(default = "default_max_domain_depth")]
    pub max_domain_depth: usize,
    #[serde(default = "default_max_domain_terms")]
    pub max_domain_terms: usize,
    #[serde(default = "default_max_response_records")]
    pub max_response_records: usize,
    #[serde(default = "default_max_domain_in_values")]
    pub max_domain_in_values: usize,
    #[serde(default = "default_approval_ttl_secs")]
    pub approval_ttl_secs: u64,
    #[serde(default = "default_max_context_keys")]
    pub max_context_keys: usize,
    #[serde(default = "default_max_context_bytes")]
    pub max_context_bytes: usize,
    #[serde(default = "default_max_batch_size")]
    pub max_batch_size: usize,
    #[serde(default = "default_max_report_bytes")]
    pub max_report_bytes: usize,
    #[serde(default = "default_audit_retention_events")]
    pub audit_retention_events: usize,
    #[serde(default = "default_metadata_cache_ttl_secs")]
    pub metadata_cache_ttl_secs: u64,
    #[serde(default = "default_max_metadata_fields")]
    pub max_metadata_fields: usize,
    #[serde(default)]
    pub disabled_tools: Vec<String>,
    #[serde(default)]
    pub remote_mcp: RemoteMcpSettings,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct RemoteMcpSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_remote_mcp_bind")]
    pub bind_address: String,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub api_key_envs: Vec<String>,
    #[serde(default = "default_remote_rate_limit_per_minute")]
    pub rate_limit_per_minute: u32,
    #[serde(default = "default_remote_max_request_bytes")]
    pub max_request_bytes: usize,
    #[serde(default = "default_remote_max_sessions")]
    pub max_sessions: usize,
    #[serde(default = "default_remote_session_ttl_secs")]
    pub session_ttl_secs: u64,
    #[serde(default)]
    pub jwt_hs256_secret_env: Option<String>,
    #[serde(default)]
    pub oauth: Option<OAuthSettings>,
    #[serde(default)]
    pub rbac: Option<RbacSettings>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct OAuthSettings {
    pub issuer: String,
    pub audience: String,
    pub jwks_url: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct RbacSettings {
    #[serde(default)]
    pub default_role: Option<String>,
    #[serde(default)]
    pub roles: BTreeMap<String, RbacRole>,
    #[serde(default)]
    pub principals: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub api_key_subjects: BTreeMap<String, String>,
    #[serde(default)]
    pub principal_tenants: BTreeMap<String, String>,
    #[serde(default)]
    pub principal_instances: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct RbacRole {
    #[serde(default)]
    pub allow: Vec<Capability>,
    #[serde(default)]
    pub deny: Vec<Capability>,
}

impl RbacSettings {
    fn validate(&self, api_key_envs: &[String]) -> Result<(), String> {
        for name in self.roles.keys() {
            if name.trim().is_empty() {
                return Err("remote_mcp.rbac role names must not be empty".to_string());
            }
        }
        if let Some(default_role) = &self.default_role
            && !self.roles.contains_key(default_role)
        {
            return Err(format!(
                "remote_mcp.rbac default_role {default_role:?} is not defined"
            ));
        }
        for (subject, roles) in &self.principals {
            if subject.trim().is_empty() {
                return Err("remote_mcp.rbac principal subjects must not be empty".to_string());
            }
            if roles.is_empty() {
                return Err(format!(
                    "remote_mcp.rbac principal {subject:?} must have at least one role"
                ));
            }
            for role in roles {
                if !self.roles.contains_key(role) {
                    return Err(format!(
                        "remote_mcp.rbac principal {subject:?} references unknown role {role:?}"
                    ));
                }
            }
        }
        for (env, subject) in &self.api_key_subjects {
            if !api_key_envs.iter().any(|name| name == env) {
                return Err(format!(
                    "remote_mcp.rbac.api_key_subjects references unknown API-key environment {env:?}"
                ));
            }
            if subject.trim().is_empty() {
                return Err(format!(
                    "remote_mcp.rbac.api_key_subjects subject for {env:?} must not be empty"
                ));
            }
        }
        Ok(())
    }

    fn validate_scopes(
        &self,
        tenant_ids: &[&str],
        instance_ids: &[&str],
        instance_names: &[&str],
    ) -> Result<(), String> {
        for (subject, tenant) in &self.principal_tenants {
            if subject.trim().is_empty() || !tenant_ids.contains(&tenant.as_str()) {
                return Err(format!(
                    "remote_mcp.rbac principal_tenants entry {subject:?} references unknown tenant {tenant:?}"
                ));
            }
        }
        for (subject, instances) in &self.principal_instances {
            if subject.trim().is_empty() || instances.is_empty() {
                return Err(
                    "remote_mcp.rbac principal_instances entries must name a subject and instances"
                        .to_string(),
                );
            }
            for instance in instances {
                if !instance_ids.contains(&instance.as_str())
                    && !instance_names
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(instance))
                {
                    return Err(format!(
                        "remote_mcp.rbac principal_instances entry {subject:?} references unknown instance {instance:?}"
                    ));
                }
            }
        }
        Ok(())
    }
}

impl OAuthSettings {
    fn validate(&self) -> Result<(), String> {
        if self.issuer.trim().is_empty()
            || self.audience.trim().is_empty()
            || self.jwks_url.trim().is_empty()
        {
            return Err("remote_mcp.oauth issuer, audience, and jwks_url are required".to_string());
        }
        if !self.issuer.starts_with("https://") {
            return Err("remote_mcp.oauth.issuer must use https".to_string());
        }
        if !self.jwks_url.starts_with("https://") {
            return Err("remote_mcp.oauth.jwks_url must use https".to_string());
        }
        Ok(())
    }
}

fn default_remote_mcp_bind() -> String {
    "127.0.0.1:3334".to_string()
}

fn default_remote_rate_limit_per_minute() -> u32 {
    120
}

fn default_remote_max_request_bytes() -> usize {
    1_048_576
}

fn default_remote_max_sessions() -> usize {
    256
}

fn default_remote_session_ttl_secs() -> u64 {
    3_600
}

impl Default for RemoteMcpSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            bind_address: default_remote_mcp_bind(),
            api_key_env: None,
            api_key_envs: Vec::new(),
            rate_limit_per_minute: default_remote_rate_limit_per_minute(),
            max_request_bytes: default_remote_max_request_bytes(),
            max_sessions: default_remote_max_sessions(),
            session_ttl_secs: default_remote_session_ttl_secs(),
            jwt_hs256_secret_env: None,
            oauth: None,
            rbac: None,
        }
    }
}

impl RemoteMcpSettings {
    pub(crate) fn validate(&self) -> Result<(), String> {
        SocketAddr::from_str(&self.bind_address)
            .map(|_| ())
            .map_err(|_| format!("invalid remote_mcp.bind_address {:?}", self.bind_address))?;
        if self.enabled {
            let mut names = self.api_key_envs.clone();
            if let Some(api_key_env) = &self.api_key_env {
                names.push(api_key_env.clone());
            }
            let jwt_secret_env = self.jwt_hs256_secret_env.as_deref().unwrap_or_default();
            if let Some(oauth) = &self.oauth {
                oauth.validate()?;
            }
            if let Some(rbac) = &self.rbac {
                rbac.validate(&names)?;
            }
            if names.is_empty() && jwt_secret_env.trim().is_empty() && self.oauth.is_none() {
                return Err(
                    "remote_mcp requires at least one API-key or JWT secret environment variable"
                        .to_string(),
                );
            }
            for name in &names {
                if name.trim().is_empty() {
                    return Err(
                        "remote_mcp API-key environment names must not be empty".to_string()
                    );
                }
            }
            for (index, name) in names.iter().enumerate() {
                if names[..index].iter().any(|other| other == name) {
                    return Err(format!("duplicate remote_mcp API-key environment {name:?}"));
                }
            }
            if self.rate_limit_per_minute == 0 {
                return Err(
                    "remote_mcp.rate_limit_per_minute must be greater than zero".to_string()
                );
            }
            if self.max_request_bytes == 0 {
                return Err("remote_mcp.max_request_bytes must be greater than zero".to_string());
            }
            if self.max_sessions == 0 {
                return Err("remote_mcp.max_sessions must be greater than zero".to_string());
            }
            if self.session_ttl_secs == 0 {
                return Err("remote_mcp.session_ttl_secs must be greater than zero".to_string());
            }
        }
        Ok(())
    }
}

fn default_global_mode() -> String {
    "crud".to_string()
}

fn default_rpc_connection_timeout_secs() -> u64 {
    10
}

fn default_rpc_request_timeout_secs() -> u64 {
    30
}

fn default_rpc_max_response_bytes() -> usize {
    10 * 1024 * 1024
}

fn default_max_query_limit() -> u64 {
    1_000
}

fn default_max_requested_fields() -> usize {
    100
}

fn default_max_read_ids() -> usize {
    100
}

fn default_max_domain_depth() -> usize {
    8
}

fn default_max_domain_terms() -> usize {
    100
}

fn default_max_response_records() -> usize {
    1_000
}

fn default_max_domain_in_values() -> usize {
    1_000
}

fn default_approval_ttl_secs() -> u64 {
    900
}

fn default_max_context_keys() -> usize {
    32
}

fn default_max_context_bytes() -> usize {
    8_192
}

fn default_max_batch_size() -> usize {
    100
}

fn default_max_report_bytes() -> usize {
    10 * 1024 * 1024
}

fn default_audit_retention_events() -> usize {
    10_000
}

fn default_metadata_cache_ttl_secs() -> u64 {
    300
}

fn default_max_metadata_fields() -> usize {
    500
}

impl Default for GlobalSettings {
    fn default() -> Self {
        Self {
            default_mode: default_global_mode(),
            rpc_connection_timeout_secs: default_rpc_connection_timeout_secs(),
            rpc_request_timeout_secs: default_rpc_request_timeout_secs(),
            rpc_max_response_bytes: default_rpc_max_response_bytes(),
            max_query_limit: default_max_query_limit(),
            max_requested_fields: default_max_requested_fields(),
            max_read_ids: default_max_read_ids(),
            max_domain_depth: default_max_domain_depth(),
            max_domain_terms: default_max_domain_terms(),
            max_response_records: default_max_response_records(),
            max_domain_in_values: default_max_domain_in_values(),
            approval_ttl_secs: default_approval_ttl_secs(),
            max_context_keys: default_max_context_keys(),
            max_context_bytes: default_max_context_bytes(),
            max_batch_size: default_max_batch_size(),
            max_report_bytes: default_max_report_bytes(),
            audit_retention_events: default_audit_retention_events(),
            metadata_cache_ttl_secs: default_metadata_cache_ttl_secs(),
            max_metadata_fields: default_max_metadata_fields(),
            disabled_tools: Vec::new(),
            remote_mcp: RemoteMcpSettings::default(),
        }
    }
}

impl GlobalSettings {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let positive_values = [
            (
                "rpc_connection_timeout_secs",
                self.rpc_connection_timeout_secs,
            ),
            ("rpc_request_timeout_secs", self.rpc_request_timeout_secs),
            ("max_query_limit", self.max_query_limit),
            ("approval_ttl_secs", self.approval_ttl_secs),
            ("metadata_cache_ttl_secs", self.metadata_cache_ttl_secs),
        ];
        for (name, value) in positive_values {
            if value == 0 {
                return Err(format!("{name} must be greater than zero"));
            }
        }

        let positive_sizes = [
            ("rpc_max_response_bytes", self.rpc_max_response_bytes),
            ("max_requested_fields", self.max_requested_fields),
            ("max_read_ids", self.max_read_ids),
            ("max_domain_depth", self.max_domain_depth),
            ("max_domain_terms", self.max_domain_terms),
            ("max_response_records", self.max_response_records),
            ("max_domain_in_values", self.max_domain_in_values),
            ("max_context_keys", self.max_context_keys),
            ("max_context_bytes", self.max_context_bytes),
            ("max_batch_size", self.max_batch_size),
            ("max_report_bytes", self.max_report_bytes),
            ("audit_retention_events", self.audit_retention_events),
            ("max_metadata_fields", self.max_metadata_fields),
        ];
        for (name, value) in positive_sizes {
            if value == 0 {
                return Err(format!("{name} must be greater than zero"));
            }
        }

        if self.max_query_limit > u64::try_from(self.max_response_records).unwrap_or(u64::MAX) {
            return Err("max_query_limit cannot exceed max_response_records".to_string());
        }
        self.remote_mcp.validate()?;
        validate_tool_names(&self.disabled_tools)?;
        Ok(())
    }
}

fn validate_tool_names(tools: &[String]) -> Result<(), String> {
    for (index, name) in tools.iter().enumerate() {
        if name.parse::<ToolName>().is_err() {
            return Err(format!("unknown tool name '{name}'"));
        }
        if tools[..index]
            .iter()
            .any(|other| other.eq_ignore_ascii_case(name))
        {
            return Err(format!("duplicate tool name '{name}'"));
        }
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Folder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OdooPrompt {
    pub id: String,
    pub name: String,
    pub content: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct Tenant {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub secret_envs: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct Config {
    #[serde(default)]
    pub global_settings: GlobalSettings,
    #[serde(default)]
    pub tenants: Vec<Tenant>,
    pub instances: Vec<OdooInstance>,
    #[serde(default)]
    pub folders: Vec<Folder>,
    pub prompts: Vec<OdooPrompt>,
}

impl Config {
    pub(crate) fn validate(&self) -> Result<(), String> {
        self.global_settings.validate()?;
        for (index, tenant) in self.tenants.iter().enumerate() {
            if tenant.id.trim().is_empty() || tenant.name.trim().is_empty() {
                return Err("tenant id and name must not be empty".to_string());
            }
            if self.tenants[..index]
                .iter()
                .any(|other| other.id.eq_ignore_ascii_case(&tenant.id))
            {
                return Err(format!("duplicate tenant id {:?}", tenant.id));
            }
            if tenant.secret_envs.iter().any(|name| name.trim().is_empty()) {
                return Err(format!(
                    "tenant {:?} secret environment names must not be empty",
                    tenant.id
                ));
            }
        }
        for (index, folder) in self.folders.iter().enumerate() {
            if folder.id.trim().is_empty() || folder.name.trim().is_empty() {
                return Err("folder id and name must not be empty".to_string());
            }
            if self.folders[..index]
                .iter()
                .any(|other| other.id.eq_ignore_ascii_case(&folder.id))
            {
                return Err(format!("duplicate folder id '{}'", folder.id));
            }
            if self.folders[..index]
                .iter()
                .any(|other| other.name.eq_ignore_ascii_case(&folder.name))
            {
                return Err(format!("duplicate folder name '{}'", folder.name));
            }
        }
        for instance in &self.instances {
            instance
                .effective_query_settings(&self.global_settings)
                .validate()
                .map_err(|error| format!("instance {:?}: {error}", instance.name))?;
            if let Some(tools) = &instance.disabled_tools {
                validate_tool_names(tools)
                    .map_err(|error| format!("instance {:?}: {error}", instance.name))?;
            }
            if let Some(folder_id) = &instance.folder_id
                && !self.folders.iter().any(|folder| folder.id == *folder_id)
            {
                return Err(format!(
                    "instance {:?} references unknown folder '{folder_id}'",
                    instance.name
                ));
            }
            if self.tenants.is_empty() {
                if instance.tenant_id.is_some() {
                    return Err(format!(
                        "instance {:?} references a tenant but no tenants are defined",
                        instance.name
                    ));
                }
            } else {
                let tenant_id = instance.tenant_id.as_deref().ok_or_else(|| {
                    format!("instance {:?} must declare tenant_id", instance.name)
                })?;
                let tenant = self
                    .tenants
                    .iter()
                    .find(|tenant| tenant.id == tenant_id)
                    .ok_or_else(|| {
                        format!(
                            "instance {:?} references unknown tenant {tenant_id:?}",
                            instance.name
                        )
                    })?;
                if !tenant.secret_envs.is_empty() {
                    let password_env = instance.password_env.as_deref().ok_or_else(|| {
                        format!(
                            "instance {:?} must use password_env scoped by tenant {tenant_id:?}",
                            instance.name
                        )
                    })?;
                    if !tenant.secret_envs.iter().any(|name| name == password_env) {
                        return Err(format!(
                            "instance {:?} password_env is not allowed for tenant {tenant_id:?}",
                            instance.name
                        ));
                    }
                }
            }
        }
        if let Some(rbac) = &self.global_settings.remote_mcp.rbac {
            let tenant_ids = self
                .tenants
                .iter()
                .map(|tenant| tenant.id.as_str())
                .collect::<Vec<_>>();
            let instance_ids = self
                .instances
                .iter()
                .map(|instance| instance.id.as_str())
                .collect::<Vec<_>>();
            let instance_names = self
                .instances
                .iter()
                .map(|instance| instance.name.as_str())
                .collect::<Vec<_>>();
            rbac.validate_scopes(&tenant_ids, &instance_ids, &instance_names)?;
        }
        Ok(())
    }

    pub fn get_path() -> std::path::PathBuf {
        if let Some(path) = std::env::var_os("ODOO_MCP_CONFIG_PATH") {
            return std::path::PathBuf::from(path);
        }
        if cfg!(debug_assertions) {
            // In debug mode, use the project root
            let manifest_dir = env!("CARGO_MANIFEST_DIR");
            std::path::Path::new(manifest_dir).join("config.json")
        } else {
            // In release mode, look in the same folder as the executable
            let exe_path =
                std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let dir = exe_path.parent().unwrap_or(std::path::Path::new("."));
            dir.join("config.json")
        }
    }

    pub fn load() -> Result<Self> {
        let config_path = Self::get_path();
        if !config_path.exists() {
            let default_config = Config::default();
            default_config.save()?;
            return Ok(default_config);
        }

        if let Some(warning) = config_file_permission_warning(&config_path) {
            eprintln!("Warning: {warning}");
        }

        let content = fs::read_to_string(&config_path)?;
        let mut config: Config = serde_json::from_str(&content)?;
        for warning in config.resolve_secrets(&EnvironmentSecretProvider::new())? {
            eprintln!("Warning: {warning}");
        }
        config.validate().map_err(anyhow::Error::msg)?;
        Ok(config)
    }

    pub fn save(&self) -> Result<()> {
        self.validate().map_err(anyhow::Error::msg)?;
        let config_path = Self::get_path();
        let content = serde_json::to_string_pretty(&self.storage_value()?)?;
        fs::write(config_path, content)?;
        Ok(())
    }

    fn storage_value(&self) -> Result<serde_json::Value> {
        let mut value = serde_json::to_value(self)?;
        let serialized_instances = value
            .get_mut("instances")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| anyhow::anyhow!("serialized configuration is missing instances"))?;

        for (serialized, instance) in serialized_instances.iter_mut().zip(&self.instances) {
            serialized["password"] =
                serde_json::Value::String(instance.password_env.as_ref().map_or_else(
                    || instance.password.expose_secret().to_string(),
                    |_| String::new(),
                ));
        }

        Ok(value)
    }

    fn resolve_secrets(&mut self, provider: &dyn SecretProvider) -> Result<Vec<String>> {
        let mut warnings = Vec::new();
        for instance in &mut self.instances {
            if let Some(variable) = instance.password_env.as_deref() {
                instance.password = provider
                    .resolve(&SecretReference::new(variable))?
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "environment variable {variable:?} for Odoo instance {:?} is not set",
                            instance.name
                        )
                    })?;
            } else if !instance.password.is_empty() {
                warnings.push(format!(
                    "Odoo instance {:?} uses legacy inline credentials; migrate to password_env",
                    instance.name
                ));
            }
        }
        Ok(warnings)
    }

    // pub fn get_active_instances(&self) -> Vec<&OdooInstance> {
    //     self.instances.iter().filter(|i| i.active).collect()
    // }

    pub fn get_active_instance(&self) -> Option<&OdooInstance> {
        self.instances.iter().find(|i| i.active)
    }

    pub fn find_instance(&self, identifier: &str) -> Option<&OdooInstance> {
        if identifier.trim().is_empty() {
            return self.get_active_instance();
        }
        self.instances
            .iter()
            .find(|i| i.id == identifier || i.name.eq_ignore_ascii_case(identifier))
    }

    pub fn toggle_active_instance(&mut self, id: &str) {
        if let Some(instance) = self.instances.iter_mut().find(|i| i.id == id) {
            instance.active = !instance.active;
        }
    }

    #[allow(dead_code)]
    pub fn set_instance_active(&mut self, id: &str, active: bool) {
        if let Some(instance) = self.instances.iter_mut().find(|i| i.id == id) {
            instance.active = active;
        }
    }
}

#[cfg(unix)]
fn config_file_permission_warning(path: &std::path::Path) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;

    let mode = fs::metadata(path).ok()?.permissions().mode();
    (mode & 0o077 != 0).then(|| {
        format!(
            "configuration file {:?} is accessible by group or other users; use permissions 0600",
            path
        )
    })
}

#[cfg(windows)]
fn config_file_permission_warning(path: &std::path::Path) -> Option<String> {
    Some(format!(
        "verify that the Windows ACL for configuration file {:?} grants access only to the service account and administrators",
        path
    ))
}

#[cfg(not(any(unix, windows)))]
fn config_file_permission_warning(path: &std::path::Path) -> Option<String> {
    Some(format!(
        "verify that configuration file {:?} is accessible only to the service account",
        path
    ))
}

pub fn generate_id() -> String {
    Uuid::new_v4().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestSecretProvider;

    impl SecretProvider for TestSecretProvider {
        fn resolve(
            &self,
            reference: &SecretReference,
        ) -> Result<Option<SecretString>, crate::secret::SecretProviderError> {
            Ok((reference.as_str() == "ODOO_TEST_PASSWORD")
                .then(|| SecretString::from("resolved-password")))
        }
    }

    #[test]
    fn rpc_transport_accepts_admin_ui_and_legacy_wire_values() {
        for (transport, wire) in [
            (RpcTransport::Auto, "auto"),
            (RpcTransport::JsonRpc, "jsonrpc"),
            (RpcTransport::Json2, "json2"),
        ] {
            assert_eq!(
                serde_json::to_value(transport).unwrap(),
                serde_json::json!(wire)
            );
            assert_eq!(
                serde_json::from_value::<RpcTransport>(serde_json::json!(wire)).unwrap(),
                transport
            );
        }
        assert_eq!(
            serde_json::from_value::<RpcTransport>(serde_json::json!("json_rpc")).unwrap(),
            RpcTransport::JsonRpc
        );
        assert_eq!(
            serde_json::from_value::<RpcTransport>(serde_json::json!("json_2")).unwrap(),
            RpcTransport::Json2
        );
    }

    #[test]
    fn resolves_environment_credentials_and_warns_about_inline_credentials() {
        let mut config: Config = serde_json::from_value(serde_json::json!({
            "instances": [
                {
                    "id": "environment",
                    "name": "Environment",
                    "url": "https://odoo.test",
                    "db": "db",
                    "username": "admin",
                    "password_env": "ODOO_TEST_PASSWORD",
                    "active": true
                },
                {
                    "id": "legacy",
                    "name": "Legacy",
                    "url": "https://odoo.test",
                    "db": "db",
                    "username": "admin",
                    "password": "inline-password",
                    "active": false
                }
            ],
            "prompts": []
        }))
        .unwrap();

        let warnings = config.resolve_secrets(&TestSecretProvider).unwrap();

        assert_eq!(
            config.instances[0].password.expose_secret(),
            "resolved-password"
        );
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Legacy"));
        assert!(!warnings[0].contains("inline-password"));
    }

    #[test]
    fn environment_credentials_are_not_persisted_or_generically_serialized() {
        let mut config: Config = serde_json::from_value(serde_json::json!({
            "instances": [{
                "id": "environment",
                "name": "Environment",
                "url": "https://odoo.test",
                "db": "db",
                "username": "admin",
                "password_env": "ODOO_TEST_PASSWORD",
                "active": true
            }],
            "prompts": []
        }))
        .unwrap();
        config.resolve_secrets(&TestSecretProvider).unwrap();

        let generic = serde_json::to_string(&config).unwrap();
        let persisted = serde_json::to_string(&config.storage_value().unwrap()).unwrap();

        assert!(!generic.contains("resolved-password"));
        assert!(!persisted.contains("resolved-password"));
        assert!(persisted.contains("ODOO_TEST_PASSWORD"));
    }

    #[cfg(windows)]
    #[test]
    fn reminds_windows_operators_to_restrict_config_acl() {
        let warning = config_file_permission_warning(std::path::Path::new("config.json")).unwrap();

        assert!(warning.contains("Windows ACL"));
        assert!(warning.contains("config.json"));
    }

    #[test]
    fn query_protection_settings_must_be_positive_and_consistent() {
        let mut settings = GlobalSettings::default();
        assert!(settings.validate().is_ok());

        settings.max_domain_terms = 0;
        assert_eq!(
            settings.validate(),
            Err("max_domain_terms must be greater than zero".to_string())
        );

        settings.max_domain_terms = 100;
        settings.max_report_bytes = 0;
        assert_eq!(
            settings.validate(),
            Err("max_report_bytes must be greater than zero".to_string())
        );

        settings.max_report_bytes = 10_485_760;
        settings.max_query_limit = 1_001;
        settings.max_response_records = 1_000;
        assert_eq!(
            settings.validate(),
            Err("max_query_limit cannot exceed max_response_records".to_string())
        );
    }

    #[test]
    fn folders_are_unique_and_instances_must_reference_existing_folders() {
        let config: Config = serde_json::from_value(serde_json::json!({
            "folders": [{"id": "f1", "name": "Production"}],
            "instances": [{
                "id": "1", "name": "Prod", "url": "https://odoo.test", "db": "db",
                "username": "admin", "password": "secret", "active": true,
                "folder_id": "f1"
            }],
            "prompts": []
        }))
        .unwrap();
        assert!(config.validate().is_ok());

        let mut missing = config.clone();
        missing.instances[0].folder_id = Some("missing".to_string());
        assert!(missing.validate().is_err());

        let mut duplicate = config.clone();
        duplicate.folders.push(Folder {
            id: "f1".to_string(),
            name: "Other".to_string(),
            description: String::new(),
        });
        assert!(duplicate.validate().is_err());
    }

    #[test]
    fn disabled_tool_names_are_validated_and_unique() {
        let valid = GlobalSettings {
            disabled_tools: vec!["odoo-delete".to_string()],
            ..GlobalSettings::default()
        };
        assert!(valid.validate().is_ok());

        let unknown = GlobalSettings {
            disabled_tools: vec!["odoo-unknown".to_string()],
            ..GlobalSettings::default()
        };
        assert_eq!(
            unknown.validate(),
            Err("unknown tool name 'odoo-unknown'".to_string())
        );

        let duplicate = GlobalSettings {
            disabled_tools: vec!["odoo-delete".to_string(), "odoo-delete".to_string()],
            ..GlobalSettings::default()
        };
        assert_eq!(
            duplicate.validate(),
            Err("duplicate tool name 'odoo-delete'".to_string())
        );
    }

    #[test]
    fn approval_ttl_has_a_safe_default_and_must_be_positive() {
        let mut settings = GlobalSettings::default();
        assert_eq!(settings.approval_ttl_secs, 900);
        settings.approval_ttl_secs = 0;
        assert_eq!(
            settings.validate(),
            Err("approval_ttl_secs must be greater than zero".to_string())
        );
    }

    #[test]
    fn instance_approval_and_risk_policies_are_configurable() {
        let defaults: OdooInstance = serde_json::from_value(serde_json::json!({
            "id": "1",
            "name": "Odoo",
            "url": "https://odoo.test",
            "db": "db",
            "username": "admin",
            "active": true
        }))
        .unwrap();
        assert_eq!(defaults.approval_policy, ApprovalPolicy::default());
        assert_eq!(defaults.risk_policy, RiskPolicy::default());

        let configured: OdooInstance = serde_json::from_value(serde_json::json!({
            "id": "2",
            "name": "Odoo",
            "url": "https://odoo.test",
            "db": "db",
            "username": "admin",
            "active": true,
            "approval_policy": {"mode": "disabled", "min_risk": "critical"},
            "risk_policy": {"models": {"account.move": "critical"}}
        }))
        .unwrap();
        assert_eq!(
            configured.approval_policy.mode,
            crate::lifecycle::approval::ApprovalMode::Disabled
        );
        assert_eq!(
            configured.approval_policy.min_risk,
            crate::risk::RiskLevel::Critical
        );
        assert_eq!(
            configured.risk_policy.models.get("account.move"),
            Some(&crate::risk::RiskLevel::Critical)
        );
    }

    #[test]
    fn approval_modes_reject_unknown_values() {
        let result = serde_json::from_value::<OdooInstance>(serde_json::json!({
            "id": "1",
            "name": "Odoo",
            "url": "https://odoo.test",
            "db": "db",
            "username": "admin",
            "active": true,
            "approval_policy": {"mode": "sometimes"}
        }));

        assert!(result.is_err());
    }

    #[test]
    fn remote_mcp_defaults_to_disabled_and_validates_bind_address() {
        let settings = GlobalSettings::default();
        assert!(!settings.remote_mcp.enabled);
        assert_eq!(settings.remote_mcp.bind_address, "127.0.0.1:3334");
        assert!(settings.validate().is_ok());

        let mut settings = GlobalSettings::default();
        settings.remote_mcp.bind_address = "not-an-address".to_string();
        assert!(settings.validate().is_err());
    }

    #[test]
    fn enabled_remote_mcp_requires_an_api_key_environment_variable() {
        let mut settings = GlobalSettings::default();
        settings.remote_mcp.enabled = true;
        assert_eq!(
            settings.validate(),
            Err(
                "remote_mcp requires at least one API-key or JWT secret environment variable"
                    .to_string()
            )
        );

        settings.remote_mcp.api_key_env = Some("ODOO_MCP_REMOTE_API_KEY".to_string());
        assert!(settings.validate().is_ok());

        settings.remote_mcp.api_key_env = Some("   ".to_string());
        assert!(settings.validate().is_err());
    }

    #[test]
    fn enabled_remote_mcp_can_use_jwt_only() {
        let mut settings = GlobalSettings::default();
        settings.remote_mcp.enabled = true;
        settings.remote_mcp.jwt_hs256_secret_env = Some("ODOO_MCP_REMOTE_JWT_SECRET".to_string());
        assert!(settings.validate().is_ok());
    }

    #[test]
    fn enabled_remote_mcp_can_use_oauth_only() {
        let mut settings = GlobalSettings::default();
        settings.remote_mcp.enabled = true;
        settings.remote_mcp.oauth = Some(OAuthSettings {
            issuer: "https://issuer.example.com".to_string(),
            audience: "odoo-mcp".to_string(),
            jwks_url: "https://issuer.example.com/.well-known/jwks.json".to_string(),
        });
        assert!(settings.validate().is_ok());

        settings.remote_mcp.oauth.as_mut().unwrap().jwks_url = "http://insecure".to_string();
        assert!(settings.validate().is_err());
    }

    #[test]
    fn remote_mcp_rbac_validates_roles_and_principals() {
        let mut settings = GlobalSettings::default();
        settings.remote_mcp.enabled = true;
        settings.remote_mcp.api_key_envs = vec!["ODOO_MCP_REMOTE_API_KEY".to_string()];
        let mut roles = BTreeMap::new();
        roles.insert(
            "viewer".to_string(),
            RbacRole {
                allow: vec![Capability::Read],
                deny: Vec::new(),
            },
        );
        settings.remote_mcp.rbac = Some(RbacSettings {
            default_role: Some("viewer".to_string()),
            roles,
            principals: BTreeMap::from([(
                "issuer:user-42".to_string(),
                vec!["viewer".to_string()],
            )]),
            api_key_subjects: BTreeMap::from([(
                "ODOO_MCP_REMOTE_API_KEY".to_string(),
                "service:automation".to_string(),
            )]),
            principal_tenants: BTreeMap::new(),
            principal_instances: BTreeMap::new(),
        });
        assert!(settings.validate().is_ok());

        settings
            .remote_mcp
            .rbac
            .as_mut()
            .unwrap()
            .principals
            .insert("issuer:user-99".to_string(), vec!["admin".to_string()]);
        assert!(settings.validate().is_err());
    }

    #[test]
    fn remote_mcp_supports_rotated_api_keys_without_duplicates() {
        let mut settings = GlobalSettings::default();
        settings.remote_mcp.enabled = true;
        settings.remote_mcp.api_key_envs = vec![
            "ODOO_MCP_REMOTE_API_KEY_OLD".to_string(),
            "ODOO_MCP_REMOTE_API_KEY_NEW".to_string(),
        ];
        assert!(settings.validate().is_ok());

        settings.remote_mcp.api_key_envs = vec![
            "ODOO_MCP_REMOTE_API_KEY".to_string(),
            "ODOO_MCP_REMOTE_API_KEY".to_string(),
        ];
        assert_eq!(
            settings.validate(),
            Err("duplicate remote_mcp API-key environment \"ODOO_MCP_REMOTE_API_KEY\"".to_string())
        );
    }

    #[test]
    fn tenant_secret_scope_is_enforced() {
        let mut config = Config {
            tenants: vec![Tenant {
                id: "tenant-a".to_string(),
                name: "Tenant A".to_string(),
                secret_envs: vec!["TENANT_A_PASSWORD".to_string()],
            }],
            ..Config::default()
        };
        config.instances.push(OdooInstance {
            id: "1".to_string(),
            name: "Tenant A Odoo".to_string(),
            url: "https://odoo.test".to_string(),
            db: "db".to_string(),
            username: "admin".to_string(),
            password: String::new().into(),
            password_env: Some("OTHER_TENANT_PASSWORD".to_string()),
            active: true,
            rpc_transport: RpcTransport::Auto,
            disabled_tools: None,
            folder_id: None,
            mode: None,
            allowed_tools: None,
            permissions: None,
            query_limits: None,
            approval_policy: ApprovalPolicy::default(),
            risk_policy: RiskPolicy::default(),
            tenant_id: Some("tenant-a".to_string()),
        });

        assert!(config.validate().is_err());
        config.instances[0].password_env = Some("TENANT_A_PASSWORD".to_string());
        assert!(config.validate().is_ok());
    }

    #[test]
    fn remote_mcp_rate_limit_must_be_positive_when_enabled() {
        let mut settings = GlobalSettings::default();
        assert_eq!(settings.remote_mcp.rate_limit_per_minute, 120);
        settings.remote_mcp.enabled = true;
        settings.remote_mcp.api_key_envs = vec!["ODOO_MCP_REMOTE_API_KEY".to_string()];
        settings.remote_mcp.rate_limit_per_minute = 0;
        assert_eq!(
            settings.validate(),
            Err("remote_mcp.rate_limit_per_minute must be greater than zero".to_string())
        );

        settings.remote_mcp.rate_limit_per_minute = 120;
        settings.remote_mcp.max_request_bytes = 0;
        assert_eq!(
            settings.validate(),
            Err("remote_mcp.max_request_bytes must be greater than zero".to_string())
        );

        settings.remote_mcp.max_request_bytes = 1_048_576;
        settings.remote_mcp.max_sessions = 0;
        assert_eq!(
            settings.validate(),
            Err("remote_mcp.max_sessions must be greater than zero".to_string())
        );

        settings.remote_mcp.max_sessions = 256;
        settings.remote_mcp.session_ttl_secs = 0;
        assert_eq!(
            settings.validate(),
            Err("remote_mcp.session_ttl_secs must be greater than zero".to_string())
        );
    }

    #[test]
    fn instance_query_limits_override_only_explicit_values() {
        let global = GlobalSettings::default();
        let instance = OdooInstance {
            id: "limited".into(),
            name: "Limited".into(),
            url: "https://odoo.test".into(),
            db: "db".into(),
            username: "admin".into(),
            password: "secret".into(),
            password_env: None,
            active: true,
            rpc_transport: RpcTransport::Auto,
            disabled_tools: None,
            folder_id: None,
            mode: None,
            allowed_tools: None,
            permissions: None,
            query_limits: Some(QueryProtectionOverrides {
                max_query_limit: Some(25),
                max_response_records: Some(25),
                ..QueryProtectionOverrides::default()
            }),
            approval_policy: ApprovalPolicy::default(),
            risk_policy: RiskPolicy::default(),
            tenant_id: None,
        };

        let effective = instance.effective_query_settings(&global);
        assert_eq!(effective.max_query_limit, 25);
        assert_eq!(effective.max_response_records, 25);
        assert_eq!(effective.max_requested_fields, global.max_requested_fields);
    }

    #[test]
    fn test_crud_instance_permissions() {
        let instance = OdooInstance {
            id: "1".into(),
            name: "Prod".into(),
            url: "https://odoo.com".into(),
            db: "db".into(),
            username: "admin".into(),
            password: "pass".into(),
            password_env: None,
            active: true,
            rpc_transport: RpcTransport::Auto,
            disabled_tools: None,
            folder_id: None,
            mode: Some("crud".into()),
            allowed_tools: None,
            permissions: None,
            query_limits: None,
            approval_policy: ApprovalPolicy::default(),
            risk_policy: RiskPolicy::default(),
            tenant_id: None,
        };

        assert!(instance.is_tool_allowed("odoo-search-read", "crud"));
        assert!(instance.is_tool_allowed("odoo-create", "crud"));
        assert!(instance.is_tool_allowed("odoo-update", "crud"));
        assert!(instance.is_tool_allowed("odoo-delete", "crud"));
    }

    #[test]
    fn test_read_only_instance_permissions() {
        let instance = OdooInstance {
            id: "2".into(),
            name: "ReadOnly".into(),
            url: "https://odoo.com".into(),
            db: "db".into(),
            username: "admin".into(),
            password: "pass".into(),
            password_env: None,
            active: false,
            rpc_transport: RpcTransport::Auto,
            disabled_tools: None,
            folder_id: None,
            mode: Some("read_only".into()),
            allowed_tools: None,
            permissions: None,
            query_limits: None,
            approval_policy: ApprovalPolicy::default(),
            risk_policy: RiskPolicy::default(),
            tenant_id: None,
        };

        assert!(instance.is_tool_allowed("odoo-search-read", "crud"));
        assert!(instance.is_tool_allowed("odoo-search-count", "crud"));
        assert!(!instance.is_tool_allowed("odoo-create", "crud"));
        assert!(!instance.is_tool_allowed("odoo-update", "crud"));
        assert!(!instance.is_tool_allowed("odoo-delete", "crud"));
        assert!(!instance.is_tool_allowed("odoo-copy", "crud"));
    }

    #[test]
    fn test_inherit_global_mode() {
        let instance = OdooInstance {
            id: "3".into(),
            name: "Inherit".into(),
            url: "https://odoo.com".into(),
            db: "db".into(),
            username: "admin".into(),
            password: "pass".into(),
            password_env: None,
            active: false,
            rpc_transport: RpcTransport::Auto,
            disabled_tools: None,
            folder_id: None,
            mode: Some("inherit".into()),
            allowed_tools: None,
            permissions: None,
            query_limits: None,
            approval_policy: ApprovalPolicy::default(),
            risk_policy: RiskPolicy::default(),
            tenant_id: None,
        };

        assert!(!instance.is_tool_allowed("odoo-create", "read_only"));
        assert!(instance.is_tool_allowed("odoo-create", "crud"));
    }

    #[test]
    fn instance_capabilities_override_legacy_mode() {
        let instance: OdooInstance = serde_json::from_value(serde_json::json!({
            "id": "restricted",
            "name": "Restricted",
            "url": "https://odoo.test",
            "db": "db",
            "username": "admin",
            "password": "secret",
            "active": true,
            "mode": "read_only",
            "permissions": {
                "allow": ["create"],
                "deny": ["read"]
            }
        }))
        .unwrap();

        assert_eq!(
            instance.policy_decision(ToolName::Create, "crud"),
            PolicyDecision::Allow
        );
        assert_eq!(
            instance.policy_decision(ToolName::SearchRead, "crud"),
            PolicyDecision::Deny
        );
        assert_eq!(
            instance.policy_decision(ToolName::Update, "crud"),
            PolicyDecision::Deny
        );
    }

    #[test]
    fn new_policy_defaults_to_deny_without_a_matching_rule() {
        let instance: OdooInstance = serde_json::from_value(serde_json::json!({
            "id": "default-deny",
            "name": "Default deny",
            "url": "https://odoo.test",
            "db": "db",
            "username": "admin",
            "password": "secret",
            "active": true,
            "mode": "crud",
            "permissions": { "allow": ["read"] }
        }))
        .unwrap();

        assert_eq!(
            instance.policy_decision(ToolName::SearchRead, "crud"),
            PolicyDecision::Allow
        );
        assert_eq!(
            instance.policy_decision(ToolName::Create, "crud"),
            PolicyDecision::Deny
        );
    }

    #[test]
    fn legacy_and_new_policy_compatibility_matrix() {
        struct Case {
            name: &'static str,
            mode: &'static str,
            allowed_tools: serde_json::Value,
            permissions: serde_json::Value,
            tool: ToolName,
            model: &'static str,
            expected: PolicyDecision,
        }

        let cases = [
            Case {
                name: "legacy crud allows create",
                mode: "crud",
                allowed_tools: serde_json::Value::Null,
                permissions: serde_json::Value::Null,
                tool: ToolName::Create,
                model: "res.partner",
                expected: PolicyDecision::Allow,
            },
            Case {
                name: "legacy read only denies update",
                mode: "read_only",
                allowed_tools: serde_json::Value::Null,
                permissions: serde_json::Value::Null,
                tool: ToolName::Update,
                model: "res.partner",
                expected: PolicyDecision::Deny,
            },
            Case {
                name: "legacy tool list overrides mode",
                mode: "read_only",
                allowed_tools: serde_json::json!(["odoo-create"]),
                permissions: serde_json::Value::Null,
                tool: ToolName::Create,
                model: "res.partner",
                expected: PolicyDecision::Allow,
            },
            Case {
                name: "new instance rule overrides legacy mode",
                mode: "read_only",
                allowed_tools: serde_json::Value::Null,
                permissions: serde_json::json!({ "allow": ["create"] }),
                tool: ToolName::Create,
                model: "res.partner",
                expected: PolicyDecision::Allow,
            },
            Case {
                name: "new model rule overrides instance rule",
                mode: "crud",
                allowed_tools: serde_json::Value::Null,
                permissions: serde_json::json!({
                    "allow": ["read"],
                    "models": { "account.move": { "deny": ["read"] } }
                }),
                tool: ToolName::SearchRead,
                model: "account.move",
                expected: PolicyDecision::Deny,
            },
            Case {
                name: "new unmatched policy defaults to deny",
                mode: "crud",
                allowed_tools: serde_json::Value::Null,
                permissions: serde_json::json!({ "allow": ["read"] }),
                tool: ToolName::Delete,
                model: "res.partner",
                expected: PolicyDecision::Deny,
            },
        ];

        for case in cases {
            let instance: OdooInstance = serde_json::from_value(serde_json::json!({
                "id": case.name,
                "name": case.name,
                "url": "https://odoo.test",
                "db": "db",
                "username": "admin",
                "password": "secret",
                "active": true,
                "mode": case.mode,
                "allowed_tools": case.allowed_tools,
                "permissions": case.permissions
            }))
            .unwrap();

            assert_eq!(
                instance.policy_decision_for_model(case.tool, case.model, "crud"),
                case.expected,
                "{}",
                case.name
            );
        }
    }
}
