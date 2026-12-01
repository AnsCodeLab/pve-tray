//! KDE system tray indicator for Proxmox VE.
//!
//! Polls `/cluster/resources` with a read-only API token and shows node CPU/RAM
//! as two bars in a StatusNotifierItem icon, with details in tooltip and menu.

mod config;
mod icon;
mod pve;

use std::process::Command;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use ksni::blocking::TrayMethods;
use ksni::menu::{MenuItem, StandardItem, SubMenu};
use ksni::{Icon, ToolTip};

use crate::config::Config;
use crate::pve::{Client, Snapshot};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

struct PveTray {
    cfg_url: String,
    warn: f64,
    snap: Option<Snapshot>,
    error: Option<String>,
    updated: Option<Instant>,
    refresh: Sender<()>,
}

impl PveTray {
    fn open_web(&self) {
        if let Err(e) = Command::new("xdg-open").arg(&self.cfg_url).spawn() {
            eprintln!("xdg-open failed: {e}");
        }
    }

    fn node_fracs(&self) -> Option<(f64, f64)> {
        if self.error.is_some() {
            return None;
        }
        let n = &self.snap.as_ref()?.node;
        Some((n.cpu, n.mem_frac()))
    }
}

/// dbusmenu treats `_` as a mnemonic marker; escape it for literal labels.
fn label(s: impl AsRef<str>) -> String {
    s.as_ref().replace('_', "__")
}

fn info(text: String) -> MenuItem<PveTray> {
    StandardItem {
        label: label(text),
        enabled: false,
        ..Default::default()
    }
    .into()
}

impl ksni::Tray for PveTray {
    fn id(&self) -> String {
        env!("CARGO_PKG_NAME").into()
    }

    fn title(&self) -> String {
        "Proxmox VE".into()
    }

    fn icon_name(&self) -> String {
        String::new()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let (cpu, mem) = match self.node_fracs() {
            Some((c, m)) => (Some(c), Some(m)),
            None => (None, None),
        };
        vec![icon::render(cpu, mem, self.warn / 100.0)]
    }

    fn tool_tip(&self) -> ToolTip {
        let description = match (&self.error, &self.snap) {
            (Some(e), _) => format!("Offline: {e}"),
            (None, Some(s)) => format!(
                "CPU {:.0}%\nRAM {:.1} / {:.1} GiB ({:.0}%)\nGuests running {}/{}",
                s.node.cpu * 100.0,
                s.node.mem / GIB,
                s.node.maxmem / GIB,
                s.node.mem_frac() * 100.0,
                s.guests.iter().filter(|g| g.running).count(),
                s.guests.len(),
            ),
            (None, None) => "Waiting for first poll".into(),
        };
        ToolTip {
            title: match &self.snap {
                Some(s) => format!("Proxmox VE: {}", s.node.name),
                None => "Proxmox VE".into(),
            },
            description,
            ..Default::default()
        }
    }

    /// Left click opens the web UI.
    fn activate(&mut self, _x: i32, _y: i32) {
        self.open_web();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut m: Vec<MenuItem<Self>> = Vec::new();

        match (&self.error, &self.snap) {
            (Some(e), _) => m.push(info(format!("Offline: {e}"))),
            (None, Some(s)) => {
                m.push(info(format!("Node {}  ({})", s.node.name, s.node.status)));
                m.push(info(format!("CPU  {:.0}%", s.node.cpu * 100.0)));
                m.push(info(format!(
                    "RAM  {:.1} / {:.1} GiB",
                    s.node.mem / GIB,
                    s.node.maxmem / GIB
                )));

                let running = s.guests.iter().filter(|g| g.running).count();
                m.push(MenuItem::Separator);
                m.push(
                    SubMenu {
                        label: format!("Guests ({running}/{} running)", s.guests.len()),
                        submenu: s
                            .guests
                            .iter()
                            .map(|g| {
                                let mark = if g.running { "\u{25B6}" } else { "\u{25A0}" };
                                let text = if g.running {
                                    format!(
                                        "{mark} {} [{} {}]  CPU {:.0}%  RAM {:.1}/{:.1} GiB",
                                        g.name,
                                        g.kind,
                                        g.vmid,
                                        g.cpu * 100.0,
                                        g.mem / GIB,
                                        g.maxmem / GIB,
                                    )
                                } else {
                                    format!("{mark} {} [{} {}]  stopped", g.name, g.kind, g.vmid)
                                };
                                info(text)
                            })
                            .collect(),
                        ..Default::default()
                    }
                    .into(),
                );
                m.push(
                    SubMenu {
                        label: "Storage".into(),
                        submenu: s
                            .storages
                            .iter()
                            .map(|st| {
                                info(format!(
                                    "{}  {:.0}%  ({:.0}/{:.0} GiB)",
                                    st.name,
                                    st.frac() * 100.0,
                                    st.used / GIB,
                                    st.total / GIB,
                                ))
                            })
                            .collect(),
                        ..Default::default()
                    }
                    .into(),
                );
            }
            (None, None) => m.push(info("Waiting for first poll".into())),
        }

        if let Some(t) = self.updated {
            m.push(MenuItem::Separator);
            m.push(info(format!("Updated {}s ago", t.elapsed().as_secs())));
        }

        m.push(MenuItem::Separator);
        m.push(
            StandardItem {
                label: "Open web UI".into(),
                icon_name: "internet-web-browser".into(),
                activate: Box::new(|t: &mut Self| t.open_web()),
                ..Default::default()
            }
            .into(),
        );
        m.push(
            StandardItem {
                label: "Refresh now".into(),
                icon_name: "view-refresh".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.refresh.send(());
                }),
                ..Default::default()
            }
            .into(),
        );
        m.push(
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        );
        m
    }
}

fn main() {
    let cfg = match Config::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("pve-tray: {e}");
            std::process::exit(1);
        }
    };

    let (tx, rx) = mpsc::channel::<()>();
    let tray = PveTray {
        cfg_url: cfg.web_url(),
        warn: cfg.warn,
        snap: None,
        error: None,
        updated: None,
        refresh: tx,
    };
    let handle = match tray.spawn() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("pve-tray: cannot register tray (is a StatusNotifier host running?): {e}");
            std::process::exit(1);
        }
    };

    let client = Client::new(&cfg);
    let interval = Duration::from_secs(cfg.interval_secs.max(2));

    loop {
        let result = client.snapshot();
        let ok = handle.update(|t: &mut PveTray| {
            match result {
                Ok(s) => {
                    t.snap = Some(s);
                    t.error = None;
                }
                Err(e) => {
                    eprintln!("pve-tray: poll failed: {e}");
                    t.error = Some(e);
                }
            }
            t.updated = Some(Instant::now());
        });
        if ok.is_none() || handle.is_closed() {
            break;
        }
        match rx.recv_timeout(interval) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}
