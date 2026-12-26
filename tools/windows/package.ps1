#Requires -Version 7.0
# Builds locally only. Both signing modes leave network updates disabled.
[CmdletBinding(DefaultParameterSetName='Engineering')]
param(
    [Parameter(ParameterSetName='Engineering',Mandatory)][switch]$UnsignedEngineering,
    [Parameter(ParameterSetName='Signed',Mandatory)][string]$SigningThumbprint,
    [Parameter(ParameterSetName='Signed',Mandatory)][string]$TimestampUrl,
    [Parameter(ParameterSetName='Engineering')][ValidateSet('1.2.99','1.3.0')][string]$Trial
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\build.ps1"
. "$PSScriptRoot\signing.ps1"
. "$PSScriptRoot\nsis.ps1"

function Assert-Executable([string]$Path,[int]$Machine,[int]$Subsystem) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'Missing DOS header.' }
        $reader.BaseStream.Position = 0x3c
        $start = $reader.ReadUInt32()
        $reader.BaseStream.Position = $start
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $Machine) { throw 'Unexpected PE architecture.' }
        $reader.BaseStream.Position = $start + 24 + 68
        if ($reader.ReadUInt16() -ne $Subsystem) { throw 'Unexpected PE subsystem.' }
    } finally { $reader.Dispose() }
}
$signer = $null
if ($PSCmdlet.ParameterSetName -eq 'Signed') {
    $signer = Get-VesivoSigner $SigningThumbprint $TimestampUrl
} elseif (!$UnsignedEngineering) {
    throw 'Explicitly select an unsigned engineering build or a signing certificate.'
}
$build = New-VesivoWindowsBuild $Trial $signer
$payload = Join-Path $build.directory 'payload'
Assert-Executable (Join-Path $payload 'Vesivo.exe') 0x8664 2
Assert-Executable (Join-Path $payload 'resources\worker\vesivo-worker.exe') 0x8664 3
$notices = Join-Path $payload 'THIRD-PARTY-NOTICES.txt'
node tools/windows/notices.mjs --out $notices | Out-Host
if ($LASTEXITCODE) { throw 'Third-party notices could not be verified.' }

# Keep the order in sync with admin/setup/files.rs. The last hash is computed
# from the uninstaller materialized by NSIS on the destination computer.
$entries = @('Vesivo.exe','LICENSE','THIRD-PARTY-NOTICES.txt','resources/manifest.json',
    'resources/cli/lark-cli.exe','resources/worker/vesivo-worker.exe',
    'resources/licenses/lark-cli-LICENSE','resources/licenses/lucide-LICENSE')
$hashes = foreach ($entry in $entries) {
    (Get-FileHash -LiteralPath (Join-Path $payload $entry) -Algorithm SHA256).Hash.ToLowerInvariant()
}
$seal = Join-Path $build.directory 'payload.json'
$version = $build.version
$manifest = @{ version = [int[]]$version.Split('.'); hashes = @($hashes) + @('') }
[IO.File]::WriteAllText($seal,($manifest | ConvertTo-Json -Compress))
$compiler = Get-VesivoNsis $build.directory
$name = "Vesivo-v$version-windows-x86_64-setup.exe"
$output = Join-Path $build.directory $name
$icon = Join-Path $build.source 'src-tauri\icons\icon.ico'
$arguments = @('/INPUTCHARSET','UTF8','/V3',"/DVERSION=$version","/DOUTPUT=$output",
    "/DICON=$icon","/DPAYLOAD=$payload","/DSEAL=$seal")
if ($signer) {
    $arguments += @("/DSIGNTOOL=$($signer.Tool)","/DCERT=$($signer.Thumbprint)","/DSTAMP=$($signer.Timestamp)")
}
& $compiler @arguments "$PSScriptRoot\installer.nsi" | Out-Host
if ($LASTEXITCODE) { throw 'NSIS compilation failed.' }
# NSIS uses a 32-bit Unicode bootstrapper. Both delivered programs are x64.
Assert-Executable $output 0x14c 2
Set-VesivoSignature $signer $output
$digest = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash.ToLowerInvariant()
$receipt = [ordered]@{
    version = $version; commit = $build.commit; build = $build.buildNumber
    platform = $build.platform; installer = $name; sha256 = $digest
    engineeringOnly = $true; rehearsal = $build.rehearsal
    authenticode = [bool]$signer; onlineUpdates = $false; published = $false
}
[IO.File]::WriteAllText((Join-Path $build.directory 'candidate.json'),($receipt | ConvertTo-Json))
[pscustomobject]@{ Installer=$output; Source=$build.source; Payload=$payload; Receipt=$receipt }
