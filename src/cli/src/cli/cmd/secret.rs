use std::io::{IsTerminal, Read, stdin};

use anyhow::{Context, Result};
use clap::Parser;

use wasmq::proto::task::TaskIdentifier;
use wasmq_secret::{AgeFileStore, SecretStore, validate_name};

use crate::utils::wasmq_home;

/// These work on the local store: values never go through the HTTP API
#[derive(Debug, Parser)]
pub enum SecretCmd {
    /// Creates or replaces a secret, reading its value from a prompt or stdin
    Set { name: String },
    /// Lists the names of the secrets
    #[clap(alias = "ls")]
    List,
    /// Removes a secret and its grants
    Rm { name: String },
    /// Allows a Task to use a secret
    Grant {
        name: String,
        /// <namespace>/<name>@<version>
        task: TaskIdentifier,
    },
    /// Stops a Task from using a secret
    Revoke {
        name: String,
        /// <namespace>/<name>@<version>
        task: TaskIdentifier,
    },
}

impl SecretCmd {
    pub async fn exec(&self) -> Result<()> {
        let store = AgeFileStore::from_env(wasmq_home()?)?;

        match self {
            SecretCmd::Set { name } => {
                validate_name(name)?;
                store.set(name, &read_value()?)?;
            }
            SecretCmd::List => {
                for name in store.list()? {
                    println!("{name}");
                }
            }
            SecretCmd::Rm { name } => store.remove(name)?,
            SecretCmd::Grant { name, task } => store.grant(name, task)?,
            SecretCmd::Revoke { name, task } => store.revoke(name, task)?,
        }

        Ok(())
    }
}

/// Prompts without echo on a terminal, otherwise reads all of stdin except for
/// its last line break
fn read_value() -> Result<String> {
    if stdin().is_terminal() {
        return rpassword::prompt_password("Value: ").context("Failed to read the value");
    }

    let mut value = String::new();
    stdin()
        .read_to_string(&mut value)
        .context("Failed to read the value from stdin")?;

    if value.ends_with('\n') {
        value.pop();

        if value.ends_with('\r') {
            value.pop();
        }
    }

    Ok(value)
}
