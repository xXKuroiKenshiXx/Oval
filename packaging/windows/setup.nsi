; Per-user installer: no administrator rights, so Oval can update itself.
;   makensis /DVERSION=1.0.0 /DSOURCE=path\oval.exe /DOUT=path\setup.exe setup.nsi
Unicode true
Name "Oval X"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Oval"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "..\..\icons\icon.ico"
UninstallIcon "..\..\icons\icon.ico"
Page directory
Page instfiles
UninstPage instfiles

!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\OvalX"

Section
  SetOutPath "$INSTDIR"
  File "/oname=oval.exe" "${SOURCE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Oval X.lnk" "$INSTDIR\oval.exe"
  CreateShortcut "$DESKTOP\Oval X.lnk" "$INSTDIR\oval.exe"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Oval X"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "xXKuroiKenshiXx"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\oval.exe"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\oval.exe"
  Delete "$INSTDIR\oval.old"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Oval X.lnk"
  Delete "$DESKTOP\Oval X.lnk"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
