@echo off
REM rcc Windows 构建（cmd 版）
setlocal
where cargo >nul 2>nul
if errorlevel 1 (
  if exist "%USERPROFILE%\.cargo\bin\cargo.exe" (
    set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
  ) else (
    echo 未找到 cargo，请先安装 Rust: https://rustup.rs
    exit /b 1
  )
)
echo ==^> 编译 rcc
cargo build --release || exit /b 1
echo ==^> 组装 dist
if not exist dist mkdir dist
copy /y target\release\rcc.exe dist\rcc.exe >nul
if exist dist\include rmdir /s /q dist\include
xcopy /e /i /q include dist\include >nul
echo.
echo 完成: dist\rcc.exe
echo 把 dist 目录加入 PATH 即可使用。
endlocal
