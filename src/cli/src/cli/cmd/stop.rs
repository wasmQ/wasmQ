use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process};
use tokio::time::{Instant, sleep};

use crate::process::pid_file::running_pid;
use crate::utils::wasmq_home;

const STOP_TIMEOUT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Parser)]
pub struct StopOpt {}

impl StopOpt {
    pub async fn exec(&self) -> Result<()> {
        let home = wasmq_home()?;
        let Some(pid) = running_pid(&home)? else {
            println!("wasmq is not running");
            return Ok(());
        };
        let raw_pid = i32::try_from(pid)
            .ok()
            .and_then(Pid::from_raw)
            .with_context(|| format!("Invalid PID {pid}"))?;

        match kill_process(raw_pid, Signal::TERM) {
            // It may exit right before the signal is sent
            Ok(()) | Err(Errno::SRCH) => {}
            Err(err) => return Err(err).with_context(|| format!("Failed to stop PID {pid}")),
        }

        let deadline = Instant::now() + STOP_TIMEOUT;

        while running_pid(&home)? == Some(pid) {
            if Instant::now() >= deadline {
                bail!("wasmq (PID {pid}) is still running after {STOP_TIMEOUT:?}");
            }

            sleep(POLL_INTERVAL).await;
        }

        println!("wasmq stopped (PID {pid})");

        Ok(())
    }
}
