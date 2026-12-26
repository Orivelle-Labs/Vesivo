#Requires -Version 7.0
# Runs only as one disposable standard user in the packaging fixture. No test
# switch, service command, login operation or renderer injection is involved.
param(
    [Parameter(Mandatory)][string]$OwnerSid,
    [Parameter(Mandatory)][ValidateSet('fresh','reopen','blocked','foreign','redirect','desktop','installing')][string]$Action,
    [Parameter(Mandatory)][string]$ServiceName
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$step = 'identity'
$cwd = (Get-Location).ProviderPath
$marker = Join-Path $cwd "$Action.result"
$stamp = Join-Path $cwd 'profile.fixture'
$channel = 'Vesivo-Engineering'

function Assert-Fixture {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    try {
        if (!$IsWindows -or ![Environment]::Is64BitProcess -or
            $identity.User.Value -cne $OwnerSid -or $identity.Name -notmatch '\\vsp5[a-z0-9_-]+$' -or
            [Security.Principal.WindowsPrincipal]::new($identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -or
            $ServiceName -cnotmatch '^VesivoFeishu-[a-f0-9]{24}$' -or
            $cwd -eq $PSScriptRoot -or (Test-Path -LiteralPath $marker)) { throw 'identity' }
    } finally { $identity.Dispose() }
    $hash = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes("$channel|$OwnerSid"))
    $derived = 'VesivoFeishu-' + [Convert]::ToHexString($hash).Substring(0,24).ToLowerInvariant()
    if (($Action -eq 'foreign') -eq ($ServiceName -ceq $derived)) { throw 'binding' }
    if ($env:VESIVO_DATA_DIR -or $env:VESIVO_CLI_PATH -or $env:WEBVIEW2_USER_DATA_FOLDER -or
        $env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER -or $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS) { throw 'environment' }
}

function New-PrivateRoot([string]$Path) {
    if (Test-Path -LiteralPath $Path) { throw 'existing' }
    $acl = [Security.AccessControl.DirectorySecurity]::new()
    $acl.SetSecurityDescriptorSddlForm("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;$OwnerSid)")
    $null = [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($Path), $acl)
}

function Assert-File([string]$Path) {
    $item = Get-Item -Force -LiteralPath $Path
    if ($item.PSIsContainer -or !$item.Length -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'regular'
    }
}

function Initialize-Profile {
    $script:step = 'profile'
    $script:saved = $false
    if ([IO.File]::Exists($stamp)) {
        Assert-File $stamp
        $prior = [IO.File]::ReadAllText($stamp)
        if ($prior -cnotin 'empty','saved') { throw 'stamp' }
        $script:saved = $prior -ceq 'saved'
        Assert-File $database
    } elseif ($Action -in 'fresh','blocked') {
        # Never open an existing user database that was not created here.
        New-PrivateRoot $data
    } else { throw 'first_run' }
    if (($Action -in 'reopen','desktop' -and !$saved) -or ($Action -eq 'fresh' -and $saved)) {
        throw 'sequence'
    }
    $item = Get-Item -Force -LiteralPath $data
    $sidType = [Security.Principal.SecurityIdentifier]
    $acl = [IO.FileSystemAclExtensions]::GetAccessControl([IO.DirectoryInfo]$item)
    if (!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        !$acl.AreAccessRulesProtected -or $acl.GetOwner($sidType).Value -cne $OwnerSid) { throw 'owner' }
    foreach ($grant in $acl.GetAccessRules($true, $true, $sidType)) {
        if ($grant.IdentityReference.Value -cnotin $OwnerSid,'S-1-5-18') { throw 'access' }
    }
}

function Assert-ProfileDenied {
    $script:step = 'profile_denial'
    # The administrator separately verifies this exact service profile exists.
    $path = Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) "Vesivo\$ServiceName\profile"
    try {
        $null = [IO.Directory]::GetFileSystemEntries($path)
        throw 'readable'
    } catch [UnauthorizedAccessException] {}
}

function Set-WorkerEnvironment([Diagnostics.ProcessStartInfo]$Info, [string]$Path) {
    # Same private environment and transport as test/windows/service/desktop.ps1.
    # For redirect, only the root identity differs from a valid invocation.
    $root = '\\?\' + $Path
    $base = "$root\external\v1\worker"
    foreach ($dir in 'cwd', 'home', 'tmp', 'config', 'cache', 'data', 'state', 'logs') {
        $null = [IO.Directory]::CreateDirectory("$base\$dir")
    }
    $Info.WorkingDirectory = Join-Path $Path 'external\v1\worker\cwd'
    $windows = [Environment]::GetFolderPath('Windows')
    $variables = @{
        SystemRoot = $windows; WINDIR = $windows; PATH = [Environment]::SystemDirectory
        LANG = 'en_US.UTF-8'; LC_ALL = 'en_US.UTF-8'; NO_COLOR = '1'
        VESIVO_DATA_DIR = $root; VESIVO_CLI_PATH = $cli; VESIVO_EXTERNAL_PROFILE = 'owned-desktop-v1'
        HOME = "$base\home"; TMPDIR = "$base\tmp"; TMP = "$base\tmp"; TEMP = "$base\tmp"
        XDG_CONFIG_HOME = "$base\config"; XDG_CACHE_HOME = "$base\cache"
        XDG_DATA_HOME = "$base\data"; XDG_STATE_HOME = "$base\state"
    }
    $Info.Environment.Clear()
    foreach ($entry in $variables.GetEnumerator()) { $Info.Environment[$entry.Key] = $entry.Value }
}

function Invoke-WorkerRequest([string]$Method, $Revision = $null) {
    $id = 'native-' + [guid]::NewGuid().ToString('D')
    $request = @{ requestId = $id; method = $Method; params = @{} }
    if ($Method -ceq 'preferences.save' -and $Action -ceq 'fresh') {
        $request.expectedRevision = $Revision
        # Closing the release main window must use its ordinary quit path.
        $request.params = @{ appearance = 'dark'; defaultMarker = $true; automaticUpdates = $false; closeBehavior = 'quit' }
    } elseif ($Method -cnotin 'snapshot','runtime.shutdown') { throw 'method' }
    $child.StandardInput.WriteLine(($request | ConvertTo-Json -Compress))
    $child.StandardInput.Flush()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.ElapsedMilliseconds -lt 125000) {
        $packet = $child.StandardOutput.ReadLineAsync()
        if (!$packet.Wait([Math]::Max(1, 125000 - [int]$clock.ElapsedMilliseconds))) { throw 'timeout' }
        $line = $packet.GetAwaiter().GetResult()
        if (!$line) { throw 'closed' }
        $reply = ConvertFrom-Json -InputObject $line -AsHashtable
        if ($reply.event -ceq 'state') { continue }
        if ($reply.requestId -cne $id -or $reply.ok -isnot [bool] -or !$reply.ok) { throw 'reply' }
        return $reply.data
    }
    throw 'timeout'
}

function Get-CheckedSnapshot([bool]$SavedPreferences) {
    $script:step = 'snapshot'
    $snapshot = Invoke-WorkerRequest 'snapshot'
    $runtime = $snapshot.runtime
    $expected = if ($Action -ceq 'blocked') { 'blocked' } else { 'ready' }
    if ($snapshot.schemaVersion -ne 2 -or $snapshot.phase -ne 3 -or $null -eq $snapshot.revision -or
        $runtime.externalProfile.state -cne $expected -or $runtime.externalProfile.profile -cne 'vesivo-owned-v1' -or
        $runtime.engine -cne 'rust' -or $runtime.paused -ne $true -or $runtime.activeReads -ne 0 -or
        $snapshot.autonomousEnabled -ne $false -or $snapshot.writesEnabled -ne $false -or
        $snapshot.chats -isnot [array] -or $snapshot.chats.Count -ne 0 -or $null -ne $snapshot.connection.accountAlias) {
        throw 'snapshot'
    }
    $script:step = 'preferences'
    $pref = $snapshot.preferences
    if ($SavedPreferences) {
        if ($pref.appearance -cne 'dark' -or $pref.defaultMarker -ne $true -or
            $pref.automaticUpdates -ne $false -or $pref.closeBehavior -cne 'quit') { throw 'modified' }
    } elseif ($pref.appearance -cne 'system') { throw 'nonempty' }
    return $snapshot
}

function Test-Worker {
    $script:step = 'environment'
    $target = $data
    if ($Action -ceq 'redirect') {
        $target = Join-Path $cwd ('other-' + [guid]::NewGuid().ToString('N'))
        New-PrivateRoot $target
    }
    $info = [Diagnostics.ProcessStartInfo]::new($worker)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $info.RedirectStandardOutput = $info.RedirectStandardError = $true
    $info.StandardInputEncoding = $info.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    Set-WorkerEnvironment $info $target
    $script:step = 'launch_worker'
    $child = [Diagnostics.Process]::Start($info)
    try {
        $errors = $child.StandardError.ReadToEndAsync()
        if ($Action -ceq 'redirect') {
            $script:step = 'redirect'
            $output = $child.StandardOutput.ReadToEndAsync()
            $child.StandardInput.Close()
            if (!$child.WaitForExit(30000) -or $child.ExitCode -ne 1 -or !$output.Wait(5000) -or $output.Result.Length -ne 0 -or
                !$errors.Wait(5000) -or $errors.Result -cnotmatch '\Avesivo_worker:startup_or_storage_failure\r?\n\z' -or
                [IO.File]::Exists((Join-Path $target 'client.sqlite')) -or [IO.File]::Exists((Join-Path $target 'client.owner'))) {
                throw 'redirect'
            }
            return
        }
        $snapshot = Get-CheckedSnapshot $saved
        if ($Action -ceq 'fresh') {
            $script:step = 'save'
            $null = Invoke-WorkerRequest 'preferences.save' $snapshot.revision
            $after = Get-CheckedSnapshot $true
            if ($after.revision -le $snapshot.revision) { throw 'revision' }
        }
        if ($Action -cne 'blocked') {
            $script:step = 'live_service'
            $service = [ServiceProcess.ServiceController]::new($ServiceName)
            try {
                if ($service.Status -ne 'Running' -or $child.HasExited) { throw 'service' }
            } finally { $service.Dispose() }
        }
        $script:step = 'shutdown'
        $null = Invoke-WorkerRequest 'runtime.shutdown'
        $child.StandardInput.Close()
        if (!$child.WaitForExit(30000) -or $child.ExitCode -ne 0 -or !$errors.Wait(5000)) { throw 'exit' }
        if ($Action -ceq 'blocked' -and $errors.Result -cnotmatch '\Avesivo_worker:feishu_service_unavailable\r?\n\z') { throw 'fallback' }
        Assert-File $database
        if ([IO.File]::Exists((Join-Path $data 'client.owner')) -or
            [IO.Directory]::Exists((Join-Path $data 'external\v1\feishu'))) { throw 'profile' }
        if ($Action -cne 'blocked') { Assert-ProfileDenied }
        if ($Action -ceq 'fresh') { [IO.File]::WriteAllText($stamp, 'saved') }
        elseif (!$saved) { [IO.File]::WriteAllText($stamp, 'empty') }
    } finally {
        if (!$child.HasExited) {
            $child.Kill($true)
            if (!$child.WaitForExit(10000)) { $script:step = 'worker_cleanup'; throw 'cleanup' }
        }
        $child.Dispose()
    }
}

# Ask SCM for individual access rights without starting a service. For the GUI,
# create an unnamed job before the host runs. Only processes in this fixture's
# job can be observed or force-closed if normal shutdown fails.
function Initialize-NativeChecks {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

public sealed class VesivoPackageJob : IDisposable {
    [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr OpenSCManager(string machine, string database, uint rights);
    [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr OpenService(IntPtr manager, string name, uint rights);
    [DllImport("advapi32.dll")] static extern bool CloseServiceHandle(IntPtr handle);

    public static int AccessError(string name, uint rights) {
        IntPtr scm = OpenSCManager(null, null, 1);
        if (scm == IntPtr.Zero) throw new Win32Exception();
        try {
            IntPtr svc = OpenService(scm, name, rights);
            if (svc == IntPtr.Zero) return Marshal.GetLastWin32Error();
            CloseServiceHandle(svc);
            return 0;
        } finally { CloseServiceHandle(scm); }
    }

    [StructLayout(LayoutKind.Sequential)]
    struct StartupInfo {
        public int size;
        public IntPtr reserved, desktop, title;
        public int x, y, width, height, cols, rows, fill, flags;
        public short show, reservedSize;
        public IntPtr reservedData, input, output, error;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct ProcessInfo { public IntPtr process, thread; public int pid, tid; }
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcess(string path, IntPtr command, IntPtr processSA, IntPtr threadSA,
        bool inherit, uint flags, IntPtr env, string cwd, ref StartupInfo startup, out ProcessInfo created);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CreateJobObject(IntPtr security, string name);
    [DllImport("kernel32.dll", SetLastError=true)] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll", SetLastError=true)] static extern bool QueryInformationJobObject(IntPtr job, int kind,
        IntPtr data, int length, IntPtr written);
    [DllImport("kernel32.dll", SetLastError=true)] static extern bool TerminateJobObject(IntPtr job, uint code);
    [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr process, uint code);
    [DllImport("kernel32.dll")] static extern uint ResumeThread(IntPtr thread);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

    IntPtr job = CreateJobObject(IntPtr.Zero, null);
    public Process Start(string path, string cwd) {
        if (job == IntPtr.Zero) throw new Win32Exception();
        var startup = new StartupInfo { size = Marshal.SizeOf<StartupInfo>() };
        var none = IntPtr.Zero;
        if (!CreateProcess(path, none, none, none, false, 4 /* CREATE_SUSPENDED */, none, cwd, ref startup, out var pi))
            throw new Win32Exception();
        try {
            if (!AssignProcessToJobObject(job, pi.process)) throw new Win32Exception();
            var app = Process.GetProcessById(pi.pid);
            _ = app.Handle; // Retain this process identity even if the host exits immediately.
            if (ResumeThread(pi.thread) != 1) throw new Win32Exception();
            return app;
        } catch {
            TerminateProcess(pi.process, 1);
            throw;
        } finally {
            CloseHandle(pi.thread);
            CloseHandle(pi.process);
        }
    }

    public int[] Members() {
        int len = 8 + 256 * IntPtr.Size;
        IntPtr data = Marshal.AllocHGlobal(len);
        try {
            if (!QueryInformationJobObject(job, 3 /* JobObjectBasicProcessIdList */, data, len, IntPtr.Zero))
                throw new Win32Exception();
            int count = Marshal.ReadInt32(data, 4);
            if (count < 0 || count > 256 || count != Marshal.ReadInt32(data)) throw new InvalidOperationException();
            var result = new int[count];
            for (int i = 0; i < count; i++) result[i] = Marshal.ReadIntPtr(data, 8 + i * IntPtr.Size).ToInt32();
            return result;
        } finally { Marshal.FreeHGlobal(data); }
    }
    public bool WaitEmpty(int milliseconds) {
        var timer = Stopwatch.StartNew();
        while (Members().Length > 0) {
            if (timer.ElapsedMilliseconds >= milliseconds) return false;
            Thread.Sleep(100);
        }
        return true;
    }
    public void Dispose() {
        if (job == IntPtr.Zero) return;
        try {
            if (Members().Length != 0 && (!TerminateJobObject(job, 1) || !WaitEmpty(10000)))
                throw new InvalidOperationException();
        } finally { CloseHandle(job); job = IntPtr.Zero; }
    }
}
'@
}

function Assert-InstalledPayload {
    $script:step = 'payload'
    foreach ($path in $exe, $worker, $cli, (Join-Path $install 'THIRD-PARTY-NOTICES.txt'), (Join-Path $install 'LICENSE')) {
        Assert-File $path
    }
    $manifestPath = Join-Path $install 'resources\manifest.json'
    Assert-File $manifestPath
    $manifest = ConvertFrom-Json -InputObject ([IO.File]::ReadAllText($manifestPath)) -AsHashtable
    $paths = 'cli/lark-cli.exe', 'worker/vesivo-worker.exe', 'licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE'
    if ($manifest.platform -cne 'windows-x86_64' -or $manifest.schemaVersion -ne 5 -or
        $manifest.phase -ne 4 -or $manifest.files.Count -ne $paths.Count) { throw 'manifest' }
    foreach ($relative in $paths) {
        $path = Join-Path $install "resources\$relative"
        Assert-File $path
        $entry = @($manifest.files | Where-Object { $_.path -ceq $relative })
        if ($entry.Count -ne 1 -or (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ine $entry[0].sha256) {
            throw 'digest'
        }
    }
    $script:step = 'shortcut'
    $programs = [Environment]::GetFolderPath('CommonPrograms')
    $shortcut = Join-Path $programs 'Vesivo.lnk'
    Assert-File $shortcut
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    $item = (New-Object -ComObject Shell.Application).NameSpace($programs).ParseName('Vesivo.lnk')
    if ($link.TargetPath -ine $exe -or $link.Arguments -or
        $item.ExtendedProperty('System.AppUserModel.ID') -cne 'app.vesivo.client') { throw 'link' }
}

function Test-BlockedStartup {
    $script:step = 'maintenance_admission'
    $job = [VesivoPackageJob]::new()
    $app = $null
    try {
        $app = $job.Start($exe,$install)
        if (!$app.WaitForExit(10000) -or $app.ExitCode -ne 0) { throw 'admission' }
        if ([IO.Directory]::Exists($data)) { throw 'created_state' }
    } finally {
        if ($app) { $app.Dispose() }
        $job.Dispose()
    }
}

function Test-Desktop {
    Assert-InstalledPayload
    $script:step = 'desktop_launch'
    $job = [VesivoPackageJob]::new()
    $app = $null
    $service = [ServiceProcess.ServiceController]::new($ServiceName)
    try {
        $app = $job.Start($exe, $install)
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $stable = 0
        while ($stable -lt 3) {
            if ($app.HasExited -or $clock.ElapsedMilliseconds -ge 125000) { throw 'startup' }
            Start-Sleep -Milliseconds 350
            $app.Refresh()
            $service.Refresh()
            $script:step = 'desktop_window'
            if ($app.MainWindowHandle -eq [IntPtr]::Zero -or $app.MainWindowTitle -cne 'Vesivo' -or !$app.Responding) {
                $stable = 0
                continue
            }
            $script:step = 'desktop_runtime'
            $webview = $false
            $helper = $false
            foreach ($member in $job.Members()) {
                if ($member -eq $app.Id) { continue }
                $proc = $null
                try {
                    $proc = [Diagnostics.Process]::GetProcessById($member)
                    if ($proc.ProcessName -ieq 'msedgewebview2') { $webview = $true }
                    if ($proc.ProcessName -ieq 'vesivo-worker' -and
                        $proc.MainModule.FileName.Replace('\\?\','') -ieq $worker) { $helper = $true }
                } catch [ArgumentException] {
                    # A short-lived WebView2 subprocess may already have exited.
                } catch [InvalidOperationException] {
                    if ($proc -and !$proc.HasExited) { throw }
                } finally { if ($proc) { $proc.Dispose() } }
            }
            if ($webview -and $helper -and $service.Status -eq 'Running' -and
                [IO.File]::Exists((Join-Path $data 'client.owner'))) { $stable++ }
            else { $stable = 0 }
        }
        $script:step = 'desktop_close'
        if (!$app.CloseMainWindow() -or !$app.WaitForExit(30000) -or $app.ExitCode -ne 0) { throw 'close' }
        $script:step = 'desktop_children'
        if (!$job.WaitEmpty(25000)) { throw 'children' }
        $script:step = 'desktop_owner'
        if ([IO.File]::Exists((Join-Path $data 'client.owner'))) { throw 'owner' }
        $script:step = 'desktop_database'
        Assert-File $database
    } finally {
        $service.Dispose()
        if ($app) { $app.Dispose() }
        try { $job.Dispose() } catch { $script:step = 'desktop_cleanup'; throw }
    }
}

try {
    Assert-Fixture
    $step = 'installed'
    $install = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'Vesivo'
    $exe = Join-Path $install 'Vesivo.exe'
    $worker = Join-Path $install 'resources\worker\vesivo-worker.exe'
    $cli = Join-Path $install 'resources\cli\lark-cli.exe'
    $data = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) $channel
    $database = Join-Path $data 'client.sqlite'
    Assert-File $worker
    Assert-File $cli
    if ($Action -in 'foreign', 'blocked', 'desktop', 'installing') {
        $step = 'native_checks'
        Initialize-NativeChecks
    }
    if ($Action -ceq 'installing') {
        Test-BlockedStartup
    } elseif ($Action -ceq 'foreign') {
        $step = 'foreign_scm'
        # Both SERVICE_START and SERVICE_QUERY_STATUS must fail with access
        # denied. Missing registrations do not prove user isolation.
        foreach ($right in 0x10, 0x04) {
            if ([VesivoPackageJob]::AccessError($ServiceName, $right) -ne 5) { throw 'access' }
        }
        Assert-ProfileDenied
    } else {
        if ($Action -ceq 'blocked') {
            $step = 'unregistered'
            if ([VesivoPackageJob]::AccessError($ServiceName, 0x04) -ne 1060) { throw 'registration' }
        }
        Initialize-Profile
        if ($Action -ceq 'desktop') { Test-Desktop }
        else { Test-Worker }
    }
    $result = "passed $Action"
    $exitCode = 0
} catch {
    $result = "failed $step"
    $exitCode = 1
}
try {
    $stream = [IO.File]::Open($marker, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes($result)
        $stream.Write($bytes, 0, $bytes.Length)
    } finally { $stream.Dispose() }
} catch { exit 1 }
exit $exitCode
