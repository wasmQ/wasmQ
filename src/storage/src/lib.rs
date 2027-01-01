mod backend;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use tokio_stream::wrappers::UnixListenerStream;
use tonic::transport::Server;
use tonic::{Request, Response, Status};
use ulid::Ulid;

use wasmq::proto::job::{Job, JobQuery, JobResult};
use wasmq_ipc::MAX_MESSAGE_SIZE;
use wasmq_ipc::proto::storage_service_server::{StorageService, StorageServiceServer};
use wasmq_ipc::proto::{
    ClaimJobRequest, ClaimJobResponse, CompleteJobRequest, CompleteJobResponse,
    GetTelemetryRequest, GetTelemetryResponse, PingRequest, PingResponse, QueryJobsRequest,
    QueryJobsResponse, ReleaseJobRequest, ReleaseJobResponse, StartJobRequest, StartJobResponse,
    StoreJobRequest, StoreJobResponse, StoreTelemetryRequest, StoreTelemetryResponse,
};

use crate::backend::Backend;
use crate::backend::sqlite::SqliteBackend;

pub struct Storage {
    backend: Arc<dyn Backend>,
}

impl Storage {
    pub async fn new(home: PathBuf) -> Result<Self> {
        let home = home.join("storage.sqlite");
        let backend = Arc::new(SqliteBackend::new(home.to_str().unwrap()).await?);

        Ok(Self { backend })
    }

    /// Serves [`StorageService`] on `incoming`
    pub async fn run(self, incoming: UnixListenerStream) -> Result<()> {
        let service = StorageServiceServer::new(self).max_decoding_message_size(MAX_MESSAGE_SIZE);

        Server::builder()
            .add_service(service)
            .serve_with_incoming(incoming)
            .await?;

        Ok(())
    }
}

#[tonic::async_trait]
impl StorageService for Storage {
    async fn ping(&self, _: Request<PingRequest>) -> Result<Response<PingResponse>, Status> {
        Ok(Response::new(PingResponse {}))
    }

    async fn store_job(
        &self,
        request: Request<StoreJobRequest>,
    ) -> Result<Response<StoreJobResponse>, Status> {
        let job: Job = required(request.into_inner().job, "job")?;
        let id = job.id;
        let job = self
            .backend
            .create_job(job)
            .await
            .map_err(|err| Status::internal(format!("Failed to store job {id}: {err}")))?;

        Ok(Response::new(StoreJobResponse {
            job: Some(job.into()),
        }))
    }

    async fn query_jobs(
        &self,
        request: Request<QueryJobsRequest>,
    ) -> Result<Response<QueryJobsResponse>, Status> {
        let query = JobQuery::try_from(request.into_inner()).map_err(invalid_argument)?;
        let jobs = self
            .backend
            .retrieve_jobs(query)
            .await
            .map_err(|err| Status::internal(format!("Failed to query jobs: {err}")))?;

        Ok(Response::new(QueryJobsResponse {
            jobs: jobs.into_iter().map(Into::into).collect(),
        }))
    }

    async fn claim_job(
        &self,
        request: Request<ClaimJobRequest>,
    ) -> Result<Response<ClaimJobResponse>, Status> {
        let request = request.into_inner();
        let id = parse_id(&request.job_id)?;
        let job = self
            .backend
            .claim_job(id, request.claimed_by)
            .await
            .map_err(|err| Status::internal(format!("Failed to claim job {id}: {err}")))?;

        Ok(Response::new(ClaimJobResponse {
            job: job.map(Into::into),
        }))
    }

    async fn release_job(
        &self,
        request: Request<ReleaseJobRequest>,
    ) -> Result<Response<ReleaseJobResponse>, Status> {
        let id = parse_id(&request.into_inner().job_id)?;

        self.backend
            .release_job(id)
            .await
            .map_err(|err| Status::internal(format!("Failed to release job {id}: {err}")))?;

        Ok(Response::new(ReleaseJobResponse {}))
    }

    async fn start_job(
        &self,
        request: Request<StartJobRequest>,
    ) -> Result<Response<StartJobResponse>, Status> {
        let id = parse_id(&request.into_inner().job_id)?;

        self.backend
            .start_job(id)
            .await
            .map_err(|err| Status::internal(format!("Failed to start job {id}: {err}")))?;

        Ok(Response::new(StartJobResponse {}))
    }

    async fn complete_job(
        &self,
        request: Request<CompleteJobRequest>,
    ) -> Result<Response<CompleteJobResponse>, Status> {
        let request = request.into_inner();
        let id = parse_id(&request.job_id)?;
        let result: JobResult = required(request.result, "result")?;

        self.backend
            .update_job_completed(id, result)
            .await
            .map_err(|err| {
                Status::internal(format!(
                    "Failed to update completion status for job {id}: {err}"
                ))
            })?;

        Ok(Response::new(CompleteJobResponse {}))
    }

    async fn store_telemetry(
        &self,
        request: Request<StoreTelemetryRequest>,
    ) -> Result<Response<StoreTelemetryResponse>, Status> {
        let request = request.into_inner();
        let id = parse_id(&request.job_id)?;

        self.backend
            .store_telemetry(id, request.telemetry_json)
            .await
            .map_err(|err| {
                Status::internal(format!("Failed to store telemetry of job {id}: {err}"))
            })?;

        Ok(Response::new(StoreTelemetryResponse {}))
    }

    async fn get_telemetry(
        &self,
        request: Request<GetTelemetryRequest>,
    ) -> Result<Response<GetTelemetryResponse>, Status> {
        let id = parse_id(&request.into_inner().job_id)?;
        let telemetry_json = self.backend.find_telemetry(id).await.map_err(|err| {
            Status::internal(format!("Failed to find telemetry of job {id}: {err}"))
        })?;

        Ok(Response::new(GetTelemetryResponse { telemetry_json }))
    }
}

fn invalid_argument(err: anyhow::Error) -> Status {
    Status::invalid_argument(format!("{err:#}"))
}

fn parse_id(id: &str) -> Result<Ulid, Status> {
    id.parse()
        .map_err(|err| Status::invalid_argument(format!("Invalid job id: {err}")))
}

fn required<T, U>(value: Option<T>, field: &str) -> Result<U, Status>
where
    U: TryFrom<T, Error = anyhow::Error>,
{
    value
        .ok_or_else(|| Status::invalid_argument(format!("Missing {field}")))?
        .try_into()
        .map_err(invalid_argument)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use serde_json::{Value, json};
    use tempfile::TempDir;
    use tokio::time::timeout;

    use wasmq::proto::job::JobStatus;
    use wasmq_ipc::client::StorageClient;
    use wasmq_ipc::transport::{self, listen};

    use super::*;

    async fn serve() -> (StorageClient, TempDir) {
        let dir = TempDir::new().unwrap();
        let storage = Storage::new(dir.path().into()).await.unwrap();
        let incoming = listen(dir.path(), transport::Server::Storage).unwrap();
        tokio::spawn(storage.run(incoming));

        (StorageClient::new(dir.path()).unwrap(), dir)
    }

    fn make_job(args: Value) -> Job {
        let task = "test/my-task@0.1.0".parse().unwrap();
        Job::new("test-job".into(), args, SystemTime::now(), task).unwrap()
    }

    #[tokio::test]
    async fn job_lifecycle() {
        let (client, _dir) = serve().await;
        let id = client.store_job(make_job(json!({}))).await.unwrap().id;

        let claimed = client.claim_job(id, "a".into()).await.unwrap().unwrap();
        assert_eq!(claimed.status, JobStatus::Claimed);
        assert!(client.claim_job(id, "b".into()).await.unwrap().is_none());

        client.release_job(id).await.unwrap();
        assert!(client.claim_job(id, "b".into()).await.unwrap().is_some());

        let result = JobResult::Success(json!(42));
        client.start_job(id).await.unwrap();
        client.complete_job(id, result.clone()).await.unwrap();
        assert!(client.complete_job(id, result.clone()).await.is_err());

        let jobs = client
            .query_jobs(JobQuery {
                status: Some(JobStatus::Completed),
                min_time: None,
                max_time: None,
                limit: None,
                retryable: false,
            })
            .await
            .unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].id, id);
        assert_eq!(jobs[0].result, Some(result));
    }

    #[tokio::test]
    async fn oversized_job_fails_fast() {
        let (client, _dir) = serve().await;
        let job = make_job(json!("x".repeat(MAX_MESSAGE_SIZE)));

        let result = timeout(Duration::from_secs(10), client.store_job(job)).await;

        assert!(result.expect("must not hang").is_err());
        client.ping().await.expect("Storage must keep working");
    }
}
