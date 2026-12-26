#Requires -Version 7.0
# Run after cargo build --locked -p vesivo-worker, before building the Tauri host.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$WorkerPath)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne [Runtime.InteropServices.Architecture]::X64) {
    throw 'Vesivo desktop assets require Windows x64.'
}
. "$PSScriptRoot\cli.ps1"
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$resources = Join-Path $root 'src-tauri\resources'
$lucide = Join-Path $root 'client\licenses\lucide.LICENSE'
$lock = Get-VesivoCliLock

function Assert-Worker([string]$Path) {
    $file = Get-Item -LiteralPath $Path -Force
    if ($file.PSIsContainer -or $file.Name -cne 'vesivo-worker.exe' -or
        ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $file.Length -lt 128 -or $file.Length -gt 512MB) { throw 'Invalid worker artifact.' }
    $reader = [IO.BinaryReader]::new($file.OpenRead())
    try {
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'Missing DOS header.' }
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw 'Expected an x64 PE worker.'
        }
        $reader.BaseStream.Position += 16
        $flags = $reader.ReadUInt16()
        if (($flags -band 0x2002) -ne 2 -or $reader.ReadUInt16() -ne 0x20b) {
            throw 'Expected a PE32+ executable worker.'
        }
    } finally {
        $reader.Dispose()
    }
}

function New-ResourceManifest([string]$Directory) {
    $rows = foreach ($path in @('cli/lark-cli.exe', 'worker/vesivo-worker.exe',
        'licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE')) {
        $item = [ordered]@{ path = $path; sha256 = (Get-VesivoFileHash (Join-Path $Directory $path)) }
        if ($path.EndsWith('.exe')) { $item['executable'] = $true }
        $item
    }
    $manifest = [ordered]@{
        schemaVersion = 5
        phase = 4
        platform = 'windows-x86_64'
        cliVersion = $lock.Version
        files = $rows
    }
    ($manifest | ConvertTo-Json -Depth 6) + "`n"
}

# Replace only an intact, previously generated Windows development tree.
# Refuse Mac resources, links and any extra files before making a request.
function Assert-WindowsResources([string]$Directory) {
    $layout = [ordered]@{
        '.' = @('cli', 'licenses', 'manifest.json', 'worker')
        'cli' = @('lark-cli.exe')
        'licenses' = @('lark-cli-LICENSE', 'lucide-LICENSE')
        'worker' = @('vesivo-worker.exe')
    }
    foreach ($level in $layout.Keys) {
        $dir = Get-Item -Force -LiteralPath (Join-Path $Directory $level)
        if (-not $dir.PSIsContainer -or ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Refusing a redirected resource directory.'
        }
        $items = @($dir.GetFileSystemInfos())
        if ($items.Count -ne $layout[$level].Count) { throw 'Use a separate clean Windows worktree.' }
        foreach ($entry in $items) {
            if ($entry.Name -cnotin $layout[$level] -or ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw 'Refusing to replace mixed or unrecognized resources.'
            }
        }
    }
    $existing = [IO.File]::ReadAllText((Join-Path $Directory 'manifest.json'))
    if ($existing -cne (New-ResourceManifest $Directory)) { throw 'Refusing to replace modified resources.' }
}

$worker = (Get-Item -LiteralPath $WorkerPath).FullName
Assert-Worker $worker
$license = Get-Item -LiteralPath $lucide -Force
if ($license.PSIsContainer -or ($license.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    $license.Length -le 0 -or $license.Length -gt 64KB) { throw 'Invalid Lucide license.' }
$replace = Test-Path -LiteralPath $resources
if ($replace) { Assert-WindowsResources $resources }
$scratch = Join-Path $root ('.local\windows-assets-' + [guid]::NewGuid().ToString('N'))
$staged = Join-Path $scratch 'resources'
$backup = "$scratch-previous"
New-Item -ItemType Directory -Path $scratch | Out-Null
try {
    foreach ($name in @('cli', 'licenses', 'worker')) {
        New-Item -ItemType Directory -Path (Join-Path $staged $name) | Out-Null
    }
    $copy = Join-Path $staged 'worker\vesivo-worker.exe'
    [IO.File]::Copy($worker, $copy)
    Assert-Worker $copy
    $licenseCopy = Join-Path $staged 'licenses\lucide-LICENSE'
    [IO.File]::Copy($lucide, $licenseCopy)
    if ((Get-VesivoFileHash $worker) -cne (Get-VesivoFileHash $copy) -or
        (Get-VesivoFileHash $lucide) -cne (Get-VesivoFileHash $licenseCopy)) {
        throw 'The worker or Lucide license changed while staging resources.'
    }
    Expand-VesivoCli -Lock $lock -Archive (Join-Path $scratch 'lark.zip') `
        -Binary (Join-Path $staged 'cli\lark-cli.exe') -License (Join-Path $staged 'licenses\lark-cli-LICENSE')
    [IO.File]::WriteAllText((Join-Path $staged 'manifest.json'), (New-ResourceManifest $staged))
    Assert-WindowsResources $staged
    if ($replace) {
        Assert-WindowsResources $resources
        [IO.Directory]::Move($resources, $backup)
    }
    try {
        [IO.Directory]::Move($staged, $resources)
    } catch {
        if ($replace -and -not (Test-Path -LiteralPath $resources)) { [IO.Directory]::Move($backup, $resources) }
        throw
    }
    if ($replace) {
        Assert-WindowsResources $backup
        Remove-Item -LiteralPath $backup -Recurse -Force
    }
    Write-Host "Prepared the verified Windows x64 development resources for CLI $($lock.Version)."
} finally {
    Remove-Item -LiteralPath $scratch -Recurse -Force
}
