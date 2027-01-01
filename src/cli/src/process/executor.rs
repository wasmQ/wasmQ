use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use bytes::Bytes;
use tokio::sync::RwLock;
use tokio::time::{MissedTickBehavior, interval, sleep};
use tracing::{debug, error, warn};
use ulid::Ulid;

use wasmq::proto::job::{Job, JobResult};
use wasmq::proto::task::TaskIdentifier;
use wasmq_executor::Executor;
use wasmq_executor::network::NetworkGrants;
use wasmq_executor::probe::Probe;
use wasmq_ipc::client::{SchedulerClient, StorageClient};
use wasmq_repository::TaskRepository;
use wasmq_secret::{AgeFileStore, SecretStore};

use crate::utils::wasmq_home;

const RESUBSCRIBE_INTERVAL: Duration = Duration::from_secs(1);
const TELEMETRY_INTERVAL: Duration = Duration::from_secs(1);

pub struct ExecutorProcess {
    id: u32,
    scheduler: SchedulerClient,
    storage: StorageClient,
    executor: Arc<Executor>,
    repository: TaskRepository,
    secrets: Arc<dyn SecretStore>,
    network: NetworkGrants,
    cache: Arc<RwLock<HashMap<TaskIdentifier, Bytes>>>,
}

impl ExecutorProcess {
    pub async fn new(socket_dir: &Path, id: u32) -> Result<Self> {
        let repository = TaskRepository::local().await?;
        let secrets = Arc::new(AgeFileStore::from_env(wasmq_home()?)?);

        let network = NetworkGrants::new(wasmq_home()?);

        Self::with(socket_dir, id, repository, secrets, network)
    }

    pub(crate) fn with(
        socket_dir: &Path,
        id: u32,
        repository: TaskRepository,
        secrets: Arc<dyn SecretStore>,
        network: NetworkGrants,
    ) -> Result<Self> {
        let cache = Arc::new(RwLock::new(HashMap::new()));
        let executor = Arc::new(Executor::new());
        let scheduler = SchedulerClient::new(socket_dir)?;
        let storage = StorageClient::new(socket_dir)?;

        Ok(Self {
            id,
            scheduler,
            storage,
            executor,
            repository,
            secrets,
            network,
            cache,
        })
    }

    /// Runs the jobs streamed by the Scheduler, subscribing again if the stream ends
    pub async fn run(&self) -> Result<()> {
        loop {
            if let Err(err) = self.consume_jobs().await {
                warn!(?err, "Lost subscription to Scheduler");
            }

            sleep(RESUBSCRIBE_INTERVAL).await;
        }
    }

    async fn consume_jobs(&self) -> Result<()> {
        let mut jobs = self.scheduler.subscribe(self.id).await?;

        while let Some(job) = jobs.next().await? {
            let job_id = job.id;

            if let Err(err) = self.execute(job).await {
                error!(?err, %job_id, "Failed to start job");
            }
        }

        bail!("Scheduler closed the stream");
    }

    /// Load module on-demand with caching
    async fn get_or_load_module(&self, tid: &TaskIdentifier) -> Result<Bytes> {
        {
            let cache = self.cache.read().await;

            if let Some(module) = cache.get(tid) {
                return Ok(module.clone());
            }
        }

        let task_bytes = self
            .repository
            .find(tid)
            .await
            .context(format!("Failed to find Task in repository: {}", tid))?;

        if let Some(wasm) = task_bytes {
            let cached_wasm = {
                let mut cache = self.cache.write().await;
                cache
                    .entry(tid.clone())
                    .or_insert_with(|| wasm.clone())
                    .clone()
            };

            return Ok(cached_wasm);
        }

        bail!("Task not found in repository: {}", tid);
    }

    pub async fn execute(&self, job: Job) -> Result<()> {
        let storage = self.storage.clone();
        let executor = Arc::clone(&self.executor);
        let tid = job.task.clone();
        let exid = self.id;
        let job_id = job.id;
        let task = match self.get_or_load_module(&tid).await {
            Ok(m) => m,
            Err(err) => {
                error!(?err, ?tid, "Failed to load WASM Task");

                let result = JobResult::Failure(format!("Task load failed: {}", err));

                if let Err(err) = storage.complete_job(job_id, result).await {
                    error!(?err, %job_id, "Failed to report job result to Storage");
                }

                bail!("Failed to load module: {}", err);
            }
        };

        let secrets = Arc::clone(&self.secrets);
        let network = self.network.clone();

        tokio::spawn(async move {
            // The Job still runs if this fails: it stays claimed, which accepts a result
            if let Err(err) = storage.start_job(job_id).await {
                warn!(?err, %job_id, "Failed to report job start to Storage");
            }

            debug!(%job_id, %tid, %exid, "Executing Job");

            let probe = Probe::default();
            let run = executor.run_job(task, &job.args, &tid, secrets.as_ref(), &network, &probe);
            tokio::pin!(run);
            // The first tick is immediate, which clears what an earlier attempt left
            let mut ticks = interval(TELEMETRY_INTERVAL);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);

            let result = loop {
                tokio::select! {
                    biased;
                    _ = ticks.tick() => publish(&storage, job_id, &probe).await,
                    result = &mut run => break result,
                }
            };
            // Before completing, so it's there once the Job shows as finished
            publish(&storage, job_id, &probe).await;

            let job_result = match result {
                Ok(output) => JobResult::Success(output),
                Err(err) => {
                    error!(err = %err.details, %job_id, "Job execution failed");
                    JobResult::Failure(err.message)
                }
            };

            if let Err(err) = storage.complete_job(job_id, job_result).await {
                error!(?err, %job_id, "Failed to report job result to Storage");
            }
        });

        Ok(())
    }
}

/// Losing telemetry doesn't fail the Job
async fn publish(storage: &StorageClient, job_id: Ulid, probe: &Probe) {
    if let Err(err) = storage.store_telemetry(job_id, &probe.sample()).await {
        warn!(?err, %job_id, "Failed to store telemetry");
    }
}
