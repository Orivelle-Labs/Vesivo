#Requires -Version 7.0
# Private copy of the NSIS distribution used by Tauri's Windows bundler.
# No package-manager installation, environment or machine configuration changes.
function Get-VesivoNsis([string]$Directory) {
    $url = 'https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.11/nsis-3.11.zip'
    $sha = 'c7d27f780ddb6cffb4730138cd1591e841f4b7edb155856901cdf5f214394fa1'
    $zip = Join-Path $Directory 'nsis-3.11.zip'
    $output = Join-Path $Directory 'compiler'
    if ((Test-Path -LiteralPath $zip) -or (Test-Path -LiteralPath $output)) {
        throw 'Use a fresh local packaging directory.'
    }
    Invoke-WebRequest -Uri $url -OutFile $zip -TimeoutSec 90 -MaximumRetryCount 2
    if ((Get-Item -LiteralPath $zip).Length -ne 2361546 -or
        (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $sha) {
        throw 'The NSIS archive does not match the pinned Tauri distribution.'
    }
    Expand-Archive -LiteralPath $zip -DestinationPath $output
    $compiler = Join-Path $output 'nsis-3.11\makensis.exe'
    if (!(Test-Path -LiteralPath $compiler -PathType Leaf)) { throw 'Missing verified NSIS compiler.' }
    return $compiler
}
