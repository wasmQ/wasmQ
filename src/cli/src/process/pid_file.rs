//! Tells whether a hub is running, and which PID it has.
//!
//! The hub holds an exclusive lock on the file for as long as it lives, and the
//! kernel releases it however the process ends. The PID is only meaningful while
//! the lock is held: otherwise it's stale, and may belong to another process.
//!
//! The file is never deleted. That would allow two hubs to lock two different
//! files at the same path.

use std::fs::{File, OpenOptions, TryLockError, create_dir_all, read_to_string};
use std::io::{ErrorKind, Seek, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, bail};

const FILE_NAME: &str = "wasmq.pid";
const READY: &str = "ready";
const RETRIES: usize = 10;
const RETRY_INTERVAL: Duration = Duration::from_millis(20);

/// Held by the hub. Dropping it releases the lock.
#[derive(Debug)]
pub struct PidFile {
    file: File,
}

impl PidFile {
    /// Locks the file and writes the PID of this process to it.
    ///
    /// Fails if another hub holds the lock.
    pub fn acquire(home: &Path) -> Result<Self> {
        create_dir_all(home)?;

        let path = path(home);
        // Must not truncate: the file may belong to a running hub
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .with_context(|| format!("Failed to open {}", path.display()))?;

        lock(&file, home)?;
        file.set_len(0)?;
        writeln!(file, "{}", process::id())?;

        Ok(Self { file })
    }

    /// Records that the hub is able to handle requests
    pub fn mark_ready(&mut self) -> Result<()> {
        self.file.set_len(0)?;
        self.file.rewind()?;
        self.file
            .write_all(format!("{}\n{READY}\n", process::id()).as_bytes())?;

        Ok(())
    }
}

/// Returns the PID of the running hub, or `None` if there isn't any
pub fn running_pid(home: &Path) -> Result<Option<u32>> {
    let path = path(home);
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(err).with_context(|| format!("Failed to open {}", path.display()));
        }
    };

    for _ in 0..RETRIES {
        // Shared, so that concurrent checks don't take each other for a hub
        match file.try_lock_shared() {
            Ok(()) => return Ok(None),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(err)) => return Err(err.into()),
        }

        // The hub may have taken the lock but not written its PID yet
        if let Some(pid) = read_pid(&path)? {
            return Ok(Some(pid));
        }

        sleep(RETRY_INTERVAL);
    }

    bail!("{} is locked but has no valid PID", path.display());
}

/// Whether the hub with the given PID is able to handle requests
pub fn is_ready(home: &Path, pid: u32) -> bool {
    read_to_string(path(home)).is_ok_and(|contents| contents == format!("{pid}\n{READY}\n"))
}

fn path(home: &Path) -> PathBuf {
    home.join(FILE_NAME)
}

fn read_pid(path: &Path) -> Result<Option<u32>> {
    let contents = read_to_string(path)?;

    // Without the line break the PID may be incomplete
    Ok(contents
        .split_once('\n')
        .and_then(|(pid, _)| pid.parse().ok()))
}

fn lock(file: &File, home: &Path) -> Result<()> {
    for _ in 0..RETRIES {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(err)) => return Err(err).context("Failed to lock PID file"),
        }

        // `running_pid` holds the lock for an instant, so make sure it's a hub
        if let Some(pid) = running_pid(home)? {
            bail!("wasmq is already running (PID {pid}). Use `wasmq stop` to stop it.");
        }

        sleep(RETRY_INTERVAL);
    }

    bail!("Failed to lock PID file");
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn reports_the_pid_while_the_lock_is_held() {
        let home = TempDir::new().unwrap();
        assert_eq!(running_pid(home.path()).unwrap(), None);

        let pid_file = PidFile::acquire(home.path()).unwrap();
        assert_eq!(running_pid(home.path()).unwrap(), Some(process::id()));

        drop(pid_file);
        assert_eq!(running_pid(home.path()).unwrap(), None);
    }

    #[test]
    fn ignores_a_stale_pid_even_if_the_process_exists() {
        let home = TempDir::new().unwrap();
        write(path(home.path()), format!("{}\n{READY}\n", process::id())).unwrap();

        assert_eq!(running_pid(home.path()).unwrap(), None);

        let _pid_file = PidFile::acquire(home.path()).unwrap();
        assert!(!is_ready(home.path(), process::id()), "must be reset");
    }

    #[test]
    fn refuses_a_second_hub_and_keeps_the_first_pid() {
        let home = TempDir::new().unwrap();
        let mut pid_file = PidFile::acquire(home.path()).unwrap();
        pid_file.mark_ready().unwrap();

        let err = PidFile::acquire(home.path()).unwrap_err();

        assert!(err.to_string().contains("already running"), "{err}");
        assert_eq!(running_pid(home.path()).unwrap(), Some(process::id()));
        assert!(is_ready(home.path(), process::id()));
    }
}
