pub mod component;
pub mod job;
pub mod network;
pub mod run;
pub mod secret;
pub mod status;
pub mod stop;
pub mod task;
pub mod ui;

use anyhow::Result;
use clap::Parser;

use crate::cli::cmd::component::ComponentCmd;
use crate::cli::cmd::job::JobCmd;
use crate::cli::cmd::network::NetworkCmd;
use crate::cli::cmd::run::RunOpt;
use crate::cli::cmd::secret::SecretCmd;
use crate::cli::cmd::status::StatusOpt;
use crate::cli::cmd::stop::StopOpt;
use crate::cli::cmd::task::TaskCmd;
use crate::cli::cmd::ui::UiOpt;

#[derive(Debug, Parser)]
pub enum Cmd {
    #[clap(subcommand, hide = true)]
    Component(ComponentCmd),
    /// Job management
    #[clap(subcommand)]
    Job(JobCmd),
    /// Which Tasks may open TCP connections
    #[clap(subcommand)]
    Network(NetworkCmd),
    /// Runs an instance of wasmq's Hub
    Run(RunOpt),
    /// Secrets which Jobs can refer to by name
    #[clap(subcommand)]
    Secret(SecretCmd),
    /// Shows whether wasmq is running and healthy
    Status(StatusOpt),
    /// Stops the running instance of wasmq
    Stop(StopOpt),
    /// Task management and development
    #[clap(subcommand)]
    Task(TaskCmd),
    /// Terminal UI to browse Jobs
    Ui(UiOpt),
}

impl Cmd {
    pub async fn exec(&self) -> Result<()> {
        match &self {
            Cmd::Component(cmd) => cmd.exec().await,
            Cmd::Job(cmd) => cmd.exec().await,
            Cmd::Network(cmd) => cmd.exec().await,
            Cmd::Run(cmd) => cmd.exec().await,
            Cmd::Secret(cmd) => cmd.exec().await,
            Cmd::Status(cmd) => cmd.exec().await,
            Cmd::Stop(cmd) => cmd.exec().await,
            Cmd::Task(cmd) => cmd.exec().await,
            Cmd::Ui(cmd) => cmd.exec().await,
        }
    }
}
