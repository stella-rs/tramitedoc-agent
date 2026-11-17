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

echo "Removing automatic updates..."
if [ "$OS" = "darwin" ]; then
    sudo launchctl bootout system /Library/LaunchDaemons/pe.tramitedoc.update.plist 2>/dev/null || true
    sudo rm -f /Library/LaunchDaemons/pe.tramitedoc.update.plist
else
    sudo systemctl disable --now tramitedoc-update.timer 2>/dev/null || true
    sudo rm -f /etc/systemd/system/tramitedoc-update.service /etc/systemd/system/tramitedoc-update.timer
    sudo systemctl daemon-reload 2>/dev/null || true
fi

echo "Removing binary..."
sudo rm -f "$BINARY_DEST"

echo "Killing remaining processes..."
sudo pkill -f tramitedoc-agent 2>/dev/null || true

echo "✓ Uninstall complete."
echo "Note: Configuration folders in Application Support or .config were not removed."
