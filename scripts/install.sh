#!/bin/bash
set -e


# R2 public URL (replace with the final domain if it changes).
R2_URL="https://pub-a33641c64e604943ba0aa9535af6c9a7.r2.dev"
# Channel: latest (default) or beta, e.g. `curl -fsSL <R2>/install.sh | TRAMITEDOC_CHANNEL=beta bash`.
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


echo ""
echo -e "${GREEN}============================================${NC}"
echo -e "${GREEN}✓ Tramitedoc Agent v${VERSION} installed!${NC}"
echo -e "${GREEN}============================================${NC}"
echo ""
echo "To uninstall:"
echo "  curl -fsSL ${R2_URL}/uninstall.sh | bash"