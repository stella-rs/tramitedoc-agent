# installers/windows/uninstall.ps1 (make uninstall-windows)
$BaseDir = "C:\Tramitedoc"
$TaskName = "TramitedocAgent"

# 1. Detener y eliminar tarea programada
Write-Host "Eliminando tarea programada..."
Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false -ErrorAction SilentlyContinue
Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "TramitedocAgent" -ErrorAction SilentlyContinue

# 2. Cerrar procesos activos
Write-Host "Cerrando procesos activos..."
Stop-Process -Name "tramitedoc-agent" -Force -ErrorAction SilentlyContinue

# 3. Eliminar archivos
Write-Host "Eliminando archivos en $BaseDir..."
if (Test-Path $BaseDir) {
    Remove-Item -Path "$BaseDir\tramitedoc-agent.exe" -Force -ErrorAction SilentlyContinue
    Write-Host "Archivos eliminados. La carpeta de logs y assets se mantuvo."
}

Write-Host "Desinstalacion completa."
