mod cli;
mod process;
mod server;
mod transport;
mod utils;

use anyhow::Result;
use clap::Parser;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use wasmq_secret::RedactingWriter;

use crate::cli::Cli;
use crate::cli::cmd::Cmd;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Logs would be drawn over the UI
    if !matches!(cli.cmd, Cmd::Ui(_)) {
        let env_layer =
            EnvFilter::try_from_default_env().or_else(|_| EnvFilter::try_new("wasmq=info"))?;

        tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer().with_writer(|| RedactingWriter(std::io::stdout())),
            )
            .with(env_layer)
            .init();
    }

    cli.exec().await?;

    Ok(())
}
