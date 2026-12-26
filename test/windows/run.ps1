# This script provisions disposable ordinary users on a fresh, GitHub-hosted VM only.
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

function New-ProbeAccount([string]$Directory) {
    $name = 'Vesivo' + [guid]::NewGuid().ToString('N').Substring(0, 12)
    $password = ConvertTo-SecureString ('Aa9!' + [guid]::NewGuid().ToString('N')) -AsPlainText -Force
    $user = New-LocalUser -Name $name -Password $password
    $users.Add($user)
    $group = Get-LocalGroup -SID 'S-1-5-32-545'
    if ($user.SID.Value -notin (Get-LocalGroupMember -Group $group).SID.Value) {
        Add-LocalGroupMember -Group $group -Member $user
    }
    Grant-FixtureAccess $root $user.SID.Value 'RX'
    New-Item -ItemType Directory -Path $Directory | Out-Null
    & icacls.exe $Directory /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)(F)' '*S-1-5-32-544:(OI)(CI)(F)' ('*{0}:(OI)(CI)(M)' -f $user.SID.Value) | Out-Null
    if ($LASTEXITCODE) { throw 'Failed to isolate the account fixture.' }
    return @{
        sid = $user.SID.Value
        credential = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
        directory = $Directory
    }
}

function Invoke-Probe($Account, [string]$Output, [string]$Flags) {
    $argsText = ('"{0}" {1}' -f $Output, $Flags).TrimEnd()
    $child = Start-Process -FilePath $exe -WorkingDirectory $bin -ArgumentList $argsText -Credential $Account.credential -LoadUserProfile -UseNewEnvironment -PassThru
    try {
        if (-not $child.WaitForExit(150000)) {
            $child.Kill($true)
            throw "$Probe probe timed out."
        }
        $receipt = Join-Path $Output "$Probe.json"
        if (-not (Test-Path -LiteralPath $receipt -PathType Leaf)) {
            throw "$Probe produced no receipt (exit $($child.ExitCode))."
        }
        $record = Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json
        if ($child.ExitCode -ne 0 -or $record.elevated -ne $false -or $record.status -ne 'passed') {
            Write-Host ($record | ConvertTo-Json -Depth 4)
            throw "$Probe failed."
        }
        return $record
    } finally { $child.Dispose() }
}

function Invoke-IsolationCheck([string]$Role, [string]$Action, [switch]$First) {
    $actor = $accounts[$Role]
    $other = if ($Role -eq 'desktop') { 'worker' } else { 'desktop' }
    $marker = Join-Path $accounts[$other].directory 'private.marker'
    $stage = if ($First) { 'first' } else { 'again' }
    $output = Join-Path $actor.directory ([guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $output | Out-Null
    $report.step = "$Role.$Action"
    Write-Host "Checking $($report.step)"
    $record = Invoke-Probe $actor $output ('"{0}" {1} "{2}" {3}' -f $actor.sid, $Action, $marker, $stage)
    if (-not ($record.expected_identity -and $record.other_directory_denied)) { throw 'Missing identity or access control.' }
    if ($First -and -not ($record.job_kill_on_close -and $record.appcontainer_file_boundary)) { throw 'Missing job or file control.' }
    # Only booleans and phase names are exported. Raw profile and status files
    # stay in this account's private directory on the disposable VM.
    $profiles = Get-Content -LiteralPath "$output\list.json" -Raw | ConvertFrom-Json -NoEnumerate
    if ($profiles -isnot [array]) { throw 'Invalid profile list.' }
    if ($Action -in 'empty', 'remove') {
        if ($profiles.Count -ne 0) { throw 'Unexpected remaining profile.' }
    } elseif ($profiles.Count -ne 1 -or $profiles[0].appId -cne 'cli_0000000000000000' -or $profiles[0].name -cne 'vesivo') {
        throw 'Expected a single synthetic profile.'
    }
    if ($Action -ne 'empty') {
        $auth = Get-Content -LiteralPath "$output\auth.json" -Raw | ConvertFrom-Json
        if ($auth.appId -cne 'cli_0000000000000000' -or $auth.dpopMode -cne 'required' -or
            $auth.identities.bot.status -cne 'ready' -or $auth.identities.user.available -eq $true) {
            throw 'Synthetic app must be ready without a logged-in user.'
        }
    }
    $report.checks += $report.step
}

$id = [guid]::NewGuid().ToString('N')
$root = Join-Path $env:RUNNER_TEMP "vesivo-p0-$id"
$bin = Join-Path $root 'bin'
$users = [Collections.Generic.List[object]]::new()
$report = [ordered]@{ scope = $Probe; status = 'failed'; step = 'build'; checks = @() }
New-Item -ItemType Directory -Path $root | Out-Null
try {
    if ($Probe -eq 'webview') { Confirm-WebViewRuntime $root }
    $exe = Join-Path $bin "$($Probe)Probe.exe"
    & "$PSScriptRoot\$Probe\build.ps1" -OutputDir $bin
    $report.step = 'provision'
    $desktop = New-ProbeAccount (Join-Path $root 'desktop')
    if ($Probe -eq 'webview') {
        $report = Invoke-Probe $desktop $desktop.directory ''
    } else {
        $worker = New-ProbeAccount (Join-Path $root 'worker')
        if ($desktop.sid -eq $worker.sid) { throw 'The desktop and worker must have different identities.' }
        $accounts = @{ desktop = $desktop; worker = $worker }
        foreach ($account in $accounts.Values) {
            Set-Content -LiteralPath (Join-Path $account.directory 'private.marker') -Value 'private'
        }
        $report.scope = 'disposable_accounts_offline'
        $report.cli_sha256 = (Get-FileHash -LiteralPath (Join-Path $bin 'lark-cli.exe')).Hash
        Invoke-IsolationCheck desktop create -First
        Invoke-IsolationCheck worker create -First
        Invoke-IsolationCheck worker verify
        Invoke-IsolationCheck desktop verify
        Invoke-IsolationCheck desktop remove
        Invoke-IsolationCheck desktop empty
        Invoke-IsolationCheck worker verify
        Invoke-IsolationCheck desktop create
        Invoke-IsolationCheck worker verify
        Invoke-IsolationCheck worker remove
        Invoke-IsolationCheck worker empty
        Invoke-IsolationCheck desktop verify
        Invoke-IsolationCheck desktop remove
        Invoke-IsolationCheck desktop empty
        $report.elevated = $false
        $report.distinct_sids = $true
        $report.cross_account_access_denied = $true
        $report.independent_key_cleanup = $true
        $report.appcontainer_file_boundary = $true
        $report.job_kill_on_close = $true
        $report.dpop_probe = 'required'
        $report.user_binding = 'not_tested'
        $report.step = 'complete'
        $report.status = 'passed'
    }
} finally {
    foreach ($user in $users) { Remove-LocalUser -SID $user.SID }
    if ($report -is [Collections.IDictionary]) {
        $report['commit'] = $env:GITHUB_SHA
        $report['os'] = [Environment]::OSVersion.VersionString
    } else {
        $report | Add-Member -NotePropertyName commit -NotePropertyValue $env:GITHUB_SHA
        $report | Add-Member -NotePropertyName os -NotePropertyValue ([Environment]::OSVersion.VersionString)
    }
    $directory = Join-Path $env:GITHUB_WORKSPACE 'evidence\windows-p0'
    New-Item -ItemType Directory -Path $directory -Force | Out-Null
    $json = $report | ConvertTo-Json -Depth 6
    $json | Set-Content -LiteralPath (Join-Path $directory "$Probe.json") -Encoding utf8NoBOM
    Write-Output $json
}
