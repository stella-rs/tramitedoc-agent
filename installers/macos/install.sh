#!/bin/bash
# installers/macos/install.sh: instala el build local (make install-macos, desde la raiz del repo)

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
    sudo cp "$BINARY_SOURCE" "$BINARY_DEST"
    sudo chmod +x "$BINARY_DEST"
    echo "✓ Binario copiado a $BINARY_DEST"
else
    echo "Error: no se encontró el binario en $BINARY_SOURCE. ¿Olvidaste ejecutar 'make build'?"
    exit 1
fi

echo "Copiando assets..."
cp -R configs/assets/* "$ASSETS_DIR/"

# Crear LaunchAgent para inicio automático
PLIST_PATH="$HOME/Library/LaunchAgents/pe.gob.regionayacucho.tramitedoc.plist"
cat <<EOF > "$PLIST_PATH"
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>pe.gob.regionayacucho.tramitedoc</string>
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

launchctl unload "$PLIST_PATH" 2>/dev/null
launchctl load "$PLIST_PATH"

echo "✓ Instalación completada correctamente."
