use std::env::current_exe;
use std::fs::{File, create_dir_all};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use std::os::unix::process::CommandExt;

use anyhow::{Context, Result, bail};
use tokio::time::sleep;

use crate::process::pid_file;

const READINESS_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Runs the hub in the background, and returns its PID once it's ready.
///
/// Needs no deadline: the hub exits by itself if a component takes too long.
pub async fn spawn_hub(home: &Path) -> Result<u32> {
    if let Some(pid) = pid_file::running_pid(home)? {
        bail!("wasmq is already running (PID {pid}). Use `wasmq stop` to stop it.");
    }

    let log_path = log_path(home);
    let mut hub = spawn(home, &log_path)?;
    let pid = hub.id();

    while !pid_file::is_ready(home, pid) {
        if let Some(status) = hub.try_wait()? {
            bail!(
                "wasmq exited during startup: {status}. See {}",
                log_path.display()
            );
        }

        sleep(READINESS_POLL_INTERVAL).await;
    }

    Ok(pid)
}

pub fn log_path(home: &Path) -> PathBuf {
    home.join("logs").join("wasmq.log")
}

fn spawn(home: &Path, log_path: &Path) -> Result<Child> {
    if let Some(dir) = log_path.parent() {
        create_dir_all(dir)?;
    }

    let log = File::options()
        .create(true)
        .append(true)
        .open(log_path)
        .with_context(|| format!("Failed to open {}", log_path.display()))?;
    let mut command = Command::new(current_exe()?);

    command
        .arg("run")
        .current_dir(home)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);

    // SAFETY: `setsid` is async-signal-safe, and the closure doesn't allocate
    unsafe {
        // A new session has no terminal, so closing the current one, or pressing
        // Ctrl+C on it, doesn't reach the hub
        command.pre_exec(|| {
            rustix::process::setsid()?;
            Ok(())
        });
    }

    command.spawn().context("Failed to start wasmq")
}
