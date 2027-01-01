use anyhow::{Context, Result};
use clap::Parser;

use wasmq::proto::task::TaskIdentifier;
use wasmq_executor::network::{Endpoint, NetworkGrants};
use wasmq_repository::TaskRepository;

use crate::utils::wasmq_home;

/// These work on the local files: access is never granted through the HTTP API
#[derive(Debug, Parser)]
pub enum NetworkCmd {
    /// Allows a loaded Task to open TCP connections to an endpoint
    Allow {
        /// <namespace>/<name>@<version>
        task: TaskIdentifier,
        /// host:port
        endpoint: Endpoint,
    },
    /// Removes an endpoint from a Task, or all of them
    Revoke {
        /// <namespace>/<name>@<version>
        task: TaskIdentifier,
        /// host:port
        endpoint: Option<Endpoint>,
    },
    /// Lists which Tasks may connect where
    #[clap(alias = "ls")]
    List,
}

impl NetworkCmd {
    pub async fn exec(&self) -> Result<()> {
        let grants = NetworkGrants::new(wasmq_home()?);

        match self {
            NetworkCmd::Allow { task, endpoint } => {
                let module = TaskRepository::local()
                    .await?
                    .find(task)
                    .await?
                    .with_context(|| format!("Load Task {task} before granting it access"))?;
                grants.allow(task, &module, endpoint.clone())?;
            }
            NetworkCmd::Revoke { task, endpoint } => grants.revoke(task, endpoint.as_ref())?,
            NetworkCmd::List => {
                for (task, grant) in grants.list()? {
                    for endpoint in grant.endpoints {
                        println!("{task} {endpoint}");
                    }
                }
            }
        }

        Ok(())
    }
}
