#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/pve-tray" "$HOME/.local/bin/pve-tray"
install -Dm644 contrib/pve-tray.service "$HOME/.config/systemd/user/pve-tray.service"
systemctl --user daemon-reload
systemctl --user enable pve-tray.service
systemctl --user restart pve-tray.service
echo "pve-tray installed and running"
