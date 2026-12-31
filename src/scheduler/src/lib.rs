mod executors;

use std::collections::BinaryHeap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use tokio::sync::Mutex;
use tokio::sync::mpsc::OwnedPermit;
use tokio::time::{interval, sleep};
use tokio_stream::wrappers::{ReceiverStream, UnixListenerStream};
use tonic::transport::Server;
use tonic::{Request, Response, Status};
use tracing::{debug, error, warn};

use wasmq::proto::job::{Job, JobQuery, JobStatus};
use wasmq_ipc::client::StorageClient;
use wasmq_ipc::proto::scheduler_service_server::{SchedulerService, SchedulerServiceServer};
use wasmq_ipc::proto::{
    ListExecutorsRequest, ListExecutorsResponse, SubscribeRequest, SubscribeResponse,
};

use crate::executors::{Assignment, Executors};

const CHECK_INTERVAL: Duration = Duration::from_secs(10);
const LOOKAHEAD_WINDOW: Duration = Duration::from_mins(5);
const PERIODIC_RELOAD: Duration = Duration::from_secs(30);
const SLEEP_INTERVAL: Duration = Duration::from_secs(1);
const MAX_JOBS_PER_BATCH: usize = 10;

pub struct Scheduler {
    storage: StorageClient,
    executors: Arc<Executors>,
    queue: Mutex<BinaryHeap<Job>>,
}

impl Scheduler {
    pub fn new(storage: StorageClient) -> Self {
        Self {
            storage,
            executors: Arc::new(Executors::default()),
            queue: Mutex::new(BinaryHeap::new()),
        }
    }

    /// Serves [`SchedulerService`] on `incoming` and dispatches jobs as they are due
    pub async fn run(&self, incoming: UnixListenerStream) -> Result<()> {
        let service = SchedulerServiceServer::new(Service {
            executors: Arc::clone(&self.executors),
        });
        let server = Server::builder()
            .add_service(service)
            .serve_with_incoming(incoming);

        tokio::select! {
            result = server => result.context("Scheduler server failed"),
            result = self.scheduler() => result.context("Scheduler clock failed"),
            result = self.periodic_reload() => result.context("Periodic reload failed"),
        }
    }

    async fn scheduler(&self) -> Result<()> {
        // preload jobs on startup into our queue
        self.load_scheduled_jobs().await?;

        loop {
            let mut queue = self.queue.lock().await;
            let job = match queue.peek() {
                Some(job) => job.clone(),
                None => {
                    drop(queue);
                    sleep(CHECK_INTERVAL).await;
                    self.load_scheduled_jobs().await?;
                    continue;
                }
            };
            let now = SystemTime::now();
            let time_until_job = match job.scheduled_at.duration_since(now) {
                Ok(duration) => duration,
                Err(_) => {
                    // Leave the job in the queue until an executor can take it
                    let Some((executor_id, slot)) = self.executors.reserve() else {
                        drop(queue);
                        sleep(SLEEP_INTERVAL).await;
                        continue;
                    };

                    if let Some(job) = queue.pop() {
                        drop(queue);
                        debug!("Executing overdue job: {:?}", job.id);
                        if let Err(err) = self.dispatch_job(job, executor_id, slot).await {
                            warn!(?err, "Failed to dispatch job");
                        }
                    }

                    continue;
                }
            };

            drop(queue);

            let sleep_duration = time_until_job.min(CHECK_INTERVAL);
            let sleep_duration = sleep_duration.max(SLEEP_INTERVAL);
            sleep(sleep_duration).await;
        }
    }

    async fn periodic_reload(&self) -> Result<()> {
        let mut interval = interval(PERIODIC_RELOAD);

        loop {
            interval.tick().await;

            if let Err(err) = self.load_scheduled_jobs().await {
                warn!(?err, "Failed to reload jobs from storage");
            }

            if let Err(err) = self.load_failed_jobs().await {
                warn!(?err, "Failed to reload failed jobs from storage");
            }
        }
    }

    /// Fetches upcoming jobs from Storage and loads them into the queue
    async fn load_scheduled_jobs(&self) -> Result<()> {
        let now = SystemTime::now();
        let future = now + LOOKAHEAD_WINDOW;
        let query = JobQuery {
            status: Some(JobStatus::Scheduled),
            max_time: Some(future),
            min_time: None,
            limit: Some(MAX_JOBS_PER_BATCH),
            retryable: false,
        };

        match self.storage.query_jobs(query).await {
            Ok(jobs) => {
                let mut queue = self.queue.lock().await;

                for job in jobs {
                    if queue.iter().any(|j| j.id == job.id) {
                        continue;
                    }

                    queue.push(job);
                }
            }
            Err(err) => {
                error!(?err, "Failed to load (scheduled) jobs from Storage");
            }
        }

        Ok(())
    }

    /// Fetches failed jobs with attempts left from Storage and loads them into the queue
    async fn load_failed_jobs(&self) -> Result<()> {
        let query = JobQuery {
            status: Some(JobStatus::Failed),
            max_time: None,
            min_time: None,
            limit: Some(MAX_JOBS_PER_BATCH),
            retryable: true,
        };

        match self.storage.query_jobs(query).await {
            Ok(jobs) => {
                let mut queue = self.queue.lock().await;

                for job in jobs {
                    if queue.iter().any(|j| j.id == job.id) {
                        continue;
                    }

                    queue.push(job);
                }
            }
            Err(err) => {
                error!(?err, "Failed to load (failed) jobs from Storage");
            }
        }

        Ok(())
    }

    /// Claims a job and sends it to the executor which `slot` belongs to.
    ///
    /// The job is only sent once Storage confirms the claim. A refused claim
    /// means the job is already taken, finished or out of attempts, so it is
    /// skipped.
    async fn dispatch_job(
        &self,
        job: Job,
        executor_id: u32,
        slot: OwnedPermit<Assignment>,
    ) -> Result<()> {
        let job_id = job.id;
        let claimed_by = format!("scheduler-executor-{}", executor_id);

        let Some(job) = self.storage.claim_job(job_id, claimed_by).await? else {
            debug!(%job_id, "Claim refused, skipping job");
            return Ok(());
        };

        let subscription = slot.send(Ok(SubscribeResponse {
            job: Some(job.into()),
        }));

        if subscription.is_closed() {
            // The executor left while the job was being claimed
            self.storage.release_job(job_id).await?;
            bail!("Executor {executor_id} disconnected before receiving job {job_id}");
        }

        Ok(())
    }
}

struct Service {
    executors: Arc<Executors>,
}

#[tonic::async_trait]
impl SchedulerService for Service {
    type SubscribeStream = ReceiverStream<Assignment>;

    async fn subscribe(
        &self,
        request: Request<SubscribeRequest>,
    ) -> Result<Response<Self::SubscribeStream>, Status> {
        let id = request.into_inner().executor_id;
        let jobs = self.executors.subscribe(id).ok_or_else(|| {
            Status::already_exists(format!("Executor {id} is already subscribed"))
        })?;

        debug!(%id, "Executor subscribed");

        Ok(Response::new(ReceiverStream::new(jobs)))
    }

    async fn list_executors(
        &self,
        _: Request<ListExecutorsRequest>,
    ) -> Result<Response<ListExecutorsResponse>, Status> {
        Ok(Response::new(ListExecutorsResponse {
            executor_ids: self.executors.ids(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;
    use tempfile::TempDir;
    use tokio::time::timeout;

    use wasmq_ipc::client::SchedulerClient;
    use wasmq_ipc::transport::{self, listen};
    use wasmq_storage::Storage;

    use super::*;

    async fn serve_storage(dir: &Path) -> StorageClient {
        let storage = Storage::new(dir.into()).await.unwrap();
        let incoming = listen(dir, transport::Server::Storage).unwrap();
        tokio::spawn(storage.run(incoming));

        StorageClient::new(dir).unwrap()
    }

    async fn store_job(storage: &StorageClient) -> Job {
        let task = "test/my-task@0.1.0".parse().unwrap();
        let job = Job::new("test-job".into(), json!({}), SystemTime::now(), task).unwrap();
        storage.store_job(job).await.unwrap()
    }

    async fn status(storage: &StorageClient, job: &Job) -> JobStatus {
        let query = JobQuery {
            status: None,
            min_time: None,
            max_time: None,
            limit: None,
            retryable: false,
        };
        let jobs = storage.query_jobs(query).await.unwrap();
        let job = jobs.into_iter().find(|j| j.id == job.id).unwrap();
        job.status
    }

    #[tokio::test]
    async fn streams_claimed_jobs_to_subscribers() {
        let dir = TempDir::new().unwrap();
        let storage = serve_storage(dir.path()).await;
        let job = store_job(&storage).await;
        let scheduler = Scheduler::new(storage.clone());
        let incoming = listen(dir.path(), transport::Server::Scheduler).unwrap();
        tokio::spawn(async move { scheduler.run(incoming).await });

        let client = SchedulerClient::new(dir.path()).unwrap();
        assert!(client.list_executors().await.unwrap().is_empty());

        // The job is due but must wait, unclaimed, for an executor
        sleep(Duration::from_millis(200)).await;
        assert_eq!(status(&storage, &job).await, JobStatus::Scheduled);

        let mut jobs = client.subscribe(7).await.unwrap();
        assert_eq!(client.list_executors().await.unwrap(), [7]);
        assert!(client.subscribe(7).await.is_err(), "id is in use");

        let received = timeout(Duration::from_secs(10), jobs.next())
            .await
            .expect("job should arrive")
            .unwrap()
            .unwrap();
        assert_eq!(received.id, job.id);
        assert_eq!(received.status, JobStatus::Claimed);

        drop(jobs);
        timeout(Duration::from_secs(10), async {
            while !client.list_executors().await.unwrap().is_empty() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("executor should be unregistered");
    }

    #[tokio::test]
    async fn does_not_send_when_claim_is_refused() {
        let dir = TempDir::new().unwrap();
        let storage = serve_storage(dir.path()).await;
        let job = store_job(&storage).await;
        storage.claim_job(job.id, "other".into()).await.unwrap();

        let scheduler = Scheduler::new(storage);
        let mut jobs = scheduler.executors.subscribe(0).unwrap();
        let (id, slot) = scheduler.executors.reserve().unwrap();

        scheduler.dispatch_job(job, id, slot).await.unwrap();
        assert!(jobs.try_recv().is_err());
    }

    #[tokio::test]
    async fn does_not_send_when_claim_fails() {
        let dir = TempDir::new().unwrap();
        let storage = serve_storage(dir.path()).await;
        let job = store_job(&storage).await;

        // Nothing listens here
        let offline = StorageClient::new(&dir.path().join("offline")).unwrap();
        let scheduler = Scheduler::new(offline);
        let mut jobs = scheduler.executors.subscribe(0).unwrap();
        let (id, slot) = scheduler.executors.reserve().unwrap();

        assert!(scheduler.dispatch_job(job, id, slot).await.is_err());
        assert!(jobs.try_recv().is_err());
    }

    #[tokio::test]
    async fn releases_the_claim_when_executor_disconnects() {
        let dir = TempDir::new().unwrap();
        let storage = serve_storage(dir.path()).await;
        let job = store_job(&storage).await;

        let scheduler = Scheduler::new(storage.clone());
        let jobs = scheduler.executors.subscribe(0).unwrap();
        let (id, slot) = scheduler.executors.reserve().unwrap();
        drop(jobs);

        assert!(scheduler.dispatch_job(job.clone(), id, slot).await.is_err());
        assert_eq!(status(&storage, &job).await, JobStatus::Scheduled);
    }
}
