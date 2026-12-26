; The installer: for the one person who runs it, without administrator rights.
; packaging/windows/build.sh calls it with VERSION, FOLDER, OUTPUT and ICON.

Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"

!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Browai"
!define CLIENT "Software\Clients\StartMenuInternet\Browai"

Name "Browai"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Browai"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText " "
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Browai"
VIAddVersionKey "FileDescription" "Browai Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Browai"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Browai.exe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"

LangString RUNS ${LANG_ENGLISH} "Browai is open. Close it, then try again."
LangString RUNS ${LANG_FRENCH} "Browai est ouvert. Fermez-le, puis réessayez."

; A program that runs cannot be written over.
!macro WAIT_UNTIL_CLOSED
  retry:
  IfFileExists "$INSTDIR\Browai.exe" 0 closed
  ClearErrors
  FileOpen $0 "$INSTDIR\Browai.exe" a
  IfErrors 0 free
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(RUNS)" /SD IDCANCEL IDRETRY retry
  Abort
  free:
  FileClose $0
  closed:
!macroend

!macro PATH_OF_TERMINALS CHANGE
  InitPluginsDir
  File "/oname=$PLUGINSDIR\path.ps1" "path.ps1"
  nsExec::Exec 'powershell -NoProfile -ExecutionPolicy Bypass -File "$PLUGINSDIR\path.ps1" -Folder "$INSTDIR" ${CHANGE}'
  Pop $0
!macroend

Function .onInit
  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Section
  !insertmacro WAIT_UNTIL_CLOSED
  ; Only the first time: a person who took it off the desktop does not want it back.
  IfFileExists "$INSTDIR\Browai.exe" +2 0
  CreateShortcut "$DESKTOP\Browai.lnk" "$INSTDIR\Browai.exe"
  ; What an older version left would otherwise stay among the new files.
  RMDir /r "$INSTDIR\share"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\*.dll"
  SetOutPath "$INSTDIR"
  File /r "${FOLDER}\*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Browai.lnk" "$INSTDIR\Browai.exe"
  !insertmacro PATH_OF_TERMINALS ""

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Browai"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\Browai.exe"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Browai"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" "$0"
SectionEnd

; What the person did with the browser stays: it is theirs, in the folder of their profile.
Section "Uninstall"
  !insertmacro WAIT_UNTIL_CLOSED
  Delete "$SMPROGRAMS\Browai.lnk"
  Delete "$DESKTOP\Browai.lnk"
  !insertmacro PATH_OF_TERMINALS "-Remove"
  RMDir /r "$INSTDIR\share"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\*.dll"
  Delete "$INSTDIR\Browai.exe"
  Delete "$INSTDIR\browai.com"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${CLIENT}"
  DeleteRegKey HKCU "Software\Classes\BrowaiLink"
  DeleteRegValue HKCU "Software\RegisteredApplications" "Browai"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
