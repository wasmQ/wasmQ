use std::env::current_exe;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tempfile::TempDir;
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};
use tracing::debug;

use wasmq_config::Config;
use wasmq_ipc::channel::IpcServer;
use wasmq_ipc::protocol::{Message, MessagePayload, ProcessType};

use crate::transport::make_transport;

pub const IPC_SENDER_HUB: ProcessType = ProcessType::Hub;

/// How long each component has to reply to its first ping
const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
const READINESS_POLL_INTERVAL: Duration = Duration::from_millis(50);

pub struct Hub {
    config: Config,
    ipc: Arc<IpcServer>,
    config_path: PathBuf,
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

        let transport = make_transport(config.clone(), IPC_SENDER_HUB).await?;
        let ipc = IpcServer::new(IPC_SENDER_HUB, transport);
        let ipc = Arc::new(ipc);

        Ok(Self {
            config,
            ipc,
            config_path,
            session_dir,
        })
    }

    #[inline]
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Spawns every component and waits for each one to be ready.
    ///
    /// Order matters: the Scheduler queries Storage and dispatches overdue jobs
    /// as soon as it starts, so it goes last.
    ///
    /// Children are killed when their handle is dropped, so a failed startup
    /// doesn't leave orphans behind.
    pub async fn spawn_processes(&mut self) -> Result<Vec<Child>> {
        let mut storage = self.spawn_component(&["storage"])?;
        self.wait_for_component(ProcessType::Storage, &mut storage)
            .await?;

        let mut child_processes = vec![storage];
        let mut executors = Vec::new();

        for id in 0..self.config.executors.count {
            executors.push(self.spawn_component(&["executor", "--id", &id.to_string()])?);
        }

        for (id, executor) in executors.iter_mut().enumerate() {
            self.wait_for_component(ProcessType::Executor(id), executor)
                .await?;
        }

        child_processes.append(&mut executors);

        let mut scheduler = self.spawn_component(&["scheduler"])?;
        self.wait_for_component(ProcessType::Scheduler, &mut scheduler)
            .await?;
        child_processes.push(scheduler);

        Ok(child_processes)
    }

    fn spawn_component(&self, args: &[&str]) -> Result<Child> {
        let child = Command::new(current_exe()?)
            .arg("component")
            .args(args)
            .arg("--config")
            .arg(&self.config_path)
            .kill_on_drop(true)
            .spawn()?;

        Ok(child)
    }

    async fn wait_for_component(&self, component: ProcessType, child: &mut Child) -> Result<()> {
        wait_until_ready(&self.ipc, component, child, STARTUP_TIMEOUT).await?;
        debug!("✓ {component:?}");

        Ok(())
    }

    pub fn ipc(&self) -> Arc<IpcServer> {
        Arc::clone(&self.ipc)
    }
}

/// Pings `component` until it replies.
///
/// Fails if `child` exits first or if there is no reply within `deadline`.
async fn wait_until_ready(
    ipc: &IpcServer,
    component: ProcessType,
    child: &mut Child,
    deadline: Duration,
) -> Result<()> {
    let ping = async {
        // Fails while the component has not bound its socket yet
        while let Err(err) = ipc
            .request(Message::new(
                IPC_SENDER_HUB,
                component,
                MessagePayload::Ping,
            ))
            .await
        {
            debug!(?err, "{component:?} is not ready yet");
            sleep(READINESS_POLL_INTERVAL).await;
        }
    };

    tokio::select! {
        status = child.wait() => bail!("{component:?} exited during startup: {}", status?),
        result = timeout(deadline, ping) => {
            result.with_context(|| format!("{component:?} was not ready after {deadline:?}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use wasmq_ipc::transport::Transport;
    use wasmq_ipc::transport::unix_socket::UnixSocketTransport;

    use super::*;

    async fn make_ipc(base_path: &Path) -> IpcServer {
        let transport = UnixSocketTransport::new(base_path.into(), IPC_SENDER_HUB)
            .await
            .expect("hub transport");
        IpcServer::new(IPC_SENDER_HUB, Box::new(transport))
    }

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
        let ipc = make_ipc(dir.path()).await;
        let mut child = spawn("sleep", &["30"]);
        let base_path = dir.path().to_path_buf();

        tokio::spawn(async move {
            // Well past the ~30ms the transport spends retrying a connection
            sleep(Duration::from_millis(500)).await;
            let storage = UnixSocketTransport::new(base_path, ProcessType::Storage)
                .await
                .unwrap();
            let ping = storage.recv().await.unwrap();
            let mut pong = Message::new(ProcessType::Storage, ping.from, MessagePayload::Pong);
            pong.reply_to(ping.id);
            storage.send(pong).await.unwrap();
        });

        wait_until_ready(
            &ipc,
            ProcessType::Storage,
            &mut child,
            Duration::from_secs(10),
        )
        .await
        .expect("component should become ready");
    }

    #[tokio::test]
    async fn fails_when_the_component_exits() {
        let dir = TempDir::new().unwrap();
        let ipc = make_ipc(dir.path()).await;
        let mut child = spawn("false", &[]);

        let err = wait_until_ready(
            &ipc,
            ProcessType::Storage,
            &mut child,
            Duration::from_secs(10),
        )
        .await
        .unwrap_err();

        assert!(err.to_string().contains("exited during startup"), "{err}");
    }

    #[tokio::test]
    async fn fails_when_the_deadline_passes() {
        let dir = TempDir::new().unwrap();
        let ipc = make_ipc(dir.path()).await;
        let mut child = spawn("sleep", &["30"]);

        let err = wait_until_ready(
            &ipc,
            ProcessType::Storage,
            &mut child,
            Duration::from_millis(200),
        )
        .await
        .unwrap_err();

        assert!(err.to_string().contains("was not ready"), "{err}");
    }
}
