use std::env::home_dir;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use tokio::fs::{File, create_dir_all, metadata, read, read_dir, write};
use tokio::io::AsyncWriteExt;

use wasmq::proto::task::{TaskIdentifier, TaskSummary};

use crate::backend::Backend;

pub struct LocalBackend {
    dir: PathBuf,
}

impl LocalBackend {
    pub async fn new() -> Result<Self> {
        let home = home_dir().context("Could not find home directory")?;
        let dir = home.join(".wasmq").join("repository");

        if !dir.exists() {
            create_dir_all(&dir)
                .await
                .context("Could not create repository directory")?;
        }

        Ok(Self { dir })
    }
}

/// Kept next to each module
#[derive(Serialize, Deserialize)]
struct Metadata {
    uploaded_at: SystemTime,
}

impl LocalBackend {
    fn metadata_path(&self, id: &TaskIdentifier) -> PathBuf {
        self.dir
            .join(&id.namespace)
            .join(format!("{}@{}.json", id.name, id.version))
    }

    /// Tasks stored without metadata go by the time their module was written
    async fn uploaded_at(&self, id: &TaskIdentifier) -> Option<SystemTime> {
        let stored = read(self.metadata_path(id)).await.ok();

        if let Some(metadata) =
            stored.and_then(|json| serde_json::from_slice::<Metadata>(&json).ok())
        {
            return Some(metadata.uploaded_at);
        }

        let module = self
            .dir
            .join(&id.namespace)
            .join(format!("{}@{}.wasm", id.name, id.version));

        metadata(module).await.ok()?.modified().ok()
    }
}

#[async_trait]
impl Backend for LocalBackend {
    async fn create(&self, id: &TaskIdentifier, bytes: Bytes) -> Result<()> {
        let namespace_dir = self.dir.join(&id.namespace);

        if !namespace_dir.exists() {
            create_dir_all(&namespace_dir)
                .await
                .context("Could not create namespace directory")?;
        }

        let file_path = namespace_dir.join(format!("{}@{}.wasm", id.name, id.version));

        if file_path.exists() {
            bail!("Task file already exists: {}", file_path.display());
        }

        println!("{:?}", file_path);

        let mut file = File::create_new(file_path)
            .await
            .context("Could not create task file")?;

        file.write_all(&bytes)
            .await
            .context("Could not write to task file")?;

        let metadata = Metadata {
            uploaded_at: SystemTime::now(),
        };
        write(self.metadata_path(id), serde_json::to_vec(&metadata)?)
            .await
            .context("Could not write task metadata")?;

        Ok(())
    }

    async fn find(&self, id: &TaskIdentifier) -> Result<Option<Bytes>> {
        let file_path = self
            .dir
            .join(&id.namespace)
            .join(format!("{}@{}.wasm", id.name, id.version));

        if file_path.exists() {
            let data = read(&file_path).await.context("Could not read task file")?;
            return Ok(Some(Bytes::from(data)));
        }

        Ok(None)
    }

    async fn list(&self) -> Result<Vec<TaskSummary>> {
        let mut tasks = Vec::new();
        let namespaces = read_dir(&self.dir)
            .await
            .context("Could not read repository directory")?;

        tokio::pin!(namespaces);

        while let Some(namespace_entry) = namespaces
            .next_entry()
            .await
            .context("Could not read namespace entry")?
        {
            let namespace_path = namespace_entry.path();
            if namespace_path.is_dir() {
                let Some(namespace) = namespace_path.file_name().and_then(|n| n.to_str()) else {
                    bail!(
                        "Failed to retrieve namespace while reading through dir. {namespace_path:?}"
                    );
                };

                let task_files = read_dir(&namespace_path)
                    .await
                    .context("Could not read namespace directory")?;

                tokio::pin!(task_files);

                while let Some(task_entry) = task_files
                    .next_entry()
                    .await
                    .context("Could not read task entry")?
                {
                    let task_path = task_entry.path();

                    if let Some(file_name) = task_path.file_name().and_then(|n| n.to_str())
                        && let Some((name_version, _)) = file_name.split_once(".wasm")
                    {
                        match TaskIdentifier::from_str(&format!("{namespace}/{}", name_version)) {
                            Ok(id) => {
                                let uploaded_at = self.uploaded_at(&id).await;
                                tasks.push(TaskSummary { id, uploaded_at });
                            }
                            Err(e) => {
                                bail!("Warning: Skipping invalid task file '{}': {}", file_name, e);
                            }
                        }
                    }
                }
            }
        }

        Ok(tasks)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn lists_when_each_task_was_uploaded() {
        let dir = tempfile::tempdir().unwrap();
        let backend = LocalBackend {
            dir: dir.path().into(),
        };
        let id: TaskIdentifier = "demo/mail@0.1.0".parse().unwrap();
        let before = SystemTime::now();
        backend.create(&id, Bytes::from("wasm")).await.unwrap();

        let tasks = backend.list().await.unwrap();
        assert_eq!(tasks.len(), 1, "metadata is not listed as a Task");
        assert!(tasks[0].uploaded_at.unwrap() >= before);

        let earlier = Metadata {
            uploaded_at: SystemTime::UNIX_EPOCH + Duration::from_secs(60),
        };
        let json = serde_json::to_vec(&earlier).unwrap();
        write(backend.metadata_path(&id), json).await.unwrap();
        let tasks = backend.list().await.unwrap();
        assert_eq!(tasks[0].uploaded_at, Some(earlier.uploaded_at));

        // As stored by an earlier version
        tokio::fs::remove_file(backend.metadata_path(&id))
            .await
            .unwrap();
        assert!(backend.list().await.unwrap()[0].uploaded_at.is_some());
    }
}
