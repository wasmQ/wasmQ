use std::{process::exit, sync::Arc};

use anyhow::Result;
use clap::Parser;

use tracing::error;
use wasmq_config::Config;
use wasmq_repository::TaskRepository;

use crate::process::detach;
use crate::process::hub::Hub;
use crate::process::pid_file::PidFile;
use crate::server::{bind, run_server};
use crate::utils::{shutdown_signal, wasmq_home};

#[derive(Debug, Parser)]
pub struct RunOpt {
    /// Run in the background, and return once wasmq is ready
    #[clap(long, short)]
    detach: bool,
}

impl RunOpt {
    pub async fn exec(&self) -> Result<()> {
        let home = wasmq_home()?;

        if self.detach {
            let pid = detach::spawn_hub(&home).await?;
            println!("wasmq is running (PID {pid})");
            println!("Logs: {}", detach::log_path(&home).display());
            return Ok(());
        }

        // Both must come before spawning components, which replace the sockets
        // of any other instance
        let mut pid_file = PidFile::acquire(&home)?;
        let listener = bind().await?;

        let mut hub = Hub::new(Config::default()).await?;
        let child_processes = hub.spawn_processes().await?;
        let hub = Arc::new(hub);
        let repo = Arc::new(TaskRepository::local().await?);
        let config = Arc::new(hub.config().to_owned());

        pid_file.mark_ready()?;

        tokio::select! {
            Err(err) = run_server(listener, Arc::clone(&config), Arc::clone(&hub), Arc::clone(&repo)) => {
                error!("Server returned an error. {:#?}", err);
            },
            _ = shutdown_signal() => {
                for mut cp in child_processes {
                    if let Err(err) = cp.kill().await {
                        error!("Failed to kill process. {:#?}", err);
                    }
                }

                exit(0);
            },
        }

        Ok(())
    }
}
