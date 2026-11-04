#!/bin/bash

VERSION="${1:-0.0.5}"

echo "🐳 Building with Docker Compose"
echo "Version: $VERSION"
echo ""

# Verificar Docker Compose
if ! command -v docker &> /dev/null || ! docker compose version &> /dev/null; then
    echo "❌ Docker Compose no está disponible"
    exit 1
fi

# Crear directorio de salida
RELEASE_DIR="dist/release"
mkdir -p "$RELEASE_DIR"

echo "📂 Output directory: $RELEASE_DIR"
echo ""

# ============================================
# 1. Compilar para plataforma actual
# ============================================
CURRENT_OS=$(uname -s | tr '[:upper:]' '[:lower:]')
CURRENT_ARCH=$(uname -m)

if [ "$CURRENT_ARCH" = "x86_64" ]; then
    CURRENT_ARCH="amd64"
elif [ "$CURRENT_ARCH" = "aarch64" ] || [ "$CURRENT_ARCH" = "arm64" ]; then
    CURRENT_ARCH="arm64"
fi

echo "🔨 Building for current platform ($CURRENT_OS-$CURRENT_ARCH)..."
make build
if [ -f "dist/tramitedoc-agent" ]; then
    cp "dist/tramitedoc-agent" "$RELEASE_DIR/tramitedoc-agent-${CURRENT_OS}-${CURRENT_ARCH}"
    chmod +x "$RELEASE_DIR/tramitedoc-agent-${CURRENT_OS}-${CURRENT_ARCH}"
    echo "   ✅ Native build complete"
fi

echo ""

# ============================================
# 2. Limpiar contenedores previos
# ============================================
echo "🧹 Cleaning previous containers..."
docker compose --profile build down --remove-orphans 2>/dev/null
docker container prune -f 2>/dev/null

echo ""

# ============================================
# 3. Compilar con Docker Compose
# ============================================
echo "🐧 Building with Docker Compose..."
echo "   ⏳ This may take several minutes..."
echo ""

docker compose --profile build up --build --abort-on-container-exit

echo ""
echo "   ✅ Docker Compose build complete"

# ============================================
# 4. Limpiar
# ============================================
echo ""
echo "🧹 Cleaning up..."
docker compose --profile build down --remove-orphans
docker system prune -f 2>/dev/null

echo ""
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo ""
echo "📊 Build Summary:"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
ls -lh "$RELEASE_DIR"
echo ""
echo "🎉 Build complete!"
echo "📁 Location: $RELEASE_DIR"
echo ""