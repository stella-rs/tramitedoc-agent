# installers/windows/install.ps1: instala el build local (make install-windows, desde la raiz del repo)
$BaseDir = "C:\Tramitedoc"
$AssetsDir = "$BaseDir\assets"
$LogsDir = "$BaseDir\logs"
$BinarySource = "dist\tramitedoc-agent.exe"
$BinaryDest = "$BaseDir\tramitedoc-agent.exe"

# Verificar privilegios de Administrador
$currentPrincipal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $currentPrincipal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host "ERROR: Necesitas ejecutar esta terminal como ADMINISTRADOR para instalar el agente." -ForegroundColor Red
    exit 1
}

# 1. Crear directorios
Write-Host "Creando estructura de carpetas en $BaseDir..."
New-Item -ItemType Directory -Force -Path $BaseDir | Out-Null
New-Item -ItemType Directory -Force -Path $AssetsDir | Out-Null
New-Item -ItemType Directory -Force -Path $LogsDir | Out-Null

# 2. Copiar binario
if (Test-Path $BinarySource) {
    Write-Host "Copiando binario a $BaseDir..."
    Copy-Item -Path $BinarySource -Destination $BinaryDest -Force
} else {
    Write-Error "No se encontro el binario en $BinarySource."
    exit 1
}

# 3. Copiar assets
Write-Host "Copiando assets iniciales..."
Copy-Item -Path "configs\assets\*" -Destination $AssetsDir -Recurse -Force

# 4. Crear tarea programada para inicio automatico
# Se usa una tarea XML (no un simple AtLogOn) porque necesitamos que el
# agente arranque para CUALQUIER usuario que use la maquina, tanto en un
# logon completo como en un Cambio Rapido de Usuario (Fast User Switching,
# donde la sesion anterior sigue abierta) o al desbloquear la estacion.
Write-Host "Configurando inicio automatico..."
$TaskXml = @"
<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger><Enabled>true</Enabled></LogonTrigger>
    <SessionStateChangeTrigger><Enabled>true</Enabled><StateChange>ConsoleConnect</StateChange></SessionStateChangeTrigger>
    <SessionStateChangeTrigger><Enabled>true</Enabled><StateChange>SessionUnlock</StateChange></SessionStateChangeTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author"><GroupId>S-1-5-32-545</GroupId><RunLevel>LeastPrivilege</RunLevel></Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author">
    <Exec><Command>$BinaryDest</Command></Exec>
  </Actions>
</Task>
"@
Register-ScheduledTask -TaskName "TramitedocAgent" -Xml $TaskXml -Force | Out-Null

# Limpiar clave HKCU heredada de versiones anteriores del instalador
Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "TramitedocAgent" -ErrorAction SilentlyContinue

Write-Host "Instalacion completada correctamente." -ForegroundColor Green
Write-Host "El agente se encuentra en $BaseDir y se iniciara con la sesion."
