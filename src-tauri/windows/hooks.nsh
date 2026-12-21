; Pumice keeps its data in %LOCALAPPDATA%\Pumice, not under the bundle identifier,
; so Tauri's own "Delete the application data" step misses it.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    RmDir /r "$LOCALAPPDATA\Pumice"
  ${EndIf}
!macroend
