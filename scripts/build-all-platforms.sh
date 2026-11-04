#!/bin/bash

VERSION="${1:-0.0.5}"

echo "🚀 Building Tramitedoc Agent v$VERSION for all platforms"
echo ""

# Verificar Docker
if ! command -v docker &> /dev/null; then
    echo "❌ Docker no está instalado"
    exit 1
fi

# Crear directorio de release
RELEASE_DIR="dist/release/v$VERSION"
mkdir -p "$RELEASE_DIR"

echo "📂 Output directory: $RELEASE_DIR"
echo ""

# ============================================
# 1. Plataforma actual (Linux/macOS)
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
    echo "   ✅ $CURRENT_OS $CURRENT_ARCH build complete"
fi

echo ""

# ============================================
# 2. Linux AMD64 (si no es la plataforma actual)
# ============================================
if [ "$CURRENT_OS" != "linux" ] || [ "$CURRENT_ARCH" != "amd64" ]; then
    echo "🐧 Building for Linux AMD64..."
    docker build --platform linux/amd64 -f docker/Dockerfile.linux-amd64 -t tramitedoc-builder-linux-amd64 .
    CONTAINER_ID=$(docker create tramitedoc-builder-linux-amd64)
    docker cp "$CONTAINER_ID:/app/dist/tramitedoc-agent-linux-amd64" "$RELEASE_DIR/tramitedoc-agent-linux-amd64"
    docker rm "$CONTAINER_ID" > /dev/null
    chmod +x "$RELEASE_DIR/tramitedoc-agent-linux-amd64"
    echo "   ✅ Linux AMD64 build complete"
    echo ""
fi

# ============================================
# 3. Linux ARM64 (si no es la plataforma actual)
# ============================================
if [ "$CURRENT_OS" != "linux" ] || [ "$CURRENT_ARCH" != "arm64" ]; then
    echo "🐧 Building for Linux ARM64..."
    docker buildx build --platform linux/arm64 -f docker/Dockerfile.linux-arm64 -t tramitedoc-builder-linux-arm64 --load .
    CONTAINER_ID=$(docker create tramitedoc-builder-linux-arm64)
    docker cp "$CONTAINER_ID:/app/dist/tramitedoc-agent-linux-arm64" "$RELEASE_DIR/tramitedoc-agent-linux-arm64"
    docker rm "$CONTAINER_ID" > /dev/null
    chmod +x "$RELEASE_DIR/tramitedoc-agent-linux-arm64"
    echo "   ✅ Linux ARM64 build complete"
    echo ""
fi

# Resumen
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo ""
echo "📊 Build Summary:"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
ls -lh "$RELEASE_DIR"
echo ""
echo "🎉 Builds completed!"
echo "📁 Location: $RELEASE_DIR"
echo ""