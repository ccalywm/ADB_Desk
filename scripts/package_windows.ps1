# ADB Desk Windows 正式版打包脚本：生成 dist\ADB Desk\ADB Desk.exe + tools。
# 用法：powershell -ExecutionPolicy Bypass -File scripts\package_windows.ps1
# exe 图标与版本资源由 crates/adb-desk/assets/app.rc 在 cargo build --release 时嵌入。
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

Write-Host "==> cargo build --release"
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release 失败" }

$dist = Join-Path $root "dist\ADB Desk"
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Force -Path $dist | Out-Null

Copy-Item (Join-Path $root "target\release\adb-desk.exe") (Join-Path $dist "ADB Desk.exe")
if (Test-Path (Join-Path $root "target\release\tools")) {
    Copy-Item -Recurse (Join-Path $root "target\release\tools") (Join-Path $dist "tools")
}

Write-Host "已生成：$dist"
