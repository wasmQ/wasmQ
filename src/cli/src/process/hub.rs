use std::env::current_exe;
use std::fs::File;
use std::io::{PipeReader, PipeWriter, Write, pipe};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use tempfile::TempDir;
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};
use tracing::debug;

use wasmq_config::Config;
use wasmq_ipc::client::{SchedulerClient, StorageClient};

use crate::transport::socket_dir;

/// How long each component has to become ready
const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
const READINESS_POLL_INTERVAL: Duration = Duration::from_millis(50);

pub struct Hub {
    config: Config,
    storage: StorageClient,
    scheduler: SchedulerClient,
    config_path: PathBuf,
    /// Stdin of every component. Nothing is written to it: components exit when
    /// it closes, so they don't outlive the Hub even if it's killed.
    components_stdin: PipeReader,
    #[allow(dead_code)]
    components_stdin_writer: PipeWriter,
    // Keep the TempDir alive for the lifetime of the Hub
    #[allow(dead_code)]
    session_dir: TempDir,
}

impl Hub {
    pub async fn new(config: Config) -> Result<Self> {
        let session_dir = TempDir::new()?;
        let session_dir_path = session_dir.path();
        let config_path = session_dir_path.join("config.toml");
        let mut config_file = File::create(&config_path)?;
        let config_toml = config.to_toml()?;
        config_file.write_all(config_toml.as_bytes())?;

        let storage = StorageClient::new(socket_dir(&config))?;
        let scheduler = SchedulerClient::new(socket_dir(&config))?;

        let (components_stdin, components_stdin_writer) = pipe()?;

        Ok(Self {
            config,
            storage,
            scheduler,
            config_path,
            components_stdin,
            components_stdin_writer,
            session_dir,
        })
    }

    #[inline]
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Spawns every component and waits for each one to be ready.
    ///
    /// Order matters: the Scheduler queries Storage as soon as it starts, and
    /// Executors subscribe to the Scheduler.
    ///
    /// Children are killed when their handle is dropped, so a failed startup
    /// doesn't leave orphans behind.
    pub async fn spawn_processes(&mut self) -> Result<Vec<Child>> {
        let mut storage = self.spawn_component(&["storage"])?;
        wait_until_ready("Storage", &mut storage, STARTUP_TIMEOUT, async || {
            self.storage.ping().await
        })
        .await?;

        let mut scheduler = self.spawn_component(&["scheduler"])?;
        wait_until_ready("Scheduler", &mut scheduler, STARTUP_TIMEOUT, async || {
            self.scheduler.list_executors().await.map(drop)
        })
        .await?;

        let mut executors = Vec::new();

        for id in 0..self.config.executors.count {
            executors.push(self.spawn_component(&["executor", "--id", &id.to_string()])?);
        }

        for (id, executor) in executors.iter_mut().enumerate() {
            let name = format!("Executor({id})");
            wait_until_ready(&name, executor, STARTUP_TIMEOUT, async || {
                let subscribed = self.scheduler.list_executors().await?;
                ensure!(subscribed.contains(&(id as u32)), "not subscribed");
                Ok(())
            })
            .await?;
        }

        let mut child_processes = vec![storage, scheduler];
        child_processes.append(&mut executors);

        Ok(child_processes)
    }

    fn spawn_component(&self, args: &[&str]) -> Result<Child> {
        let child = Command::new(current_exe()?)
            .arg("component")
            .args(args)
            .arg("--config")
            .arg(&self.config_path)
            .stdin(Stdio::from(self.components_stdin.try_clone()?))
            .kill_on_drop(true)
            .spawn()?;

        Ok(child)
    }

    pub fn storage(&self) -> &StorageClient {
        &self.storage
    }

    pub fn scheduler(&self) -> &SchedulerClient {
        &self.scheduler
    }
}

/// Calls `probe` until it succeeds.
///
/// Fails if `child` exits first or if `probe` doesn't succeed within `deadline`.
async fn wait_until_ready(
    component: &str,
    child: &mut Child,
    deadline: Duration,
    probe: impl AsyncFn() -> Result<()>,
) -> Result<()> {
    let ready = async {
        while let Err(err) = probe().await {
            debug!(?err, "{component} is not ready yet");
            sleep(READINESS_POLL_INTERVAL).await;
        }
    };

    tokio::select! {
        status = child.wait() => bail!("{component} exited during startup: {}", status?),
        result = timeout(deadline, ready) => {
            result.with_context(|| format!("{component} was not ready after {deadline:?}"))?;
        }
    }

    debug!("✓ {component}");

    Ok(())
}

#[cfg(test)]
mod tests {
    use wasmq_ipc::transport::{Server, listen};
    use wasmq_storage::Storage;

    use super::*;

    const DEADLINE: Duration = Duration::from_secs(10);

    fn spawn(program: &str, args: &[&str]) -> Child {
        Command::new(program)
            .args(args)
            .kill_on_drop(true)
            .spawn()
            .expect("spawn")
    }

    #[tokio::test]
    async fn waits_for_a_slow_component() {
        let dir = TempDir::new().unwrap();
        let client = StorageClient::new(dir.path()).unwrap();
        let mut child = spawn("sleep", &["30"]);
        let path = dir.path().to_path_buf();

        tokio::spawn(async move {
            sleep(Duration::from_millis(500)).await;
            let storage = Storage::new(path.clone()).await.unwrap();
            storage.run(listen(&path, Server::Storage).unwrap()).await
        });

        wait_until_ready("Storage", &mut child, DEADLINE, async || {
            client.ping().await
        })
        .await
        .expect("component should become ready");
    }

    #[tokio::test]
    async fn fails_when_the_component_exits() {
        let mut child = spawn("false", &[]);

        let err = wait_until_ready("Storage", &mut child, DEADLINE, async || bail!("down"))
            .await
            .unwrap_err();

        assert!(err.to_string().contains("exited during startup"), "{err}");
    }

    #[tokio::test]
    async fn fails_when_the_deadline_passes() {
        let mut child = spawn("sleep", &["30"]);
        let deadline = Duration::from_millis(200);

        let err = wait_until_ready("Storage", &mut child, deadline, async || bail!("down"))
            .await
            .unwrap_err();

        assert!(err.to_string().contains("was not ready"), "{err}");
    }
}
