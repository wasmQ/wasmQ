pub mod component;
pub mod job;
pub mod run;
pub mod status;
pub mod stop;
pub mod task;

use anyhow::Result;
use clap::Parser;

use crate::cli::cmd::component::ComponentCmd;
use crate::cli::cmd::job::JobCmd;
use crate::cli::cmd::run::RunOpt;
use crate::cli::cmd::status::StatusOpt;
use crate::cli::cmd::stop::StopOpt;
use crate::cli::cmd::task::TaskCmd;

#[derive(Debug, Parser)]
pub enum Cmd {
    #[clap(subcommand, hide = true)]
    Component(ComponentCmd),
    /// Job management
    #[clap(subcommand)]
    Job(JobCmd),
    /// Runs an instance of wasmq's Hub
    Run(RunOpt),
    /// Shows whether wasmq is running and healthy
    Status(StatusOpt),
    /// Stops the running instance of wasmq
    Stop(StopOpt),
    /// Task management and development
    #[clap(subcommand)]
    Task(TaskCmd),
}

impl Cmd {
    pub async fn exec(&self) -> Result<()> {
        match &self {
            Cmd::Component(cmd) => cmd.exec().await,
            Cmd::Job(cmd) => cmd.exec().await,
            Cmd::Run(cmd) => cmd.exec().await,
            Cmd::Status(cmd) => cmd.exec().await,
            Cmd::Stop(cmd) => cmd.exec().await,
            Cmd::Task(cmd) => cmd.exec().await,
        }
    }
}
