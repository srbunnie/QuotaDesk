; An agent may keep the quota reader open for days. Windows does not replace an executable in
; use, but lets it be renamed: the open sessions go on with the old file, the next ones get the
; new one, and a later installation deletes what is left.
!macro NSIS_HOOK_PREINSTALL
  Push $0
  Delete "$INSTDIR\quotadesk-cli.old-*.exe"
  ClearErrors
  Delete "$INSTDIR\quotadesk-cli.exe"
  ${If} ${Errors}
    System::Call 'kernel32::GetTickCount() i .r0'
    Rename "$INSTDIR\quotadesk-cli.exe" "$INSTDIR\quotadesk-cli.old-$0.exe"
  ${EndIf}
  ClearErrors
  Pop $0
!macroend

; When it finds another version, the installer offers to uninstall it first. That would turn off
; the start with Windows and close the open readers, so the other option comes selected. Here
; the variable of that page already exists.
!define MUI_CUSTOMFUNCTION_GUIINIT SuggestUpdate
!macro NSIS_HOOK_PREFINISHPAGE
  Function SuggestUpdate
    ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
    ${If} $0 != "${VERSION}"
      StrCpy $ReinstallPageCheck 2
    ${EndIf}
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; An update runs the previous uninstaller too: the user's choice to start with Windows stays.
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
    ; Without the app a reader only answers that it is inactive, and it would hold the folder.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\quotadesk-cli.exe" "${PRODUCTNAME} (quotadesk-cli.exe)"
  ${EndIf}
  Delete "$INSTDIR\quotadesk-cli.old-*.exe"
!macroend
