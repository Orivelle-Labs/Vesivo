#Requires -Version 7.0
# Disposable SCM fixture. Optional desktop checks use the signed WebView2 runtime.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$WorkerPath,
    [Parameter(Mandatory)][string]$ProbePath,
    [Parameter(Mandatory)][string]$CliPath,
    [string]$DesktopPath
)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:RUNNER_ARCH -ne 'X64' -or $env:GITHUB_REPOSITORY -ne 'Orivelle-Labs/Vesivo' -or
    $env:GITHUB_ACTIONS -ne 'true' -or !$IsWindows -or ![Environment]::Is64BitProcess) {
    throw 'Requires a disposable GitHub-hosted Windows x64 VM.'
}
. "$PSScriptRoot\..\..\tools\windows\cli.ps1"

function New-TestDirectory([string]$Path, [string]$Additional = '') {
    # Never adopt or later clean up an existing installation.
    if (Test-Path -LiteralPath $Path) { throw 'Expected a fresh fixture directory.' }
    $acl = [Security.AccessControl.DirectorySecurity]::new()
    $acl.SetSecurityDescriptorSddlForm("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)$Additional")
    $null = [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($Path), $acl)
}

function New-DesktopUser([string]$Folder) {
    $username = 'Vesivo' + [guid]::NewGuid().ToString('N').Substring(0, 12)
    $password = ConvertTo-SecureString ('Aa9!' + [guid]::NewGuid().ToString('N')) -AsPlainText -Force
    $user = New-LocalUser -Name $username -Password $password
    $users.Add($user)
    $sid = $user.SID.Value
    $group = Get-LocalGroup -SID 'S-1-5-32-545'
    if ($sid -notin (Get-LocalGroupMember -Group $group).SID.Value) {
        Add-LocalGroupMember -Group $group -Member $user
    }
    $path = Join-Path $root $Folder
    New-TestDirectory $path "(A;OICI;0x1301bf;;;$sid)"
    return @{
        sid = $sid; directory = $path
        credential = [pscredential]::new("$env:COMPUTERNAME\$username", $password)
    }
}

function Invoke-AsUser($Account, [string]$Program, [string]$Arguments) {
    $start = @{
        FilePath = $Program; ArgumentList = $Arguments; WorkingDirectory = $Account.directory
        Credential = $Account.credential; LoadUserProfile = $true; UseNewEnvironment = $true
        PassThru = $true
    }
    $process = Start-Process @start
    try {
        if (!$process.WaitForExit(210000)) {
            $process.Kill($true)
            $null = $process.WaitForExit(10000)
            throw 'Temporary desktop process timed out.'
        }
        return $process.ExitCode
    } finally { $process.Dispose() }
}

function Wait-ForServiceExit {
    $service = Get-Service -Name $name
    try {
        $service.WaitForStatus('Stopped', [TimeSpan]::FromSeconds(45))
    } finally { $service.Dispose() }
    $state = Get-CimInstance Win32_Service -Filter "Name='$name'"
    if (!$state -or $state.State -ne 'Stopped' -or $state.ExitCode -ne 0) {
        throw 'The service did not stop successfully on its own.'
    }
}

function Invoke-DesktopCheck([string]$Action) {
    $report.step = $Action
    Write-Host "Checking offline service lifecycle ($Action)"
    $arguments = '-NoLogo -NoProfile -NonInteractive -File "{0}" -OwnerSid {1} -ServiceName {2} -Action {3}' -f $driver, $desktop.sid, $name, $Action
    $code = Invoke-AsUser $desktop (Join-Path $PSHOME 'pwsh.exe') $arguments
    $marker = Join-Path $desktop.directory "$Action.result"
    if (![IO.File]::Exists($marker)) { throw "No desktop result ($Action, exit $code)." }
    $result = [IO.File]::ReadAllText($marker)
    if ($code -ne 0 -or $result -cne "passed $Action") {
        if ($result -cmatch '\Afailed ([a-z_]{1,48})\z') { $report.step = "$Action.$($Matches[1])" }
        throw "Desktop service check failed ($($report.step), exit $code)."
    }
    if ($Action -ceq 'unregistered') {
        $report.checks += 'unregistered_local_only'
        return
    }
    # Never stop the service to make an assertion pass. The client process
    # has exited, so the service's own peer-lifetime monitor must stop it.
    Wait-ForServiceExit
    if ((Join-Path $parent 'profile') -notin [IO.Directory]::GetDirectories($parent)) {
        throw 'The service did not create its own private profile.'
    }
    $report.checks += $Action
}

function Install-Worker([string]$Source, [string]$Expected) {
    # SCM reports STOPPED just before its process releases the executable.
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        try {
            [IO.File]::Copy($Source, $worker, $true)
            break
        } catch {
            if ($timer.ElapsedMilliseconds -ge 10000) { throw }
            Start-Sleep -Milliseconds 150
        }
    }
    if ((Get-VesivoFileHash $worker) -cne $Expected) { throw 'Worker copy mismatch.' }
}

function Confirm-WebViewRuntime {
    # Same trusted bootstrapper as the P0 WebView2 probe. The runner is
    # disposable and upstream account/data traffic is never required.
    $client = 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $pv = Get-ItemPropertyValue -LiteralPath $client -Name pv -ErrorAction SilentlyContinue
    if ($pv -and $pv -ne '0.0.0.0') { return }
    $setup = Join-Path $root 'MicrosoftEdgeWebview2Setup.exe'
    Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $setup -TimeoutSec 90
    $signature = Get-AuthenticodeSignature -LiteralPath $setup
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)') {
        throw 'Could not verify the Microsoft WebView2 Runtime installer.'
    }
    $install = Start-Process -FilePath $setup -ArgumentList '/silent', '/install' -Wait -PassThru
    if ($install.ExitCode -ne 0) { throw "WebView2 setup failed ($($install.ExitCode))." }
    Remove-Item -LiteralPath $setup
}

function Install-DesktopFixture {
    $report.step = 'desktop_resources'
    $source = (Get-Item -LiteralPath $WorkerPath).Directory.Parent
    if ($source.Name -cne 'resources') { throw 'Desktop acceptance requires the prepared resources tree.' }
    $target = Join-Path $root 'resources'
    $manifest = Join-Path $source.FullName 'manifest.json'
    $data = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json
    $layout = 'worker/vesivo-worker.exe', 'cli/lark-cli.exe', 'licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE'
    if ($data.platform -cne 'windows-x86_64' -or $data.schemaVersion -ne 5 -or $data.files.Count -ne $layout.Count) {
        throw 'Invalid Windows resource manifest.'
    }
    [IO.Directory]::CreateDirectory((Join-Path $target 'licenses')) | Out-Null
    foreach ($relative in $layout) {
        # Only these fixed names are copied. The CLI and worker are already
        # installed and must be byte-identical to the manifest's exact files.
        $entry = @($data.files | Where-Object { $_.path -ceq $relative })
        $original = Join-Path $source.FullName $relative
        $dest = Join-Path $target $relative
        if ($entry.Count -ne 1 -or (Get-VesivoFileHash $original) -cne $entry[0].sha256) {
            throw 'Resource does not match the prepared Windows manifest.'
        }
        if ($relative.StartsWith('licenses/')) { Copy-Item -LiteralPath $original -Destination $dest }
        if ((Get-VesivoFileHash $dest) -cne $entry[0].sha256) { throw 'Installed resource mismatch.' }
    }
    Copy-Item -LiteralPath $manifest -Destination $target
    $report.desktop_sha256 = Get-VesivoFileHash $DesktopPath
    Copy-Item -LiteralPath $DesktopPath -Destination $exe
    if ((Get-VesivoFileHash $exe) -cne $report.desktop_sha256) { throw 'Desktop copy mismatch.' }
}

function Invoke-DesktopStartup {
    $report.step = 'desktop_startup'
    $receipt = Join-Path $desktop.directory 'desktop.json'
    if ((Test-Path -LiteralPath $receipt) -or (Test-Path -LiteralPath (Join-Path $desktop.directory 'desktop-profile'))) {
        throw 'Desktop startup requires a fresh application profile.'
    }
    # Launch the actual host with a fresh Windows user environment, not the
    # worker environment. The host owns the app profile and WebView2 location.
    $code = Invoke-AsUser $desktop $exe '--windows-acceptance'
    if (![IO.File]::Exists($receipt)) { throw "No desktop startup receipt (exit $code)." }
    $result = Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json -AsHashtable
    if ($code -ne 0 -or $result.ok -ne $true) {
        if ($result.stage -is [string] -and $result.stage -cmatch '\A[a-z_]{1,48}\z') { $report.step = "desktop.$($result.stage)" }
        throw "Desktop startup failed ($($report.step), exit $code)."
    }
    foreach ($check in 'ok', 'window', 'snapshot', 'home', 'shutdown',
            'auth_private', 'auth_isolated', 'auth_ipc_disabled', 'auth_cleanup',
            'launch_animation', 'launch_interactive', 'launch_reduced_motion', 'power_lifecycle', 'tray_panel', 'focus_notification') {
        if ($result[$check] -isnot [bool] -or !$result[$check]) { throw "Missing desktop check ($check)." }
    }
    Wait-ForServiceExit
    $report.checks += 'desktop_window', 'desktop_snapshot', 'desktop_home', 'desktop_shutdown'
    $report.checks += 'auth_private', 'auth_isolated', 'auth_ipc_disabled', 'auth_cleanup'
    $report.checks += 'launch_animation', 'launch_interactive', 'launch_reduced_motion', 'power_lifecycle', 'tray_panel', 'focus_notification'
}

function Remove-ProbeProfile([string]$Sid) {
    if ($Sid -notin $users.SID.Value) { throw 'Unrecognized test user.' }
    $limit = [Diagnostics.Stopwatch]::StartNew()
    do {
        $entry = Get-CimInstance Win32_UserProfile -Filter "SID='$Sid'"
        if (!$entry) { return }
        if ($entry.Special -or $entry.SID -cne $Sid) { throw 'Unexpected system-owned profile.' }
        if (!$entry.Loaded) {
            $entry | Remove-CimInstance -ErrorAction Stop
            if (!(Get-CimInstance Win32_UserProfile -Filter "SID='$Sid'")) { return }
        }
        Start-Sleep -Milliseconds 500
    } while ($limit.ElapsedMilliseconds -lt 30000)
    throw 'A temporary desktop profile is still loaded.'
}

function Confirm-RetiredService {
    if (!$registered -or !$reportServiceSid -or $reportServiceSid -notlike 'S-1-5-80-*') {
        throw 'Unverified service identity.'
    }
    $limit = [Diagnostics.Stopwatch]::StartNew()
    do {
        $service = Get-CimInstance Win32_Service -Filter "Name='$name'"
        $processes = @(Get-CimInstance Win32_Process -Filter "Name='vesivo-worker.exe' OR Name='lark-cli.exe' OR Name='vesivo.exe'")
        if (!$service -and !$processes.Count) { break }
        if ($limit.ElapsedMilliseconds -gt 30000) { throw 'Service registration or owned processes remain.' }
        Start-Sleep -Milliseconds 250
    } while ($true)
    $report.checks += 'service_unregistered', 'processes_exited'
    $entry = Get-CimInstance Win32_UserProfile -Filter "SID='$reportServiceSid'"
    if (!$entry) {
        $report.system_profile = 'absent'
        return
    }
    if ($entry.SID -cne $reportServiceSid) { throw 'Unexpected service profile identity.' }
    # SCM creates the virtual account profile. On Windows Server 2025 its
    # registry hive can stay loaded after all processes and the service are
    # gone. Do not unload an OS-owned hive or confuse it with application
    # credential deletion. Only this disposable VM owns the residual profile.
    if ($entry.Loaded -or $entry.Special) {
        if ($report.checks -cnotcontains 'final_inventory_empty' -or
            $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
            ($entry.Loaded -and !(Test-Path -LiteralPath ("Registry::HKEY_USERS\" + $reportServiceSid)))) {
            throw 'Retained system profile without verified empty application state.'
        }
        $report.system_profile = 'retained_by_windows_until_vm_disposal'
        Write-Host 'The OS owns the retired virtual profile. Its application credential inventory is empty.'
        return
    }
    $entry | Remove-CimInstance -ErrorAction Stop
    if (Get-CimInstance Win32_UserProfile -Filter "SID='$reportServiceSid'") { throw 'Unloaded profile not removed.' }
    $report.system_profile = 'removed'
}

function Remove-TestTree([string]$Path) {
    # The service and desktop each own protected, non-inheriting subtrees.
    # Reclaim only these newly created fixture trees, after every process has
    # exited. Do not follow links or emit private profile names in CI logs.
    if ($Path -notin @($root, $base)) { throw 'Unexpected fixture root.' }
    function Remove-FixtureDirectory([IO.DirectoryInfo]$Directory) {
        if ($Directory.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw [IO.InvalidDataException]::new('Unexpected link.') }
        try { $children = $Directory.GetFileSystemInfos() }
        catch [UnauthorizedAccessException] {
            # Enumerate the parent first. A recursive grant cannot reach a
            # protected child until the owner of that directory is changed.
            & takeown.exe /F $Directory.FullName /A *> $null
            if ($LASTEXITCODE) { throw [IO.IOException]::new('Fixture ownership failed.') }
            & icacls.exe $Directory.FullName /grant:r '*S-1-5-32-544:F' /L /Q *> $null
            if ($LASTEXITCODE) { throw [UnauthorizedAccessException]::new('Fixture ACL failed.') }
            $children = $Directory.GetFileSystemInfos()
        }
        foreach ($child in $children) {
            if ($child.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw [IO.InvalidDataException]::new('Unexpected link.') }
            if ($child -is [IO.DirectoryInfo]) { Remove-FixtureDirectory $child }
            else { $child.Delete() }
        }
        $Directory.Delete()
    }
    Remove-FixtureDirectory ([IO.DirectoryInfo]::new($Path))
}

$root = Join-Path $env:RUNNER_TEMP ('Vesivo service ' + [guid]::NewGuid().ToString('N'))
$base = Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) 'Vesivo'
$worker = Join-Path $root 'resources\worker\vesivo-worker.exe'
$cli = Join-Path $root 'resources\cli\lark-cli.exe'
$driver = Join-Path $root 'desktop.ps1'
$exe = Join-Path $root 'vesivo.exe'
$sc = Join-Path ([Environment]::SystemDirectory) 'sc.exe'
$users = [Collections.Generic.List[object]]::new()
$report = [ordered]@{
    scope = 'offline_windows_service'; commit = $env:GITHUB_SHA; os = [Environment]::OSVersion.VersionString
    status = 'failed'; step = 'inputs'; checks = @(); cleanup_errors = @()
    live_login = 'not_tested'; installer = 'not_tested'
}
$createdRoot = $createdBase = $registered = $false
$sid = $reportServiceSid = $null
try {
    $WorkerPath = (Get-Item -LiteralPath $WorkerPath).FullName
    $CliPath = (Get-Item -LiteralPath $CliPath).FullName
    $report.worker_sha256 = Get-VesivoFileHash $WorkerPath
    $ProbePath = (Get-Item -LiteralPath $ProbePath).FullName
    $report.probe_sha256 = Get-VesivoFileHash $ProbePath
    if ($DesktopPath) { $report.scope = 'offline_windows_desktop' }
    $report.cli_sha256 = (Get-VesivoCliLock).Pins.binarySha256
    if ($report.worker_sha256 -ceq $report.probe_sha256 -or (Get-VesivoFileHash $CliPath) -cne $report.cli_sha256) {
        throw 'Expected distinct release and test workers plus the pinned Windows CLI.'
    }
    $report.step = 'provision'
    New-TestDirectory $root
    $createdRoot = $true
    if ($DesktopPath) {
        $DesktopPath = (Get-Item -LiteralPath $DesktopPath).FullName
        $report.step = 'webview_runtime'
        Confirm-WebViewRuntime
        $report.step = 'provision'
    }
    $desktop = New-DesktopUser 'desktop'
    $other = New-DesktopUser 'other'
    if ($desktop.sid -eq $other.sid) { throw 'Expected two distinct desktop identities.' }
    $sha = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes("Vesivo-Development|$($desktop.sid)"))
    $name = 'VesivoFeishu-' + [Convert]::ToHexString($sha).Substring(0, 24).ToLowerInvariant()
    $account = "NT SERVICE\$name"
    $parent = Join-Path $base $name
    $command = '"{0}" --feishu-service {1}' -f $worker, $desktop.sid
    foreach ($file in $worker, $cli) {
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file)) | Out-Null
    }
    Copy-Item -LiteralPath "$PSScriptRoot\service\desktop.ps1" -Destination $driver
    Copy-Item -LiteralPath $CliPath -Destination $cli
    if ((Get-VesivoFileHash $cli) -cne $report.cli_sha256) { throw 'CLI copy mismatch.' }
    if ($DesktopPath) { Install-Worker $WorkerPath $report.worker_sha256 }
    else { Install-Worker $ProbePath $report.probe_sha256 }

    & $sc create $name type= own start= demand binPath= $command obj= $account | Out-Null
    if ($LASTEXITCODE) { throw 'Could not register the temporary service.' }
    $registered = $true
    $sid = [Security.Principal.NTAccount]::new($account).Translate([Security.Principal.SecurityIdentifier]).Value
    if (!$sid.StartsWith('S-1-5-80-') -or $sid -in $desktop.sid, $other.sid) { throw 'Invalid virtual account.' }
    $reportServiceSid = $sid
    & $sc privs $name SeChangeNotifyPrivilege | Out-Null
    if ($LASTEXITCODE) { throw 'Could not restrict service privileges.' }
    $config = Get-ItemProperty -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Services\$name"
    if ($config.ImagePath -cne $command -or $config.ObjectName -cne $account -or
        $config.Type -ne 16 -or $config.Start -ne 3 -or
        ($config.RequiredPrivileges -join ',') -cne 'SeChangeNotifyPrivilege') {
        throw 'Unexpected on-demand service configuration.'
    }
    # RX on the immutable installation only. The two user directories have
    # protected DACLs, so this grant cannot propagate into either of them.
    & icacls.exe $root /grant:r ('*{0}:(OI)(CI)(RX)' -f $sid) ('*{0}:(OI)(CI)(RX)' -f $desktop.sid) | Out-Null
    if ($LASTEXITCODE) { throw 'Could not authorize read-only access to the installation.' }
    # Go EvalSymlinks resolves the case of every component with FindFirstFile.
    # Allow only this service to list the parent, with no write or inheritance.
    New-TestDirectory $base "(A;;0x1200a1;;;$sid)"
    $createdBase = $true
    # Read/execute, add files/subdirectories and delete children on the
    # service parent only. The service creates "profile" with its own DACL.
    New-TestDirectory $parent "(A;;0x1200ef;;;$sid)"
    & $sc sdset $name ('D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;CCLCRP;;;{0})' -f $desktop.sid) | Out-Null
    if ($LASTEXITCODE) { throw 'Could not authorize the designated desktop SID.' }

    $report.step = 'other_start_denied'
    if ((Invoke-AsUser $other $sc "start $name") -ne 5) { throw 'Expected ERROR_ACCESS_DENIED for the other account.' }
    $report.checks += 'other_start_denied'
    if (!$DesktopPath) {
        foreach ($action in 'create', 'verify', 'clear', 'empty') { Invoke-DesktopCheck $action }
        $report.step = 'production_copy'
        Install-Worker $WorkerPath $report.worker_sha256
    } else { Install-DesktopFixture }
    foreach ($action in 'shutdown', 'interrupt', 'reopen') { Invoke-DesktopCheck $action }
    if ($DesktopPath) { Invoke-DesktopStartup }
    if ((Get-VesivoFileHash $cli) -cne $report.cli_sha256 -or (Get-VesivoFileHash $worker) -cne $report.worker_sha256) {
        throw 'The installed worker or CLI changed during acceptance.'
    }
    $report.checks += 'desktop_profile_denied', 'service_self_stop', 'production_profile_ready'
    $report.step = 'inventory'
    Install-Worker $ProbePath $report.probe_sha256
    Invoke-DesktopCheck 'empty'
    $report.checks += 'final_inventory_empty'
    Install-Worker $WorkerPath $report.worker_sha256
    $report.step = 'retire'
} finally {
    # Continue independent cleanups and retain a sanitized report on failure.
    if ($registered) {
        try {
            $service = Get-Service -Name $name
            try {
                if ($service.Status -eq 'StartPending') {
                    $service.WaitForStatus('Running', [TimeSpan]::FromSeconds(45))
                }
                if ($service.Status -ne 'Stopped') {
                    if ($service.Status -ne 'StopPending') { Stop-Service -InputObject $service -NoWait }
                    $service.WaitForStatus('Stopped', [TimeSpan]::FromSeconds(45))
                }
            } finally { $service.Dispose() }
        } catch { $report.cleanup_errors += 'stop' }
        & $sc delete $name | Out-Null
        if ($LASTEXITCODE) { $report.cleanup_errors += 'unregister' }
        elseif ($reportServiceSid) {
            try {
                Confirm-RetiredService
                if ($report.step -ceq 'retire') {
                    Invoke-DesktopCheck 'unregistered'
                    $report.step = 'complete'
                    $report.status = 'passed'
                }
            } catch { $report.cleanup_errors += 'service_profile_' + $_.Exception.GetType().Name }
        }
    }
    if ($createdBase) {
        try { Remove-TestTree $base } catch { $report.cleanup_errors += 'service_tree_' + $_.Exception.GetType().Name }
    }
    if ($createdRoot) {
        try { Remove-TestTree $root } catch { $report.cleanup_errors += 'installation_' + $_.Exception.GetType().Name }
    }
    foreach ($user in $users) {
        try { Remove-ProbeProfile $user.SID.Value } catch { $report.cleanup_errors += 'desktop_profile' }
        try { Remove-LocalUser -SID $user.SID } catch { $report.cleanup_errors += 'desktop_user' }
    }
    if ($createdBase -and (Test-Path -LiteralPath $base)) { $report.cleanup_errors += 'service_tree_remaining' }
    if ($createdRoot -and (Test-Path -LiteralPath $root)) { $report.cleanup_errors += 'installation_remaining' }
    if ($report.cleanup_errors.Count) { $report.status = 'failed' }
    elseif ($createdRoot -and $createdBase -and $users.Count -eq 2) {
        $report.checks += 'fixture_files_removed', 'desktop_accounts_removed'
    }
    $directory = Join-Path $env:GITHUB_WORKSPACE 'evidence\windows-p2'
    New-Item -ItemType Directory -Path $directory -Force | Out-Null
    $json = $report | ConvertTo-Json -Depth 4
    $json | Set-Content -LiteralPath (Join-Path $directory 'service.json') -Encoding utf8NoBOM
    Write-Output $json
}
if ($report.status -ne 'passed') { throw 'The service fixture did not clean up successfully.' }
