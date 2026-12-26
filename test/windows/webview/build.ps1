# Build the synthetic Windows-only probe, without installing the SDK or changing NuGet settings.
# Run WebViewProbe.exe <separate-empty-directory> as a standard desktop user.
# Only webview.json is evidence. Keep the ephemeral browser data out of artifacts.
param([Parameter(Mandatory)][string]$OutputDir)
$ErrorActionPreference = 'Stop'
$OutputDir = [IO.Path]::GetFullPath($OutputDir)
[IO.Directory]::CreateDirectory($OutputDir) | Out-Null
if ([IO.Directory]::GetFileSystemEntries($OutputDir).Length) { throw 'A fresh probe build directory is required.' }
$version = '1.0.3537.50'
# NuGet PackageHash (SHA512) for Microsoft.Web.WebView2 at this exact version.
$expected = 'QWnduPtmvtQjH07KtLRQgyYa857P1/cyM8stgy052d53P6WoN4mngtL0bGhs+0DyivdYVirm0GOfaRSM7bcc6w=='
$package = Join-Path $OutputDir 'webview2.nupkg'
Invoke-WebRequest -Uri "https://www.nuget.org/api/v2/package/Microsoft.Web.WebView2/$version" -OutFile $package -TimeoutSec 90
if ((Get-FileHash -LiteralPath $package -Algorithm SHA512).Hash -cne [Convert]::ToHexString([Convert]::FromBase64String($expected))) {
    throw 'Unexpected WebView2 SDK package.'
}
$sdk = [IO.Compression.ZipFile]::OpenRead($package)
try {
    foreach ($path in @(
        'lib/net462/Microsoft.Web.WebView2.Core.dll',
        'lib/net462/Microsoft.Web.WebView2.WinForms.dll',
        'runtimes/win-x64/native/WebView2Loader.dll'
    )) {
        $entry = $sdk.GetEntry($path)
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $OutputDir $entry.Name))
    }
} finally {
    $sdk.Dispose()
}
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
& $compiler /nologo /target:winexe /platform:x64 /langversion:5 /optimize+ `
    /reference:System.Windows.Forms.dll /reference:System.Drawing.dll /reference:System.Web.Extensions.dll `
    "/reference:$OutputDir\Microsoft.Web.WebView2.Core.dll" "/reference:$OutputDir\Microsoft.Web.WebView2.WinForms.dll" `
    "/out:$OutputDir\WebViewProbe.exe" "$PSScriptRoot\WebViewProbe.cs"
if ($LASTEXITCODE -ne 0) { throw 'WebView2 probe compilation failed.' }
