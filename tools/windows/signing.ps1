#Requires -Version 7.0
# Use an existing Windows certificate store. No private material is exported,
# put on the command line, or supplied to the hosted acceptance workflow.
function Get-VesivoSigner([string]$Thumbprint, [string]$Timestamp) {
    if ($Thumbprint -cnotmatch '^[A-Fa-f0-9]{40}$' -or
        $Timestamp -cnotmatch '^https://[a-zA-Z0-9.-]+(/[a-zA-Z0-9_./-]*)?$') {
        throw 'Expected a certificate thumbprint and an HTTPS RFC 3161 timestamp service.'
    }
    $certificate = Get-Item -LiteralPath "Cert:\CurrentUser\My\$Thumbprint" -ErrorAction Stop
    $now = Get-Date
    $eku = @($certificate.Extensions |
        Where-Object { $_ -is [Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension] } |
        ForEach-Object { $_.EnhancedKeyUsages } | ForEach-Object { $_.Value })
    if (!$certificate.HasPrivateKey -or $certificate.NotBefore -gt $now -or $certificate.NotAfter -le $now -or
        '1.3.6.1.5.5.7.3.3' -notin $eku) {
        throw 'Expected a current code-signing certificate with access to its private key.'
    }
    $kits = Get-ItemPropertyValue -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots' -Name KitsRoot10
    $tool = Get-ChildItem -LiteralPath (Join-Path $kits 'bin') -Directory |
        Where-Object { $_.Name -match '^10\.\d+\.\d+\.\d+$' } |
        Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName 'x64\signtool.exe' } |
        Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
    if (!$tool -or $tool -match '["$%!]') { throw 'A Windows SDK x64 SignTool installation is required.' }
    $signature = Get-AuthenticodeSignature -LiteralPath $tool
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)') {
        throw 'Could not validate the Microsoft signing tool.'
    }
    return @{ Tool = $tool; Thumbprint = $certificate.Thumbprint; Timestamp = $Timestamp }
}

function Set-VesivoSignature($Signer, [string]$File) {
    if (!$Signer) { return }
    & $Signer.Tool sign /sha1 $Signer.Thumbprint /fd SHA256 /tr $Signer.Timestamp /td SHA256 $File | Out-Host
    if ($LASTEXITCODE) { throw 'Authenticode signing failed.' }
    & $Signer.Tool verify /pa /tw $File | Out-Host
    if ($LASTEXITCODE) { throw 'Authenticode verification failed.' }
    $signature = Get-AuthenticodeSignature -LiteralPath $File
    if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or
        $signature.SignerCertificate.Thumbprint -ne $Signer.Thumbprint) {
        throw 'The file was not timestamped and signed by the selected certificate.'
    }
}
