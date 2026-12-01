use std::time::Duration;

use serde::Deserialize;
use ureq::tls::TlsConfig;

use crate::config::Config;

#[derive(Debug, Deserialize)]
struct Envelope {
    data: Vec<Resource>,
}

#[derive(Debug, Deserialize)]
struct Resource {
    #[serde(rename = "type")]
    kind: String,
    name: Option<String>,
    node: Option<String>,
    storage: Option<String>,
    vmid: Option<u64>,
    status: Option<String>,
    cpu: Option<f64>,
    mem: Option<f64>,
    maxmem: Option<f64>,
    disk: Option<f64>,
    maxdisk: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    pub status: String,
    /// 0.0..=1.0
    pub cpu: f64,
    pub mem: f64,
    pub maxmem: f64,
}

impl Node {
    pub fn mem_frac(&self) -> f64 {
        frac(self.mem, self.maxmem)
    }
}

#[derive(Debug, Clone)]
pub struct Guest {
    pub vmid: u64,
    pub name: String,
    /// "qemu" or "lxc"
    pub kind: String,
    pub running: bool,
    pub cpu: f64,
    pub mem: f64,
    pub maxmem: f64,
}

#[derive(Debug, Clone)]
pub struct Storage {
    pub name: String,
    pub used: f64,
    pub total: f64,
}

impl Storage {
    pub fn frac(&self) -> f64 {
        frac(self.used, self.total)
    }
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub node: Node,
    pub guests: Vec<Guest>,
    pub storages: Vec<Storage>,
}

fn frac(used: f64, total: f64) -> f64 {
    if total > 0.0 {
        (used / total).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub struct Client {
    agent: ureq::Agent,
    url: String,
    auth: String,
}

impl Client {
    pub fn new(cfg: &Config) -> Self {
        // PVE ships a self-signed certificate; this is a LAN-only read-only token.
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(TlsConfig::builder().disable_verification(true).build())
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into();
        Self {
            agent,
            url: format!(
                "https://{}:{}/api2/json/cluster/resources",
                cfg.host, cfg.port
            ),
            auth: format!("PVEAPIToken={}={}", cfg.token_id, cfg.token_secret),
        }
    }

    pub fn snapshot(&self) -> Result<Snapshot, String> {
        let env: Envelope = self
            .agent
            .get(&self.url)
            .header("Authorization", &self.auth)
            .call()
            .map_err(|e| e.to_string())?
            .body_mut()
            .read_json()
            .map_err(|e| e.to_string())?;

        let mut node = None;
        let mut guests = Vec::new();
        let mut storages = Vec::new();

        for r in env.data {
            match r.kind.as_str() {
                "node" if node.is_none() => {
                    node = Some(Node {
                        name: r.node.unwrap_or_default(),
                        status: r.status.unwrap_or_default(),
                        cpu: r.cpu.unwrap_or(0.0),
                        mem: r.mem.unwrap_or(0.0),
                        maxmem: r.maxmem.unwrap_or(0.0),
                    });
                }
                "qemu" | "lxc" => guests.push(Guest {
                    vmid: r.vmid.unwrap_or(0),
                    name: r.name.unwrap_or_else(|| "?".into()),
                    kind: r.kind,
                    running: r.status.as_deref() == Some("running"),
                    cpu: r.cpu.unwrap_or(0.0),
                    mem: r.mem.unwrap_or(0.0),
                    maxmem: r.maxmem.unwrap_or(0.0),
                }),
                "storage" => storages.push(Storage {
                    name: r.storage.unwrap_or_else(|| "?".into()),
                    used: r.disk.unwrap_or(0.0),
                    total: r.maxdisk.unwrap_or(0.0),
                }),
                _ => {}
            }
        }

        guests.sort_by_key(|g| g.vmid);
        let node = node.ok_or("no node in cluster/resources (token lacks Sys.Audit?)")?;
        Ok(Snapshot {
            node,
            guests,
            storages,
        })
    }
}
