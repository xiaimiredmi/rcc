@echo off
setlocal EnableExtensions EnableDelayedExpansion
title rcc installer
color 07

echo ==================================================
echo    rcc  -  self-contained C compiler  installer
echo ==================================================
echo.
echo This window is: %~f0
echo Looking for rcc.exe next to this file...
echo.

set "HERE=%~dp0"
set "SRC="

if exist "%HERE%rcc.exe"        set "SRC=%HERE%rcc.exe"
if not defined SRC if exist "%HERE%win64\rcc.exe" set "SRC=%HERE%win64\rcc.exe"
if not defined SRC if exist "%HERE%win32\rcc.exe" set "SRC=%HERE%win32\rcc.exe"
if not defined SRC if exist "%HERE%..\rcc.exe"    set "SRC=%HERE%..\rcc.exe"
if not defined SRC if exist "%HERE%..\win64\rcc.exe" set "SRC=%HERE%..\win64\rcc.exe"

if not defined SRC goto noexe

echo Found: %SRC%
echo.

set "INCSRC="
if exist "%HERE%include"            set "INCSRC=%HERE%include"
if not defined INCSRC if exist "%HERE%win64\include" set "INCSRC=%HERE%win64\include"
if not defined INCSRC if exist "%HERE%win32\include" set "INCSRC=%HERE%win32\include"
if not defined INCSRC if exist "%HERE%..\include"    set "INCSRC=%HERE%..\include"

rem ---- install directory: a system location users do not browse ----
rem ProgramData is hidden by default, and the versioned subfolder means an
rem upgrade never overwrites a working install.
set "RCCVER=1.4.14"
set "DEST=C:\ProgramData\rcc\%RCCVER%"
rem no admin rights? fall back to the per-user profile
if not exist "C:\ProgramData" set "DEST=%LOCALAPPDATA%\rcc\%RCCVER%"
if defined RCC_NOADMIN set "DEST=%LOCALAPPDATA%\rcc\%RCCVER%"
if defined RCC_HOME set "DEST=%RCC_HOME%"

echo [1/4] install to: %DEST%
if not exist "%DEST%" mkdir "%DEST%" 2>nul
if not exist "%DEST%" goto destfail

copy /y "%SRC%" "%DEST%\rcc.exe" >nul
if errorlevel 1 goto copyfail
echo       rcc.exe copied

if not defined INCSRC goto noinc
if exist "%DEST%\include" rmdir /s /q "%DEST%\include"
xcopy /e /i /q /y "%INCSRC%" "%DEST%\include" >nul
echo       include copied
goto pathstep

:noinc
echo       WARN: include folder not found, headers will be missing
goto pathstep

:pathstep
echo.
echo [2/4] claim PATH and drop older installs
rem Every previous version left its own "...\rcc\<ver>" entry in PATH and
rem kept its folder, so "where rcc" could still resolve to the old binary.
rem rcc-path.ps1 removes every rcc version directory from the user PATH,
rem puts the one being installed first, drops machine-wide leftovers when
rem the shell is elevated, and deletes the older version folders.
set "RCCDIR=%DEST%"
if exist "%~dp0rcc-path.ps1" goto runpath
echo       WARN: rcc-path.ps1 missing, doing a minimal PATH append
powershell -NoProfile -ExecutionPolicy Bypass -Command "$p=[Environment]::GetEnvironmentVariable('Path','User'); if($p -eq $null){$p=''}; $a=@($p -split ';' | Where-Object {$_ -ne '' -and $_ -ne $env:RCCDIR}); $a=@($env:RCCDIR)+$a; [Environment]::SetEnvironmentVariable('Path',($a -join ';'),'User')"
goto pathdone

:runpath
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0rcc-path.ps1" -InstallDir "%DEST%"
if errorlevel 1 goto pathfail
:pathdone
echo       In a NEW cmd window run:  where rcc
echo       If it still points at an old folder, run:
echo             powershell -ExecutionPolicy Bypass -File rcc-path.ps1 -InstallDir "%DEST%"
goto selftest

:pathfail
echo       WARN: PATH update failed. Add this folder manually:
echo             %DEST%
goto selftest

:selftest
echo.
echo [3/4] self test
"%DEST%\rcc.exe" --version
if errorlevel 1 goto runfail

set "TC=%TEMP%\rcc_selftest.c"
set "TE=%TEMP%\rcc_selftest.exe"
> "%TC%" echo #include ^<stdio.h^>
>> "%TC%" echo int main(void) { printf("rcc self test ok\n"); return 0; }
"%DEST%\rcc.exe" -O2 -o "%TE%" "%TC%"
if errorlevel 1 goto testfail
"%TE%"
if errorlevel 1 goto testfail
del /q "%TC%" >nul 2>nul
del /q "%TE%" >nul 2>nul

echo.
echo [4/4] done
echo.
echo ==================================================
echo    INSTALL OK
echo ==================================================
echo.
echo Installed in: %DEST%
echo Close this window, open a NEW cmd, then try:
echo     rcc --version
echo     rcc hello.c -o hello.exe
echo     hello.exe
echo.
echo No clang, no gcc, no Visual Studio needed.
echo Uninstall: delete C:\ProgramData\rcc and remove its PATH entry.
echo.
pause
exit /b 0

:destfail
echo [ERROR] cannot create %DEST%
echo.
echo Creating a folder in the root of C: needs administrator rights.
echo Either:
echo   1) right click install.bat, "Run as administrator", or
echo   2) install into your profile instead:
echo         set RCC_NOADMIN=1
echo         install.bat
echo.
pause
exit /b 1

:noexe
echo [ERROR] rcc.exe not found.
echo.
echo I looked in:
echo     %HERE%
echo     %HERE%win64
echo     %HERE%win32
echo     %HERE%..
echo.
echo Make sure rcc.exe, include\, install.bat and HOWTO.txt
echo are all unpacked into the SAME folder, then run this again.
echo.
pause
exit /b 1

:copyfail
echo [ERROR] cannot copy rcc.exe to %DEST%
echo If rcc.exe is running, close it first.
pause
exit /b 1

:runfail
echo [ERROR] %DEST%\rcc.exe --version failed.
echo The file may be blocked. Right click rcc.exe, Properties,
echo tick Unblock, then run this installer again.
pause
exit /b 1

:testfail
echo [ERROR] self test failed: rcc could not build a working exe.
echo Please send this whole window content to the developer.
pause
exit /b 1