#!/bin/bash
# Installs Sacred Saver for the current user. Do not use sudo.
#   bash install.sh           install or update (build first, see README.md)
#   bash install.sh remove    uninstall; settings are kept
set -euo pipefail
[ "$(id -u)" != 0 ] || { echo "Please run this without sudo."; exit 1; }
cd "$(dirname "$0")"
BIN="$HOME/.local/bin"
APPS="$HOME/.local/share/applications"
ICONS="$HOME/.local/share/icons/hicolor/scalable/apps"
AUTO="$HOME/.config/autostart"

stop() {
  pkill -x sacred-saver || return 0
  for _ in $(seq 30); do pgrep -x sacred-saver >/dev/null || return 0; sleep 0.1; done
  echo "The running screensaver did not stop."; exit 1
}

if [ "${1:-}" = remove ]; then
  stop
  rm -f "$BIN/sacred-saver" "$BIN/sacred-saver-settings" "$AUTO/sacred-saver.desktop" \
    "$APPS/sacred-saver-settings.desktop" "$ICONS/sacred-saver.svg"
  systemctl --user daemon-reload
  echo "Removed. Your settings are still in ~/.config/sacred-saver.conf"
  exit 0
fi

OUT=$(cargo metadata --no-deps --format-version 1 | grep -o '"target_directory":"[^"]*"' | cut -d'"' -f4)/release
for f in sacred-saver sacred-saver-settings; do
  [ -x "$OUT/$f" ] || { echo "Not built yet: $OUT/$f"; exit 1; }
done
stop
mkdir -p "$BIN" "$APPS" "$ICONS" "$AUTO"
install -m 755 "$OUT/sacred-saver" "$OUT/sacred-saver-settings" "$BIN/"
install -m 644 packaging/sacred-saver.svg "$ICONS/"
# full path, because the desktop may not look in ~/.local/bin
sed "s#^Exec=.*#Exec=$BIN/sacred-saver-settings#" packaging/sacred-saver-settings.desktop > "$APPS/sacred-saver-settings.desktop"
cat > "$AUTO/sacred-saver.desktop" <<D
[Desktop Entry]
Type=Application
Name=Sacred Saver
Comment=Dark sacred geometry screensaver
Exec=$BIN/sacred-saver
Icon=sacred-saver
D
# systemd only notices new autostart entries when reloaded, and it can outlive a logout
systemctl --user daemon-reload
# its own unit, so closing this terminal does not stop it
systemd-run --user --quiet --collect --unit="sacred-saver-$$" \
  --setenv=WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}" --setenv=XDG_SESSION_ID="${XDG_SESSION_ID:-}" "$BIN/sacred-saver"
sleep 1
pgrep -x sacred-saver >/dev/null || { echo "Installed, but the screensaver did not start."; exit 1; }
echo "Installed and running."
