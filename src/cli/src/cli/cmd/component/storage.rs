use std::env::home_dir;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use tracing::debug;

use wasmq_config::Config;

use crate::process::storage;
use crate::transport::socket_dir;

#[derive(Debug, Parser)]
pub struct StorageSpawnOpt {
    #[clap(long, short)]
    config: PathBuf,
}

impl StorageSpawnOpt {
    pub async fn exec(&self) -> Result<()> {
        let config = Config::from_file(&self.config)?;
        let mut home = home_dir().context("Failed to get home directory")?;
        home.push(".wasmq");

        debug!("Starting storage process…");
        storage::run(socket_dir(&config), home).await
    }
}
