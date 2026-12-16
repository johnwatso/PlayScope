; PlayScope installer. Build it with scripts/build-installer.sh, which supplies VERSION, PAYLOAD and OUT.
Unicode true
!include MUI2.nsh
!include x64.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include Sections.nsh

!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\PlayScope"

Name "PlayScope"
Var Updating
Var SetupDir
OutFile "${OUT}"
InstallDir "$PROGRAMFILES64\PlayScope"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "PlayScope"
VIAddVersionKey FileDescription "PlayScope installer"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright ""

!define MUI_ABORTWARNING
!define MUI_CUSTOMFUNCTION_ABORT CleanupOnAbort
!define MUI_CUSTOMFUNCTION_UNABORT un.CleanupOnAbort
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\playscope.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start PlayScope (it appears in the system tray)"
!insertmacro MUI_PAGE_COMPONENTS
; AMD's terms, shown only when the AMD helper is ticked.
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipAmdTerms
!define MUI_PAGE_HEADER_TEXT "AMD helper"
!define MUI_PAGE_HEADER_SUBTEXT "These terms cover only the optional AMD helper."
!insertmacro MUI_PAGE_LICENSE "../amd/EULA.txt"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Removes the private staging directory without recursively deleting anything unexpected.
!macro CleanupSetup
  ${If} $SetupDir != ""
    Delete "$SetupDir\PawnIO_setup.exe"
    Delete "$SetupDir\setup.ps1"
    RMDir "$SetupDir"
    StrCpy $SetupDir ""
  ${EndIf}
!macroend

; Makes a fresh staging directory whose owner and DACL exclude the unelevated user token.
; It is a direct child of Program Files, so an unelevated process cannot pre-create the path.
!macro PrepareSetupFunction PREFIX
Function ${PREFIX}PrepareSetup
  InitPluginsDir
  ${GetFileName} "$PLUGINSDIR" $1
  StrCpy $SetupDir "$PROGRAMFILES64\PlayScope Installer $1"
  ; Create with the final security descriptor in one Windows operation. Do not
  ; reuse an existing directory, even if the generated name happens to collide.
  System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)", i 1, *p .r2, p 0) i.r0'
  ${If} $0 == 0
    StrCpy $SetupDir ""
    StrCpy $0 11
    Return
  ${EndIf}
  ; SECURITY_ATTRIBUTES for the 32-bit NSIS process.
  System::Call '*(i 12, p r2, i 0) p.r3'
  ${If} $3 == 0
    System::Call 'kernel32::LocalFree(p r2)'
    StrCpy $SetupDir ""
    StrCpy $0 12
    Return
  ${EndIf}
  System::Call 'kernel32::CreateDirectoryW(w "$SetupDir", p r3) i.r0'
  System::Free $3
  System::Call 'kernel32::LocalFree(p r2)'
  ${If} $0 == 0
    StrCpy $SetupDir ""
    StrCpy $0 13
    Return
  ${EndIf}
  ; Reject a reparse point even though the fresh path is beneath a protected parent.
  System::Call 'kernel32::GetFileAttributesW(w "$SetupDir") i.r1'
  IntOp $2 $1 & 0x400
  ${If} $1 == -1
  ${OrIf} $2 != 0
    RMDir "$SetupDir"
    StrCpy $SetupDir ""
    StrCpy $0 1
    Return
  ${EndIf}
  ClearErrors
  SetOutPath "$SetupDir"
  ${If} ${Errors}
    !insertmacro CleanupSetup
    StrCpy $0 14
    Return
  ${EndIf}
  File "setup.ps1"
  SetOutPath "$WINDIR"
  ${If} ${Errors}
    !insertmacro CleanupSetup
    StrCpy $0 1
    Return
  ${EndIf}
  StrCpy $0 0
FunctionEnd
!macroend
!insertmacro PrepareSetupFunction ""
!insertmacro PrepareSetupFunction "un."

; Runs one action of setup.ps1 in 64-bit PowerShell and leaves its exit code in $0.
!macro Setup ACTION
  nsExec::ExecToLog '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$SetupDir\setup.ps1" ${ACTION} "$INSTDIR"'
  Pop $0
!macroend

!macro StopRunning
  !insertmacro Setup running
  ${If} $0 == 10
    MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "PlayScope is running and will be closed. If you are in a match, its summary won't be saved." /SD IDOK IDOK +2
    Abort
    !insertmacro Setup stop
  ${EndIf}
!macroend

Section "PlayScope" SecMain
  SectionIn RO
  ${If} $Updating == 1
    Sleep 3000 ; PlayScope started this installer and is closing itself
  ${EndIf}
  !insertmacro StopRunning
  SetOutPath "$INSTDIR"
  ClearErrors
  File "${PAYLOAD}/playscope.exe"
  File "${PAYLOAD}/WinSparkle.dll"
  ; The app runs these as files: hardware and PC details during a match, and the sign-in task and PresentMon repair.
  File "../app/src/sensors.ps1"
  File "setup.ps1"
  SetOutPath "$INSTDIR\licenses"
  File /r "${PAYLOAD}/licenses/*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\PlayScope.lnk" "$INSTDIR\playscope.exe"
  ; The dashboard's Connect button opens playscope:// links.
  WriteRegStr HKLM "Software\Classes\playscope" "" "URL:PlayScope"
  WriteRegStr HKLM "Software\Classes\playscope" "URL Protocol" ""
  WriteRegStr HKLM "Software\Classes\playscope\shell\open\command" "" '"$INSTDIR\playscope.exe" "%1"'
  WriteRegStr HKLM "${UNINSTALL}" DisplayName "PlayScope"
  WriteRegStr HKLM "${UNINSTALL}" DisplayVersion "${VERSION}"
  WriteRegStr HKLM "${UNINSTALL}" Publisher "PlayScope"
  WriteRegStr HKLM "${UNINSTALL}" DisplayIcon "$INSTDIR\playscope.exe"
  WriteRegStr HKLM "${UNINSTALL}" InstallLocation "$INSTDIR"
  WriteRegStr HKLM "${UNINSTALL}" UninstallString '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${UNINSTALL}" QuietUninstallString '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${UNINSTALL}" NoModify 1
  WriteRegDWORD HKLM "${UNINSTALL}" NoRepair 1
SectionEnd

Section "Frame rate (PresentMon)" SecFps
  SetOutPath "$INSTDIR"
  File "${PAYLOAD}/PresentMon.exe"
SectionEnd

Section "Sensors (LibreHardwareMonitor)" SecSensors
  ; Start clean, so libraries from two versions never mix.
  RMDir /r "$INSTDIR\lhm"
  SetOutPath "$INSTDIR\lhm"
  File "${PAYLOAD}/lhm/*.dll"
  SetOutPath "$INSTDIR"
SectionEnd

Section /o "AMD tuning detection" SecAmd
  SetOutPath "$INSTDIR"
  File "${PAYLOAD}/playscope-amd.exe"
  SetOutPath "$INSTDIR\licenses"
  File "/oname=AMD-helper-EULA.txt" "../amd/EULA.txt"
  SetOutPath "$INSTDIR"
SectionEnd

Section "CPU sensor driver (PawnIO)" SecDriver
  DetailPrint "Installing the PawnIO driver..."
  !insertmacro Setup driver
  ${If} $0 == 3010
    SetRebootFlag true
  ${ElseIf} $0 != 0
    MessageBox MB_OK|MB_ICONINFORMATION "The PawnIO driver could not be installed, so CPU temperature and power may be missing. Everything else will work. You can install it later from https://pawnio.eu." /SD IDOK
  ${EndIf}
SectionEnd

; Left as it was when updating, so it is unticked then.
Section "Start when I sign in" SecStart
  !insertmacro Setup autostart
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONINFORMATION "PlayScope could not be set to start when you sign in. You can still start it from the Start menu." /SD IDOK
  ${EndIf}
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Match history and network performance."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecFps} "Adds FPS, 1% lows and frame times."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecSensors} "Adds temperatures, clocks, power and fan speeds."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAmd} "For AMD graphics cards. Records its tuning settings with each match. Has its own licence terms."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDriver} "Needed for CPU temperature and power. A kernel driver, downloaded from its official GitHub release. Untick it if your anti-cheat software objects."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStart} "Starts PlayScope in the system tray, without a Windows prompt each time."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function SkipAmdTerms
  ${IfNot} ${SectionIsSelected} ${SecAmd}
    Abort
  ${EndIf}
FunctionEnd

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "PlayScope needs 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext all
  Call PrepareSetup
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONSTOP "PlayScope could not create a secure temporary folder ($0)." /SD IDOK
    SetErrorLevel $0
    Abort
  ${EndIf}
  ; Update in place, unless /D chose a folder.
  ReadRegStr $1 HKLM "${UNINSTALL}" InstallLocation
  ${If} $1 != ""
  ${AndIf} $INSTDIR == "$PROGRAMFILES64\PlayScope"
    StrCpy $INSTDIR $1
  ${EndIf}
  ; When updating, keep the parts chosen last time.
  ${If} ${FileExists} "$INSTDIR\playscope.exe"
    ${IfNot} ${FileExists} "$INSTDIR\PresentMon.exe"
      !insertmacro UnselectSection ${SecFps}
    ${EndIf}
    ${IfNot} ${FileExists} "$INSTDIR\lhm\LibreHardwareMonitorLib.dll"
      !insertmacro UnselectSection ${SecSensors}
    ${EndIf}
    ; The terms accepted for the AMD helper cover its updates.
    ${If} ${FileExists} "$INSTDIR\playscope-amd.exe"
      !insertmacro SelectSection ${SecAmd}
    ${EndIf}
    ; The sign-in task already points here, or was turned down or switched off.
    !insertmacro UnselectSection ${SecStart}
    ; Nor add a driver that was turned down before.
    !insertmacro UnselectSection ${SecDriver}
  ${ElseIfNot} ${Silent}
    ; Offer the AMD helper on PCs with AMD's driver. Its terms are shown next, so a silent install can't accept them.
    ${DisableX64FSRedirection}
    ${If} ${FileExists} "$WINDIR\System32\amdadlx64.dll"
      !insertmacro SelectSection ${SecAmd}
    ${EndIf}
    ${EnableX64FSRedirection}
  ${EndIf}
  ; For unattended installs: /NODRIVER leaves out PawnIO, and /AMD accepts amd/EULA.txt and installs the AMD helper.
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/AMD" $2
  ${IfNot} ${Errors}
    !insertmacro SelectSection ${SecAmd}
  ${EndIf}
  ClearErrors
  ${GetOptions} $1 "/NODRIVER" $2
  ${IfNot} ${Errors}
    !insertmacro UnselectSection ${SecDriver}
  ${EndIf}
  ; Used by the app's own updater: start PlayScope again afterwards.
  StrCpy $Updating 0
  ClearErrors
  ${GetOptions} $1 "/UPDATE" $2
  ${IfNot} ${Errors}
    StrCpy $Updating 1
  ${EndIf}
FunctionEnd

Function .onInstSuccess
  !insertmacro CleanupSetup
  ${If} $Updating == 1
    Exec '"$INSTDIR\playscope.exe"'
  ${EndIf}
FunctionEnd

Function .onInstFailed
  !insertmacro CleanupSetup
FunctionEnd

Function CleanupOnAbort
  !insertmacro CleanupSetup
FunctionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext all
  Call un.PrepareSetup
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONSTOP "PlayScope could not create a secure temporary folder ($0)." /SD IDOK
    SetErrorLevel $0
    Abort
  ${EndIf}
FunctionEnd

Function un.CleanupOnAbort
  !insertmacro CleanupSetup
FunctionEnd

; Matches and settings in C:\ProgramData\Hopwatch are kept, and so is PawnIO, which other tools may use.
Section "Uninstall"
  !insertmacro StopRunning
  !insertmacro Setup remove-autostart
  Delete "$SMPROGRAMS\PlayScope.lnk"
  Delete "$INSTDIR\playscope.exe"
  Delete "$INSTDIR\WinSparkle.dll"
  Delete "$INSTDIR\sensors.ps1"
  Delete "$INSTDIR\setup.ps1"
  Delete "$INSTDIR\PresentMon.exe"
  Delete "$INSTDIR\playscope-amd.exe"
  RMDir /r "$INSTDIR\lhm"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "Software\Classes\playscope"
  DeleteRegKey HKLM "${UNINSTALL}"
  !insertmacro CleanupSetup
SectionEnd
