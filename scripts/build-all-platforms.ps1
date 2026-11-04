# scripts/build-all-platforms.ps1
param(
    [string]$Version = "0.0.5"
)

$ErrorActionPreference = "Stop"

Write-Host "🚀 Building Tramitedoc Agent v$Version for all platforms" -ForegroundColor Green
Write-Host ""

# Verificar Docker
try {
    docker --version | Out-Null
} catch {
    Write-Host "❌ Docker no está instalado o no está corriendo" -ForegroundColor Red
    Write-Host "Descarga Docker Desktop desde: https://www.docker.com/products/docker-desktop" -ForegroundColor Yellow
    exit 1
}

# Verificar buildx para multi-arquitectura
docker buildx version | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Host "⚠️ Docker Buildx no está disponible" -ForegroundColor Yellow
    Write-Host "Habilitándolo..." -ForegroundColor Cyan
    docker buildx create --use --name multiarch-builder
}

# Crear directorio de release
$releaseDir = "dist/release/v$Version"
New-Item -ItemType Directory -Force -Path $releaseDir | Out-Null

Write-Host "📂 Directorio de salida: $releaseDir" -ForegroundColor Cyan
Write-Host ""

# ============================================
# 1. Windows (nativo)
# ============================================
Write-Host "🪟 Building for Windows (native)..." -ForegroundColor Cyan
try {
    make build
    if (Test-Path "dist/tramitedoc-agent.exe") {
        Copy-Item "dist/tramitedoc-agent.exe" "$releaseDir/tramitedoc-agent-windows-x64.exe"
        Write-Host "   ✅ Windows x64 build complete" -ForegroundColor Green
        
        # Crear instalador si existe Inno Setup
        $iscc = "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
        if (Test-Path $iscc) {
            Write-Host "   📦 Creating Windows installer..." -ForegroundColor Cyan
            make installer-windows
            if (Test-Path "dist/release/tramitedoc-agent-setup.exe") {
                Copy-Item "dist/release/tramitedoc-agent-setup.exe" "$releaseDir/tramitedoc-agent-windows-setup.exe"
                Write-Host "   ✅ Windows installer created" -ForegroundColor Green
            }
        }
    } else {
        Write-Host "   ⚠️ Windows build failed" -ForegroundColor Yellow
    }
} catch {
    Write-Host "   ❌ Error building Windows: $_" -ForegroundColor Red
}

Write-Host ""

# ============================================
# 2. Linux AMD64
# ============================================
Write-Host "🐧 Building for Linux AMD64..." -ForegroundColor Cyan
try {
    docker build --platform linux/amd64 -f docker/Dockerfile.linux-amd64 -t tramitedoc-builder-linux-amd64 .
    
    # Extraer el binario
    $containerId = docker create tramitedoc-builder-linux-amd64
    docker cp "${containerId}:/app/dist/tramitedoc-agent-linux-amd64" "$releaseDir/tramitedoc-agent-linux-amd64"
    docker rm $containerId | Out-Null
    
    Write-Host "   ✅ Linux AMD64 build complete" -ForegroundColor Green
} catch {
    Write-Host "   ❌ Error building Linux AMD64: $_" -ForegroundColor Red
}

Write-Host ""

# ============================================
# 3. Linux ARM64
# ============================================
Write-Host "🐧 Building for Linux ARM64..." -ForegroundColor Cyan
Write-Host "   ⚠️ Esto puede tardar más tiempo (emulación ARM64)" -ForegroundColor Yellow
try {
    docker buildx build --platform linux/arm64 -f docker/Dockerfile.linux-arm64 -t tramitedoc-builder-linux-arm64 --load .
    
    # Extraer el binario
    $containerId = docker create tramitedoc-builder-linux-arm64
    docker cp "${containerId}:/app/dist/tramitedoc-agent-linux-arm64" "$releaseDir/tramitedoc-agent-linux-arm64"
    docker rm $containerId | Out-Null
    
    Write-Host "   ✅ Linux ARM64 build complete" -ForegroundColor Green
} catch {
    Write-Host "   ❌ Error building Linux ARM64: $_" -ForegroundColor Red
    Write-Host "   💡 Tip: Asegúrate de tener Docker Desktop con soporte ARM64 habilitado" -ForegroundColor Yellow
}

Write-Host ""

# ============================================
# 4. macOS (Nota importante)
# ============================================
Write-Host "🍎 macOS builds..." -ForegroundColor Cyan
Write-Host "   ⚠️ IMPORTANTE: Los binarios de macOS NO se pueden compilar correctamente desde Windows/Linux" -ForegroundColor Yellow
Write-Host "   📝 Opciones:" -ForegroundColor Cyan
Write-Host "      1. Usa GitHub Actions con 'macos-13' y 'macos-14' runners" -ForegroundColor White
Write-Host "      2. Compila en una Mac física o VM de macOS" -ForegroundColor White
Write-Host "      3. Usa un servicio como MacStadium o AWS EC2 Mac" -ForegroundColor White
Write-Host ""
Write-Host "   ℹ️ Se requiere para:" -ForegroundColor Cyan
Write-Host "      - darwin_amd64 (Intel Macs) → macos-13 runner" -ForegroundColor White
Write-Host "      - darwin_arm64 (Apple Silicon) → macos-14 runner" -ForegroundColor White

Write-Host ""
Write-Host "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━" -ForegroundColor Gray

# Resumen
Write-Host ""
Write-Host "📊 Build Summary:" -ForegroundColor Green
Write-Host "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━" -ForegroundColor Gray

$files = Get-ChildItem "$releaseDir/*" -File
if ($files.Count -gt 0) {
    foreach ($file in $files) {
        $size = [math]::Round($file.Length / 1MB, 2)
        Write-Host "   ✓ $($file.Name) ($size MB)" -ForegroundColor Green
    }
    
    Write-Host ""
    Write-Host "🎉 Builds completados: $($files.Count)" -ForegroundColor Green
    Write-Host "📁 Ubicación: $releaseDir" -ForegroundColor Cyan
} else {
    Write-Host "   ⚠️ No se generaron binarios" -ForegroundColor Yellow
}

Write-Host ""
Write-Host "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━" -ForegroundColor Gray
Write-Host ""