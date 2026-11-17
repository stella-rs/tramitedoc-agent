#!/bin/bash
# Root job that runs `tramitedoc-agent update` (sourced by the macOS and Linux install.sh / uninstall.sh).
# Same unit/plist as scripts/install.sh, which cannot source this file (it runs from curl | bash).

UPDATE_LABEL="pe.tramitedoc.update"

# install_update_task <binary>: systemd timer (Linux) or LaunchDaemon (macOS), every ~6 h and after boot.
install_update_task() {
    local bin="$1"
    if [ "$(uname -s)" = "Darwin" ]; then
        local plist="/Library/LaunchDaemons/${UPDATE_LABEL}.plist"
        sudo tee "$plist" > /dev/null <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>${UPDATE_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>${bin}</string>
        <string>update</string>
    </array>
    <key>StartInterval</key>
    <integer>21600</integer>
    <key>RunAtLoad</key>
    <true/>
    <key>LowPriorityIO</key>
    <true/>
</dict>
</plist>
PLIST
        sudo chown root:wheel "$plist"
        sudo chmod 644 "$plist"
        sudo launchctl bootout system "$plist" 2>/dev/null || true
        sudo launchctl bootstrap system "$plist"
    else
        sudo tee /etc/systemd/system/tramitedoc-update.service > /dev/null <<UNIT
[Unit]
Description=Actualiza Tramitedoc Agent
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=${bin} update
UNIT
        sudo tee /etc/systemd/system/tramitedoc-update.timer > /dev/null <<UNIT
[Unit]
Description=Busca nuevas versiones de Tramitedoc Agent

[Timer]
OnBootSec=15min
OnUnitActiveSec=6h
RandomizedDelaySec=1h
Persistent=true

[Install]
WantedBy=timers.target
UNIT
        sudo systemctl daemon-reload
        sudo systemctl enable --now tramitedoc-update.timer
    fi
    echo "✓ Actualización automática programada (desactivable con AUTOUPDATE=0)"
}

remove_update_task() {
    if [ "$(uname -s)" = "Darwin" ]; then
        local plist="/Library/LaunchDaemons/${UPDATE_LABEL}.plist"
        sudo launchctl bootout system "$plist" 2>/dev/null || true
        sudo rm -f "$plist"
    else
        sudo systemctl disable --now tramitedoc-update.timer 2>/dev/null || true
        sudo rm -f /etc/systemd/system/tramitedoc-update.service /etc/systemd/system/tramitedoc-update.timer
        sudo systemctl daemon-reload 2>/dev/null || true
    fi
}
