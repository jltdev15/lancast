; Native Windows build input required. Not built or signed in the Linux environment.
Unicode True
Name "LANCast"
OutFile "..\..\dist\LANCast-0.1.0-dev-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\LANCast"
RequestExecutionLevel user
!include "MUI2.nsh"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Section
  SetOutPath "$INSTDIR"
  File "..\..\target\release\lancast.exe"
  File "lancast.cmd"
  File /r "runtime"
  File /r "licenses"
  CreateShortcut "$SMPROGRAMS\LANCast.lnk" "$INSTDIR\lancast.cmd"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
SectionEnd
Section "Uninstall"
  Delete "$SMPROGRAMS\LANCast.lnk"
  Delete "$INSTDIR\lancast.exe"
  Delete "$INSTDIR\lancast.cmd"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir /r "$INSTDIR\runtime"
  RMDir /r "$INSTDIR\licenses"
  RMDir "$INSTDIR"
  ; Per-user data deliberately retained; see admin guide for explicit deletion.
SectionEnd
