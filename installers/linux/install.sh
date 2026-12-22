#!/bin/bash
# installers/linux/install.sh: installs the local build (make install/linux, from the repo root).
set -euo pipefail

BASE_DIR="$HOME/.config/tramitedoc"
ASSETS_DIR="$BASE_DIR/assets"
LOGS_DIR="$BASE_DIR/logs"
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
else
    echo "Error: no se encontró el binario en $BINARY_SOURCE"
    exit 1
fi

# Machine policy: APIS="https://api" CONFIRM=0|1 (make install/linux APIS=...); any web domain may use the agent
source "$(dirname "$0")/../policy.sh"
write_policy "/etc/tramitedoc/policy.json"

# Root job that installs new versions (installers/update-task.sh); AUTOUPDATE=0 in the policy turns it off.
source "$(dirname "$0")/../update-task.sh"
install_update_task "$BINARY_DEST"

echo "Copiando assets..."
cp -R configs/assets/* "$ASSETS_DIR/"

# systemd user service (optional, for the current user)
SERVICE_DIR="$HOME/.config/systemd/user"
mkdir -p "$SERVICE_DIR"
SERVICE_PATH="$SERVICE_DIR/tramitedoc.service"

cat <<EOF > "$SERVICE_PATH"
[Unit]
Description=Tramitedoc Agent
After=network.target

[Service]
ExecStart=$BINARY_DEST
Restart=always

[Install]
WantedBy=default.target
EOF

systemctl --user daemon-reload
systemctl --user enable tramitedoc
systemctl --user restart tramitedoc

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
