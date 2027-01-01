//! Clients which expose wasmq's domain types instead of the generated ones

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use tonic::transport::Channel;
use tonic::{Status, Streaming};
use ulid::Ulid;

use wasmq::proto::job::{Job, JobQuery, JobResult, JobTelemetry};

use crate::MAX_MESSAGE_SIZE;
use crate::proto::scheduler_service_client::SchedulerServiceClient;
use crate::proto::storage_service_client::StorageServiceClient;
use crate::proto::{
    ClaimJobRequest, CompleteJobRequest, GetTelemetryRequest, ListExecutorsRequest, PingRequest,
    ReleaseJobRequest, StartJobRequest, StoreJobRequest, StoreTelemetryRequest, SubscribeRequest,
    SubscribeResponse,
};
use crate::transport::{Server, connect};

#[derive(Debug, Clone)]
pub struct StorageClient {
    inner: StorageServiceClient<Channel>,
}

impl StorageClient {
    pub fn new(base_path: &Path) -> Result<Self> {
        let channel = connect(base_path, Server::Storage)?;
        let inner = StorageServiceClient::new(channel).max_decoding_message_size(MAX_MESSAGE_SIZE);

        Ok(Self { inner })
    }

    pub async fn ping(&self) -> Result<()> {
        self.inner
            .clone()
            .ping(PingRequest {})
            .await
            .map_err(into_error)?;

        Ok(())
    }

    pub async fn store_job(&self, job: Job) -> Result<Job> {
        let request = StoreJobRequest {
            job: Some(job.into()),
        };
        let response = self
            .inner
            .clone()
            .store_job(request)
            .await
            .map_err(into_error)?;

        response
            .into_inner()
            .job
            .context("Storage did not return the stored job")?
            .try_into()
    }

    pub async fn query_jobs(&self, query: JobQuery) -> Result<Vec<Job>> {
        let response = self
            .inner
            .clone()
            .query_jobs(crate::proto::QueryJobsRequest::from(query))
            .await
            .map_err(into_error)?;

        response
            .into_inner()
            .jobs
            .into_iter()
            .map(Job::try_from)
            .collect()
    }

    /// Returns `None` when the claim is refused
    pub async fn claim_job(&self, job_id: Ulid, claimed_by: String) -> Result<Option<Job>> {
        let request = ClaimJobRequest {
            job_id: job_id.to_string(),
            claimed_by,
        };
        let response = self
            .inner
            .clone()
            .claim_job(request)
            .await
            .map_err(into_error)?;

        response.into_inner().job.map(Job::try_from).transpose()
    }

    pub async fn release_job(&self, job_id: Ulid) -> Result<()> {
        let request = ReleaseJobRequest {
            job_id: job_id.to_string(),
        };
        self.inner
            .clone()
            .release_job(request)
            .await
            .map_err(into_error)?;

        Ok(())
    }

    pub async fn start_job(&self, job_id: Ulid) -> Result<()> {
        let request = StartJobRequest {
            job_id: job_id.to_string(),
        };
        self.inner
            .clone()
            .start_job(request)
            .await
            .map_err(into_error)?;

        Ok(())
    }

    pub async fn complete_job(&self, job_id: Ulid, result: JobResult) -> Result<()> {
        let request = CompleteJobRequest {
            job_id: job_id.to_string(),
            result: Some(result.into()),
        };
        self.inner
            .clone()
            .complete_job(request)
            .await
            .map_err(into_error)?;

        Ok(())
    }
}

impl StorageClient {
    pub async fn store_telemetry(&self, job_id: Ulid, telemetry: &JobTelemetry) -> Result<()> {
        let request = StoreTelemetryRequest {
            job_id: job_id.to_string(),
            telemetry_json: serde_json::to_string(telemetry)?,
        };
        self.inner
            .clone()
            .store_telemetry(request)
            .await
            .map_err(into_error)?;

        Ok(())
    }

    /// Returns `None` if the job never ran
    pub async fn get_telemetry(&self, job_id: Ulid) -> Result<Option<JobTelemetry>> {
        let request = GetTelemetryRequest {
            job_id: job_id.to_string(),
        };
        let response = self
            .inner
            .clone()
            .get_telemetry(request)
            .await
            .map_err(into_error)?;

        response
            .into_inner()
            .telemetry_json
            .map(|json| serde_json::from_str(&json).context("Invalid telemetry"))
            .transpose()
    }
}

#[derive(Debug, Clone)]
pub struct SchedulerClient {
    inner: SchedulerServiceClient<Channel>,
}

impl SchedulerClient {
    pub fn new(base_path: &Path) -> Result<Self> {
        let channel = connect(base_path, Server::Scheduler)?;
        let inner =
            SchedulerServiceClient::new(channel).max_decoding_message_size(MAX_MESSAGE_SIZE);

        Ok(Self { inner })
    }

    /// Registers an executor for as long as the returned stream is kept
    pub async fn subscribe(&self, executor_id: u32) -> Result<JobStream> {
        let response = self
            .inner
            .clone()
            .subscribe(SubscribeRequest { executor_id })
            .await
            .map_err(into_error)?;

        Ok(JobStream {
            inner: response.into_inner(),
        })
    }

    pub async fn list_executors(&self) -> Result<Vec<u32>> {
        let response = self
            .inner
            .clone()
            .list_executors(ListExecutorsRequest {})
            .await
            .map_err(into_error)?;

        Ok(response.into_inner().executor_ids)
    }
}

/// Jobs assigned to an executor
pub struct JobStream {
    inner: Streaming<SubscribeResponse>,
}

impl JobStream {
    /// Waits for the next job. Returns `None` when the Scheduler closes the stream.
    pub async fn next(&mut self) -> Result<Option<Job>> {
        let Some(response) = self.inner.message().await.map_err(into_error)? else {
            return Ok(None);
        };

        response
            .job
            .context("Scheduler sent no job")?
            .try_into()
            .map(Some)
    }
}

/// `Status` prints its metadata too, which is noise in logs and API responses
fn into_error(status: Status) -> anyhow::Error {
    anyhow!("{} ({:?})", status.message(), status.code())
}
