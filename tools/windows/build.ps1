#Requires -Version 7.0
function New-VesivoWindowsBuild([string]$Trial, $Signer) {
    if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
        [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
        throw 'A native Windows x64 environment is required.'
    }
    $root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
    if ($root -ne (Get-Location).Path) { throw 'Run the build from the Vesivo repository root.' }
    $arguments = @('tools/windows/stage.mjs')
    if ($Trial) { $arguments += $Trial }
    $identity = & node @arguments
    if ($LASTEXITCODE) { throw 'Version staging failed.' }
    $build = $identity | ConvertFrom-Json
    $savedTarget = $env:CARGO_TARGET_DIR
    $target = Join-Path $root 'target'
    try {
        $env:CARGO_TARGET_DIR = $target
        Push-Location -LiteralPath $build.source
        try {
            npm run build | Out-Host
            if ($LASTEXITCODE) { throw 'Frontend build failed.' }
            cargo build --locked --release -p vesivo-worker | Out-Host
            if ($LASTEXITCODE) { throw 'Native worker build failed.' }
            $worker = Join-Path $target 'release\vesivo-worker.exe'
            $copy = Join-Path $build.directory 'vesivo-worker.exe'
            [IO.File]::Copy($worker,$copy)
            # Signing must precede resource pinning. Never modify a Cargo output
            # in place, and never re-sign or rewrite the upstream CLI.
            Set-VesivoSignature $Signer $copy
            & "$PSScriptRoot\prepare-assets.ps1" -WorkerPath $copy | Out-Host
            $resources = Join-Path $root 'src-tauri\resources'
            Copy-Item -LiteralPath $resources -Destination '.\src-tauri\resources' -Recurse
            cargo build --locked --release -p vesivo --features tauri/custom-protocol | Out-Host
            if ($LASTEXITCODE) { throw 'Desktop build failed.' }
            $payload = (New-Item -ItemType Directory -Path (Join-Path $build.directory 'payload')).FullName
            Copy-Item -LiteralPath $resources -Destination (Join-Path $payload 'resources') -Recurse
            Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $payload
            $hostFile = Join-Path $payload 'Vesivo.exe'
            [IO.File]::Copy((Join-Path $target 'release\vesivo.exe'),$hostFile)
            Set-VesivoSignature $Signer $hostFile
            if ((Get-Item -LiteralPath $hostFile).VersionInfo.ProductVersion -ne $build.version) {
                throw 'The Windows version resource does not match the staged candidate.'
            }
        } finally { Pop-Location }
    } finally { $env:CARGO_TARGET_DIR = $savedTarget }
    return $build
}
