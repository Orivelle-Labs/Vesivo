param([Parameter(Mandatory)][string]$OutputDir)
$ErrorActionPreference = 'Stop'
$OutputDir = [IO.Path]::GetFullPath($OutputDir)
New-Item -ItemType Directory -Path $OutputDir | Out-Null
$lock = Get-Content -LiteralPath "$PSScriptRoot\..\..\..\config\cli-lock.json" -Raw | ConvertFrom-Json
if ($lock.version -ne '1.0.100' -or $lock.tag -ne 'v1.0.100') { throw 'Re-verify the Windows CLI archive for the new lock.' }
$archive = Join-Path $OutputDir 'lark.zip'
$url = "https://github.com/larksuite/cli/releases/download/$($lock.tag)/lark-cli-$($lock.version)-windows-amd64.zip"
Invoke-WebRequest -Uri $url -OutFile $archive -TimeoutSec 120 -MaximumRetryCount 2
$expected = '93118ca1992b4e5f1a40c14301f6fbde703d5e9160a9113099e409b4bd1c1d8d'
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) { throw 'Unexpected CLI archive.' }
$zip = [IO.Compression.ZipFile]::OpenRead($archive)
try {
    $bin = @($zip.Entries | Where-Object { $_.Name -eq 'lark-cli.exe' })
    if ($bin.Count -ne 1) { throw 'Expected one Windows lark-cli.exe.' }
    [IO.Compression.ZipFileExtensions]::ExtractToFile($bin[0], (Join-Path $OutputDir 'lark-cli.exe'))
} finally {
    $zip.Dispose()
}
$vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'The GitHub VM has no MSVC x64 build tools.' }
$setup = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
Push-Location -LiteralPath $OutputDir
try {
    & cmd.exe /d /c ('call "{0}" >nul && cl.exe /nologo /std:c++17 /EHsc /W4 /MT /utf-8 /Fe:IsolationProbe.exe "{1}\IsolationProbe.cpp"' -f $setup, $PSScriptRoot)
    if ($LASTEXITCODE) { throw 'Failed to compile the isolation probe.' }
} finally {
    Pop-Location
}
