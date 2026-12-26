#Requires -Version 7.0
[CmdletBinding(DefaultParameterSetName='Rehearsal')]
param(
    [Parameter(ParameterSetName='Rehearsal', Mandatory)]$Baseline,
    [Parameter(ParameterSetName='Engineering', Mandatory)][switch]$Engineering,
    [Parameter(Mandatory)]$Candidate
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\..\hosted.ps1"

$root = Join-Path $env:RUNNER_TEMP ('Vesivo package ' + [guid]::NewGuid().ToString('N'))
$base = Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) 'Vesivo'
$programs = [Environment]::GetFolderPath('ProgramFiles')
$app = Join-Path $programs 'Vesivo'
$old = Join-Path $programs 'Vesivo.Previous'
$link = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Vesivo.lnk'
$key = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Vesivo'
$uninstall = Join-Path $app 'Uninstall.exe'
$driver = Join-Path $root 'user.ps1'
$users = [Collections.Generic.List[object]]::new()
$report = [ordered]@{
    commit=$env:GITHUB_SHA; os=[Environment]::OSVersion.VersionString
    previous=($Engineering ? $null : $Baseline.Receipt); candidate=$Candidate.Receipt
    status='failed'; step='inputs'; checks=@(); cleanup_errors=@()
    live_login='not_tested'; interactive_uac='not_tested'; service_hives='windows_managed_on_disposable_runner'
}

function Get-ServiceName($User) {
    $bytes = [Text.Encoding]::UTF8.GetBytes("Vesivo-Engineering|$($User.sid)")
    return 'VesivoFeishu-' + [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).Substring(0,24).ToLowerInvariant()
}
function Invoke-Setup([string]$Step, $Build, $User, [int]$Expected=0) {
    $report.step = $Step
    $path = $Build.Installer
    if ((Get-FileHash -LiteralPath $path).Hash -ne $Build.Receipt.sha256) { throw 'Installer changed.' }
    $proc = Start-Process -FilePath $path -ArgumentList '/S',"/OwnerSid=$($User.sid)" -Wait -PassThru
    try {
        if ($proc.ExitCode -ne $Expected) {
            throw "Unexpected installer result $($proc.ExitCode) at $Step (expected $Expected)."
        }
    } finally {
        $proc.Dispose()
        if (Get-ChildItem -LiteralPath $programs -Filter 'Vesivo.Setup-*') { $report.cleanup_errors += 'setup_stage' }
        if (Get-ChildItem -LiteralPath ([IO.Path]::GetDirectoryName($link)) -File -Force |
            Where-Object Name -Match '^Vesivo\.[a-f0-9-]{36}\.lnk$') { $report.cleanup_errors += 'temporary_link' }
    }
    if ($report.cleanup_errors.Count) { throw 'Temporary setup files were left behind.' }
    $report.checks += $Step
    Write-Host "Verified $Step"
}
function Confirm-Install($Build, [object[]]$Registered) {
    $product = Get-ItemProperty -LiteralPath $key
    if ($product.DisplayVersion -cne $Build.Receipt.version -or $product.InstallLocation -ine $app -or
        $product.UninstallString -ine ('"' + $uninstall + '"') -or !(Test-Path -LiteralPath $uninstall) -or
        !(Test-Path -LiteralPath $link) -or (Test-Path -LiteralPath $old)) { throw 'Unexpected shell registration.' }
    $acl = Get-Acl -LiteralPath $link
    $rules = $acl.GetAccessRules($true,$true,[System.Security.Principal.SecurityIdentifier])
    $access = @{}
    foreach ($rule in $rules) {
        if ($rule.AccessControlType -ne 'Allow' -or $rule.IsInherited) { throw 'Unexpected shortcut inheritance.' }
        $access[$rule.IdentityReference.Value] = [int]$rule.FileSystemRights
    }
    if (!$acl.AreAccessRulesProtected -or $acl.GetOwner([System.Security.Principal.SecurityIdentifier]).Value -cne 'S-1-5-32-544' -or
        $rules.Count -ne 3 -or $access['S-1-5-18'] -ne 0x1f01ff -or
        $access['S-1-5-32-544'] -ne 0x1f01ff -or $access['S-1-5-11'] -ne 0x1200a9) {
        throw 'Unexpected shortcut permissions.'
    }
    $payload = $Build.Payload
    $expected = @(Get-ChildItem -LiteralPath $payload -Recurse -File)
    if ($expected.Count -ne 8 -or @(Get-ChildItem -LiteralPath $app -Recurse -File).Count -ne 9) { throw 'Unexpected inventory.' }
    foreach ($file in $expected) {
        $target = Join-Path $app ([IO.Path]::GetRelativePath($payload,$file.FullName))
        if ((Get-FileHash -LiteralPath $file.FullName).Hash -cne (Get-FileHash -LiteralPath $target).Hash) {
            throw 'Installed files differ from the verified package.'
        }
    }
    $services = @(Get-CimInstance Win32_Service -Filter "Name LIKE 'VesivoFeishu-%'")
    if ($services.Count -ne $Registered.Count) { throw 'Service count mismatch.' }
    foreach ($user in $Registered) {
        $name = Get-ServiceName $user
        $entry = Get-ItemProperty -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Services\$name"
        $expectedImage = '"{0}\resources\worker\vesivo-worker.exe" --feishu-service {1}' -f $app,$user.sid
        if ($entry.ImagePath -ine $expectedImage -or $entry.ObjectName -ine "NT SERVICE\$name" -or
            $entry.Type -ne 16 -or $entry.Start -ne 3 -or
            ($entry.RequiredPrivileges -join ',') -cne 'SeChangeNotifyPrivilege') { throw 'Unexpected registered permissions.' }
    }
    $journal = Get-Content -LiteralPath (Join-Path $base 'Setup\installation.json') -Raw | ConvertFrom-Json
    if ($null -ne $journal.change -or ($journal.current.version -join '.') -cne $Build.Receipt.version) {
        throw 'Installer left a pending transaction.'
    }
}
function Invoke-Profile($User,[string]$Action,$ServiceOwner=$User) {
    $report.step = "profile_$Action"
    $name = Get-ServiceName $ServiceOwner
    $result = Join-Path $User.directory "$Action.result"
    if (Test-Path -LiteralPath $result) { [IO.File]::Delete($result) }
    $arguments = '-NoLogo -NoProfile -NonInteractive -File "{0}" -OwnerSid {1} -ServiceName {2} -Action {3}' -f $driver,$User.sid,$name,$Action
    $exitCode = Invoke-AsUser $User (Join-Path $PSHOME 'pwsh.exe') $arguments
    $stage = 'no_marker'
    if (Test-Path -LiteralPath $result -PathType Leaf) {
        $text = [IO.File]::ReadAllText($result)
        if ($text -cmatch '^(passed|failed) [a-z_]{1,48}$') { $stage = $text }
    }
    if ($exitCode -ne 0 -or $stage -cne "passed $Action") { throw "Desktop profile $Action did not pass ($exitCode, $stage)." }
    if ($Action -in 'fresh','reopen','desktop') { Wait-ForServiceExit }
    $report.checks += "profile_$Action"
    Write-Host "Verified profile $Action"
}
function Uninstall-Vesivo {
    $report.step = 'uninstall'
    $process = Start-Process -FilePath $uninstall -ArgumentList '/S' -Wait -PassThru
    try {
        if ($process.ExitCode) { throw "Uninstall exited with $($process.ExitCode)." }
    } finally { $process.Dispose() }
    # NSIS may start a temporary copy. Verify the resulting machine state.
    foreach ($path in $app,$old,$link,$key) {
        if (Test-Path -LiteralPath $path) { throw 'An installed object was not removed.' }
    }
    if ((Get-CimInstance Win32_Service -Filter "Name LIKE 'VesivoFeishu-%'") -or
        (Get-ChildItem -LiteralPath $programs -Filter 'Vesivo.Setup-*')) { throw 'Uninstall left a service or stage.' }
    foreach ($user in $one,$two) {
        if (!(Test-Path -LiteralPath (Join-Path $base (Get-ServiceName $user)))) { throw 'An account directory was removed.' }
    }
    $report.checks += 'uninstalled_preserving_profiles'
}

function Test-Upgrade {
    Invoke-Setup 'install' $Baseline $one
    Confirm-Install $Baseline @($one)
    # A concurrent ordinary launch must exit before mapping a lasting UI,
    # creating a profile or starting any background work.
    $gate = [IO.FileStream]::new((Join-Path $programs 'Vesivo.Setup-lock'),
        [IO.FileMode]::CreateNew,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None,
        4096,[IO.FileOptions]::DeleteOnClose)
    try { Invoke-Profile $one 'installing' }
    finally { $gate.Dispose() }
    Invoke-Profile $one 'fresh'
    Invoke-Profile $one 'redirect'
    Invoke-Profile $two 'foreign' $one
    Invoke-Profile $two 'blocked'

    # Do not swap while another session is reading the installed executable.
    $active = [IO.File]::Open((Join-Path $app 'Vesivo.exe'),'Open','Read','Read')
    try { Invoke-Setup 'refuse_busy_image' $Candidate $one 36 }
    finally { $active.Dispose() }
    Confirm-Install $Baseline @($one)
    Invoke-Profile $one 'reopen'

    # An existing, unregistered per-user directory must not be adopted.
    # This fails after files switch and proves immediate rollback.
    $sentinel = Join-Path $base (Get-ServiceName $two)
    New-TestDirectory $sentinel
    try {
        Invoke-Setup 'rollback_on_registration_conflict' $Candidate $two 48
        Confirm-Install $Baseline @($one)
        Invoke-Profile $one 'reopen'
    } finally { [IO.Directory]::Delete($sentinel) }

    # Force an interrupted shell update. Recovery still needs the locked
    # shortcut and must leave a resumable intent until the lock is released.
    # The old image is already incomplete. After rollback its registration
    # must remain disabled and a new repair must still be possible.
    [IO.File]::Delete((Join-Path $app 'resources\worker\vesivo-worker.exe'))
    $busy = [IO.File]::Open($link,'Open','Read','ReadWrite')
    try { Invoke-Setup 'interrupted_shortcut' $Candidate $one 46 }
    finally { $busy.Dispose() }
    $state = Get-Content -LiteralPath (Join-Path $base 'Setup\installation.json') -Raw | ConvertFrom-Json
    if (!$state.change) { throw 'An interrupted update had no repair intent.' }
    $name = Get-ServiceName $one
    $service = Get-ItemProperty -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Services\$name"
    if ($service.Start -ne 4) { throw 'An incomplete previous image must stay disabled.' }
    $report.checks += 'damaged_predecessor_disabled'
    Invoke-Setup 'resume_previous' $Baseline $one
    Confirm-Install $Baseline @($one)
    Invoke-Profile $one 'reopen'

    Invoke-Setup 'upgrade' $Candidate $one
    Confirm-Install $Candidate @($one)
    Invoke-Profile $one 'reopen'
    # Simulate the exact protected journal left by a commit after SCM
    # registration and previous-tree cleanup, before the last disk write.
    $journalFile = Join-Path $base 'Setup\installation.json'
    $record = Get-Content -LiteralPath $journalFile -Raw | ConvertFrom-Json
    $record.change = @{ Switching = @{ next = $record.current; had_tree = $true; ready = $true } }
    [IO.File]::WriteAllText($journalFile,($record | ConvertTo-Json -Depth 8))
    [IO.File]::Delete((Join-Path $app 'resources\worker\vesivo-worker.exe'))
    Invoke-Setup 'reject_downgrade' $Baseline $one 33
    if ((Get-ItemProperty -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Services\$name").Start -ne 4) {
        throw 'Committed damaged service was re-enabled.'
    }
    # The key belongs to this disposable fixture. Model both an unknown
    # nonempty key and an interruption before the first value was written.
    $item = Get-Item -LiteralPath $key
    foreach ($property in $item.GetValueNames()) {
        Remove-ItemProperty -LiteralPath $key -Name $property
    }
    New-ItemProperty -LiteralPath $key -Name TestForeign -Value 'preserve' -PropertyType String | Out-Null
    Invoke-Setup 'reject_unrelated_registry_entry' $Candidate $one 34
    if ((Get-ItemPropertyValue -LiteralPath $key -Name TestForeign) -cne 'preserve') { throw 'Unknown registry entry changed.' }
    Remove-ItemProperty -LiteralPath $key -Name TestForeign
    Invoke-Setup 'repair_after_commit_with_empty_key' $Candidate $one
    Confirm-Install $Candidate @($one)
    Invoke-Profile $one 'reopen'
    Invoke-Setup 'register_second' $Candidate $two
    Confirm-Install $Candidate @($one,$two)
    Invoke-Profile $two 'fresh'
    Invoke-Profile $one 'foreign' $two

    $unknown = Join-Path $app 'unrecognized.test'
    [IO.File]::WriteAllText($unknown,'preserve')
    try {
        Invoke-Setup 'reject_unknown_inventory' $Candidate $one 36
        if ([IO.File]::ReadAllText($unknown) -cne 'preserve') { throw 'Unknown data changed.' }
    } finally { [IO.File]::Delete($unknown) }
    [IO.File]::Delete((Join-Path $app 'THIRD-PARTY-NOTICES.txt'))
    Invoke-Setup 'repair_missing_file' $Candidate $one
    Confirm-Install $Candidate @($one,$two)
    Invoke-Profile $two 'reopen'
    Invoke-Profile $one 'desktop'
    Uninstall-Vesivo
}

$created = $false
try {
    if ($PSCmdlet.ParameterSetName -eq 'Engineering') {
        $number = git rev-list --count HEAD
        $r = $Candidate.Receipt
        if (!$Engineering -or $LASTEXITCODE -or $number -cnotmatch '^[1-9]\d*$' -or
            $r.build -cne $number -or $r.version -cne "0.0.$number" -or $r.commit -cne $env:GITHUB_SHA -or
            $r.installer -cne "Vesivo-v0.0.$number-windows-x86_64-setup.exe" -or
            $r.platform -cne 'windows-x86_64' -or !$r.engineeringOnly -or $r.rehearsal -or
            $r.authenticode -or $r.published -or $r.onlineUpdates -or
            (Get-Item -LiteralPath $Candidate.Installer).VersionInfo.ProductVersion -cne $r.version) {
            throw 'Expected the untagged, offline engineering installer from this checkout.'
        }
    } elseif ($Baseline.Receipt.version -cne '1.2.99' -or $Candidate.Receipt.version -cne '1.3.0' -or
        !$Baseline.Receipt.rehearsal -or !$Candidate.Receipt.rehearsal -or
        $Baseline.Receipt.commit -cne $env:GITHUB_SHA -or $Candidate.Receipt.commit -cne $env:GITHUB_SHA) {
        throw 'Expected the two trusted local engineering builds.'
    }
    foreach ($path in $base,$app,$old,$link,$key) {
        if (Test-Path -LiteralPath $path) { throw 'A pre-existing installation cannot be used for this test.' }
    }
    if ((Get-CimInstance Win32_Service -Filter "Name LIKE 'VesivoFeishu-%'") -or
        (Get-ChildItem -LiteralPath $programs -Filter 'Vesivo.Setup-*')) { throw 'Expected a fresh machine.' }
    New-TestDirectory $root '(A;OICI;0x1200a9;;;AU)'
    $created = $true
    Confirm-WebViewRuntime
    Copy-Item -LiteralPath "$PSScriptRoot\user.ps1" -Destination $driver
    $one = New-DesktopUser 'one' 'vsp5'
    $two = New-DesktopUser 'two' 'vsp5'
    if ($Engineering) {
        Invoke-Setup 'install' $Candidate $one
        Confirm-Install $Candidate @($one)
        Invoke-Profile $one 'fresh'
        Invoke-Profile $one 'desktop'
        Invoke-Profile $one 'reopen'
        Invoke-Profile $two 'blocked'
        Invoke-Setup 'register_second' $Candidate $two
        Confirm-Install $Candidate @($one,$two)
        Invoke-Profile $two 'fresh'
        Invoke-Profile $one 'foreign' $two
        Uninstall-Vesivo
    } else {
        Test-Upgrade
    }

    Invoke-Setup 'reinstall' $Candidate $one
    Confirm-Install $Candidate @($one)
    Invoke-Profile $one 'reopen'
    Invoke-Profile $two 'blocked'
    Uninstall-Vesivo
    $report.step = 'complete'
    $report.status = 'passed'
} finally {
    if ($created) {
        # Never substitute fixture deletion for a successful real uninstall.
        if (Test-Path -LiteralPath $uninstall) {
            $failedAt = $report.step
            try { Uninstall-Vesivo } catch { $report.cleanup_errors += 'uninstall' }
            $report.step = $failedAt
        }
        foreach ($user in $users) {
            try { Remove-ProbeProfile $user.SID.Value } catch { $report.cleanup_errors += 'desktop_profile' }
            try { Remove-LocalUser -SID $user.SID } catch { $report.cleanup_errors += 'desktop_user' }
        }
        if (Get-CimInstance Win32_Service -Filter "Name LIKE 'VesivoFeishu-%'") {
            $report.cleanup_errors += 'service_remaining'
        } elseif (Test-Path -LiteralPath $base) {
            try { Remove-TestTree $base } catch { $report.cleanup_errors += 'retained_fixture' }
        }
        try { Remove-TestTree $root } catch { $report.cleanup_errors += 'fixture_root' }
        if ($report.cleanup_errors.Count) { $report.status='failed' }
    }
    $out = Join-Path $env:GITHUB_WORKSPACE '.local\windows\receipts'
    New-Item -ItemType Directory -Path $out -Force | Out-Null
    $json = $report | ConvertTo-Json -Depth 6
    $json | Set-Content -LiteralPath (Join-Path $out 'installer.json') -Encoding utf8NoBOM
    Write-Host "Completed stage $($report.step), cleanup errors $($report.cleanup_errors.Count)"
}
if ($report.status -ne 'passed') { throw 'Windows installer acceptance did not complete.' }
