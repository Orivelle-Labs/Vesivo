#Requires -Version 7.0
# Copied into the test installation by service.ps1. Only the temporary desktop
# account runs this helper, once per action. Never print native output or data.
param(
    [Parameter(Mandatory)][string]$OwnerSid,
    [Parameter(Mandatory)][string]$ServiceName,
    [Parameter(Mandatory)][ValidateSet('create', 'verify', 'clear', 'empty', 'shutdown', 'interrupt', 'reopen', 'unregistered')]
    [string]$Action
)
$ErrorActionPreference = 'Stop'
$desktop = Join-Path $PSScriptRoot 'desktop'
$worker = Join-Path $PSScriptRoot 'resources\worker\vesivo-worker.exe'
$cli = Join-Path $PSScriptRoot 'resources\cli\lark-cli.exe'
$profilePath = Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) "Vesivo\$ServiceName\profile"
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if (!$IsWindows -or $identity.User.Value -cne $OwnerSid -or
    [Security.Principal.WindowsPrincipal]::new($identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -or
    $ServiceName -cnotmatch '^VesivoFeishu-[0-9a-f]{24}$' -or (Get-Location).Path -ne $desktop) {
    throw 'Expected an ordinary user in the isolated desktop directory.'
}

function Set-WorkerEnvironment([Diagnostics.ProcessStartInfo]$Info) {
    $data = Join-Path $desktop 'local'
    if ($Action -eq 'shutdown') {
        if ([IO.Directory]::Exists($data)) { throw 'Expected fresh local data.' }
        # The data owner must be this user, not the provisioning administrator.
        $acl = [Security.AccessControl.DirectorySecurity]::new()
        $acl.SetSecurityDescriptorSddlForm("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;$OwnerSid)")
        $null = [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($data), $acl)
    } elseif (![IO.File]::Exists((Join-Path $data 'client.sqlite'))) {
        throw 'Reopening requires the previous worker database.'
    }
    # Rust canonicalize() uses verbatim DOS paths. Match external_runtime.rs,
    # including the private runtime locations and the system-only PATH.
    $root = '\\?\' + $data
    $relative = 'external\v1\worker'
    $base = "$root\$relative"
    foreach ($dir in 'cwd', 'home', 'tmp', 'config', 'cache', 'data', 'state', 'logs') {
        [IO.Directory]::CreateDirectory("$base\$dir") | Out-Null
    }
    $Info.WorkingDirectory = "$data\$relative\cwd"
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
    foreach ($item in $variables.GetEnumerator()) { $Info.Environment[$item.Key] = $item.Value }
}

function Invoke-WorkerRequest([string]$Method) {
    $id = 'native-' + [guid]::NewGuid().ToString('D')
    $request = @{ method = $Method; requestId = $id; params = @{} }
    $refuse = $Method -cin 'connection.prepare', 'data.clearConfiguration', 'data.eraseAll'
    if ($refuse) {
        $request.expectedRevision = $snapshot.revision
        switch ($Method) {
            'connection.prepare' { $request.params.acceptIndependentStorage = $true }
            'data.clearConfiguration' { $request.params.confirm = 'CLEAR_LOCAL_CONFIGURATION' }
            'data.eraseAll' { $request.params.confirm = 'ERASE_ALL_LOCAL_DATA' }
        }
    }
    $packet = $request | ConvertTo-Json -Compress
    $child.StandardInput.WriteLine($packet)
    $child.StandardInput.Flush()
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.ElapsedMilliseconds -lt 125000) {
        $read = $child.StandardOutput.ReadLineAsync()
        if (!$read.Wait(125000)) { throw 'Worker request timed out.' }
        $line = $read.GetAwaiter().GetResult()
        if (!$line) { throw 'Worker closed its response pipe.' }
        $reply = ConvertFrom-Json -InputObject $line -AsHashtable
        if ($reply.event -ceq 'state') { continue }
        if ($refuse) {
            if ($reply.requestId -cne $id -or $reply.ok -isnot [bool] -or $reply.ok -or $reply.error.kind -cne 'unsupported') {
                throw 'The worker must refuse the request when the service is missing.'
            }
            return
        }
        if ($reply.requestId -cne $id -or $reply.ok -isnot [bool] -or !$reply.ok) {
            throw 'Unexpected worker response.'
        }
        return $reply.data
    }
    throw 'No matching worker response.'
}

function Test-Lifecycle {
    $script:step = 'snapshot'
    $snapshot = Invoke-WorkerRequest 'snapshot'
    $runtime = $snapshot.runtime
    $expected = if ($Action -eq 'unregistered') { 'blocked' } else { 'ready' }
    if ($runtime.externalProfile.state -cne $expected) {
        $script:step = 'profile_state'
        throw 'Unexpected service availability.'
    }
    if ($runtime.engine -cne 'rust' -or
        $runtime.externalProfile.profile -cne 'vesivo-owned-v1' -or $runtime.paused -ne $true -or
        $runtime.activeReads -ne 0 -or $snapshot.writesEnabled -ne $false -or
        $snapshot.autonomousEnabled -ne $false -or $snapshot.chats.Count -ne 0) {
        throw 'The ready, paused, empty desktop snapshot was not returned.'
    }
    if ($Action -eq 'unregistered') {
        $script:step = 'no_fallback'
        Invoke-WorkerRequest 'connection.prepare'
        $script:step = 'cleanup_blocked'
        foreach ($method in 'data.clearConfiguration', 'data.eraseAll') {
            $snapshot = Invoke-WorkerRequest 'snapshot'
            Invoke-WorkerRequest $method
            $after = Invoke-WorkerRequest 'snapshot'
            if ($after.revision -ne ($snapshot.revision + 1) -or
                $after.runtime.externalProfile.state -cne 'blocked' -or !$after.runtime.paused -or
                $after.connection.identityState -cne $snapshot.connection.identityState -or
                $after.data.messageCount -ne $snapshot.data.messageCount -or
                $after.data.operationCount -ne $snapshot.data.operationCount -or
                $after.preferences.appearance -cne $snapshot.preferences.appearance) {
                throw 'Refused cleanup changed the local profile.'
            }
        }
        if ([IO.Directory]::Exists((Join-Path $desktop 'local\external\v1\feishu'))) {
            throw 'A desktop Feishu profile was created.'
        }
    } else {
        $script:step = 'live_service'
        $service = [ServiceProcess.ServiceController]::new($ServiceName)
        try {
            if ($service.Status -ne 'Running' -or $child.HasExited) { throw 'Service or worker not running.' }
        } finally { $service.Dispose() }
    }

    $script:step = $Action
    if ($Action -eq 'interrupt') {
        # Simulate abrupt loss of the authenticated owner. Do not signal the
        # SCM service or close stdin before terminating the worker.
        $child.Kill()
        if (!$child.WaitForExit(15000) -or $child.ExitCode -eq 0) { throw 'Worker was not interrupted.' }
    } else {
        $null = Invoke-WorkerRequest 'runtime.shutdown'
        $child.StandardInput.Close()
        if (!$child.WaitForExit(30000) -or $child.ExitCode -ne 0) { throw 'Worker did not exit cleanly.' }
    }
}

$step = 'prepare'
$child = $null
$marker = Join-Path $desktop "$Action.result"
try {
    $info = [Diagnostics.ProcessStartInfo]::new($worker)
    $info.WorkingDirectory = $desktop
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardInputEncoding = $info.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $probe = $Action -in 'create', 'verify', 'clear', 'empty'
    if ($probe) {
        $info.ArgumentList.Add('--windows-acceptance')
        $info.ArgumentList.Add($Action)
    } else {
        Set-WorkerEnvironment $info
    }
    $step = 'launch'
    $child = [Diagnostics.Process]::Start($info)
    $errors = $child.StandardError.ReadToEndAsync()
    if ($probe) {
        $step = 'probe'
        $output = $child.StandardOutput.ReadToEndAsync()
        if (!$child.WaitForExit(150000) -or $child.ExitCode -ne 0 -or !$output.Wait(5000) -or
            $output.Result -cnotmatch "\AVESIVO_WINDOWS_OK $Action(?:\r?\n)?\z") {
            if ($child.HasExited -and $errors.Wait(5000) -and
                $errors.Result -cmatch '\AVESIVO_WINDOWS_FAIL ([a-z_]{1,48})(?:\r?\n)?\z') {
                $step = $Matches[1]
            }
            throw 'Synthetic worker acceptance failed.'
        }
    } else {
        Test-Lifecycle
    }
    if (!$errors.Wait(5000)) { throw 'Worker still holds an output stream.' }
    $step = 'profile_denial'
    # The supervisor verifies existence separately. A missing path, other
    # failure, or a readable empty directory is not proof of isolation.
    try {
        $null = [IO.Directory]::GetFileSystemEntries($profilePath)
        throw 'Desktop can enumerate the service profile.'
    } catch [UnauthorizedAccessException] {}
    [IO.File]::WriteAllText($marker, "passed $Action")
} catch {
    [IO.File]::WriteAllText($marker, "failed $step")
    exit 1
} finally {
    if ($child) {
        if (!$child.HasExited) { $child.Kill($true); $null = $child.WaitForExit(10000) }
        $child.Dispose()
    }
}
