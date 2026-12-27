# rcc Windows build script (PowerShell)
# usage: powershell -ExecutionPolicy Bypass -File build.ps1
$ErrorActionPreference = "Stop"

Write-Host "==> checking the Rust toolchain" -ForegroundColor Cyan
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $cargoPath = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    if (Test-Path $cargoPath) {
        $env:Path = (Join-Path $env:USERPROFILE ".cargo\bin") + ";" + $env:Path
    } else {
        Write-Host "cargo not found, install Rust first: https://rustup.rs" -ForegroundColor Red
        exit 1
    }
}
cargo --version

Write-Host "==> building rcc (release)" -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { exit 1 }

Write-Host "==> assembling the release directory dist\" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item target\release\rcc.exe dist\rcc.exe -Force
if (Test-Path dist\include) { Remove-Item dist\include -Recurse -Force }
Copy-Item include dist\include -Recurse -Force

Write-Host "==> self-check" -ForegroundColor Cyan
$src = Join-Path $env:TEMP "rcc_selfcheck.c"
Set-Content -Path $src -Encoding ASCII -Value @'
#include <stdio.h>
int main(void) { printf("rcc build ok\n"); return 0; }
'@
& .\dist\rcc.exe -o (Join-Path $env:TEMP "rcc_selfcheck.exe") $src
if ($LASTEXITCODE -ne 0) { Write-Host "build failed" -ForegroundColor Red; exit 1 }
& (Join-Path $env:TEMP "rcc_selfcheck.exe")

Write-Host ""
Write-Host "done: dist\rcc.exe" -ForegroundColor Green
Write-Host "add dist to PATH, or:"
Write-Host '  $env:Path = "' + (Resolve-Path dist).Path + ';' + $env:Path
Write-Host ""
Write-Host "note: rcc.exe needs clang as its assembler and linker (it only has to be on PATH)."
