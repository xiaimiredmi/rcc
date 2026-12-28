; rcc - self-contained C compiler installer (NSIS)
; English UI, lets the user choose the install directory, appends it to the
; per-user PATH (dedup-aware), and writes an uninstaller.

Unicode true
!include "MUI2.nsh"
!include "StrFunc.nsh"

!define APPNAME "rcc"
!define APPVERSION "1.4.10"
!define PUBLISHER "rcc"

; Output name and the exe that goes in. build-setup.sh passes both so the same
; script yields the x64 and the win32 installer.
!ifndef OUTFILE
!define OUTFILE "rcc-1.4.10-windows-x64-setup.exe"
!endif
!ifndef EXEFILE
!define EXEFILE "rcc.exe"
!endif

${StrStr}

Name "rcc ${APPVERSION}"
OutFile "${OUTFILE}"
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

; Remove every occurrence of "$INSTDIR" from the per-user PATH. The work is
; done by the installed rcc-unpath.ps1: splitting the ';' separated value with
; NSIS string commands is not possible, and an inline -Command one-liner has to
; fight the installer compiler's own $ parsing.
Function un.RemoveFromPath
  nsExec::ExecToLog 'powershell -NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\rcc-unpath.ps1" -Dir "$INSTDIR"'
FunctionEnd

Section "Install"
  SetOutPath "$INSTDIR"

  File "${EXEFILE}"
  File "VERSION"
  File "README.md"
  File "HOWTO.txt"
  File "hello.c"
  File "rcc-unpath.ps1"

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
  Delete "$INSTDIR\rcc-unpath.ps1"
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
