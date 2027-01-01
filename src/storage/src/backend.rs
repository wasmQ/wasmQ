pub mod sqlite;

use anyhow::Result;
use async_trait::async_trait;
use ulid::Ulid;

use wasmq::proto::job::{Job, JobQuery, JobResult};

#[async_trait]
pub trait Backend: Send + Sync {
    async fn create_job(&self, job: Job) -> Result<Job>;
    async fn retrieve_jobs(&self, query: JobQuery) -> Result<Vec<Job>>;
    /// Records the outcome of a job. Fails if the job is not currently claimed or running.
    async fn update_job_completed(&self, id: Ulid, result: JobResult) -> Result<()>;
    /// Claims a job. Returns `None` if it's already taken, finished or out of attempts.
    async fn claim_job(&self, job_id: Ulid, claimed_by: String) -> Result<Option<Job>>;
    /// Marks a claimed job as running. Fails if the job is not currently claimed.
    async fn start_job(&self, job_id: Ulid) -> Result<()>;
    /// Returns a claimed job to `scheduled`. Fails if the job is not currently claimed.
    async fn release_job(&self, job_id: Ulid) -> Result<()>;
}
