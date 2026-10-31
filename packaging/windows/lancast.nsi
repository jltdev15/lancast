; Self-contained per-user offline installer. No web/download/firewall actions.
Unicode True
!ifndef PAYLOAD
  !error "Define PAYLOAD with the staged runtime directory"
!endif
!ifndef OUTPUT
  !error "Define OUTPUT with the installer output path"
!endif
!ifndef ROLE
  !define ROLE "host and viewer"
!endif
!ifndef APP_VERSION
  !error "Define APP_VERSION from the compiled application's Cargo version"
!endif
!ifndef APP_DISPLAY_NAME
  !define APP_DISPLAY_NAME "LANCast"
!endif
!define MUI_ICON "${PAYLOAD}/lancast.ico"
!define MUI_UNICON "${PAYLOAD}/lancast.ico"
Icon "${PAYLOAD}/lancast.ico"
UninstallIcon "${PAYLOAD}/lancast.ico"
Name "LANCast (${ROLE})"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\LANCast"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "x64.nsh"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "LANCast requires 64-bit Windows 10/11."
    Abort
  ${EndIf}
FunctionEnd
Section
  Delete "$INSTDIR\lancast.exe"
  RMDir /r "$INSTDIR\runtime"
  RMDir /r "$INSTDIR\licenses"
  RMDir /r "$INSTDIR\docs"
  SetOutPath "$INSTDIR"
  File /r "${PAYLOAD}/*"
  Delete "$SMPROGRAMS\LANCast.lnk"
  Delete "$SMPROGRAMS\LANCast Viewer.lnk"
  CreateShortcut "$SMPROGRAMS\${APP_DISPLAY_NAME}.lnk" "$INSTDIR\lancast.cmd" "" "$INSTDIR\lancast.ico" 0
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LANCast" "DisplayName" "LANCast (${ROLE})"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LANCast" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LANCast" "DisplayIcon" "$INSTDIR\lancast.ico"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LANCast" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
  Delete "$SMPROGRAMS\LANCast.lnk"
  Delete "$SMPROGRAMS\LANCast Viewer.lnk"
  Delete "$INSTDIR\lancast.ico"
  Delete "$INSTDIR\lancast.exe"
  Delete "$INSTDIR\lancast.cmd"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\runtime-manifest.json"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir /r "$INSTDIR\runtime"
  RMDir /r "$INSTDIR\licenses"
  RMDir /r "$INSTDIR\docs"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LANCast"
  ; Per-user data deliberately retained; see admin guide for explicit deletion.
SectionEnd
