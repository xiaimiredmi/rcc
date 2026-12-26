@echo off
setlocal EnableExtensions EnableDelayedExpansion
title rcc vs MSVC vs clang
cd /d "%~dp0"

echo ==========================================================
echo    rcc  vs  MSVC cl.exe  vs  clang
echo    build size / speed / output-identity compare
echo ==========================================================
echo.

set "SRC=%~1"
if "%SRC%"=="" set "SRC=demo_max.c"
if not exist "%SRC%" (
    echo [ERROR] source not found: %SRC%
    echo Usage: compare.bat [file.c]
    echo.
    pause
    exit /b 1
)

echo source: %SRC%
echo.

rem ================= [1/5] locate compilers =================
echo [1/5] locate compilers

set "RCC="
for %%P in (rcc.exe) do if exist "%%~$PATH:P" set "RCC=%%~$PATH:P"
if not defined RCC if exist "%~dp0rcc.exe" set "RCC=%~dp0rcc.exe"
if not defined RCC if exist "%~dp0..\rcc.exe" set "RCC=%~dp0..\rcc.exe"
if not defined RCC if exist "%~dp0..\win64\rcc.exe" set "RCC=%~dp0..\win64\rcc.exe"

if defined RCC (
    echo       rcc     : %RCC%
) else (
    echo       rcc     : NOT FOUND  ^(run install.bat first^)
)

set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" set "VSWHERE=%ProgramFiles%\Microsoft Visual Studio\Installer\vswhere.exe"
set "VSPATH="
if exist "%VSWHERE%" (
    for /f "usebackq delims=" %%I in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSPATH=%%I"
)
if defined VSPATH (
    if exist "%VSPATH%\VC\Auxiliary\Build\vcvars64.bat" (
        call "%VSPATH%\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul
    )
)

set "CL="
for %%P in (cl.exe) do if exist "%%~$PATH:P" set "CL=%%~$PATH:P"
if defined CL (
    echo       MSVC cl : found
) else (
    echo       MSVC cl : not in PATH, trying clang-cl / clang only
)

set "CLANGCL="
for %%P in (clang-cl.exe) do if exist "%%~$PATH:P" set "CLANGCL=%%~$PATH:P"
set "CLANG="
for %%P in (clang.exe) do if exist "%%~$PATH:P" set "CLANG=%%~$PATH:P"
if not defined CLANGCL if defined VSPATH (
    for %%D in ("%VSPATH%\VC\Tools\Llvm\x64\bin\clang-cl.exe") do if exist %%~D set "CLANGCL=%%~D"
)
if not defined CLANG if exist "%ProgramFiles%\LLVM\bin\clang.exe" set "CLANG=%ProgramFiles%\LLVM\bin\clang.exe"
if defined CLANGCL (
    echo       clang-cl: found
) else if defined CLANG (
    echo       clang   : found
) else (
    echo       clang   : NOT FOUND
)
if not defined RCC if not defined CL if not defined CLANGCL if not defined CLANG (
    echo.
    echo [ERROR] no compiler at all was found.
    pause
    exit /b 1
)

rem ================= [2/5] build =================
echo.
echo [2/5] build

if defined RCC (
    "%RCC%" -O2 -o demo_rcc.exe "%SRC%"
    if errorlevel 1 (echo       rcc     : FAILED) else (echo       rcc     : ok   demo_rcc.exe)
)

if defined CL (
    cl /nologo /O2 /MT /Fe:demo_cl_mt.exe "%SRC%" >nul 2>nul
    if exist demo_cl_mt.exe (echo       cl /MT  : ok   demo_cl_mt.exe) else (echo       cl /MT  : failed)
    cl /nologo /O2 /MD /Fe:demo_cl_md.exe "%SRC%" >nul 2>nul
    if exist demo_cl_md.exe (echo       cl /MD  : ok   demo_cl_md.exe) else (echo       cl /MD  : failed)
)

if defined CLANGCL (
    clang-cl /nologo /O2 /MT /Fe:demo_clang.exe "%SRC%" >nul 2>nul
    if exist demo_clang.exe (echo       clang-cl: ok   demo_clang.exe) else (echo       clang-cl: failed)
) else if defined CLANG (
    clang -O2 -o demo_clang.exe "%SRC%" >nul 2>nul
    if exist demo_clang.exe (echo       clang   : ok   demo_clang.exe) else (echo       clang   : failed)
)

rem clean leftover obj files
if exist "%SRC:.c=.obj%" del /q "%SRC:.c=.obj%" >nul 2>nul

rem ================= [3/5] size =================
echo.
echo [3/5] size of the exe  ^(bytes^)
echo.

set "RCCSZ=0"
call :getsize demo_rcc.exe RCCSZ
set "CLMTSZ=0"
call :getsize demo_cl_mt.exe CLMTSZ
set "CLMDSZ=0"
call :getsize demo_cl_md.exe CLMDSZ
set "CLANGSZ=0"
call :getsize demo_clang.exe CLANGSZ

call :row "rcc        -O2"        "%RCCSZ%"  "static, zero DLL"
call :row "cl  /O2 /MT"          "%CLMTSZ%" "static CRT"
call :row "cl  /O2 /MD"          "%CLMDSZ%" "needs vcruntime140.dll"
call :row "clang -O2"            "%CLANGSZ%" "depends on its CRT mode"

if not "%RCCSZ%"=="0" (
    echo.
    if not "%CLMTSZ%"=="0" call :ratio "cl /MT"  "%CLMTSZ%"
    if not "%CLMDSZ%"=="0" call :ratio "cl /MD"  "%CLMDSZ%"
    if not "%CLANGSZ%"=="0" call :ratio "clang"  "%CLANGSZ%"
)

rem ================= [4/5] output identity =================
echo.
echo [4/5] run and compare output
echo.

if not exist demo_rcc.exe goto skipcmp
demo_rcc.exe > out_rcc.txt 2>&1
set "H_RCC="
call :hash out_rcc.txt H_RCC
echo       rcc     output hash: %H_RCC%

if exist demo_cl_mt.exe (
    demo_cl_mt.exe > out_cl.txt 2>&1
    set "H_CL="
    call :hash out_cl.txt H_CL
    echo       cl      output hash: %H_CL%
    if "%H_CL%"=="%H_RCC%" (echo       -> identical to rcc) else (echo       -> DIFFERS from rcc, see out_rcc.txt vs out_cl.txt)
)
if exist demo_clang.exe (
    demo_clang.exe > out_clang.txt 2>&1
    set "H_CG="
    call :hash out_clang.txt H_CG
    echo       clang   output hash: %H_CG%
    if "%H_CG%"=="%H_RCC%" (echo       -> identical to rcc) else (echo       -> DIFFERS from rcc, see out_rcc.txt vs out_clang.txt)
)
goto timing

:skipcmp
echo       rcc exe missing, skip output compare

:timing
rem ================= [5/5] speed =================
echo.
echo [5/5] speed  ^(best of 3 runs, milliseconds^)
echo.
set "PS="
for %%P in (powershell.exe) do if exist "%%~$PATH:P" set "PS=%%~$PATH:P"
if not defined PS (
    echo       powershell not available, skip timing
    goto end
)
echo       if nothing prints below, PowerShell is blocked on this machine
call :timeit demo_rcc.exe   "rcc"
call :timeit demo_cl_mt.exe "cl /MT"
call :timeit demo_cl_md.exe "cl /MD"
call :timeit demo_clang.exe "clang"

:end
echo.
echo ==========================================================
echo    done. out_*.txt kept for diffing.
echo ==========================================================
echo.
pause
exit /b 0

rem ---------------- helpers ----------------
:getsize
set "%~2=0"
if exist "%~1" (
    for %%A in ("%~1") do set "%~2=%%~zA"
)
exit /b 0

:row
set "S=%~2"
if "%S%"=="0" (
    echo    %~1 : not built
) else (
    set /a K=S/1024
    echo    %~1 : !S! bytes  ^(!K! KB^)  %~3
)
exit /b 0

:ratio
set /a P=%~2*100/RCCSZ
echo    %~1 is !P!%% of rcc size
exit /b 0

:hash
set "%~2=n/a"
if not exist "%~1" exit /b 0
set "CT="
for %%P in (certutil.exe) do if exist "%%~$PATH:P" set "CT=%%~$PATH:P"
if not defined CT exit /b 0
for /f "skip=1 tokens=* delims=" %%H in ('"%CT%" -hashfile "%~1" MD5') do (
    if not defined HS set "HS=%%H"
)
set "HS=%HS: =%"
if defined HS set "%~2=%HS%"
set "HS="
exit /b 0

:timeit
if not exist "%~1" exit /b 0
"%PS%" -NoProfile -Command "$f='%~1'; $best=1e9; for($i=0;$i -lt 3;$i++){ $t=(Measure-Command { & $f | Out-Null }).TotalMilliseconds; if($t -lt $best){$best=$t} }; Write-Host ('      %~2 : ' + [math]::Round($best,1) + ' ms')"
exit /b 0