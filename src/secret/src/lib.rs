//! Secrets which jobs refer to by name.
//!
//! Job arguments hold `"$secret.NAME"` instead of a value. The value is looked
//! up in memory right before each attempt, only for tasks it was granted to.

mod backend;
mod redact;
mod resolve;

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use wasmq::proto::task::TaskIdentifier;

pub use backend::{AgeFileStore, KEY_FILE_ENV};
pub use redact::{RedactingWriter, Redactor, redact_line, remember_for_logs};
pub use resolve::{REFERENCE_PREFIX, Resolved, references, resolve};

/// Errors name secrets, and never carry their values
#[derive(Debug, Error)]
pub enum SecretError {
    #[error("Secret \"{0}\" does not exist")]
    Missing(String),
    #[error("Secret \"{name}\" is not granted to task {task}")]
    NotGranted { name: String, task: String },
    #[error("Task {task} has no grant for secret \"{name}\"")]
    NoSuchGrant { name: String, task: String },
    #[error("Invalid secret name \"{0}\": use letters, digits, '_', '-' and '.'")]
    InvalidName(String),
    #[error("A secret value cannot be empty")]
    EmptyValue,
    #[error("Secret store is unavailable: {0}")]
    Unavailable(String),
}

pub type Result<T, E = SecretError> = std::result::Result<T, E>;

/// Keeps secrets and which tasks may read each of them. Tasks have no access to
/// a secret until it's granted.
pub trait SecretStore: Send + Sync {
    /// Creates or replaces a secret. Replacing keeps its grants.
    fn set(&self, name: &str, value: &str) -> Result<()>;
    /// Removes a secret along with its grants
    fn remove(&self, name: &str) -> Result<()>;
    /// Names of every secret
    fn list(&self) -> Result<Vec<String>>;
    fn grant(&self, name: &str, task: &TaskIdentifier) -> Result<()>;
    fn revoke(&self, name: &str, task: &TaskIdentifier) -> Result<()>;
    /// Values of the secrets in `names`. Fails unless every one of them exists
    /// and is granted to `task`.
    fn get(
        &self,
        names: &BTreeSet<String>,
        task: &TaskIdentifier,
    ) -> Result<BTreeMap<String, String>>;
}

pub fn validate_name(name: &str) -> Result<()> {
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));

    if valid {
        Ok(())
    } else {
        Err(SecretError::InvalidName(name.to_string()))
    }
}
