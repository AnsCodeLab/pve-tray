use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use ureq::tls::TlsConfig;

use crate::config::Config;

#[derive(Debug, Deserialize)]
struct Envelope {
    data: Vec<Resource>,
}

#[derive(Debug, Deserialize)]
struct ConfigEnvelope {
    data: GuestConfig,
}

#[derive(Debug, Deserialize)]
struct GuestConfig {
    description: Option<String>,
}

/// Descriptions rarely change, so the per-guest config is refetched this often.
const DESCRIPTION_TTL: Duration = Duration::from_secs(60);

#[derive(Debug, Deserialize)]
struct Resource {
    #[serde(rename = "type")]
    kind: String,
    name: Option<String>,
    node: Option<String>,
    storage: Option<String>,
    vmid: Option<u64>,
    status: Option<String>,
    uptime: Option<u64>,
    cpu: Option<f64>,
    maxcpu: Option<f64>,
    mem: Option<f64>,
    maxmem: Option<f64>,
    disk: Option<f64>,
    maxdisk: Option<f64>,
    netin: Option<f64>,
    netout: Option<f64>,
    diskread: Option<f64>,
    diskwrite: Option<f64>,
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

/// Bytes per second since the previous poll.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rates {
    pub net_in: f64,
    pub net_out: f64,
    pub disk_read: f64,
    pub disk_write: f64,
}

#[derive(Debug, Clone)]
pub struct Guest {
    pub vmid: u64,
    pub name: String,
    /// "qemu" or "lxc"
    pub kind: String,
    pub running: bool,
    pub uptime: u64,
    pub cpu: f64,
    pub cores: f64,
    pub mem: f64,
    pub maxmem: f64,
    /// Used disk. Zero for VMs: PVE cannot see inside the guest disk.
    pub disk: f64,
    pub maxdisk: f64,
    /// `None` on the first poll or after a counter reset.
    pub rates: Option<Rates>,
    /// The "Notes" text set on the guest in the PVE web UI.
    pub description: Option<String>,
}

impl Guest {
    pub fn mem_frac(&self) -> f64 {
        frac(self.mem, self.maxmem)
    }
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

/// Cumulative counters from one poll, used to derive rates on the next.
#[derive(Clone, Copy)]
struct Counters {
    net_in: f64,
    net_out: f64,
    disk_read: f64,
    disk_write: f64,
}

impl Counters {
    fn rates_since(self, prev: Counters, secs: f64) -> Option<Rates> {
        let d = |now: f64, old: f64| {
            if now >= old { Some((now - old) / secs) } else { None }
        };
        Some(Rates {
            net_in: d(self.net_in, prev.net_in)?,
            net_out: d(self.net_out, prev.net_out)?,
            disk_read: d(self.disk_read, prev.disk_read)?,
            disk_write: d(self.disk_write, prev.disk_write)?,
        })
    }
}

pub struct Client {
    agent: ureq::Agent,
    base: String,
    auth: String,
    prev: Mutex<Option<(Instant, HashMap<u64, Counters>)>>,
    /// Per-guest description with the time it was fetched.
    descriptions: Mutex<HashMap<u64, (Instant, Option<String>)>>,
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
            base: format!("https://{}:{}/api2/json", cfg.host, cfg.port),
            auth: format!("PVEAPIToken={}={}", cfg.token_id, cfg.token_secret),
            prev: Mutex::new(None),
            descriptions: Mutex::new(HashMap::new()),
        }
    }

    /// Guest description from `/nodes/{node}/{kind}/{vmid}/config`. A failed fetch
    /// keeps the previous value and retries after the TTL.
    fn description(&self, node: &str, kind: &str, vmid: u64) -> Option<String> {
        let mut cache = self.descriptions.lock().ok()?;
        if let Some((fetched, d)) = cache.get(&vmid) {
            if fetched.elapsed() < DESCRIPTION_TTL {
                return d.clone();
            }
        }
        let fetched: Result<ConfigEnvelope, String> = self
            .agent
            .get(format!("{}/nodes/{node}/{kind}/{vmid}/config", self.base))
            .header("Authorization", &self.auth)
            .call()
            .map_err(|e| e.to_string())
            .and_then(|mut r| r.body_mut().read_json().map_err(|e| e.to_string()));
        let value = match fetched {
            Ok(env) => env
                .data
                .description
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            Err(_) => cache.get(&vmid).and_then(|(_, d)| d.clone()),
        };
        cache.insert(vmid, (Instant::now(), value.clone()));
        value
    }

    pub fn snapshot(&self) -> Result<Snapshot, String> {
        let env: Envelope = self
            .agent
            .get(format!("{}/cluster/resources", self.base))
            .header("Authorization", &self.auth)
            .call()
            .map_err(|e| e.to_string())?
            .body_mut()
            .read_json()
            .map_err(|e| e.to_string())?;
        let now = Instant::now();

        let mut prev_guard = self.prev.lock().map_err(|e| e.to_string())?;
        let prev = prev_guard.take();

        let mut node = None;
        let mut guests = Vec::new();
        let mut storages = Vec::new();
        let mut counters = HashMap::new();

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
                "qemu" | "lxc" => {
                    let vmid = r.vmid.unwrap_or(0);
                    let running = r.status.as_deref() == Some("running");
                    let cur = Counters {
                        net_in: r.netin.unwrap_or(0.0),
                        net_out: r.netout.unwrap_or(0.0),
                        disk_read: r.diskread.unwrap_or(0.0),
                        disk_write: r.diskwrite.unwrap_or(0.0),
                    };
                    let rates = if running {
                        prev.as_ref().and_then(|(t, map)| {
                            let secs = now.duration_since(*t).as_secs_f64();
                            let old = map.get(&vmid)?;
                            if secs > 0.0 { cur.rates_since(*old, secs) } else { None }
                        })
                    } else {
                        None
                    };
                    counters.insert(vmid, cur);
                    let description =
                        self.description(r.node.as_deref().unwrap_or(""), &r.kind, vmid);
                    guests.push(Guest {
                        vmid,
                        name: r.name.unwrap_or_else(|| "?".into()),
                        kind: r.kind,
                        running,
                        uptime: r.uptime.unwrap_or(0),
                        cpu: r.cpu.unwrap_or(0.0),
                        cores: r.maxcpu.unwrap_or(0.0),
                        mem: r.mem.unwrap_or(0.0),
                        maxmem: r.maxmem.unwrap_or(0.0),
                        disk: r.disk.unwrap_or(0.0),
                        maxdisk: r.maxdisk.unwrap_or(0.0),
                        description,
                        rates,
                    });
                }
                "storage" => storages.push(Storage {
                    name: r.storage.unwrap_or_else(|| "?".into()),
                    used: r.disk.unwrap_or(0.0),
                    total: r.maxdisk.unwrap_or(0.0),
                }),
                _ => {}
            }
        }

        *prev_guard = Some((now, counters));
        guests.sort_by_key(|g| g.vmid);
        let node = node.ok_or("no node in cluster/resources (token lacks Sys.Audit?)")?;
        Ok(Snapshot {
            node,
            guests,
            storages,
        })
    }
}
