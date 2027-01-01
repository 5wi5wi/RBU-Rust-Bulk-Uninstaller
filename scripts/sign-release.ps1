# Invoked only on a disposable hosted runner after the candidate gate.
param(
    [Parameter(Mandatory)][string[]]$Files,
    [string]$TimestampServer = $(if ($env:RBU_TIMESTAMP_URL) { $env:RBU_TIMESTAMP_URL } else { 'http://timestamp.digicert.com' }),
    [switch]$VerifyOnly
)
$ErrorActionPreference = 'Stop'

if ($VerifyOnly) {
    foreach ($path in $Files) {
        $file = (Get-Item -LiteralPath $path).FullName
        $check = Get-AuthenticodeSignature -LiteralPath $file
        if ($check.Status -ne 'Valid') {
            throw "Authenticode signature invalid for $file ($($check.Status))"
        }
        if ($TimestampServer -and !$check.TimeStamperCertificate) {
            throw "Authenticode signature for $file is missing a trusted timestamp"
        }
    }
    return
}

if (!$env:RBU_SIGNING_PFX) {
    if ($env:RBU_SIGNING_PASSWORD -or $env:REQUIRE_SIGNATURE -eq 'true') {
        throw 'Missing required code signing certificate'
    }
    Write-Host 'No signing certificate configured. Producing unsigned binaries.'
    return
}
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REF_TYPE -ne 'tag') {
    throw 'Signing requires a hosted tag build'
}
$bytes = [Convert]::FromBase64String($env:RBU_SIGNING_PFX)
try {
    $cert = [Security.Cryptography.X509Certificates.X509Certificate2]::new(
        $bytes, $env:RBU_SIGNING_PASSWORD, [Security.Cryptography.X509Certificates.X509KeyStorageFlags]::UserKeySet)
    if (!$cert.HasPrivateKey) { throw 'Signing key unavailable' }
    foreach ($path in $Files) {
        $file = (Get-Item -LiteralPath $path).FullName
        $signParams = @{
            LiteralPath   = $file
            Certificate   = $cert
            HashAlgorithm = 'SHA256'
        }
        if ($TimestampServer) {
            $signParams['TimestampServer'] = $TimestampServer
        }
        $result = Set-AuthenticodeSignature @signParams
        $check = Get-AuthenticodeSignature -LiteralPath $file
        if ($result.Status -ne 'Valid' -or $check.Status -ne 'Valid' -or
            $check.SignerCertificate.Thumbprint -ne $cert.Thumbprint) {
            throw "Authenticode verification failed for $file"
        }
        if ($TimestampServer -and !$check.TimeStamperCertificate) {
            throw "RFC 3161 timestamp verification failed for $file"
        }
    }
} finally {
    if ($cert) { $cert.Dispose() }
    [Array]::Clear($bytes, 0, $bytes.Length)
}
