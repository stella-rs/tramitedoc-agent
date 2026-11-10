# installers/windows/install.ps1: installs the local build (make install/windows, from the repo root).
$BaseDir = "C:\Tramitedoc"
$AssetsDir = "$BaseDir\assets"
$LogsDir = "$BaseDir\logs"
$BinarySource = "dist\tramitedoc-agent.exe"
$BinaryDest = "$BaseDir\tramitedoc-agent.exe"

# Require Administrator
$currentPrincipal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $currentPrincipal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host "ERROR: Necesitas ejecutar esta terminal como ADMINISTRADOR para instalar el agente." -ForegroundColor Red
    exit 1
}

# 1. Create directories
Write-Host "Creando estructura de carpetas en $BaseDir..."
New-Item -ItemType Directory -Force -Path $BaseDir | Out-Null
New-Item -ItemType Directory -Force -Path $AssetsDir | Out-Null
New-Item -ItemType Directory -Force -Path $LogsDir | Out-Null

# 2. Copy the binary
if (Test-Path $BinarySource) {
    Write-Host "Copiando binario a $BaseDir..."
    Copy-Item -Path $BinarySource -Destination $BinaryDest -Force
} else {
    Write-Error "No se encontro el binario en $BinarySource."
    exit 1
}

# Machine policy from ORIGINS="https://a,https://b", APIS="https://api", CONFIRM=0|1 (make install/windows ORIGINS=...)
function JsonList($csv) {
    $items = $csv.Split(",") | ForEach-Object { $_.Trim() } | Where-Object { $_ }
    return "[" + (($items | ForEach-Object { '"' + $_.Replace('\', '\\').Replace('"', '\"') + '"' }) -join ", ") + "]"
}
if ($env:ORIGINS -or $env:APIS -or $env:CONFIRM) {
    $fields = @()
    if ($env:ORIGINS) { $fields += '"allowed_origins": ' + (JsonList $env:ORIGINS) }
    if ($env:APIS) { $fields += '"trusted_apis": ' + (JsonList $env:APIS) }
    if ($env:CONFIRM -eq "0") { $fields += '"confirm_signing": false' } elseif ($env:CONFIRM) { $fields += '"confirm_signing": true' }
    $PolicyPath = "$BaseDir\policy.json"
    Set-Content -Path $PolicyPath -Value ("{" + ($fields -join ", ") + "}") -Encoding ASCII
    # Users inherit Modify under C:\: only Administrators and SYSTEM write the policy.
    icacls $PolicyPath /inheritance:r /grant:r "*S-1-5-32-544:F" "*S-1-5-18:F" "*S-1-5-32-545:R" | Out-Null
    Write-Host "Politica del equipo en $PolicyPath"
}

# 3. Copy assets
Write-Host "Copiando assets iniciales..."
Copy-Item -Path "configs\assets\*" -Destination $AssetsDir -Recurse -Force

# 4. Scheduled task (XML, not plain AtLogOn) so the agent starts for ANY user on logon, Fast User Switching or unlock.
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

# Remove the HKCU Run key left by older installers
Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "TramitedocAgent" -ErrorAction SilentlyContinue

Write-Host "Instalacion completada correctamente." -ForegroundColor Green
Write-Host "El agente se encuentra en $BaseDir y se iniciara con la sesion."
