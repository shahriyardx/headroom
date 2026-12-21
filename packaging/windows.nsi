Unicode true
!include "FileFunc.nsh"
!include "LogicLib.nsh"
Name "Headroom"
OutFile "../${OUT}"
InstallDir "$LOCALAPPDATA\Headroom"
RequestExecutionLevel user
Icon "icons/icon.ico"
UninstallIcon "icons/icon.ico"
SetCompressor /SOLID lzma
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Headroom"
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Section
  SetOutPath "$INSTDIR"
  ; An in-app update starts this installer just before the old process exits.
  StrCpy $0 100
  retry:
    IfFileExists "$INSTDIR\headroom.exe" 0 install
    ClearErrors
    Rename "$INSTDIR\headroom.exe" "$INSTDIR\headroom.old"
    IfErrors 0 install
    Sleep 100
    IntOp $0 $0 - 1
    IntCmp $0 0 busy busy retry
  busy:
    MessageBox MB_ICONSTOP "Close Headroom and run the installer again." /SD IDOK
    Abort
  install:
    ClearErrors
    File /oname=headroom.exe "../${BINARY}"
    IfErrors 0 success
    Rename "$INSTDIR\headroom.old" "$INSTDIR\headroom.exe"
    Abort
  success:
    Delete "$INSTDIR\headroom.old"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Headroom.lnk" "$INSTDIR\headroom.exe"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Headroom"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\headroom.exe"
    WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    ${GetParameters} $1
    ClearErrors
    ${GetOptions} $1 "/RESTART" $2
    ${IfNot} ${Errors}
      Exec '"$INSTDIR\headroom.exe"'
    ${EndIf}
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\Headroom.lnk"
  Delete "$INSTDIR\headroom.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
