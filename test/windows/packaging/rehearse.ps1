#Requires -Version 7.0
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\..\hosted.ps1"
$repository = (Get-Location).Path
# Check syntax first, including scripts executed later under disposable users.
$files = Get-ChildItem -File -Recurse -Filter '*.ps1' -Path '.\tools\windows','.\test\windows'
foreach ($file in $files) {
    $tokens = $null
    $errors = $null
    $null = [Management.Automation.Language.Parser]::ParseFile($file.FullName,[ref]$tokens,[ref]$errors)
    if ($errors) {
        $errors | ForEach-Object { Write-Host "$($file.Name) line $($_.Extent.StartLineNumber) $($_.ErrorId)" }
        throw 'Invalid PowerShell input.'
    }
}
$package = Join-Path $repository 'tools\windows\package.ps1'
$next = & $package -UnsignedEngineering -Trial '1.3.0'
$env:CARGO_TARGET_DIR = Join-Path $repository 'target'
Push-Location -LiteralPath $next.Source
try {
    $script = Join-Path $repository 'test\windows\release\rehearse.mjs'
    $receipt = node $script --installer $next.Installer --version '1.3.0'
    if ($LASTEXITCODE) { throw 'Shared release.json verification failed.' }
    $verification = $receipt | ConvertFrom-Json
    if (!$verification.ok -or !$verification.nativeVerified -or $verification.onlineUpdates -or
        $verification.installed -or $verification.published -or $verification.signature -cne 'ephemeral-test' -or
        $verification.sha256 -cne $next.Receipt.sha256) { throw 'Invalid update rehearsal receipt.' }
} finally { Pop-Location }
$previous = & $package -UnsignedEngineering -Trial '1.2.99'
$out = Join-Path $repository 'evidence\windows-p5'
New-Item -ItemType Directory -Path $out -Force | Out-Null
$receipt | Set-Content -LiteralPath (Join-Path $out 'update.json') -Encoding utf8NoBOM
Write-Host $receipt
& "$PSScriptRoot\install.ps1" -Baseline $previous -Candidate $next
