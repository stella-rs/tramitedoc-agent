#!/bin/bash
# installers/linux/install.sh: instala el build local (make install-linux, desde la raiz del repo)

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
    sudo cp "$BINARY_SOURCE" "$BINARY_DEST"
    sudo chmod +x "$BINARY_DEST"
else
    echo "Error: no se encontró el binario en $BINARY_SOURCE"
    exit 1
fi

echo "Copiando assets..."
cp -R configs/assets/* "$ASSETS_DIR/"

# Crear servicio de systemd (opcional, para el usuario actual)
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

echo "✓ Instalación completada correctamente."
