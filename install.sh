#!/usr/bin/env bash
# Builds Reims Manager and installs it for this user: ~/.local/bin/reims-manager, its icon and
# its menu entry. Run again to update. `./install.sh --uninstall` removes them.
set -euo pipefail
cd "$(dirname "$0")"

bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps"

if [[ ${1:-} == --uninstall ]]; then
  rm -f "$bin/reims-manager" "$apps/reims-manager.desktop" "$icons/reims-manager.svg"
  echo "Removed Reims Manager."
  exit 0
fi

# A release archive carries a prebuilt ./reims-manager; a checkout is built here.
if [[ -x ./reims-manager && -f ./reims-manager ]]; then
  built=./reims-manager
else
  command -v cargo >/dev/null || { echo "Needs Rust (cargo): pacman -S rust, or https://rustup.rs" >&2; exit 1; }
  cargo build --release --locked
  built=target/release/reims-manager
fi
install -Dm755 "$built" "$bin/reims-manager"
install -Dm644 packaging/reims-manager.svg "$icons/reims-manager.svg"
install -Dm644 packaging/reims-manager.desktop "$apps/reims-manager.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$apps" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q "${icons%/scalable/apps}" 2>/dev/null || true
echo "Installed: $bin/reims-manager (menu: Reims Manager)"
