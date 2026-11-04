# scripts/build-docker.ps1
param(
    [string]$Version = "0.0.5"
)

$ErrorActionPreference = "Stop"

Write-Host "🐳 Building with Docker Compose" -ForegroundColor Green
Write-Host "Version: $Version" -ForegroundColor Cyan
Write-Host ""

# Verificar Docker
try {
    docker compose version | Out-Null
} catch {
    Write-Host "❌ Docker Compose no está disponible" -ForegroundColor Red
    Write-Host "Instala Docker Desktop: https://www.docker.com/products/docker-desktop" -ForegroundColor Yellow
    exit 1
}

# Crear directorio de salida
$releaseDir = "dist/release"
New-Item -ItemType Directory -Force -Path $releaseDir | Out-Null

Write-Host "📂 Directorio de salida: $releaseDir" -ForegroundColor Cyan
Write-Host ""

# ============================================
# 1. Compilar Windows (nativo)
# ============================================
Write-Host "🪟 Building Windows (native)..." -ForegroundColor Cyan
try {
    make build
    if (Test-Path "dist/tramitedoc-agent.exe") {
        Copy-Item "dist/tramitedoc-agent.exe" "$releaseDir/tramitedoc-agent-windows-x64.exe"
        Write-Host "   ✅ Windows x64 compiled" -ForegroundColor Green
        
        # Crear instalador si existe Inno Setup
        $iscc = "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
        if (Test-Path $iscc) {
            Write-Host "   📦 Creating installer..." -ForegroundColor Cyan
            & $iscc "installers/windows/installer.iss"
            if (Test-Path "dist/release/tramitedoc-agent-setup.exe") {
                Copy-Item "dist/release/tramitedoc-agent-setup.exe" "$releaseDir/tramitedoc-agent-windows-setup.exe"
                Write-Host "   ✅ Installer created" -ForegroundColor Green
            }
        }
    }
} catch {
    Write-Host "   ⚠️ Windows build failed: $_" -ForegroundColor Yellow
}

Write-Host ""

# ============================================
# 2. Limpiar contenedores previos
# ============================================
Write-Host "🧹 Cleaning previous containers..." -ForegroundColor Yellow
docker compose --profile build down --remove-orphans 2>$null | Out-Null
docker container prune -f 2>$null | Out-Null

Write-Host ""

# ============================================
# 3. Compilar Linux con Docker Compose
# ============================================
Write-Host "🐧 Building Linux binaries with Docker Compose..." -ForegroundColor Cyan
Write-Host "   ⏳ Esto puede tardar varios minutos..." -ForegroundColor Yellow
Write-Host ""

try {
    # Build y ejecutar todos los servicios
    docker compose --profile build up --build --abort-on-container-exit
    
    Write-Host ""
    Write-Host "   ✅ Docker Compose build complete" -ForegroundColor Green
} catch {
    Write-Host "   ❌ Docker Compose failed: $_" -ForegroundColor Red
    Write-Host ""
    Write-Host "💡 Troubleshooting:" -ForegroundColor Yellow
    Write-Host "   1. Verifica que Docker Desktop esté corriendo" -ForegroundColor White
    Write-Host "   2. Habilita buildx: docker buildx create --use" -ForegroundColor White
    Write-Host "   3. Revisa los logs: docker compose logs" -ForegroundColor White
}

Write-Host ""

# ============================================
# 4. Limpiar contenedores
# ============================================
Write-Host "🧹 Cleaning up containers..." -ForegroundColor Yellow
docker compose --profile build down --remove-orphans
docker system prune -f 2>$null | Out-Null

Write-Host ""
Write-Host "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━" -ForegroundColor Gray

# ============================================
# 5. Verificar resultados
# ============================================
Write-Host ""
Write-Host "📊 Build Summary:" -ForegroundColor Green
Write-Host "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━" -ForegroundColor Gray

$expectedFiles = @(
    "tramitedoc-agent-windows-x64.exe",
    "tramitedoc-agent-linux-amd64",
    "tramitedoc-agent-linux-arm64"
)

$builtFiles = @()
$missingFiles = @()

foreach ($file in $expectedFiles) {
    $filePath = Join-Path $releaseDir $file
    if (Test-Path $filePath) {
        $size = [math]::Round((Get-Item $filePath).Length / 1MB, 2)
        Write-Host "   ✅ $file ($size MB)" -ForegroundColor Green
        $builtFiles += $file
    } else {
        Write-Host "   ❌ $file (missing)" -ForegroundColor Red
        $missingFiles += $file
    }
}

Write-Host ""
Write-Host "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━" -ForegroundColor Gray
Write-Host ""

if ($builtFiles.Count -gt 0) {
    Write-Host "🎉 Successfully built: $($builtFiles.Count)/$($expectedFiles.Count) binaries" -ForegroundColor Green
    Write-Host "📁 Location: $releaseDir" -ForegroundColor Cyan
} else {
    Write-Host "⚠️ No binaries were built" -ForegroundColor Yellow
}

if ($missingFiles.Count -gt 0) {
    Write-Host ""
    Write-Host "⚠️ Missing binaries: $($missingFiles -join ', ')" -ForegroundColor Yellow
    Write-Host "💡 Check Docker logs with: docker compose logs" -ForegroundColor Cyan
}

Write-Host ""