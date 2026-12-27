@echo off
REM rcc Windows build (cmd)
setlocal
where cargo >nul 2>nul
if errorlevel 1 (
  if exist "%USERPROFILE%\.cargo\bin\cargo.exe" (
    set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
  ) else (
    echo cargo not found, install Rust first: https://rustup.rs
    exit /b 1
  )
)
echo ==^> building rcc
cargo build --release || exit /b 1
echo ==^> assembling dist
if not exist dist mkdir dist
copy /y target\release\rcc.exe dist\rcc.exe >nul
if exist dist\include rmdir /s /q dist\include
xcopy /e /i /q include dist\include >nul
echo.
echo done: dist\rcc.exe
echo add the dist directory to PATH to use it.
endlocal
