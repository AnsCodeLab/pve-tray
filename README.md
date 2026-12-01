# pve-tray

KDE Plasma (StatusNotifierItem) system tray indicator for Proxmox VE, written in Rust.

![pve-tray menu: node stats, guest list and a guest detail submenu](docs/screenshot.png)

- Icon: two bars, node CPU (left) and RAM (right). Green below the warn threshold, amber above it, red at 95%+. A red cross means the host is unreachable.
- Tooltip: node CPU and RAM, plus one line per VM and container (state, CPU, RAM).
- Menu: node stats, then every VM and container as its own entry. Each opens a detail list: type and ID, the guest description (the Notes field in the PVE web UI), uptime, CPU and cores, RAM, disk, network and disk I/O rates (computed between polls). Also storage usage, open web UI, refresh, quit.
- Left click opens the PVE web UI.

## Setup

1. Create a read-only API token on the PVE host:

   ```sh
   pveum user token add root@pam tray --privsep 1
   pveum acl modify / --tokens 'root@pam!tray' --roles PVEAuditor
   ```

2. Write `~/.config/pve-tray/config.toml` (mode 600, it holds the token secret):

   ```toml
   host = "192.168.1.10"
   port = 8006               # optional
   token_id = "root@pam!tray"
   token_secret = "<secret>"
   interval_secs = 10        # optional
   warn = 80                 # optional, percent
   ```

3. Install and enable autostart:

   ```sh
   ./install.sh
   ```

New tray items are hidden by Plasma by default. Open the tray's "^" popup, right-click the icon area, choose "Configure System Tray..." and set "Proxmox VE" to "Always shown".

TLS verification is disabled because PVE ships a self-signed certificate. Use it on a trusted LAN only.
