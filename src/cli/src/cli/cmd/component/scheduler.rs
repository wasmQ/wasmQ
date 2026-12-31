use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;

use tracing::debug;
use wasmq_config::Config;

use crate::process::scheduler;
use crate::transport::socket_dir;

#[derive(Debug, Parser)]
pub struct SchedulerSpawnOpt {
    #[clap(long, short)]
    config: PathBuf,
}

impl SchedulerSpawnOpt {
    pub async fn exec(&self) -> Result<()> {
        let config = Config::from_file(&self.config)?;

        debug!("Starting scheduler process…");
        scheduler::run(socket_dir(&config)).await
    }
}
