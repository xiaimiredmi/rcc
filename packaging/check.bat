@echo off
setlocal EnableExtensions
title rcc self check
color 07

echo ==================================================
echo    rcc  -  environment self check
echo ==================================================
echo Send this whole window back if something fails.
echo.

echo [1] current directory
cd
echo.

echo [2] every rcc your PATH can reach
set "N=0"
for /f "delims=" %%p in ('where rcc 2^>nul') do (
  set /a N+=1
  echo   %%p
)
if "%N%"=="0" echo   none, PATH does not contain an rcc folder
if %N% GTR 1 (
  echo   WARN: more than one rcc is on PATH, the first one wins
  echo         fix: powershell -ExecutionPolicy Bypass -File rcc-path.ps1 -PruneOnly
)
echo.

echo [3] version of the first one
rcc --version 2>nul
if errorlevel 1 echo   rcc cannot be started from PATH
echo.

echo [4] explicit install folders
for %%d in ("C:\ProgramData\rcc" "%LOCALAPPDATA%\rcc") do (
  if exist "%%~d" (
    for /d %%v in ("%%~d\*") do (
      if exist "%%~v\rcc.exe" echo   found %%~v\rcc.exe
    )
  )
)
echo.

echo [5] compile and run a small program
set "TC=%TEMP%\rcc_check.c"
set "TE=%TEMP%\rcc_check.exe"
> "%TC%" echo #include ^<stdio.h^>
>> "%TC%" echo int main(void) { int i, s = 0; for (i = 1; i ^<= 10; i++) s += i; printf("rcc ok, sum=%%d\n", s); return 0; }
rcc -O2 -o "%TE%" "%TC%"
if errorlevel 1 (
  echo   COMPILE FAILED
  goto end
)
echo   compile ok
"%TE%"
if errorlevel 1 (
  echo   RUN FAILED
  goto end
)
del /q "%TC%" >nul 2>nul
del /q "%TE%" >nul 2>nul

echo.
echo ==================================================
echo    ALL CHECKS PASSED
echo ==================================================

:end
echo.
pause