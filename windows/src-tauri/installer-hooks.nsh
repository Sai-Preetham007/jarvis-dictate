; Jarvis keeps settings and logs in %APPDATA%\Jarvis (as the Mac does in Application
; Support/Jarvis), not under the bundle identifier that Tauri's "Delete app data" box
; removes. Delete it only when the user asked for that (the box, or /DELETEAPPDATA), and
; never during an update.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RmDir /r "$APPDATA\Jarvis"
  ${EndIf}
!macroend
