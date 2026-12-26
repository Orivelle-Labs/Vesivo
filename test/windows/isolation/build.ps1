param([Parameter(Mandatory)][string]$OutputDir)
$ErrorActionPreference = 'Stop'
$OutputDir = [IO.Path]::GetFullPath($OutputDir)
New-Item -ItemType Directory -Path $OutputDir | Out-Null
. "$PSScriptRoot\..\..\..\tools\windows\cli.ps1"
Expand-VesivoCli -Lock (Get-VesivoCliLock) -Archive (Join-Path $OutputDir 'lark.zip') `
    -Binary (Join-Path $OutputDir 'lark-cli.exe') -License (Join-Path $OutputDir 'lark-cli-LICENSE')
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
