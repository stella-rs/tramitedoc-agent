# Signs a file with the SSL.com eSigner EV cert via eSignerCKA (local TOTP, no .pfx/prompt); needs signtool.exe.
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
