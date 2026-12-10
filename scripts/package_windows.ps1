$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $RootDir

$AppName = "Vector Dekorin"
$OutDir = Join-Path $RootDir "dist\VectorDekorin-Windows"
$ZipPath = Join-Path $RootDir "dist\VectorDekorin-Windows.zip"

Write-Host "==> Building release binary for Windows (.exe)..."
cargo build --release --bin vector-dekorin

if (Test-Path $OutDir) { Remove-Item -Recurse -Force $OutDir }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Copy-Item "$RootDir\target\release\vector-dekorin.exe" "$OutDir\Vector Dekorin.exe"

@"
Vector Dekorin (Windows Edition)
================================
Double-click 'Vector Dekorin.exe' to launch.
Project files use the .vdek extension.
"@ | Set-Content -Path "$OutDir\README.txt" -Encoding UTF8

if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
Compress-Archive -Path "$OutDir\*" -DestinationPath $ZipPath

Write-Host "==> Done! Portable Windows app ready at:"
Write-Host "    $OutDir\Vector Dekorin.exe"
Write-Host "    $ZipPath"
