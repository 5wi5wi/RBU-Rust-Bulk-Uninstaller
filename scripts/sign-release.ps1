# Invoked only on a disposable hosted runner after the candidate gate.
param([Parameter(Mandatory)][string[]]$Files)
$ErrorActionPreference = 'Stop'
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
        $result = Set-AuthenticodeSignature -LiteralPath $file -Certificate $cert -HashAlgorithm SHA256
        $check = Get-AuthenticodeSignature -LiteralPath $file
        if ($result.Status -ne 'Valid' -or $check.Status -ne 'Valid' -or
            $check.SignerCertificate.Thumbprint -ne $cert.Thumbprint) {
            throw "Authenticode verification failed for $file"
        }
    }
} finally {
    if ($cert) { $cert.Dispose() }
    [Array]::Clear($bytes, 0, $bytes.Length)
}
