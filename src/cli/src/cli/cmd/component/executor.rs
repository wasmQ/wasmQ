use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;

use tracing::debug;
use wasmq_config::Config;

use crate::process::executor::ExecutorProcess;
use crate::transport::socket_dir;

#[derive(Debug, Parser)]
pub struct ExecutorSpawnOpt {
    #[clap(long, short)]
    config: PathBuf,
    #[clap(long, short)]
    id: u32,
}

impl ExecutorSpawnOpt {
    pub async fn exec(&self) -> Result<()> {
        let config = Config::from_file(&self.config)?;
        let executor = ExecutorProcess::new(socket_dir(&config), self.id).await?;

        debug!(id=%self.id, "Starting executor process…");
        executor.run().await
    }
}
