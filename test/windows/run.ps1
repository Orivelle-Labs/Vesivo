# This script provisions an ordinary user on a fresh, GitHub-hosted VM only.
param([Parameter(Mandatory)][ValidateSet('webview', 'isolation')][string]$Probe)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:RUNNER_ARCH -ne 'X64' -or $env:GITHUB_REPOSITORY -ne 'Orivelle-Labs/Vesivo' -or
    $env:GITHUB_ACTIONS -ne 'true' -or -not $IsWindows -or -not [Environment]::Is64BitProcess) {
    throw 'Requires a disposable GitHub-hosted Windows x64 VM.'
}

function Grant-FixtureAccess([string]$Path, [string]$Sid, [string]$Access) {
    & icacls.exe $Path /grant ('*{0}:(OI)(CI)({1})' -f $Sid, $Access) | Out-Null
    if ($LASTEXITCODE) { throw 'Failed to grant access to the test directory.' }
}

function Confirm-WebViewRuntime([string]$Root) {
    $client = 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $pv = Get-ItemPropertyValue -LiteralPath $client -Name pv -ErrorAction SilentlyContinue
    if ($pv -and $pv -ne '0.0.0.0') { return }
    $setup = Join-Path $Root 'MicrosoftEdgeWebview2Setup.exe'
    Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $setup -TimeoutSec 90
    $signature = Get-AuthenticodeSignature -LiteralPath $setup
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)') {
        throw 'Could not verify Microsoft WebView2 Runtime installer.'
    }
    $install = Start-Process -FilePath $setup -ArgumentList '/silent', '/install' -Wait -PassThru
    if ($install.ExitCode -ne 0) { throw "WebView2 setup failed ($($install.ExitCode))." }
}

$id = [guid]::NewGuid().ToString('N')
$root = Join-Path $env:RUNNER_TEMP "vesivo-p0-$id"
$bin = Join-Path $root 'bin'
$output = Join-Path $root 'output'
$name = 'Vesivo' + $id.Substring(0, 12)
$user = $null
New-Item -ItemType Directory -Path $root | Out-Null
try {
    if ($Probe -eq 'webview') { Confirm-WebViewRuntime $root }
    $exe = Join-Path $bin "$($Probe)Probe.exe"
    & "$PSScriptRoot\$Probe\build.ps1" -OutputDir $bin
    New-Item -ItemType Directory -Path $output | Out-Null

    # Both the test account and its only password live for this job. No runner
    # identity, GitHub credentials or real application profile is passed along.
    $password = ConvertTo-SecureString ('Aa9!' + [guid]::NewGuid().ToString('N')) -AsPlainText -Force
    $user = New-LocalUser -Name $name -Password $password
    $group = Get-LocalGroup -SID 'S-1-5-32-545'
    if ($user.SID.Value -notin (Get-LocalGroupMember -Group $group).SID.Value) {
        Add-LocalGroupMember -Group $group -Member $user
    }
    Grant-FixtureAccess $root $user.SID.Value 'RX'
    Grant-FixtureAccess $output $user.SID.Value 'M'
    $account = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
    $child = Start-Process -FilePath $exe -WorkingDirectory $bin -ArgumentList ('"{0}"' -f $output) -Credential $account -LoadUserProfile -UseNewEnvironment -PassThru
    if (-not $child.WaitForExit(150000)) {
        $child.Kill($true)
        throw "$Probe probe timed out."
    }
    $receipt = Join-Path $output "$Probe.json"
    if (-not (Test-Path -LiteralPath $receipt -PathType Leaf)) {
        throw "$Probe produced no receipt (exit $($child.ExitCode))."
    }
    $report = Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json
    if ($Probe -eq 'isolation') {
        $report | Add-Member -NotePropertyName cli_sha256 -NotePropertyValue (Get-FileHash (Join-Path $bin 'lark-cli.exe')).Hash
        foreach ($case in @('ordinary', 'container')) {
            $path = Join-Path $output "$case.status"
            $ready = $false
            if (Test-Path -LiteralPath $path -PathType Leaf) {
                # auth status can exit successfully with missing credentials.
                # Do not log or upload its raw JSON or any profile data.
                $auth = Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
                $ready = $auth.appId -ceq 'cli_0000000000000000' -and $auth.dpopMode -ceq 'required' -and
                    $auth.identities.bot.status -ceq 'ready'
            }
            $report | Add-Member -NotePropertyName "$($case)_ready" -NotePropertyValue $ready
            if (-not $ready) { $report.status = 'failed' }
        }
    }
    $report | Add-Member -NotePropertyName commit -NotePropertyValue $env:GITHUB_SHA
    $report | Add-Member -NotePropertyName os -NotePropertyValue ([Environment]::OSVersion.VersionString)
    $directory = Join-Path $env:GITHUB_WORKSPACE 'evidence\windows-p0'
    New-Item -ItemType Directory -Path $directory -Force | Out-Null
    $json = $report | ConvertTo-Json -Depth 6
    $json | Set-Content -LiteralPath (Join-Path $directory "$Probe.json") -Encoding utf8NoBOM
    Write-Output $json
    if ($child.ExitCode -ne 0 -or $report.status -ne 'passed' -or $report.elevated -ne $false) {
        throw "$Probe acceptance failed."
    }
} finally {
    if ($user) { Remove-LocalUser -SID $user.SID }
    # The runner destroys the VM and the disposable profile after this job.
}
