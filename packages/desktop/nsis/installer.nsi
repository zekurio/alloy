# The Windows installer, which scripts/build-installer.mjs builds:
#
#   makensis -DVERSION=X.Y.Z -DAPP_DIR=<staged app> -DOUTFILE=<setup.exe> installer.nsi
#
# It installs for the current user, without elevation. An interactive run
# shows its progress, then starts Alloy. The app's updater runs it as
# `--updated /S --force-run`: silently, leaving the shortcuts as the user has
# them, and starting Alloy again once it has finished.

!ifndef VERSION | APP_DIR | OUTFILE
  !error "Pass -DVERSION, -DAPP_DIR and -DOUTFILE."
!endif

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include FileFunc.nsh
!include LogicLib.nsh
!include MUI2.nsh

!define APP_ID "dev.zekurio.alloy"
!define PRODUCT "Alloy"
!define EXE "alloy.exe"
!define AGENT_EXE "alloy-agent.exe"
!define UNINSTALLER "Uninstall Alloy.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
# The login item app/src/autostart.rs registers, and Task Manager's toggle
# for it.
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define STARTUP_APPROVED_KEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
!define AUTOSTART_NAME "Alloy"
# Where app/src/updater downloads installers.
!define UPDATER_CACHE "alloy-updater"

Name "${PRODUCT}"
OutFile "${OUTFILE}"
# Not `Programs\Alloy`: the Electron app installed to `Programs\alloy`, the
# same folder on Windows, and its uninstaller deletes that folder whole.
InstallDir "$LOCALAPPDATA\Programs\Alloy Desktop"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" InstallLocation
BrandingText "${PRODUCT} ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow
AutoCloseWindow true

VIProductVersion "${VERSION}.0"
# The version info carries no LegalCopyright; the license ships with the source.
!pragma warning disable 9100
VIAddVersionKey ProductName "${PRODUCT}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "${PRODUCT} Setup"

!define MUI_ICON "../assets/icon.ico"
!define MUI_UNICON "../assets/icon.ico"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
# Windows picks the user's language from these.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "German"

LangString appRunning ${LANG_ENGLISH} "Alloy is running. Select OK to close it and continue."
LangString appRunning ${LANG_GERMAN} "Alloy läuft. Wähle OK, um es zu schließen und fortzufahren."
LangString appNotClosed ${LANG_ENGLISH} "Alloy couldn't be closed. Close it, then select Retry."
LangString appNotClosed ${LANG_GERMAN} "Alloy konnte nicht geschlossen werden. Schließe es und wähle dann Wiederholen."

# Set by `--updated` and `--force-run`.
Var updated
Var forceRun

!macro readFlags
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "--updated" $1
  ${IfNot} ${Errors}
    StrCpy $updated 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "--force-run" $1
  ${IfNot} ${Errors}
    StrCpy $forceRun 1
  ${EndIf}
!macroend

# Sets RESULT to 0 while this user runs Alloy or its recorder: tasklist's CSV
# rows start with the quoted image name.
!macro findAlloy RESULT
  nsExec::Exec `"$SYSDIR\cmd.exe" /C tasklist /FI "USERNAME eq %USERNAME%" /FO CSV /NH | "$SYSDIR\findstr.exe" /B /I /C:"\"${EXE}\"" /C:"\"${AGENT_EXE}\""`
  Pop ${RESULT}
!macroend

# Closing its window leaves Alloy in the tray, so a running app is ended. The
# updater quits Alloy as it starts this installer, so an update first waits for
# it to exit.
!macro closeAlloyFunction UN
  Function ${UN}closeAlloy
    !insertmacro findAlloy $0
    ${If} $0 != 0
      Return
    ${EndIf}
    ${If} $updated == 1
      StrCpy $1 0
      ${Do}
        Sleep 500
        !insertmacro findAlloy $0
        ${If} $0 != 0
          Return
        ${EndIf}
        IntOp $1 $1 + 1
      ${LoopUntil} $1 >= 20
    ${Else}
      MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(appRunning)" /SD IDOK IDOK close
      Quit
    ${EndIf}
    close:
    # By name only: /T would end this installer too, which the updater
    # starts as a child of alloy.exe.
    nsExec::Exec `"$SYSDIR\cmd.exe" /C taskkill /F /FI "USERNAME eq %USERNAME%" /IM ${EXE} /IM ${AGENT_EXE}`
    Pop $0
    Sleep 1000
    !insertmacro findAlloy $0
    ${If} $0 != 0
      Return
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(appNotClosed)" /SD IDCANCEL IDRETRY close
    Abort "$(appNotClosed)"
  FunctionEnd
!macroend
!insertmacro closeAlloyFunction ""
!insertmacro closeAlloyFunction "un."

Function .onInit
  !insertmacro readFlags
FunctionEnd

Section
  Call closeAlloy
  # A previous version's resources may hold files this one no longer ships.
  ${If} ${FileExists} "$INSTDIR\${UNINSTALLER}"
    RMDir /r "$INSTDIR\resources"
  ${EndIf}
  SetOutPath "$INSTDIR"
  File /r "${APP_DIR}/*"
  WriteUninstaller "$INSTDIR\${UNINSTALLER}"

  ${If} $updated != 1
    CreateShortCut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${EXE}"
    CreateShortCut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\${EXE}"
  ${EndIf}

  WriteRegStr HKCU "${UNINSTALL_KEY}" DisplayName "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" DisplayIcon "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" DisplayVersion "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" Publisher "zekurio"
  WriteRegStr HKCU "${UNINSTALL_KEY}" InstallLocation "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" UninstallString '"$INSTDIR\${UNINSTALLER}"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" QuietUninstallString '"$INSTDIR\${UNINSTALLER}" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" NoModify 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" NoRepair 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" EstimatedSize $0
SectionEnd

Function .onInstSuccess
  ${If} $forceRun == 1
  ${OrIfNot} ${Silent}
    HideWindow
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro readFlags
FunctionEnd

Section Uninstall
  SetAutoClose true
  Call un.closeAlloy
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$DESKTOP\${PRODUCT}.lnk"
  # The layout build-app.mjs stages. The folder itself goes once it is empty.
  RMDir /r "$INSTDIR\resources"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\libmpv-2.dll"
  Delete "$INSTDIR\${UNINSTALLER}"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"

  ${If} $updated != 1
    DeleteRegValue HKCU "${RUN_KEY}" "${AUTOSTART_NAME}"
    DeleteRegValue HKCU "${STARTUP_APPROVED_KEY}" "${AUTOSTART_NAME}"
    RMDir /r "$LOCALAPPDATA\${UPDATER_CACHE}"
    RMDir /r "$TEMP\Alloy"
    # The local folder named after the app id (app/src/paths.rs): caches and
    # logs. Settings, saved servers, and the capture library in the roaming
    # folder stay, and so do recordings.
    RMDir /r "$LOCALAPPDATA\${APP_ID}"
  ${EndIf}
SectionEnd
