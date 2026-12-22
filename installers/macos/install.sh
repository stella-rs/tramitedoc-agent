#!/bin/bash
# installers/macos/install.sh: installs the local build (make install/macos, from the repo root).
set -euo pipefail

BASE_DIR="$HOME/Library/Application Support/tramitedoc"
ASSETS_DIR="$BASE_DIR/assets"
LOGS_DIR="$HOME/Library/Logs/tramitedoc"
BINARY_SOURCE="dist/tramitedoc-agent"
BINARY_DEST="/usr/local/bin/tramitedoc-agent"

echo "Creando estructura de carpetas..."
mkdir -p "$BASE_DIR"
mkdir -p "$ASSETS_DIR"
mkdir -p "$LOGS_DIR"

echo "Copiando binario..."
if [ -f "$BINARY_SOURCE" ]; then
    # /usr/local/bin may not exist (e.g. Apple Silicon without Homebrew)
    sudo install -d "$(dirname "$BINARY_DEST")"
    sudo install -m 755 "$BINARY_SOURCE" "$BINARY_DEST"
    echo "✓ Binario copiado a $BINARY_DEST"
else
    echo "Error: no se encontró el binario en $BINARY_SOURCE. ¿Olvidaste ejecutar 'make build'?"
    exit 1
fi

# Machine policy: APIS="https://api" CONFIRM=0|1 (make install/macos APIS=...); any web domain may use the agent
source "$(dirname "$0")/../policy.sh"
write_policy "/Library/Application Support/tramitedoc/policy.json"

# Root job that installs new versions (installers/update-task.sh); AUTOUPDATE=0 in the policy turns it off.
source "$(dirname "$0")/../update-task.sh"
install_update_task "$BINARY_DEST"

echo "Copiando assets..."
cp -R configs/assets/* "$ASSETS_DIR/"

# Pre-rename service label: stop and remove it so the old agent does not keep port 8765.
LEGACY_PLIST="$HOME/Library/LaunchAgents/pe.gob.regionayacucho.tramitedoc.plist"
launchctl unload "$LEGACY_PLIST" 2>/dev/null || true
rm -f "$LEGACY_PLIST"

# LaunchAgent for auto start
PLIST_PATH="$HOME/Library/LaunchAgents/pe.tramitedoc.agent.plist"
cat <<EOF > "$PLIST_PATH"
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>pe.tramitedoc.agent</string>
    <key>ProgramArguments</key>
    <array>
        <string>$BINARY_DEST</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
</dict>
</plist>
EOF

launchctl unload "$PLIST_PATH" 2>/dev/null || true
launchctl load "$PLIST_PATH"

echo "Verificando el agente en ws://127.0.0.1:8765..."
for _ in $(seq 1 20); do
    if (exec 3<>/dev/tcp/127.0.0.1/8765) 2>/dev/null; then
        echo "✓ Instalación completada correctamente."
        exit 0
    fi
    sleep 0.5
done
echo "Error: el agente no responde en el puerto 8765 (revisar los logs)"
exit 1
