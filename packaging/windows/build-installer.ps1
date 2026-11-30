# Builds RGDraw and its Windows installer:
#   dist\RGDraw-<version>-setup.exe        (installer)
#   dist\RGDraw-<version>-windows.zip      (portable: just unzip and run)
#
# Needs Rust with the Visual Studio C++ build tools (as for any build), and
# Inno Setup 6, free from https://jrsoftware.org/isdl.php
# (or: winget install JRSoftware.InnoSetup).
#
# Run from anywhere, with RGDraw closed:
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build-installer.ps1

$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $root

$version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.+)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value
Write-Host "Building RGDraw $version ..."

cargo build --release -p rgdraw
if ($LASTEXITCODE -ne 0) { throw "cargo build failed (is RGDraw still running?)" }

$candidates = @(
    (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
    (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe"),
    (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe")
)
$iscc = $candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) {
    $cmd = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($cmd) { $iscc = $cmd.Source }
}

New-Item -ItemType Directory -Force "dist" | Out-Null
$zip = "dist\RGDraw-$version-windows.zip"
Compress-Archive -Force -Path "target\release\rgdraw.exe", "samples", "README.md", "LICENSE-MIT", "LICENSE-APACHE" -DestinationPath $zip
Write-Host "Portable zip: $zip"

if (-not $iscc) {
    Write-Warning "Inno Setup 6 wasn't found, so no installer was made. Install it from https://jrsoftware.org/isdl.php (or: winget install JRSoftware.InnoSetup) and run this again."
    exit 1
}
& $iscc "/DAppVersion=$version" "packaging\windows\rgdraw.iss"
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
Write-Host "Installer: dist\RGDraw-$version-setup.exe"
