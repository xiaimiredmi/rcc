; rcc - self-contained C compiler installer (NSIS)
; English UI, lets the user choose the install directory, appends it to the
; per-user PATH (dedup-aware), and writes an uninstaller.

Unicode true
!include "MUI2.nsh"
!include "StrFunc.nsh"

!define APPNAME "rcc"
!define APPVERSION "1.4.9"
!define PUBLISHER "rcc"

${StrStr}

Name "rcc ${APPVERSION}"
OutFile "rcc-1.4.9-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\rcc\${APPVERSION}"
InstallDirRegKey HKCU "Software\${APPNAME}" "InstallDir"
RequestExecutionLevel user

!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Append $INSTDIR to the per-user PATH unless it is already a path entry.
Function AddToPath
  ReadRegStr $0 HKCU "Environment" "Path"
  StrCmp $0 "" 0 check
    WriteRegExpandStr HKCU "Environment" "Path" "$INSTDIR"
    Goto done
  check:
    ${StrStr} $1 "$0" "$INSTDIR"
    StrCmp $1 "" append
    Goto done
  append:
    WriteRegExpandStr HKCU "Environment" "Path" "$0;$INSTDIR"
  done:
FunctionEnd

; Remove every occurrence of "$INSTDIR" from the per-user PATH. This runs
; through PowerShell so the splitting handles ';' separators correctly.
Function un.RemoveFromPath
  nsExec::ExecToLog 'powershell -NoProfile -WindowStyle Hidden -Command "$d = [Environment]::GetEnvironmentVariable(''Path'',''User''); if ($d) { $parts = $d -split '';'' | Where-Object { $_ -and $_ -ne ''$INSTDIR'' }; [Environment]::SetEnvironmentVariable(''Path'', ($parts -join '';''), ''User'') }"'
FunctionEnd

Section "Install"
  SetOutPath "$INSTDIR"

  File "rcc.exe"
  File "VERSION"
  File "README.md"
  File "HOWTO.txt"
  File "hello.c"

  SetOutPath "$INSTDIR\include"
  File "include\*.h"

  SetOutPath "$INSTDIR\examples"
  File "examples\*.c"
  File "examples\*.txt"
  File "examples\*.bat"

  WriteRegStr HKCU "Software\${APPNAME}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\${APPNAME}" "Version" "${APPVERSION}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  Call AddToPath
SectionEnd

Section "Uninstall"
  Call un.RemoveFromPath

  Delete "$INSTDIR\rcc.exe"
  Delete "$INSTDIR\VERSION"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\HOWTO.txt"
  Delete "$INSTDIR\hello.c"
  Delete "$INSTDIR\include\*.h"
  RMDir "$INSTDIR\include"
  Delete "$INSTDIR\examples\*.c"
  Delete "$INSTDIR\examples\*.txt"
  Delete "$INSTDIR\examples\*.bat"
  RMDir "$INSTDIR\examples"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\${APPNAME}"
SectionEnd
