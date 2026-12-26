# rcc Windows 构建脚本（PowerShell）
# 用法: powershell -ExecutionPolicy Bypass -File build.ps1
$ErrorActionPreference = "Stop"

Write-Host "==> 检查 Rust 工具链" -ForegroundColor Cyan
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $cargoPath = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    if (Test-Path $cargoPath) {
        $env:Path = (Join-Path $env:USERPROFILE ".cargo\bin") + ";" + $env:Path
    } else {
        Write-Host "未找到 cargo，请先安装 Rust: https://rustup.rs" -ForegroundColor Red
        exit 1
    }
}
cargo --version

Write-Host "==> 编译 rcc (release)" -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { exit 1 }

Write-Host "==> 组装发布目录 dist\" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item target\release\rcc.exe dist\rcc.exe -Force
if (Test-Path dist\include) { Remove-Item dist\include -Recurse -Force }
Copy-Item include dist\include -Recurse -Force

Write-Host "==> 自检" -ForegroundColor Cyan
$src = Join-Path $env:TEMP "rcc_selfcheck.c"
Set-Content -Path $src -Encoding ASCII -Value @'
#include <stdio.h>
int main(void) { printf("rcc build ok\n"); return 0; }
'@
& .\dist\rcc.exe -o (Join-Path $env:TEMP "rcc_selfcheck.exe") $src
if ($LASTEXITCODE -ne 0) { Write-Host "编译失败" -ForegroundColor Red; exit 1 }
& (Join-Path $env:TEMP "rcc_selfcheck.exe")

Write-Host ""
Write-Host "完成：dist\rcc.exe" -ForegroundColor Green
Write-Host "把 dist  加入 PATH，或者："
Write-Host '  $env:Path = "' + (Resolve-Path dist).Path + ';' + $env:Path
Write-Host ""
Write-Host "注意：rcc.exe 需要 clang 作为汇编器/链接器（已在 PATH 中即可）。"
