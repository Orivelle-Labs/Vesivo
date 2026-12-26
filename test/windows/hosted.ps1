#Requires -Version 7.0
# Shared only by fixtures which own this disposable VM, their synthetic
# users and two fresh test trees. Never included in a shipped installation.
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:RUNNER_ARCH -ne 'X64' -or $env:GITHUB_REPOSITORY -ne 'Orivelle-Labs/Vesivo' -or
    $env:GITHUB_ACTIONS -ne 'true' -or !$IsWindows -or ![Environment]::Is64BitProcess) {
    throw 'Requires a disposable GitHub-hosted Windows x64 VM.'
}

function New-TestDirectory([string]$Path, [string]$Additional = '') {
    # Never adopt or later clean up an existing installation.
    if (Test-Path -LiteralPath $Path) { throw 'Expected a fresh fixture directory.' }
    $acl = [Security.AccessControl.DirectorySecurity]::new()
    $acl.SetSecurityDescriptorSddlForm("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)$Additional")
    $null = [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($Path), $acl)
}

function New-DesktopUser([string]$Folder, [ValidateSet('Vesivo','vsp5')][string]$Prefix = 'Vesivo') {
    $username = $Prefix + [guid]::NewGuid().ToString('N').Substring(0, 12)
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
