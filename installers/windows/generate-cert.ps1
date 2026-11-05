# installers/windows/generate-cert.ps1 (make cert-windows)
# Genera un certificado autofirmado de "Firma de codigo" para uso interno
# (equipos del dominio, no reconocido por CAs publicas). La password del
# .pfx se pide de forma interactiva y oculta: nunca se pasa por parametro,
# variable de entorno ni queda en el historial.
param(
    [string]$Subject = "CN=Gobierno Regional de Ayacucho - OTIC, O=Gobierno Regional de Ayacucho, C=PE",
    [string]$OutDir = "certs",
    [int]$ValidYears = 5
)

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Write-Host "Generando certificado de firma de codigo (uso interno)..."
$cert = New-SelfSignedCertificate `
    -Type CodeSigningCert `
    -Subject $Subject `
    -CertStoreLocation Cert:\CurrentUser\My `
    -NotAfter (Get-Date).AddYears($ValidYears) `
    -KeyUsage DigitalSignature `
    -KeyAlgorithm RSA -KeyLength 2048

$pfxPath = Join-Path $OutDir "tramitedoc-codesign.pfx"
$cerPath = Join-Path $OutDir "tramitedoc-codesign.cer"

$securePwd = Read-Host -AsSecureString -Prompt "Define una password para proteger el .pfx generado"
Export-PfxCertificate -Cert $cert -FilePath $pfxPath -Password $securePwd | Out-Null
Export-Certificate -Cert $cert -FilePath $cerPath | Out-Null

# El certificado ya quedo exportado a disco; se retira del almacen personal
# para no dejarlo instalado sin necesidad en la maquina de build.
Remove-Item -Path "Cert:\CurrentUser\My\$($cert.Thumbprint)" -Force

Write-Host ""
Write-Host "Listo:" -ForegroundColor Green
Write-Host "  Privado (NO subir a git):  $pfxPath"
Write-Host "  Publico (para GPO):        $cerPath"
Write-Host ""
Write-Host "Siguiente paso: importar $cerPath por GPO en el dominio, en"
Write-Host "  Trusted Root Certification Authorities y Trusted Publishers,"
Write-Host "  para que los equipos confien en el editor sin advertencias."
