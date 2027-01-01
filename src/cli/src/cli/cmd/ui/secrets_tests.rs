//! Runs jobs through an Executor and Storage, then looks for secret values
//! everywhere they could be kept or shown. Lives here to render the UI.

use std::collections::HashMap;
use std::fs::{read, read_dir, write};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use age::secrecy::ExposeSecret;
use anyhow::Result;
use async_trait::async_trait;
use bytes::Bytes;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Rect};
use ratatui::widgets::{StatefulWidget, Table, Widget};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};

use wasmq::proto::job::{Job, JobDetails, JobQuery, JobResult};
use wasmq::proto::task::{TaskIdentifier, TaskSummary};
use wasmq_executor::network::NetworkGrants;
use wasmq_ipc::client::StorageClient;
use wasmq_ipc::transport::{Server, listen};
use wasmq_repository::TaskRepository;
use wasmq_repository::backend::Backend;
use wasmq_secret::{AgeFileStore, RedactingWriter, SecretStore};
use wasmq_storage::Storage;

use super::app::{JobScroll, Tab};
use super::components::molecules::job_row;
use super::components::organisms::JobDetail;
use crate::process::executor::ExecutorProcess;

/// Returns its input as the output, or as the error
fn echo_component(fails: bool) -> Bytes {
    let discriminant = u8::from(fails);

    let component = format!(
        r#"(component
          (core module $m
            (memory (export "mem") 4)
            (global $next (mut i32) (i32.const 1024))
            (func (export "realloc") (param i32 i32 i32 i32) (result i32)
              global.get $next
              global.get $next
              local.get 3
              i32.add
              i32.const 7
              i32.add
              i32.const -8
              i32.and
              global.set $next)
            (func (export "handler") (param i32 i32) (result i32)
              i32.const 16
              i32.const {discriminant}
              i32.store8
              i32.const 20
              local.get 0
              i32.store
              i32.const 24
              local.get 1
              i32.store
              i32.const 16))
          (core instance $i (instantiate $m))
          (func (export "handler") (param "data" string) (result (result string (error string)))
            (canon lift (core func $i "handler") (memory (core memory $i "mem")) (realloc (core func $i "realloc")))))"#
    );

    wat::parse_str(component).unwrap().into()
}

struct Tasks(HashMap<TaskIdentifier, Bytes>);

#[async_trait]
impl Backend for Tasks {
    async fn create(&self, _: &TaskIdentifier, _: Bytes) -> Result<()> {
        unimplemented!()
    }

    async fn find(&self, id: &TaskIdentifier) -> Result<Option<Bytes>> {
        Ok(self.0.get(id).cloned())
    }

    async fn list(&self) -> Result<Vec<TaskSummary>> {
        unimplemented!()
    }
}

#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl Write for Logs {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Wasmq {
    dir: TempDir,
    _key_dir: TempDir,
    secrets: Arc<AgeFileStore>,
    storage: StorageClient,
    executor: ExecutorProcess,
}

impl Wasmq {
    async fn start() -> Self {
        let dir = TempDir::new().unwrap();
        let key_dir = TempDir::new().unwrap();
        let key_file: PathBuf = key_dir.path().join("key");
        let identity = age::pq::Identity::generate();
        write(&key_file, identity.to_string().expose_secret()).unwrap();

        let server = Storage::new(dir.path().into()).await.unwrap();
        tokio::spawn(server.run(listen(dir.path(), Server::Storage).unwrap()));

        let tasks = Tasks(HashMap::from([
            (task("echo"), echo_component(false)),
            (task("fail"), echo_component(true)),
        ]));
        let secrets = Arc::new(AgeFileStore::new(dir.path().into(), key_file));
        let executor = ExecutorProcess::with(
            dir.path(),
            0,
            TaskRepository::new(Arc::new(tasks)),
            secrets.clone(),
            NetworkGrants::new(dir.path().into()),
        )
        .unwrap();

        Self {
            storage: StorageClient::new(dir.path()).unwrap(),
            dir,
            _key_dir: key_dir,
            secrets,
            executor,
        }
    }

    async fn store(&self, name: &str, args: Value) -> Job {
        let job = Job::new("test-job".into(), args, SystemTime::now(), task(name)).unwrap();
        self.storage.store_job(job).await.unwrap()
    }

    /// Runs one attempt and returns the job as it ends up
    async fn attempt(&self, job: &Job) -> Job {
        let claimed = self.storage.claim_job(job.id, "test".into()).await;
        let claimed = claimed.unwrap().expect("job is claimable");
        let attempts = claimed.attempts;
        self.executor.execute(claimed).await.unwrap();

        timeout(Duration::from_secs(30), async {
            loop {
                let query = JobQuery {
                    status: None,
                    min_time: None,
                    max_time: None,
                    limit: None,
                    retryable: false,
                };
                let jobs = self.storage.query_jobs(query).await.unwrap();
                let found = jobs.into_iter().find(|j| j.id == job.id).unwrap();

                if found.attempts > attempts {
                    return found;
                }

                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("attempt should finish")
    }

    /// Everything kept on disk
    fn disk(&self) -> String {
        read_dir(self.dir.path())
            .unwrap()
            .filter_map(|entry| read(entry.unwrap().path()).ok())
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .collect()
    }
}

fn task(name: &str) -> TaskIdentifier {
    format!("test/{name}@0.1.0").parse().unwrap()
}

fn failure(job: &Job) -> &str {
    match &job.result {
        Some(JobResult::Failure(error)) => error,
        other => panic!("expected a failure, got {other:?}"),
    }
}

fn success(job: &Job) -> &Value {
    match &job.result {
        Some(JobResult::Success(value)) => value,
        other => panic!("expected a success, got {other:?}"),
    }
}

/// What `job view` prints, and what the UI draws
fn shown(job: &Job, details: JobDetails) -> String {
    let area = Rect::new(0, 0, 400, 100);
    let mut buffer = Buffer::empty(area);
    let details = Ok(details);

    for tab in Tab::ALL {
        JobDetail {
            job: Some(job),
            details: Some(&details),
            tab,
            cursor: Default::default(),
        }
        .render(area, &mut buffer, &mut JobScroll::default());
    }

    let detail: String = buffer.content().iter().map(|cell| cell.symbol()).collect();

    let mut buffer = Buffer::empty(area);
    Widget::render(
        Table::new([job_row(job)], [Constraint::Length(50); 7]),
        area,
        &mut buffer,
    );
    let row: String = buffer.content().iter().map(|cell| cell.symbol()).collect();

    format!(
        "{}\n{detail}\n{row}",
        serde_json::to_string_pretty(job).unwrap()
    )
}

// Quotes and a backslash, so escaped forms are checked too
const FIRST: &str = "hunter2-\"quoted\"\\first";
const SECOND: &str = "rotated-second-value";

#[tokio::test]
async fn secret_values_are_never_stored_or_shown() {
    let logs = Logs::default();
    let writer = logs.clone();
    // Everything, including what dependencies log
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || RedactingWriter(writer.clone()))
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let wasmq = Wasmq::start().await;
    let secrets = &wasmq.secrets;
    secrets.set("api_key", FIRST).unwrap();
    let nested = json!({ "a": [{ "b": "$secret.api_key" }], "c": "$secret.api_key", "d": 1 });
    let redacted = json!({ "a": [{ "b": "[REDACTED]" }], "c": "[REDACTED]", "d": 1 });
    let mut jobs = Vec::new();

    // Not granted, then granted for the retry
    let job = wasmq.store("echo", nested.clone()).await;
    let ungranted = wasmq.attempt(&job).await;
    assert_eq!(
        failure(&ungranted),
        "Secret \"api_key\" is not granted to task test/echo@0.1.0"
    );
    secrets.grant("api_key", &task("echo")).unwrap();
    let retried = wasmq.attempt(&job).await;
    assert_eq!(success(&retried), &redacted);
    assert_eq!(retried.args, nested, "references are kept");
    jobs.extend([ungranted, retried]);

    // A task putting its input in an error, before and after a rotation
    secrets.grant("api_key", &task("fail")).unwrap();
    let job = wasmq.store("fail", nested.clone()).await;
    let first = wasmq.attempt(&job).await;
    secrets.set("api_key", SECOND).unwrap();
    let rotated = wasmq.attempt(&job).await;

    for job in [&first, &rotated] {
        assert!(failure(job).contains("[REDACTED]"), "{}", failure(job));
    }

    secrets.revoke("api_key", &task("fail")).unwrap();
    let revoked = wasmq.attempt(&job).await;
    assert!(failure(&revoked).contains("is not granted"));
    jobs.extend([first, rotated, revoked]);

    let job = wasmq.store("echo", json!(["$secret.nope"])).await;
    let missing = wasmq.attempt(&job).await;
    assert_eq!(failure(&missing), "Secret \"nope\" does not exist");
    jobs.push(missing);

    // Removing a secret also removes its grants
    secrets.remove("api_key").unwrap();
    secrets.set("api_key", SECOND).unwrap();
    let job = wasmq.store("echo", nested).await;
    let removed = wasmq.attempt(&job).await;
    assert!(failure(&removed).contains("is not granted"));
    jobs.push(removed);

    let mut everything = wasmq.disk();
    for job in &jobs {
        let telemetry = wasmq.storage.get_telemetry(job.id).await.unwrap();
        let details = JobDetails {
            telemetry: telemetry.expect("telemetry is stored"),
            network: Vec::new(),
        };
        everything.push_str(&shown(job, details));
    }
    let logs = String::from_utf8_lossy(&logs.0.lock().unwrap()).into_owned();
    assert!(logs.contains("Job execution failed"), "logs were captured");
    assert!(everything.contains("$secret.api_key"), "the search works");
    everything.push_str(&logs);

    for value in [FIRST, SECOND, "hunter2"] {
        assert!(!everything.contains(value), "found {value}");
    }
}

#[tokio::test]
async fn jobs_without_references_need_no_secret_store() {
    let dir = TempDir::new().unwrap();
    let mut wasmq = Wasmq::start().await;
    let tasks = Tasks(HashMap::from([(task("echo"), echo_component(false))]));
    wasmq.executor = ExecutorProcess::with(
        wasmq.dir.path(),
        0,
        TaskRepository::new(Arc::new(tasks)),
        // Neither secrets nor a key exist
        Arc::new(AgeFileStore::new(
            dir.path().join("data"),
            dir.path().join("key"),
        )),
        NetworkGrants::new(dir.path().join("data")),
    )
    .unwrap();
    let args = json!({ "text": "costs $secret", "list": [1, null] });

    let job = wasmq.store("echo", args.clone()).await;
    assert_eq!(success(&wasmq.attempt(&job).await), &args);

    let job = wasmq.store("echo", json!("$secret.api_key")).await;
    let job = wasmq.attempt(&job).await;
    assert_eq!(failure(&job), "Secret \"api_key\" does not exist");
    assert!(!dir.path().join("key").exists());
}
