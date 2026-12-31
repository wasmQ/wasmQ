use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use tracing::debug;

use wasmq_config::Config;

use crate::process::storage;
use crate::transport::socket_dir;
use crate::utils::wasmq_home;

#[derive(Debug, Parser)]
pub struct StorageSpawnOpt {
    #[clap(long, short)]
    config: PathBuf,
}

impl StorageSpawnOpt {
    pub async fn exec(&self) -> Result<()> {
        let config = Config::from_file(&self.config)?;
        let home = wasmq_home()?;

        debug!("Starting storage process…");
        storage::run(socket_dir(&config), home).await
    }
}
