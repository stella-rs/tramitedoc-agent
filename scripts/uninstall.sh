#!/bin/bash
# Remote uninstaller (published to R2 next to install.sh).

PLIST_PATH="$HOME/Library/LaunchAgents/pe.tramitedoc.agent.plist"
# Pre-rename service label, removed too.
LEGACY_PLIST="$HOME/Library/LaunchAgents/pe.gob.regionayacucho.tramitedoc.plist"
BINARY_DEST="/usr/local/bin/tramitedoc-agent"

echo "Detecting OS..."
OS=$(uname -s | tr '[:upper:]' '[:lower:]')

if [ "$OS" = "darwin" ]; then
    echo "Stopping macOS service..."
    for p in "$PLIST_PATH" "$LEGACY_PLIST"; do
        launchctl unload "$p" 2>/dev/null || true
        rm -f "$p"
    done
else
    echo "Stopping Linux service..."
    systemctl --user stop tramitedoc.service 2>/dev/null || true
    systemctl --user disable tramitedoc.service 2>/dev/null || true
    rm -f "$HOME/.config/systemd/user/tramitedoc.service"
    systemctl --user daemon-reload
fi

echo "Removing binary..."
sudo rm -f "$BINARY_DEST"

echo "Killing remaining processes..."
sudo pkill -f tramitedoc-agent 2>/dev/null || true

echo "✓ Uninstall complete."
echo "Note: Configuration folders in Application Support or .config were not removed."
