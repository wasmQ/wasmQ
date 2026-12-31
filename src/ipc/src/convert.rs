//! Conversions between wasmq's domain types and the generated ones

use std::time::SystemTime;

use anyhow::{Context, Error, Result, bail, ensure};
use prost_types::Timestamp;
use serde_json::Value;

use wasmq::proto::job::{Job, JobQuery, JobResult, JobStatus};
use wasmq::proto::task::TaskIdentifier;

use crate::proto;

fn into_system_time(timestamp: Option<Timestamp>) -> Result<Option<SystemTime>> {
    timestamp
        .map(SystemTime::try_from)
        .transpose()
        .context("Invalid timestamp")
}

impl From<JobStatus> for proto::JobStatus {
    fn from(status: JobStatus) -> Self {
        match status {
            JobStatus::Claimed => Self::Claimed,
            JobStatus::Pending => Self::Pending,
            JobStatus::Scheduled => Self::Scheduled,
            JobStatus::Running => Self::Running,
            JobStatus::Completed => Self::Completed,
            JobStatus::Failed => Self::Failed,
            JobStatus::Cancelled => Self::Cancelled,
        }
    }
}

impl TryFrom<proto::JobStatus> for JobStatus {
    type Error = Error;

    fn try_from(status: proto::JobStatus) -> Result<Self> {
        Ok(match status {
            proto::JobStatus::Unspecified => bail!("Missing job status"),
            proto::JobStatus::Claimed => Self::Claimed,
            proto::JobStatus::Pending => Self::Pending,
            proto::JobStatus::Scheduled => Self::Scheduled,
            proto::JobStatus::Running => Self::Running,
            proto::JobStatus::Completed => Self::Completed,
            proto::JobStatus::Failed => Self::Failed,
            proto::JobStatus::Cancelled => Self::Cancelled,
        })
    }
}

impl From<JobResult> for proto::JobResult {
    fn from(result: JobResult) -> Self {
        use proto::job_result::Outcome;

        let outcome = match result {
            JobResult::Success(value) => Outcome::SuccessJson(value.to_string()),
            JobResult::Failure(error) => Outcome::Failure(error),
        };

        Self {
            outcome: Some(outcome),
        }
    }
}

impl TryFrom<proto::JobResult> for JobResult {
    type Error = Error;

    fn try_from(result: proto::JobResult) -> Result<Self> {
        use proto::job_result::Outcome;

        Ok(match result.outcome.context("Missing job outcome")? {
            Outcome::SuccessJson(json) => {
                Self::Success(serde_json::from_str(&json).context("Invalid job result")?)
            }
            Outcome::Failure(error) => Self::Failure(error),
        })
    }
}

impl From<TaskIdentifier> for proto::TaskIdentifier {
    fn from(task: TaskIdentifier) -> Self {
        Self {
            namespace: task.namespace,
            name: task.name,
            version: task.version.to_string(),
        }
    }
}

impl TryFrom<proto::TaskIdentifier> for TaskIdentifier {
    type Error = Error;

    fn try_from(task: proto::TaskIdentifier) -> Result<Self> {
        ensure!(
            !task.namespace.is_empty() && !task.name.is_empty(),
            "Task namespace and name cannot be empty"
        );

        Ok(Self {
            namespace: task.namespace,
            name: task.name,
            version: task.version.parse().context("Invalid task version")?,
        })
    }
}

impl From<Job> for proto::Job {
    fn from(job: Job) -> Self {
        Self {
            id: job.id.to_string(),
            name: job.name,
            args_json: job.args.to_string(),
            status: proto::JobStatus::from(job.status).into(),
            scheduled_at: Some(job.scheduled_at.into()),
            task: Some(job.task.into()),
            started_at: job.started_at.map(Into::into),
            completed_at: job.completed_at.map(Into::into),
            errors: job.errors,
            result: job.result.map(Into::into),
            attempts: job.attempts,
            max_attempts: job.max_attempts,
            metadata_json: Value::Object(job.metadata).to_string(),
            claimed_at: job.claimed_at.map(Into::into),
            claimed_by: job.claimed_by,
        }
    }
}

impl TryFrom<proto::Job> for Job {
    type Error = Error;

    fn try_from(job: proto::Job) -> Result<Self> {
        Ok(Self {
            status: job.status().try_into()?,
            id: job.id.parse().context("Invalid job id")?,
            name: job.name,
            args: serde_json::from_str(&job.args_json).context("Invalid job args")?,
            scheduled_at: into_system_time(job.scheduled_at)?.context("Missing scheduled_at")?,
            task: job.task.context("Missing task")?.try_into()?,
            started_at: into_system_time(job.started_at)?,
            completed_at: into_system_time(job.completed_at)?,
            errors: job.errors,
            result: job.result.map(TryInto::try_into).transpose()?,
            attempts: job.attempts,
            max_attempts: job.max_attempts,
            metadata: serde_json::from_str(&job.metadata_json).context("Invalid job metadata")?,
            claimed_at: into_system_time(job.claimed_at)?,
            claimed_by: job.claimed_by,
        })
    }
}

impl From<JobQuery> for proto::QueryJobsRequest {
    fn from(query: JobQuery) -> Self {
        Self {
            status: query
                .status
                .map(|status| proto::JobStatus::from(status).into()),
            min_time: query.min_time.map(Into::into),
            max_time: query.max_time.map(Into::into),
            limit: query.limit.map(|limit| limit as u64),
            retryable: query.retryable,
        }
    }
}

impl TryFrom<proto::QueryJobsRequest> for JobQuery {
    type Error = Error;

    fn try_from(query: proto::QueryJobsRequest) -> Result<Self> {
        Ok(Self {
            status: query
                .status
                .map(|_| query.status().try_into())
                .transpose()?,
            min_time: into_system_time(query.min_time)?,
            max_time: into_system_time(query.max_time)?,
            limit: query.limit.map(usize::try_from).transpose()?,
            retryable: query.retryable,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn job_survives_a_round_trip() {
        let task = "test/my-task@0.1.0".parse().unwrap();
        // 2^53 + 1 is the first integer a double can't represent
        let args = json!({ "big": 9_007_199_254_740_993_u64, "nested": [null, 1.5] });
        let mut job = Job::new("test-job".into(), args, SystemTime::now(), task).unwrap();
        job.status = JobStatus::Failed;
        job.errors = vec!["boom".into()];
        job.result = Some(JobResult::Success(json!({ "ok": true })));
        job.metadata.insert("key".into(), json!("value"));
        job.claimed_at = Some(SystemTime::now());
        job.claimed_by = Some("someone".into());

        let round_trip = Job::try_from(proto::Job::from(job.clone())).unwrap();

        assert_eq!(round_trip, job);
    }

    #[test]
    fn job_without_required_fields_is_rejected() {
        assert!(Job::try_from(proto::Job::default()).is_err());
        assert!(JobResult::try_from(proto::JobResult::default()).is_err());
    }

    #[test]
    fn invalid_task_is_rejected() {
        let task = |namespace: &str, name: &str, version: &str| proto::TaskIdentifier {
            namespace: namespace.into(),
            name: name.into(),
            version: version.into(),
        };

        assert!(TaskIdentifier::try_from(task("test", "my-task", "0.1.0")).is_ok());
        assert!(TaskIdentifier::try_from(task("", "my-task", "0.1.0")).is_err());
        assert!(TaskIdentifier::try_from(task("test", "", "0.1.0")).is_err());
        assert!(TaskIdentifier::try_from(task("test", "my-task", "one")).is_err());
    }
}
