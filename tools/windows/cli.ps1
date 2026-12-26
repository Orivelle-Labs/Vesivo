#Requires -Version 7.0
# One verified download path for the disposable CLI probe and the desktop build.
function Get-VesivoFileHash([string]$Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
}

function Get-VesivoCliLock {
    $config = Join-Path $PSScriptRoot '..\..\config'
    $pins = Get-Content -Raw -LiteralPath (Join-Path $config 'windows-assets.json') | ConvertFrom-Json
    $source = [IO.File]::ReadAllText((Join-Path $config 'cli-lock.json')).Replace("`r`n", "`n")
    # Bind all shared metadata (including the tag and upstream source revision).
    # Ignore the checkout's choice of line endings.
    $bytes = [IO.MemoryStream]::new([Text.Encoding]::UTF8.GetBytes($source))
    try {
        $digest = (Get-FileHash -InputStream $bytes -Algorithm SHA256).Hash
    } finally {
        $bytes.Dispose()
    }
    $cli = $source | ConvertFrom-Json
    if ($pins.cliLockSha256 -ne $digest -or $cli.version -cnotmatch '^\d+\.\d+\.\d+$' -or
        $cli.tag -cne "v$($cli.version)" -or $cli.sourceRepository -cne 'https://github.com/larksuite/cli' -or
        $cli.sourceRevision -cnotmatch '^[0-9a-f]{40}$' -or $cli.license -cne 'MIT') {
        throw 'The shared CLI lock changed. Review the Windows archive and pins before proceeding.'
    }
    foreach ($pin in @($pins.archiveSha256, $pins.binarySha256, $pins.licenseSha256)) {
        if ($pin -cnotmatch '^[0-9a-f]{64}$') { throw 'Invalid Windows CLI digest.' }
    }
    [pscustomobject]@{
        Version = $cli.version
        Url = "$($cli.sourceRepository)/releases/download/$($cli.tag)/lark-cli-$($cli.version)-windows-amd64.zip"
        Pins = $pins
    }
}

function Expand-VesivoCli {
    param(
        [Parameter(Mandatory)]$Lock,
        [Parameter(Mandatory)][string]$Archive,
        [Parameter(Mandatory)][string]$Binary,
        [Parameter(Mandatory)][string]$License
    )
    if (Test-Path -LiteralPath $Archive) { throw 'A fresh CLI archive path is required.' }
    Invoke-WebRequest -Uri $Lock.Url -OutFile $Archive -TimeoutSec 120 -MaximumRetryCount 2
    if ((Get-VesivoFileHash $Archive) -cne $Lock.Pins.archiveSha256) { throw 'Unexpected Windows CLI archive.' }
    $zip = [IO.Compression.ZipFile]::OpenRead($Archive)
    try {
        # Only extract these two members. Never use ZIP paths as destinations.
        foreach ($item in @(
            @{ Name = 'lark-cli.exe'; Target = $Binary; Hash = $Lock.Pins.binarySha256; Limit = 256MB }
            @{ Name = 'LICENSE'; Target = $License; Hash = $Lock.Pins.licenseSha256; Limit = 64KB }
        )) {
            $matchesByName = @($zip.Entries | Where-Object { $_.Name -ieq $item.Name })
            if ($matchesByName.Count -ne 1 -or $matchesByName[0].Length -le 0 -or
                $matchesByName[0].Length -gt $item.Limit) { throw "Invalid CLI member $($item.Name)." }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($matchesByName[0], $item.Target)
            if ((Get-VesivoFileHash $item.Target) -cne $item.Hash) { throw "Unexpected CLI member $($item.Name)." }
        }
    } finally {
        $zip.Dispose()
    }
}
