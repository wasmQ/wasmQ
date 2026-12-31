use std::collections::BinaryHeap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, anyhow, bail};
use tokio::sync::Mutex;
use tokio::time::{interval, sleep};
use tracing::{debug, error, warn};
use ulid::Ulid;

use wasmq::proto::job::{Job, JobQuery, JobStatus};
use wasmq_ipc::channel::IpcServer;
use wasmq_ipc::protocol::{Message, MessagePayload, ProcessType};
use wasmq_ipc::transport::Transport;

const IPC_SENDER_SCHEDULER: ProcessType = ProcessType::Scheduler;
const CHECK_INTERVAL: Duration = Duration::from_secs(10);
const LOOKAHEAD_WINDOW: Duration = Duration::from_mins(5);
const PERIODIC_RELOAD: Duration = Duration::from_secs(30);
const SLEEP_INTERVAL: Duration = Duration::from_secs(1);
const MAX_JOBS_PER_BATCH: usize = 10;

pub struct Scheduler {
    ipc: Arc<IpcServer>,
    executor_count: usize,
    current_executor: Mutex<usize>,
    queue: Arc<Mutex<BinaryHeap<Job>>>,
}

impl Scheduler {
    pub async fn new(transport: Box<dyn Transport>, executor_count: usize) -> Result<Self> {
        let ipc = Arc::new(IpcServer::new(IPC_SENDER_SCHEDULER, transport));
        let queue = Arc::new(Mutex::new(BinaryHeap::new()));

        Ok(Self {
            ipc,
            executor_count,
            current_executor: Mutex::new(0),
            queue,
        })
    }

    pub async fn run(&mut self) -> Result<()> {
        tokio::select! {
            Err(err) = self.scheduler() => {
                error!(?err, "Scheduler clock failed.");
            }
            Err(err) = self.message_consumer() => {
                error!(?err, "Scheduler message consumer failed.");
            }
            Err(err) = self.periodic_reload() => {
                error!(?err, "Periodic reload failed.");
            }
        }

        Ok(())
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
                    if let Some(job) = queue.pop() {
                        drop(queue);
                        debug!("Executing overdue job: {:?}", job.id);
                        if let Err(err) = self.dispatch_job(job).await {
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
        let request = Message::new(
            IPC_SENDER_SCHEDULER,
            ProcessType::Storage,
            MessagePayload::QueryJobs(JobQuery {
                status: Some(JobStatus::Scheduled),
                max_time: Some(future),
                min_time: None,
                limit: Some(MAX_JOBS_PER_BATCH),
                retryable: false,
            }),
        );

        match self.ipc.request(request).await {
            Ok(response) => {
                if let MessagePayload::JobsResult(jobs) = response.payload {
                    let mut queue = self.queue.lock().await;

                    for job in jobs {
                        if queue.iter().any(|j| j.id == job.id) {
                            continue;
                        }

                        queue.push(job);
                    }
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
        let request = Message::new(
            IPC_SENDER_SCHEDULER,
            ProcessType::Storage,
            MessagePayload::QueryJobs(JobQuery {
                status: Some(JobStatus::Failed),
                max_time: None,
                min_time: None,
                limit: Some(MAX_JOBS_PER_BATCH),
                retryable: true,
            }),
        );

        match self.ipc.request(request).await {
            Ok(response) => {
                if let MessagePayload::JobsResult(jobs) = response.payload {
                    let mut queue = self.queue.lock().await;

                    for job in jobs {
                        if queue.iter().any(|j| j.id == job.id) {
                            continue;
                        }

                        queue.push(job);
                    }
                }
            }
            Err(err) => {
                error!(?err, "Failed to load (failed) jobs from Storage");
            }
        }

        Ok(())
    }

    /// Dispatch Jobs by performing Round-Robin distribution on available
    /// executor processes and sending a [`Message`] to the next executor.
    ///
    /// The job is only sent once Storage confirms the claim. A refused claim
    /// means the job is already taken, finished or out of attempts, so it is
    /// skipped.
    async fn dispatch_job(&self, job: Job) -> Result<()> {
        let mut current_executor = self.current_executor.lock().await;
        let executor_id = *current_executor;
        *current_executor = (*current_executor + 1) % self.executor_count;
        drop(current_executor);
        let job_id = job.id;
        let claimed_by = format!("scheduler-executor-{}", executor_id);

        let response = self
            .ipc
            .request(Message::new(
                IPC_SENDER_SCHEDULER,
                ProcessType::Storage,
                MessagePayload::ClaimJob {
                    executor_id,
                    job_id,
                    claimed_by,
                },
            ))
            .await
            .with_context(|| format!("Failed to claim job {job_id}"))?;

        let MessagePayload::JobsResult(claimed) = response.payload else {
            bail!("Unexpected response from Storage when claiming job {job_id}");
        };

        let Some(job) = claimed.into_iter().next() else {
            debug!(%job_id, "Claim refused, skipping job");
            return Ok(());
        };

        let msg = Message::new(
            IPC_SENDER_SCHEDULER,
            ProcessType::Executor(executor_id),
            MessagePayload::ExecuteJob(job),
        );

        if let Err(err) = self.ipc.send(msg).await {
            // If dispatch fails, revert job status to `Scheduled`
            self.release_job(job_id).await.with_context(|| {
                format!("Failed to release job {job_id} after dispatch error: {err}")
            })?;
            bail!("Failed to send message to dispatch job via IPC. {:?}", err);
        }

        Ok(())
    }

    /// Gives up the claim on a job so it can be scheduled again
    async fn release_job(&self, job_id: Ulid) -> Result<()> {
        let response = self
            .ipc
            .request(Message::new(
                IPC_SENDER_SCHEDULER,
                ProcessType::Storage,
                MessagePayload::UpdateJobStatus(job_id, JobStatus::Scheduled),
            ))
            .await?;

        match response.payload {
            MessagePayload::JobUpdated(result) => result.map_err(|err| anyhow!(err)),
            _ => bail!("Unexpected response from Storage"),
        }
    }

    async fn message_consumer(&self) -> Result<()> {
        let ipc_clone = Arc::clone(&self.ipc);

        tokio::spawn(async move {
            let _ = ipc_clone.listen().await;
        });

        let rx = self.ipc.receiver().await;
        let mut rx = rx.lock().await;

        while let Some(msg) = rx.recv().await {
            if let Some(response) = self.handle_message(msg.clone()).await {
                let response_msg = Message::new(ProcessType::Storage, msg.from, response)
                    .reply_to(msg.id)
                    .to_owned();

                if let Err(err) = self.ipc.send(response_msg).await {
                    eprintln!(
                        "Error while sending message from Scheduler to IPC. {:#?}",
                        err
                    );
                }
            }
        }

        Ok(())
    }

    async fn handle_message(&self, msg: Message) -> Option<MessagePayload> {
        match msg.payload {
            MessagePayload::Ping => Some(MessagePayload::Pong),
            MessagePayload::Shutdown => Some(MessagePayload::ShutdownAck),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use async_trait::async_trait;
    use serde_json::json;

    use super::*;

    /// Records outgoing messages and plays the role of Storage and Executor
    struct FakeTransport {
        sent: Arc<StdMutex<Vec<MessagePayload>>>,
        /// Response to `ClaimJob`, `None` simulates Storage being unreachable
        claim: Option<Vec<Job>>,
        executor_up: bool,
    }

    #[async_trait]
    impl Transport for FakeTransport {
        async fn send(&self, msg: Message) -> Result<()> {
            self.sent.lock().unwrap().push(msg.payload);

            if !self.executor_up {
                bail!("executor is down");
            }

            Ok(())
        }

        async fn recv(&self) -> Result<Message> {
            std::future::pending().await
        }

        async fn request(&self, msg: Message) -> Result<Message> {
            self.sent.lock().unwrap().push(msg.payload.clone());

            let payload = match msg.payload {
                MessagePayload::ClaimJob { .. } => {
                    MessagePayload::JobsResult(self.claim.clone().context("storage is down")?)
                }
                MessagePayload::UpdateJobStatus(..) => MessagePayload::JobUpdated(Ok(())),
                other => panic!("unexpected request: {other:?}"),
            };

            Ok(Message::new(msg.to, msg.from, payload))
        }

        async fn close(&self) -> Result<()> {
            Ok(())
        }
    }

    fn make_job() -> Job {
        let task = "test/my-task@0.1.0".parse().expect("task identifier");
        Job::new("test-job".into(), json!({}), SystemTime::now(), task).expect("job")
    }

    async fn dispatch(
        job: Job,
        claim: Option<Vec<Job>>,
        executor_up: bool,
    ) -> (Result<()>, Vec<MessagePayload>) {
        let sent = Arc::new(StdMutex::new(Vec::new()));
        let transport = FakeTransport {
            sent: Arc::clone(&sent),
            claim,
            executor_up,
        };
        let scheduler = Scheduler::new(Box::new(transport), 1).await.unwrap();
        let result = scheduler.dispatch_job(job).await;
        let sent = sent.lock().unwrap().clone();

        (result, sent)
    }

    #[tokio::test]
    async fn executes_the_claimed_job() {
        let job = make_job();
        let mut claimed = job.clone();
        claimed.status = JobStatus::Claimed;

        let (result, sent) = dispatch(job, Some(vec![claimed.clone()]), true).await;

        assert!(result.is_ok());
        assert!(matches!(
            sent.as_slice(),
            [MessagePayload::ClaimJob { .. }, MessagePayload::ExecuteJob(job)] if *job == claimed
        ));
    }

    #[tokio::test]
    async fn does_not_execute_when_claim_is_refused() {
        let (result, sent) = dispatch(make_job(), Some(vec![]), true).await;

        assert!(result.is_ok());
        assert!(matches!(sent.as_slice(), [MessagePayload::ClaimJob { .. }]));
    }

    #[tokio::test]
    async fn does_not_execute_when_claim_fails() {
        let (result, sent) = dispatch(make_job(), None, true).await;

        assert!(result.is_err());
        assert!(matches!(sent.as_slice(), [MessagePayload::ClaimJob { .. }]));
    }

    #[tokio::test]
    async fn releases_the_claim_when_executor_is_unreachable() {
        let job = make_job();
        let id = job.id;

        let (result, sent) = dispatch(job.clone(), Some(vec![job]), false).await;

        assert!(result.is_err());
        assert!(matches!(
            sent.as_slice(),
            [
                MessagePayload::ClaimJob { .. },
                MessagePayload::ExecuteJob(_),
                MessagePayload::UpdateJobStatus(released, JobStatus::Scheduled),
            ] if *released == id
        ));
    }
}
