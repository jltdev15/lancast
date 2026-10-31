param(
    [Parameter(Mandatory=$true)][string]$GStreamerMsvcRoot,
    [Parameter(Mandatory=$true)][string]$CrtRedistRoot,
    [Parameter(Mandatory=$true)][string]$RuntimeNotices,
    [switch]$ViewerOnly
)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -and $PSVersionTable.PSVersion.Major -ge 6) { throw 'Build this package natively on Windows.' }
$root = Resolve-Path "$PSScriptRoot\..\.."
$env:PATH = "$GStreamerMsvcRoot\bin;$env:PATH"
$env:PKG_CONFIG_PATH = "$GStreamerMsvcRoot\lib\pkgconfig"
Push-Location $root
try {
    $arguments = @('build','--locked','--release','-p','lancast')
    $version = (& cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages | Where-Object { $_.name -eq 'lancast' } | Select-Object -ExpandProperty version
    if ($ViewerOnly) { $arguments += @('--features','viewer-only') }
    & cargo @arguments
    if ($LASTEXITCODE -ne 0) { throw 'The native Rust build failed.' }
    $role = if ($ViewerOnly) { 'viewer-only' } else { 'host-and-viewer' }
    $stage = "$root\.build\windows-$role"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    $notices = "$root\.build\windows-notices"
    & python "$root\packaging\collect-rust-notices.py" $notices
    if ($LASTEXITCODE -ne 0) { throw 'Rust notice collection failed.' }
    Copy-Item -Recurse -Force $RuntimeNotices "$notices\runtime"
    & python "$PSScriptRoot\bundle-runtime.py" --gstreamer $GStreamerMsvcRoot --crt $CrtRedistRoot --binary "$root\target\release\lancast.exe" --notices $notices --output $stage
    if ($LASTEXITCODE -ne 0) { throw 'Runtime import verification failed.' }
    New-Item -ItemType Directory -Force "$root\dist" | Out-Null
    & makensis "/DPAYLOAD=$stage" "/DOUTPUT=$root\dist\LANCast-$version-Windows-x64-$role-Setup.exe" "/DAPP_VERSION=$version" "/DROLE=$role" "$PSScriptRoot\lancast.nsi"
    if ($LASTEXITCODE -ne 0) { throw 'NSIS failed.' }
} finally { Pop-Location }
