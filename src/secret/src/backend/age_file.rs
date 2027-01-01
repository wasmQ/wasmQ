//! Secrets in a single file encrypted with `age`.
//!
//! The key is kept in `~/.config/wasmq/wasmq.key`, or in the file named by
//! [`KEY_FILE_ENV`], and is created along with the first secret. It must not be
//! in the same directory as the secrets.

use std::collections::{BTreeMap, BTreeSet};
use std::env::{home_dir, var_os};
use std::fs::{DirBuilder, File, OpenOptions, create_dir_all, read};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use age::secrecy::ExposeSecret;
use age::{Decryptor, Encryptor, Identity, IdentityFile, Recipient};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use wasmq::proto::task::TaskIdentifier;

use crate::{Result, SecretError, SecretStore, validate_name};

pub const KEY_FILE_ENV: &str = "WASMQ_SECRETS_KEY_FILE";

const FILE_NAME: &str = "secrets.age";
const LOCK_FILE_NAME: &str = "secrets.lock";
/// Relative to the home directory
const DEFAULT_KEY_FILE: &str = ".config/wasmq/wasmq.key";

#[derive(Default, Serialize, Deserialize)]
struct Entry {
    value: String,
    grants: BTreeSet<String>,
}

type Entries = BTreeMap<String, Entry>;

/// Both halves of the key in the key file
struct Key {
    identities: Vec<Box<dyn Identity + Send + Sync>>,
    recipients: Vec<Box<dyn Recipient + Send>>,
}

/// The file and the key are read on every operation, so changes apply to the
/// next attempt of a job without restarting anything
pub struct AgeFileStore {
    dir: PathBuf,
    key_file: PathBuf,
}

impl AgeFileStore {
    /// `dir` is where wasmq keeps its data
    pub fn new(dir: PathBuf, key_file: PathBuf) -> Self {
        Self { dir, key_file }
    }

    /// Uses the key file named by [`KEY_FILE_ENV`], or else the default one
    pub fn from_env(dir: PathBuf) -> Result<Self> {
        let key_file = match var_os(KEY_FILE_ENV) {
            Some(path) => PathBuf::from(path),
            None => home_dir()
                .ok_or_else(|| unavailable("cannot find the home directory"))?
                .join(DEFAULT_KEY_FILE),
        };

        Ok(Self::new(dir, key_file))
    }

    /// Creates the key file, unless there is one already or there are secrets,
    /// which a new key couldn't read
    fn create_key(&self) -> Result<()> {
        let path = &self.key_file;

        // A relative path is rejected when the key is read
        if !path.is_absolute() || path.exists() || self.dir.join(FILE_NAME).exists() {
            return Ok(());
        }

        let failed =
            |err: std::io::Error| unavailable(format!("cannot create the key file: {err}"));

        if let Some(parent) = path.parent() {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)
                .map_err(failed)?;

            // Checked before writing, so no key is left next to the secrets
            self.ensure_outside(&parent.canonicalize().map_err(failed)?)?;
        }

        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .map_err(failed)?;
        let identity = age::pq::Identity::generate();
        writeln!(file, "{}", identity.to_string().expose_secret()).map_err(failed)?;
        file.sync_all().map_err(failed)
    }

    fn ensure_outside(&self, path: &Path) -> Result<()> {
        match self.dir.canonicalize() {
            Ok(dir) if path.starts_with(&dir) => Err(unavailable(format!(
                "the key file must be outside of {}",
                dir.display()
            ))),
            _ => Ok(()),
        }
    }

    fn key(&self) -> Result<Key> {
        let path = &self.key_file;

        // The detached hub runs from another directory
        if !path.is_absolute() {
            return Err(unavailable(format!(
                "{KEY_FILE_ENV} must be an absolute path"
            )));
        }

        let path = path.canonicalize().map_err(|err| {
            unavailable(format!(
                "cannot open the key file {}: {err}",
                path.display()
            ))
        })?;
        self.ensure_outside(&path)?;

        let contents =
            read(&path).map_err(|err| unavailable(format!("cannot read the key file: {err}")))?;
        // The format of `age-keygen`. Errors could quote the key, so they're dropped.
        let invalid = || unavailable("the key file has no usable age identity");
        let file = IdentityFile::from_buffer(contents.as_slice()).map_err(|_| invalid())?;
        let recipients = file.to_recipients().map_err(|_| invalid())?;
        let identities = file.into_identities().map_err(|_| invalid())?;

        if identities.is_empty() || recipients.is_empty() {
            return Err(invalid());
        }

        Ok(Key {
            identities,
            recipients,
        })
    }

    /// Empty if no secret was ever stored, which needs no key
    fn read_all(&self) -> Result<Entries> {
        if !self.dir.join(FILE_NAME).exists() {
            return Ok(Entries::new());
        }

        self.load(&self.key()?)
    }

    fn load(&self, key: &Key) -> Result<Entries> {
        let encrypted = match read(self.dir.join(FILE_NAME)) {
            Ok(encrypted) => encrypted,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Entries::new()),
            Err(err) => return Err(unavailable(format!("cannot read secrets: {err}"))),
        };
        let decrypt_failed = |err: String| unavailable(format!("cannot decrypt secrets: {err}"));
        let identities = key.identities.iter().map(|i| i.as_ref() as &dyn Identity);
        let mut plain = Vec::new();
        Decryptor::new(encrypted.as_slice())
            .map_err(|err| decrypt_failed(err.to_string()))?
            .decrypt(identities)
            .map_err(|err| decrypt_failed(err.to_string()))?
            .read_to_end(&mut plain)
            .map_err(|err| decrypt_failed(err.to_string()))?;

        // The parser's error may quote the contents
        serde_json::from_slice(&plain).map_err(|_| unavailable("the secrets file is corrupted"))
    }

    fn save(&self, key: &Key, entries: &Entries) -> Result<()> {
        let plain =
            serde_json::to_vec(entries).map_err(|_| unavailable("cannot serialize secrets"))?;
        let encrypt_failed = |err: String| unavailable(format!("cannot encrypt secrets: {err}"));
        let recipients = key.recipients.iter().map(|r| r.as_ref() as &dyn Recipient);
        let mut encrypted = Vec::new();
        let mut writer = Encryptor::with_recipients(recipients)
            .map_err(|err| encrypt_failed(err.to_string()))?
            .wrap_output(&mut encrypted)
            .map_err(|err| encrypt_failed(err.to_string()))?;
        writer
            .write_all(&plain)
            .and_then(|()| writer.finish().map(drop))
            .map_err(|err| encrypt_failed(err.to_string()))?;
        let write = || -> std::io::Result<()> {
            // Replaced at once, so readers never see a partial file
            let mut file = NamedTempFile::new_in(&self.dir)?;
            file.write_all(&encrypted)?;
            file.as_file().sync_all()?;
            file.persist(self.dir.join(FILE_NAME))?;
            Ok(())
        };

        write().map_err(|err| unavailable(format!("cannot write secrets: {err}")))
    }

    fn lock(&self) -> Result<File> {
        let lock = || -> std::io::Result<File> {
            create_dir_all(&self.dir)?;
            let file = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(Path::new(&self.dir).join(LOCK_FILE_NAME))?;
            file.lock()?;
            Ok(file)
        };

        lock().map_err(|err| unavailable(format!("cannot lock secrets: {err}")))
    }

    fn update(&self, change: impl FnOnce(&mut Entries) -> Result<()>) -> Result<()> {
        let _lock = self.lock()?;
        self.create_key()?;
        let key = self.key()?;
        let mut entries = self.load(&key)?;
        change(&mut entries)?;
        self.save(&key, &entries)
    }
}

impl SecretStore for AgeFileStore {
    fn set(&self, name: &str, value: &str) -> Result<()> {
        validate_name(name)?;

        if value.is_empty() {
            return Err(SecretError::EmptyValue);
        }

        self.update(|entries| {
            entries.entry(name.to_string()).or_default().value = value.to_string();
            Ok(())
        })
    }

    fn remove(&self, name: &str) -> Result<()> {
        self.update(|entries| {
            entries
                .remove(name)
                .map(drop)
                .ok_or_else(|| SecretError::Missing(name.to_string()))
        })
    }

    fn list(&self) -> Result<Vec<String>> {
        Ok(self.read_all()?.into_keys().collect())
    }

    fn grant(&self, name: &str, task: &TaskIdentifier) -> Result<()> {
        self.update(|entries| {
            entries
                .get_mut(name)
                .ok_or_else(|| SecretError::Missing(name.to_string()))?
                .grants
                .insert(task.to_string());
            Ok(())
        })
    }

    fn revoke(&self, name: &str, task: &TaskIdentifier) -> Result<()> {
        self.update(|entries| {
            let removed = entries
                .get_mut(name)
                .ok_or_else(|| SecretError::Missing(name.to_string()))?
                .grants
                .remove(&task.to_string());

            if removed {
                Ok(())
            } else {
                Err(SecretError::NoSuchGrant {
                    name: name.to_string(),
                    task: task.to_string(),
                })
            }
        })
    }

    fn get(
        &self,
        names: &BTreeSet<String>,
        task: &TaskIdentifier,
    ) -> Result<BTreeMap<String, String>> {
        let mut entries = self.read_all()?;
        let task = task.to_string();

        names
            .iter()
            .map(|name| {
                let entry = entries
                    .remove(name)
                    .ok_or_else(|| SecretError::Missing(name.clone()))?;

                if !entry.grants.contains(&task) {
                    return Err(SecretError::NotGranted {
                        name: name.clone(),
                        task: task.clone(),
                    });
                }

                Ok((name.clone(), entry.value))
            })
            .collect()
    }
}

fn unavailable(reason: impl Into<String>) -> SecretError {
    SecretError::Unavailable(reason.into())
}

#[cfg(test)]
mod tests {
    use std::fs::{metadata, remove_file};
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn creates_the_key_only_along_with_the_first_secret() {
        let dir = TempDir::new().unwrap();
        let home = TempDir::new().unwrap();
        let key_file = home.path().join(DEFAULT_KEY_FILE);
        let store = AgeFileStore::new(dir.path().into(), key_file.clone());

        assert!(store.list().unwrap().is_empty());
        assert!(!key_file.exists(), "reading creates nothing");

        store.set("a", "value").unwrap();
        let mode = metadata(&key_file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let key = read(&key_file).unwrap();
        store.set("b", "value").unwrap();
        assert_eq!(read(&key_file).unwrap(), key, "the key is kept");

        remove_file(&key_file).unwrap();
        assert!(store.set("c", "value").is_err());
        assert!(!key_file.exists(), "a lost key isn't replaced");
    }

    #[test]
    fn refuses_a_key_next_to_the_secrets() {
        let dir = TempDir::new().unwrap();
        let key_file = dir.path().join("wasmq.key");
        let store = AgeFileStore::new(dir.path().into(), key_file.clone());

        assert!(store.set("a", "value").is_err());
        assert!(!key_file.exists());
    }
}
