# installers/windows/sign.ps1
# Firma un archivo con el certificado EV Code Signing de eSigner (SSL.com),
# instalado en el almacen de certificados de Windows via eSignerCKA en modo
# "Automated Code Signing". No requiere .pfx ni password interactiva:
# eSignerCKA autoriza cada firma automaticamente usando el TOTP guardado
# localmente (ver master key en C:\eSignerCKA\master_key.txt). Requiere
# signtool.exe (Windows SDK / Visual Studio Build Tools) en el PATH.
param(
    [Parameter(Mandatory = $true)][string]$FilePath,
    [string]$CertSubjectName = "Gobierno Regional Ayacucho"
)

if (-not (Test-Path $FilePath)) {
    Write-Error "No se encontro el archivo a firmar en $FilePath"
    exit 1
}

& signtool sign /n $CertSubjectName /fd sha256 /tr http://timestamp.digicert.com /td sha256 $FilePath
$exitCode = $LASTEXITCODE

if ($exitCode -ne 0) {
    Write-Error "signtool fallo con codigo $exitCode"
    exit $exitCode
}
Write-Host "Archivo firmado correctamente: $FilePath" -ForegroundColor Green
