# Signs a file with the eSigner (SSL.com) EV code-signing cert via eSignerCKA Automated Code Signing (TOTP stored locally, no .pfx or prompt); needs signtool.exe in PATH.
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
