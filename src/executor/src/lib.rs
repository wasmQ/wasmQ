pub mod network;
pub mod probe;
mod runtime;

use std::collections::HashSet;
use std::net::SocketAddr;

use anyhow::Result;
use bytes::Bytes;
use serde_json::Value;

use wasmq::proto::task::TaskIdentifier;
use wasmq_secret::{SecretStore, remember_for_logs, resolve};

use self::network::NetworkGrants;
use self::probe::Probe;
use self::runtime::wasmtime::WasmtimeRuntime;

/// Why a Job failed. Secret values are already redacted from both fields.
#[derive(Debug)]
pub struct JobError {
    /// To be stored as the result of the Job
    pub message: String,
    /// Full error chain, for logs
    pub details: String,
}

#[derive(Clone)]
pub enum Runtime {
    Wasm(WasmtimeRuntime),
}

#[derive(Clone)]
pub struct Executor {
    runtime: Runtime,
}

impl Default for Executor {
    fn default() -> Self {
        Self::new()
    }
}

impl Executor {
    pub fn new() -> Self {
        Self {
            runtime: Runtime::Wasm(WasmtimeRuntime::new()),
        }
    }

    /// Runs a module without access to sockets
    pub async fn run(&self, module: Bytes, input: Bytes) -> Result<Value> {
        self.run_connected(module, input, HashSet::new(), Probe::default())
            .await
    }

    async fn run_connected(
        &self,
        module: Bytes,
        input: Bytes,
        addresses: HashSet<SocketAddr>,
        probe: Probe,
    ) -> Result<Value> {
        match &self.runtime {
            Runtime::Wasm(runtime) => {
                let runtime = runtime.clone();
                tokio::spawn(async move { runtime.execute(module, input, addresses, probe).await })
                    .await?
            }
        }
    }

    /// Runs an attempt of a Job, whose `args` may refer to secrets.
    ///
    /// The values are only held in memory, and are redacted from the outcome.
    pub async fn run_job(
        &self,
        module: Bytes,
        args: &Value,
        task: &TaskIdentifier,
        secrets: &dyn SecretStore,
        network: &NetworkGrants,
        probe: &Probe,
    ) -> Result<Value, JobError> {
        let addresses = network
            .addresses(task, &module)
            .await
            .map_err(|err| JobError {
                message: err.to_string(),
                details: format!("{err:?}"),
            })?;
        let resolved = resolve(args, task, secrets).map_err(|err| JobError {
            message: err.to_string(),
            details: err.to_string(),
        })?;
        let redactor = resolved.redactor;
        remember_for_logs(&redactor);

        probe.redact(redactor.clone());

        let input = resolved.args.to_string().into();

        let output = self
            .run_connected(module, input, addresses, probe.clone())
            .await;
        probe.finish();

        match output {
            Ok(output) => Ok(redactor.value(output)),
            Err(err) => Err(JobError {
                message: redactor.text(&err.to_string()),
                // Redacted before it's logged, which would escape it
                details: redactor.text(&format!("{err:?}")),
            }),
        }
    }
}
