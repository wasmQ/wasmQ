mod executor;
mod scheduler;
mod storage;

use std::io::{copy, sink, stdin};
use std::process::exit;
use std::thread;

use anyhow::Result;
use clap::Parser;

use crate::cli::cmd::component::executor::ExecutorSpawnOpt;
use crate::cli::cmd::component::scheduler::SchedulerSpawnOpt;
use crate::cli::cmd::component::storage::StorageSpawnOpt;

#[derive(Debug, Parser)]
pub enum ComponentCmd {
    Executor(ExecutorSpawnOpt),
    Storage(StorageSpawnOpt),
    Scheduler(SchedulerSpawnOpt),
}

impl ComponentCmd {
    pub async fn exec(&self) -> Result<()> {
        exit_with_hub();

        match &self {
            ComponentCmd::Executor(cmd) => cmd.exec().await,
            ComponentCmd::Storage(cmd) => cmd.exec().await,
            ComponentCmd::Scheduler(cmd) => cmd.exec().await,
        }
    }
}

/// Exits once stdin is closed, which happens when the hub ends for any reason.
///
/// Uses a plain thread because Tokio waits for blocking reads on shutdown.
fn exit_with_hub() {
    thread::spawn(|| {
        let _ = copy(&mut stdin(), &mut sink());
        exit(0);
    });
}
