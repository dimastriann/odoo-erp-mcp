use crate::error::AppError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use uuid::Uuid;

const CREDENTIAL_VERSION: u8 = 1;
#[cfg(test)]
const HASH_ROUNDS: u32 = 500;
#[cfg(not(test))]
const HASH_ROUNDS: u32 = 210_000;
const MIN_PASSWORD_CHARS: usize = 12;
const MAX_PASSWORD_CHARS: usize = 256;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct StoredUiCredential {
    version: u8,
    salt: String,
    hash: String,
}

impl StoredUiCredential {
    fn for_password(password: &str) -> Self {
        let salt = Uuid::new_v4().simple().to_string();
        let hash = derive_hash(&salt, password);
        Self {
            version: CREDENTIAL_VERSION,
            salt,
            hash,
        }
    }

    fn validate(&self) -> Result<(), AppError> {
        if self.version != CREDENTIAL_VERSION {
            return Err(AppError::configuration(format!(
                "Unsupported UI credential version {}",
                self.version
            )));
        }
        if self.salt.len() < 16 || self.salt.len() > 128 {
            return Err(AppError::configuration("UI credential salt is malformed"));
        }
        if self.hash.len() != 64 || !self.hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(AppError::configuration("UI credential hash is malformed"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub(crate) enum UiPassword {
    Environment(String),
    Stored(StoredUiCredential),
}

impl UiPassword {
    pub(crate) fn load_or_environment(
        path: &Path,
        environment_password: String,
    ) -> Result<Self, AppError> {
        if !path.exists() {
            return Ok(Self::Environment(environment_password));
        }
        let bytes = fs::read(path).map_err(|error| {
            AppError::configuration(format!("Failed to read UI credential file: {error}"))
        })?;
        let stored: StoredUiCredential = serde_json::from_slice(&bytes).map_err(|error| {
            AppError::configuration(format!("Failed to parse UI credential file: {error}"))
        })?;
        stored.validate()?;
        Ok(Self::Stored(stored))
    }

    pub(crate) fn verify(&self, candidate: &str) -> bool {
        match self {
            Self::Environment(expected) => {
                constant_time_eq(expected.as_bytes(), candidate.as_bytes())
            }
            Self::Stored(stored) => {
                let candidate_hash = derive_hash(&stored.salt, candidate);
                constant_time_eq(candidate_hash.as_bytes(), stored.hash.as_bytes())
            }
        }
    }

    pub(crate) fn source(&self) -> &'static str {
        match self {
            Self::Environment(_) => "environment",
            Self::Stored(_) => "stored",
        }
    }
}

pub(crate) fn validate_password(password: &str) -> Result<(), AppError> {
    let length = password.chars().count();
    if !(MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&length) {
        return Err(AppError::input_validation(format!(
            "Password must be between {MIN_PASSWORD_CHARS} and {MAX_PASSWORD_CHARS} characters"
        )));
    }
    if password.chars().all(char::is_whitespace) {
        return Err(AppError::input_validation("Password must not be blank"));
    }
    Ok(())
}

pub(crate) fn save_password(path: &Path, password: &str) -> Result<StoredUiCredential, AppError> {
    validate_password(password)?;
    let stored = StoredUiCredential::for_password(password);
    write_credential(path, &stored)?;
    Ok(stored)
}

fn write_credential(path: &Path, stored: &StoredUiCredential) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            AppError::internal(format!("Failed to create UI credential directory: {error}"))
        })?;
    }
    let bytes =
        serde_json::to_vec_pretty(stored).map_err(|error| AppError::internal(error.to_string()))?;
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes)
        .map_err(|error| AppError::internal(format!("Failed to write UI credentials: {error}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600)).map_err(|error| {
            let _ = fs::remove_file(&temporary);
            AppError::internal(format!("Failed to secure UI credentials: {error}"))
        })?;
    }
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        AppError::internal(format!("Failed to store UI credentials: {error}"))
    })
}

fn derive_hash(salt: &str, password: &str) -> String {
    let mut digest = Sha256::digest(format!("{salt}\0{password}").as_bytes());
    for _ in 0..HASH_ROUNDS {
        let mut hasher = Sha256::new();
        hasher.update(digest);
        hasher.update(salt.as_bytes());
        digest = hasher.finalize();
    }
    digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
}

pub(crate) fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |difference, (left, right)| difference | (left ^ right))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_path() -> PathBuf {
        std::env::temp_dir().join(format!("odoo-ui-credentials-{}.json", Uuid::new_v4()))
    }

    #[test]
    fn stored_passwords_verify_only_the_original_secret() {
        let path = temp_path();
        let stored = save_password(&path, "correct horse battery").unwrap();

        let password = UiPassword::Stored(stored.clone());
        assert!(password.verify("correct horse battery"));
        assert!(!password.verify("correct horse battery!"));
        assert_eq!(password.source(), "stored");
        assert_ne!(stored.hash, "correct horse battery");
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("correct horse battery"));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn stored_credentials_round_trip_through_disk() {
        let path = temp_path();
        save_password(&path, "a-long-local-password").unwrap();

        let loaded = UiPassword::load_or_environment(&path, "ignored-env".to_string()).unwrap();

        assert_eq!(loaded.source(), "stored");
        assert!(loaded.verify("a-long-local-password"));
        assert!(!loaded.verify("ignored-env"));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn missing_credentials_fall_back_to_the_environment_password() {
        let path = temp_path();
        let loaded = UiPassword::load_or_environment(&path, "env-secret".to_string()).unwrap();

        assert_eq!(loaded.source(), "environment");
        assert!(loaded.verify("env-secret"));
        assert!(!loaded.verify("wrong"));
    }

    #[test]
    fn malformed_or_unknown_credentials_are_rejected() {
        let path = temp_path();
        fs::write(&path, "{not-json").unwrap();
        assert!(UiPassword::load_or_environment(&path, "env".to_string()).is_err());

        let unsupported = StoredUiCredential {
            version: 9,
            salt: "salt".repeat(8),
            hash: "0".repeat(64),
        };
        fs::write(&path, serde_json::to_vec(&unsupported).unwrap()).unwrap();
        assert!(load_stored_error(&path).contains("Unsupported UI credential version"));

        let malformed = StoredUiCredential {
            version: 1,
            salt: "salt".repeat(8),
            hash: "not-a-hash".to_string(),
        };
        fs::write(&path, serde_json::to_vec(&malformed).unwrap()).unwrap();
        assert!(load_stored_error(&path).contains("malformed"));
        let _ = fs::remove_file(path);
    }

    fn load_stored_error(path: &Path) -> String {
        UiPassword::load_or_environment(path, "env".to_string())
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn password_policy_requires_reasonable_length() {
        assert!(validate_password("short").is_err());
        assert!(validate_password("            ").is_err());
        assert!(validate_password(&"a".repeat(12)).is_ok());
        assert!(validate_password(&"a".repeat(257)).is_err());
    }

    #[test]
    fn hashes_are_salted_per_password_change() {
        let first = save_password(&temp_path(), "same-password-value").unwrap();
        let second = save_password(&temp_path(), "same-password-value").unwrap();

        assert_ne!(first.salt, second.salt);
        assert_ne!(first.hash, second.hash);
    }

    #[test]
    fn constant_time_comparison_rejects_length_and_content_differences() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secre"));
        assert!(!constant_time_eq(b"secret", b"secreu"));
    }
}
