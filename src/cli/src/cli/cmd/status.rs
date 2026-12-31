use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use tokio::time::timeout;

use wasmq::client::Client;

use crate::process::pid_file::{is_ready, running_pid};
use crate::utils::wasmq_home;

const HEALTH_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Parser)]
pub struct StatusOpt {}

impl StatusOpt {
    /// Fails unless wasmq is running and healthy, so scripts can rely on the exit code
    pub async fn exec(&self) -> Result<()> {
        let home = wasmq_home()?;
        let Some(pid) = running_pid(&home)? else {
            bail!("wasmq is not running");
        };

        if !is_ready(&home, pid) {
            bail!("wasmq is starting (PID {pid})");
        }

        println!("wasmq is running (PID {pid})");

        let client = Client::new("http://localhost:6283");
        let health = timeout(HEALTH_TIMEOUT, client.api.v0.health.retrieve())
            .await
            .context("Health check timed out")?
            .context("Health check failed")?;

        println!("storage: {}", label(health.storage));
        println!("scheduler: {}", label(health.scheduler));
        println!("executors: {}", health.executors);

        if !health.storage || !health.scheduler || health.executors == 0 {
            bail!("wasmq is unhealthy");
        }

        Ok(())
    }
}

fn label(is_up: bool) -> &'static str {
    if is_up { "up" } else { "down" }
}
