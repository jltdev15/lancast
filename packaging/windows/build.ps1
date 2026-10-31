param([Parameter(Mandatory=$true)][string]$GStreamerMsvcRoot, [switch]$ViewerOnly)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -and $PSVersionTable.PSVersion.Major -ge 6) { throw 'Build this package natively on Windows.' }
$root = Resolve-Path "$PSScriptRoot\..\.."
$env:PATH = "$GStreamerMsvcRoot\bin;$env:PATH"
$env:PKG_CONFIG_PATH = "$GStreamerMsvcRoot\lib\pkgconfig"
Push-Location $root
try {
    $arguments = @('build','--locked','--release','-p','lancast')
    if ($ViewerOnly) { $arguments += @('--features','viewer-only') }
    & cargo @arguments
    if ($LASTEXITCODE -ne 0) { throw 'The native Rust build failed.' }
    if (-not (Test-Path "$PSScriptRoot\runtime\bin")) { throw 'Stage the matching GStreamer redistributable in packaging/windows/runtime and redistribution notices in licenses before running NSIS. Never download at install time.' }
    if (-not (Test-Path "$PSScriptRoot\licenses")) { throw 'Redistribution notices are required.' }
    New-Item -ItemType Directory -Force "$root\dist" | Out-Null
    & makensis "$PSScriptRoot\lancast.nsi"
    if ($LASTEXITCODE -ne 0) { throw 'NSIS failed.' }
} finally { Pop-Location }
