//! Which tasks may open TCP connections, and where to.
//!
//! A grant belongs to an exact task version and to the SHA-256 of its module, so
//! a different module loaded under the same version gets no access. Tasks
//! without a grant have no sockets at all. HTTP isn't affected.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;
use std::fs::{File, OpenOptions, create_dir_all, read};
use std::io::{ErrorKind, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::str::FromStr;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use tokio::net::lookup_host;

use wasmq::proto::task::TaskIdentifier;

const FILE_NAME: &str = "network.json";
const LOCK_FILE_NAME: &str = "network.lock";

/// A `host:port` which a task may connect to
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Endpoint {
    host: String,
    port: u16,
}

impl FromStr for Endpoint {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        let invalid = || anyhow!("Invalid endpoint \"{value}\": use host:port or [ipv6]:port");
        let (host, port) = value.rsplit_once(':').ok_or_else(invalid)?;
        let port = port.parse().ok().filter(|p| *p != 0).ok_or_else(invalid)?;

        let host = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
            Some(ip) => ip.parse::<Ipv6Addr>().map_err(|_| invalid())?.to_string(),
            None if !host.is_empty()
                && host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_')) =>
            {
                host.to_ascii_lowercase()
            }
            None => return Err(invalid()),
        };

        Ok(Self { host, port })
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Grant {
    pub sha256: String,
    pub endpoints: BTreeSet<Endpoint>,
}

/// Grants by task, as `namespace/name@version`
pub type Grants = BTreeMap<String, Grant>;

/// Grants kept in a file, read again on every use
#[derive(Debug, Clone)]
pub struct NetworkGrants {
    dir: PathBuf,
}

impl NetworkGrants {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn list(&self) -> Result<Grants> {
        match read(self.dir.join(FILE_NAME)) {
            Ok(contents) => {
                serde_json::from_slice(&contents).context("The network grants file is corrupted")
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(Grants::new()),
            Err(err) => Err(err).context("Cannot read the network grants"),
        }
    }

    /// Lets the task, with this exact `module`, connect to `endpoint`
    pub fn allow(&self, task: &TaskIdentifier, module: &[u8], endpoint: Endpoint) -> Result<()> {
        let sha256 = digest(module);

        self.update(|grants| {
            let grant = grants.entry(task.to_string()).or_insert_with(|| Grant {
                sha256: sha256.clone(),
                endpoints: BTreeSet::new(),
            });

            if grant.sha256 != sha256 {
                bail!(
                    "Task {task} changed since it was granted network access. \
                     If this is expected, run `wasmq network revoke {task}` and grant it again"
                );
            }

            grant.endpoints.insert(endpoint);
            Ok(())
        })
    }

    /// Removes one endpoint, or the whole grant if there's none given
    pub fn revoke(&self, task: &TaskIdentifier, endpoint: Option<&Endpoint>) -> Result<()> {
        self.update(|grants| {
            let key = task.to_string();
            let grant = grants
                .get_mut(&key)
                .with_context(|| format!("Task {task} has no network grant"))?;

            if let Some(endpoint) = endpoint {
                if !grant.endpoints.remove(endpoint) {
                    bail!("Task {task} has no grant for {endpoint}");
                }
            } else {
                grant.endpoints.clear();
            }

            if grant.endpoints.is_empty() {
                grants.remove(&key);
            }

            Ok(())
        })
    }

    /// Addresses the task may connect to right now. Empty without a grant.
    pub(crate) async fn addresses(
        &self,
        task: &TaskIdentifier,
        module: &[u8],
    ) -> Result<HashSet<SocketAddr>> {
        let mut addresses = HashSet::new();
        let Some(grant) = self.list()?.remove(&task.to_string()) else {
            return Ok(addresses);
        };

        if grant.sha256 != digest(module) {
            bail!("Task {task} changed since it was granted network access");
        }

        for endpoint in &grant.endpoints {
            // Only an address which was granted as such may be a private one
            if let Ok(ip) = endpoint.host.parse::<IpAddr>() {
                addresses.insert(SocketAddr::new(ip.to_canonical(), endpoint.port));
                continue;
            }

            // A name which fails to resolve only makes its own endpoint unreachable
            let Ok(resolved) = lookup_host((endpoint.host.as_str(), endpoint.port)).await else {
                continue;
            };

            addresses.extend(
                resolved
                    .map(|a| SocketAddr::new(a.ip().to_canonical(), a.port()))
                    .filter(|a| is_public(a.ip())),
            );
        }

        Ok(addresses)
    }

    fn update(&self, change: impl FnOnce(&mut Grants) -> Result<()>) -> Result<()> {
        create_dir_all(&self.dir)?;
        let lock: File = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join(LOCK_FILE_NAME))?;
        lock.lock()?;

        let mut grants = self.list()?;
        change(&mut grants)?;

        // Replaced at once, so readers never see a partial file
        let mut file = NamedTempFile::new_in(&self.dir)?;
        file.write_all(&serde_json::to_vec_pretty(&grants)?)?;
        file.as_file().sync_all()?;
        file.persist(self.dir.join(FILE_NAME))?;

        Ok(())
    }
}

fn digest(module: &[u8]) -> String {
    Sha256::digest(module)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => {
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_unique_local()
                || ip.is_unicast_link_local())
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();

    !(first == 0
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        // Shared address space, used by carriers and VPNs
        || (first == 100 && (64..128).contains(&second)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task() -> TaskIdentifier {
        "demo/mail@0.1.0".parse().unwrap()
    }

    fn endpoint(value: &str) -> Endpoint {
        value.parse().unwrap()
    }

    #[test]
    fn parses_endpoints() {
        assert_eq!(
            endpoint("SMTP.Example.com:587").to_string(),
            "smtp.example.com:587"
        );
        assert_eq!(endpoint("[::1]:25").to_string(), "[::1]:25");

        for invalid in ["example.com", "example.com:0", ":25", "::1:25", "a b:25"] {
            assert!(invalid.parse::<Endpoint>().is_err(), "{invalid}");
        }
    }

    #[tokio::test]
    async fn grants_only_the_module_it_was_given_for() {
        let dir = tempfile::tempdir().unwrap();
        let grants = NetworkGrants::new(dir.path().into());
        let address: SocketAddr = "127.0.0.1:25".parse().unwrap();

        assert!(grants.addresses(&task(), b"one").await.unwrap().is_empty());
        grants
            .allow(&task(), b"one", endpoint("127.0.0.1:25"))
            .unwrap();
        assert_eq!(
            grants.addresses(&task(), b"one").await.unwrap(),
            [address].into()
        );
        assert!(grants.addresses(&task(), b"two").await.is_err());
        assert!(
            grants
                .allow(&task(), b"two", endpoint("127.0.0.1:26"))
                .is_err()
        );

        grants.revoke(&task(), None).unwrap();
        assert!(grants.addresses(&task(), b"two").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn names_cannot_reach_private_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let grants = NetworkGrants::new(dir.path().into());

        grants
            .allow(&task(), b"one", endpoint("localhost:25"))
            .unwrap();

        assert!(grants.addresses(&task(), b"one").await.unwrap().is_empty());
    }
}
