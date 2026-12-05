#!/bin/bash
set -e


# Public URL of the R2 bucket (custom domain).
R2_URL="https://sign.stella.org.pe"
# Channel: latest (default) or beta, e.g. `curl -fsSL <R2>/install.sh | TRAMITEDOC_CHANNEL=beta bash`.
# Any web system may use the agent; to restrict: `... | ORIGINS="https://*.example.gob.pe" bash` (also APIS, CONFIRM=0|1, CONTACT=email).
CHANNEL="${TRAMITEDOC_CHANNEL:-latest}"
case "$CHANNEL" in latest|beta) ;; *) echo "Canal no soportado: $CHANNEL (latest|beta)"; exit 1 ;; esac
LATEST_JSON="${R2_URL}/${CHANNEL}.json"
INSTALL_DIR="/usr/local/bin"


RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'


echo -e "${GREEN}============================================${NC}"
echo -e "${GREEN}Tramitedoc Agent - Installer${NC}"
echo -e "${GREEN}============================================${NC}"
echo ""


# Detect OS and architecture
OS=$(uname -s | tr '[:upper:]' '[:lower:]')
ARCH=$(uname -m)


case $ARCH in
    x86_64)  ARCH_KEY="amd64" ;;
    aarch64|arm64) ARCH_KEY="arm64" ;;
    *)
        echo -e "${RED}Arquitectura no soportada: $ARCH${NC}"
        exit 1
        ;;
esac


case $OS in
    linux)  PLATFORM="linux_${ARCH_KEY}" ;;
    darwin) PLATFORM="darwin_${ARCH_KEY}" ;;
    *)
        echo -e "${RED}Sistema operativo no soportado: $OS${NC}"
        exit 1
        ;;
esac


# Fetch the channel manifest
echo -e "${YELLOW}Checking ${CHANNEL} version from R2...${NC}"
LATEST=$(curl -fsSL "$LATEST_JSON")
# No dependencies (no python or jq): the manifest has one key per line.
VERSION=$(printf '%s\n' "$LATEST" | sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' | head -1)
DOWNLOAD_URL=$(printf '%s\n' "$LATEST" | sed -n "s/.*\"${PLATFORM}\": *\"\([^\"]*\)\".*/\1/p" | head -1)
if [ -z "$VERSION" ] || [ -z "$DOWNLOAD_URL" ]; then
    echo -e "${RED}No se pudo leer ${CHANNEL}.json (plataforma ${PLATFORM})${NC}"
    exit 1
fi


echo -e "${GREEN}Latest version: v${VERSION}${NC}"
echo -e "${YELLOW}Platform: ${PLATFORM}${NC}"


# Download the binary
echo -e "${YELLOW}Downloading tramitedoc-agent...${NC}"
TMP_BIN=$(mktemp)
curl -fsSL "$DOWNLOAD_URL" -o "$TMP_BIN"
chmod +x "$TMP_BIN"


# Install the binary
echo -e "${YELLOW}Installing to $INSTALL_DIR...${NC}"
sudo mkdir -p "$INSTALL_DIR"
sudo mv "$TMP_BIN" "$INSTALL_DIR/tramitedoc-agent"


# macOS: remove the Gatekeeper quarantine
if [ "$OS" = "darwin" ]; then
    xattr -dr com.apple.quarantine "$INSTALL_DIR/tramitedoc-agent" 2>/dev/null || true
    echo -e "${GREEN}✓ Gatekeeper quarantine removed${NC}"
fi


# Create config directories
if [ "$OS" = "darwin" ]; then
    CONFIG_DIR="$HOME/Library/Application Support/tramitedoc"
    LOG_DIR="$HOME/Library/Logs/tramitedoc"
else
    CONFIG_DIR="$HOME/.config/tramitedoc"
    LOG_DIR="$CONFIG_DIR/logs"
fi


ASSETS_DIR="$CONFIG_DIR/assets"
DOCS_PATH="$HOME/Documents/TDOCUMENTOS"


mkdir -p "$CONFIG_DIR" "$ASSETS_DIR" "$LOG_DIR" "$DOCS_PATH"


# Machine policy (copy of installers/policy.sh), e.g. `curl -fsSL <R2>/install.sh | ORIGINS="https://sgd.example.gob.pe" bash`.
# Without ORIGINS/APIS/CONFIRM/CONTACT an existing policy is kept; with any of them it is rewritten.
json_list() {
    local out="" item
    IFS=',' read -ra items <<< "$1"
    for item in "${items[@]}"; do
        item="${item#"${item%%[![:space:]]*}"}"
        item="${item%"${item##*[![:space:]]}"}"
        [ -z "$item" ] && continue
        item="${item//\\/\\\\}"
        item="${item//\"/\\\"}"
        out="${out:+$out, }\"$item\""
    done
    echo "[$out]"
}

write_policy() {
    local path fields=""
    [ -z "${ORIGINS:-}${APIS:-}${CONFIRM:-}${CONTACT:-}" ] && return 0
    if [ "$OS" = "darwin" ]; then path="/Library/Application Support/tramitedoc/policy.json"; else path="/etc/tramitedoc/policy.json"; fi
    [ -n "${ORIGINS:-}" ] && fields="\"allowed_origins\": $(json_list "$ORIGINS")"
    [ -n "${APIS:-}" ] && fields="${fields:+$fields, }\"trusted_apis\": $(json_list "$APIS")"
    if [ "${CONFIRM:-}" = "0" ]; then
        fields="${fields:+$fields, }\"confirm_signing\": false"
    elif [ -n "${CONFIRM:-}" ]; then
        fields="${fields:+$fields, }\"confirm_signing\": true"
    fi
    [ -n "${CONTACT:-}" ] && fields="${fields:+$fields, }\"contact_email\": $(json_list "$CONTACT" | sed 's/^\[\(.*\)\]$/\1/')"
    fields="${fields}, \"update_channel\": \"${CHANNEL}\""
    sudo install -d -m 755 "$(dirname "$path")"
    echo "{$fields}" | sudo tee "$path" > /dev/null
    sudo chmod 644 "$path"
    echo -e "${GREEN}✓ Política del equipo en $path${NC}"
    [ -n "${ORIGINS:-}" ] && echo "  Sistemas permitidos: $ORIGINS"
}

write_policy


# Install the service
if [ "$OS" = "darwin" ]; then
    PLIST_DIR="$HOME/Library/LaunchAgents"
    PLIST_FILE="pe.tramitedoc.agent.plist"

    # Pre-rename service label: stop and remove it so the old agent does not keep port 8765.
    LEGACY_PLIST="$HOME/Library/LaunchAgents/pe.gob.regionayacucho.tramitedoc.plist"
    launchctl unload "$LEGACY_PLIST" 2>/dev/null || true
    rm -f "$LEGACY_PLIST"

    mkdir -p "$PLIST_DIR"


    cat > "$PLIST_DIR/$PLIST_FILE" << EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>pe.tramitedoc.agent</string>
    <key>ProgramArguments</key>
    <array>
        <string>/usr/local/bin/tramitedoc-agent</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardOutPath</key>
    <string>${LOG_DIR}/agent.log</string>
    <key>StandardErrorPath</key>
    <string>${LOG_DIR}/agent.log</string>
</dict>
</plist>
EOF


    launchctl unload "$PLIST_DIR/$PLIST_FILE" 2>/dev/null || true
    launchctl load "$PLIST_DIR/$PLIST_FILE"
    echo -e "${GREEN}✓ Launch agent installed and started${NC}"


else
    # Linux systemd
    mkdir -p "$HOME/.config/systemd/user"
    cat > "$HOME/.config/systemd/user/tramitedoc.service" << EOF
[Unit]
Description=Tramitedoc Agent
After=network.target


[Service]
Type=simple
ExecStart=/usr/local/bin/tramitedoc-agent
Restart=always
RestartSec=5


[Install]
WantedBy=default.target
EOF


    systemctl --user daemon-reload
    systemctl --user enable tramitedoc.service
    systemctl --user restart tramitedoc.service
    echo -e "${GREEN}✓ Systemd service installed and started${NC}"
fi


# Root job that installs new versions (copy of installers/update-task.sh: this script runs from curl | bash).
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

install_update_task "$INSTALL_DIR/tramitedoc-agent"

echo ""
echo -e "${GREEN}============================================${NC}"
echo -e "${GREEN}✓ Tramitedoc Agent v${VERSION} installed!${NC}"
echo -e "${GREEN}============================================${NC}"
echo ""
echo "To uninstall:"
echo "  curl -fsSL ${R2_URL}/uninstall.sh | bash"