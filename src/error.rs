use serde::Serialize;
use serde_json::Value;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ErrorCode {
    Authentication,
    Authorization,
    Configuration,
    InputValidation,
    Internal,
    OdooAccess,
    OdooValidation,
    Protocol,
    Timeout,
    Transport,
    ToolDisabled,
    Verification,
}

impl ErrorCode {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Authentication => "AUTHENTICATION_FAILED",
            Self::Authorization => "PERMISSION_DENIED",
            Self::Configuration => "CONFIGURATION_ERROR",
            Self::InputValidation => "INVALID_ARGUMENTS",
            Self::Internal => "INTERNAL_ERROR",
            Self::OdooAccess => "ODOO_ACCESS_ERROR",
            Self::OdooValidation => "ODOO_VALIDATION_ERROR",
            Self::Protocol => "PROTOCOL_ERROR",
            Self::Timeout => "TIMEOUT",
            Self::Transport => "TRANSPORT_ERROR",
            Self::ToolDisabled => "TOOL_DISABLED",
            Self::Verification => "VERIFICATION_FAILED",
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct StructuredErrorResponse<'a> {
    success: bool,
    error: StructuredError<'a>,
}

#[derive(Debug, Serialize)]
struct StructuredError<'a> {
    code: &'static str,
    message: &'a str,
    retryable: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum AppError {
    Authentication { message: String },
    Authorization { message: String },
    Configuration { message: String },
    InputValidation { message: String },
    Internal { message: String },
    OdooAccess { message: String },
    OdooValidation { message: String },
    Protocol { message: String },
    Timeout { message: String },
    Transport { message: String },
    ToolDisabled { message: String },
    Verification { message: String },
}

impl AppError {
    pub(crate) const fn code(&self) -> ErrorCode {
        match self {
            Self::Authentication { .. } => ErrorCode::Authentication,
            Self::Authorization { .. } => ErrorCode::Authorization,
            Self::Configuration { .. } => ErrorCode::Configuration,
            Self::InputValidation { .. } => ErrorCode::InputValidation,
            Self::Internal { .. } => ErrorCode::Internal,
            Self::OdooAccess { .. } => ErrorCode::OdooAccess,
            Self::OdooValidation { .. } => ErrorCode::OdooValidation,
            Self::Protocol { .. } => ErrorCode::Protocol,
            Self::Timeout { .. } => ErrorCode::Timeout,
            Self::Transport { .. } => ErrorCode::Transport,
            Self::ToolDisabled { .. } => ErrorCode::ToolDisabled,
            Self::Verification { .. } => ErrorCode::Verification,
        }
    }

    pub(crate) const fn is_retryable(&self) -> bool {
        matches!(self, Self::Timeout { .. } | Self::Transport { .. })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn structured_response(&self) -> StructuredErrorResponse<'_> {
        StructuredErrorResponse {
            success: false,
            error: StructuredError {
                code: self.code().as_str(),
                message: self.message(),
                retryable: self.is_retryable(),
            },
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Authentication { message }
            | Self::Authorization { message }
            | Self::Configuration { message }
            | Self::InputValidation { message }
            | Self::Internal { message }
            | Self::OdooAccess { message }
            | Self::OdooValidation { message }
            | Self::Protocol { message }
            | Self::Timeout { message }
            | Self::Transport { message }
            | Self::ToolDisabled { message }
            | Self::Verification { message } => message.as_str(),
        }
    }

    pub(crate) fn authentication(message: impl Into<String>) -> Self {
        Self::Authentication {
            message: message.into(),
        }
    }

    pub(crate) fn authorization(message: impl Into<String>) -> Self {
        Self::Authorization {
            message: message.into(),
        }
    }

    pub(crate) fn configuration(message: impl Into<String>) -> Self {
        Self::Configuration {
            message: message.into(),
        }
    }

    pub(crate) fn input_validation(message: impl Into<String>) -> Self {
        Self::InputValidation {
            message: message.into(),
        }
    }

    pub(crate) fn invalid_arguments(operation: &str, error: impl Display) -> Self {
        Self::input_validation(format!("Error: Invalid {operation} arguments: {error}"))
    }

    pub(crate) fn from_odoo_rpc(error: &Value) -> Self {
        let detail = error
            .pointer("/data/message")
            .or_else(|| error.get("message"))
            .and_then(Value::as_str)
            .filter(|message| !message.trim().is_empty())
            .unwrap_or("Odoo request failed");
        let message = format!("Odoo RPC Error: {detail}");
        match error
            .pointer("/data/name")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "odoo.exceptions.AccessError" => Self::OdooAccess { message },
            "odoo.exceptions.ValidationError" => Self::OdooValidation { message },
            _ => Self::internal(message),
        }
    }

    pub(crate) fn protocol(message: impl Into<String>) -> Self {
        Self::Protocol {
            message: message.into(),
        }
    }

    pub(crate) fn timeout(message: impl Into<String>) -> Self {
        Self::Timeout {
            message: message.into(),
        }
    }

    pub(crate) fn transport(message: impl Into<String>) -> Self {
        Self::Transport {
            message: message.into(),
        }
    }

    pub(crate) fn internal(message: impl Into<String>) -> Self {
        Self::Internal {
            message: message.into(),
        }
    }

    pub(crate) fn tool_disabled(message: impl Into<String>) -> Self {
        Self::ToolDisabled {
            message: message.into(),
        }
    }

    pub(crate) fn verification(message: impl Into<String>) -> Self {
        Self::Verification {
            message: message.into(),
        }
    }
}

impl Display for AppError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Authentication { message }
            | Self::Authorization { message }
            | Self::Configuration { message }
            | Self::InputValidation { message }
            | Self::Internal { message }
            | Self::OdooAccess { message }
            | Self::OdooValidation { message }
            | Self::Protocol { message }
            | Self::Timeout { message }
            | Self::Transport { message }
            | Self::ToolDisabled { message }
            | Self::Verification { message } => formatter.write_str(message),
        }
    }
}

impl Error for AppError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_error_preserves_its_message() {
        let error = AppError::internal("unexpected failure");

        assert_eq!(error.to_string(), "unexpected failure");
        assert_eq!(
            error,
            AppError::Internal {
                message: "unexpected failure".to_string()
            }
        );
    }

    #[test]
    fn invalid_arguments_preserve_the_existing_wire_message() {
        let error = AppError::invalid_arguments("search", "domain must be nested");

        assert_eq!(
            error.to_string(),
            "Error: Invalid search arguments: domain must be nested"
        );
        assert!(matches!(error, AppError::InputValidation { .. }));
    }

    #[test]
    fn configuration_error_preserves_its_message() {
        let error = AppError::configuration("No active Odoo instance configured");

        assert_eq!(error.to_string(), "No active Odoo instance configured");
        assert!(matches!(error, AppError::Configuration { .. }));
    }

    #[test]
    fn identity_errors_have_distinct_categories() {
        let authentication = AppError::authentication("Authentication failed");
        let authorization = AppError::authorization("Permission denied");

        assert!(matches!(authentication, AppError::Authentication { .. }));
        assert!(matches!(authorization, AppError::Authorization { .. }));
    }

    #[test]
    fn classifies_validation_and_access_errors_from_odoo_payloads() {
        let validation = AppError::from_odoo_rpc(&serde_json::json!({
            "data": {
                "name": "odoo.exceptions.ValidationError",
                "message": "Invalid quantity"
            }
        }));
        let access = AppError::from_odoo_rpc(&serde_json::json!({
            "data": {
                "name": "odoo.exceptions.AccessError",
                "message": "Access denied"
            }
        }));

        assert!(matches!(&validation, AppError::OdooValidation { .. }));
        assert!(matches!(&access, AppError::OdooAccess { .. }));
        assert_eq!(validation.to_string(), "Odoo RPC Error: Invalid quantity");
        assert_eq!(access.to_string(), "Odoo RPC Error: Access denied");
    }

    #[test]
    fn communication_errors_have_distinct_categories() {
        assert!(matches!(
            AppError::transport("connection refused"),
            AppError::Transport { .. }
        ));
        assert!(matches!(
            AppError::timeout("request timed out"),
            AppError::Timeout { .. }
        ));
        assert!(matches!(
            AppError::protocol("invalid response"),
            AppError::Protocol { .. }
        ));
    }

    #[test]
    fn categories_map_to_stable_machine_codes() {
        let cases = [
            (AppError::authentication(""), "AUTHENTICATION_FAILED"),
            (AppError::authorization(""), "PERMISSION_DENIED"),
            (AppError::configuration(""), "CONFIGURATION_ERROR"),
            (AppError::input_validation(""), "INVALID_ARGUMENTS"),
            (AppError::internal(""), "INTERNAL_ERROR"),
            (
                AppError::from_odoo_rpc(&serde_json::json!({
                    "data": {"name": "odoo.exceptions.AccessError"}
                })),
                "ODOO_ACCESS_ERROR",
            ),
            (
                AppError::from_odoo_rpc(&serde_json::json!({
                    "data": {"name": "odoo.exceptions.ValidationError"}
                })),
                "ODOO_VALIDATION_ERROR",
            ),
            (AppError::protocol(""), "PROTOCOL_ERROR"),
            (AppError::timeout(""), "TIMEOUT"),
            (AppError::transport(""), "TRANSPORT_ERROR"),
            (AppError::verification(""), "VERIFICATION_FAILED"),
        ];

        for (error, expected) in cases {
            assert_eq!(error.code().as_str(), expected);
        }
    }

    #[test]
    fn only_transient_communication_errors_are_retryable() {
        assert!(AppError::timeout("timeout").is_retryable());
        assert!(AppError::transport("connection reset").is_retryable());

        let permanent_errors = [
            AppError::authentication("authentication failed"),
            AppError::authorization("permission denied"),
            AppError::configuration("invalid configuration"),
            AppError::input_validation("invalid input"),
            AppError::internal("internal error"),
            AppError::protocol("malformed response"),
            AppError::verification("verification failed"),
        ];
        assert!(permanent_errors.iter().all(|error| !error.is_retryable()));
    }

    #[test]
    fn structured_response_contains_code_message_and_retryability() {
        let error = AppError::timeout("Odoo request timed out");
        let response = serde_json::to_value(error.structured_response()).unwrap();

        assert_eq!(
            response,
            serde_json::json!({
                "success": false,
                "error": {
                    "code": "TIMEOUT",
                    "message": "Odoo request timed out",
                    "retryable": true
                }
            })
        );
    }

    #[test]
    fn odoo_error_response_excludes_debug_context_and_secrets() {
        let error = AppError::from_odoo_rpc(&serde_json::json!({
            "message": "Odoo Server Error",
            "data": {
                "name": "odoo.exceptions.ValidationError",
                "message": "Invalid quantity",
                "debug": "Traceback: password=super-secret",
                "context": {"api_key": "private-key"}
            }
        }));
        let response = serde_json::to_string(&error.structured_response()).unwrap();

        assert!(response.contains("Invalid quantity"));
        assert!(!response.contains("Traceback"));
        assert!(!response.contains("super-secret"));
        assert!(!response.contains("private-key"));
    }

    #[test]
    fn every_category_serializes_with_its_stable_contract() {
        let cases = [
            (
                AppError::authentication("authentication message"),
                "AUTHENTICATION_FAILED",
                false,
            ),
            (
                AppError::authorization("authorization message"),
                "PERMISSION_DENIED",
                false,
            ),
            (
                AppError::configuration("configuration message"),
                "CONFIGURATION_ERROR",
                false,
            ),
            (
                AppError::input_validation("validation message"),
                "INVALID_ARGUMENTS",
                false,
            ),
            (
                AppError::from_odoo_rpc(&serde_json::json!({
                    "message": "internal message"
                })),
                "INTERNAL_ERROR",
                false,
            ),
            (
                AppError::from_odoo_rpc(&serde_json::json!({
                    "data": {
                        "name": "odoo.exceptions.AccessError",
                        "message": "Odoo access message"
                    }
                })),
                "ODOO_ACCESS_ERROR",
                false,
            ),
            (
                AppError::from_odoo_rpc(&serde_json::json!({
                    "data": {
                        "name": "odoo.exceptions.ValidationError",
                        "message": "Odoo validation message"
                    }
                })),
                "ODOO_VALIDATION_ERROR",
                false,
            ),
            (
                AppError::protocol("protocol message"),
                "PROTOCOL_ERROR",
                false,
            ),
            (AppError::timeout("timeout message"), "TIMEOUT", true),
            (
                AppError::transport("transport message"),
                "TRANSPORT_ERROR",
                true,
            ),
            (
                AppError::verification("verification message"),
                "VERIFICATION_FAILED",
                false,
            ),
        ];

        for (error, code, retryable) in cases {
            let message = error.to_string();
            let response = serde_json::to_value(error.structured_response()).unwrap();

            assert_eq!(response["success"], false);
            assert_eq!(response["error"]["code"], code);
            assert_eq!(response["error"]["message"], message);
            assert_eq!(response["error"]["retryable"], retryable);
        }
    }
}
