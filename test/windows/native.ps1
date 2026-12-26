# chrono::Local calls GetTimeZoneInformationForYear on Windows. The archived
# JS civil-day oracle needs Los Angeles, including both daylight transitions.
# Never change the time zone on a developer workstation or self-hosted runner.
[CmdletBinding()]
param([switch]$Desktop)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or
    $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_ARCH -ne 'X64' -or
    $env:GITHUB_REPOSITORY -ne 'Orivelle-Labs/Vesivo') {
    throw 'Requires a disposable Windows x64 runner hosted by GitHub.'
}

$original = (Get-TimeZone).Id
try {
    Set-TimeZone -Id 'Pacific Standard Time'
    [TimeZoneInfo]::ClearCachedData()
    $zone = Get-TimeZone
    if ($zone.Id -ne 'Pacific Standard Time' -or !$zone.SupportsDaylightSavingTime) {
        throw 'Pacific time with daylight saving rules is required for the civil-day oracle.'
    }
    Write-Host "Civil-day oracle uses $($zone.Id) on this VM"
    if ($Desktop) {
        cargo test --locked -p vesivo --lib --no-fail-fast
    } else {
        cargo test --locked -p vesivo-core -p vesivo-worker --no-fail-fast
    }
    if ($LASTEXITCODE) { throw "Native test failure ($LASTEXITCODE)" }
} finally {
    Set-TimeZone -Id $original
    [TimeZoneInfo]::ClearCachedData()
    if ((Get-TimeZone).Id -ne $original) { throw 'Failed to restore the runner time zone.' }
}
