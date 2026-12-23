; Close a running Velora before its files are replaced.
;
; Tauri's own check asks Windows' Restart Manager who is using velora.exe. That has been seen to answer
; "nobody" while a Velora started at sign-in was running from that very file; the upgrade then went
; ahead and the old version simply kept running in the tray. Looking for the process by name doesn't
; have that gap. Downloads are safe: progress is saved every second and resumes on the next start.
!macro VELORA_CLOSE_RUNNING
  Push $R8
  Push $R9
  ; Velora's own updater starts this installer and quits; give it time to finish saving.
  ${If} $PassiveMode = 1
    StrCpy $R9 0
    ${DoWhile} $R9 < 40
      nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
      Pop $R8
      ${If} $R8 <> 0
        ${ExitDo}
      ${EndIf}
      Sleep 250
      IntOp $R9 $R9 + 1
    ${Loop}
  ${EndIf}
  nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
  Pop $R8
  ${If} $R8 = 0
    ${If} $PassiveMode != 1
      MessageBox MB_OKCANCEL|MB_ICONINFORMATION "Velora is running. Click OK to close it and continue.$\n$\nUnfinished downloads continue the next time you open Velora." /SD IDOK IDOK +2
      Abort
    ${EndIf}
    nsis_tauri_utils::KillProcessCurrentUser "${MAINBINARYNAME}.exe"
    Pop $R8
    ; Ending a process takes a moment; wait up to five seconds for it to be gone.
    StrCpy $R9 0
    ${DoWhile} $R9 < 20
      nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
      Pop $R8
      ${If} $R8 <> 0
        ${ExitDo}
      ${EndIf}
      Sleep 250
      IntOp $R9 $R9 + 1
    ${Loop}
    ${If} $R8 = 0
      MessageBox MB_OK|MB_ICONSTOP "Velora couldn't be closed. Quit it from its icon next to the clock, then run this installer again." /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
  ${EndIf}
  Pop $R9
  Pop $R8
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro VELORA_CLOSE_RUNNING
!macroend

; Remove what "Open magnet links with Velora" registered. An update keeps it.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "Software\Classes\Velora.Torrent"
    DeleteRegKey HKCU "Software\Classes\Velora.Magnet"
    DeleteRegValue HKCU "Software\Classes\.torrent\OpenWithProgids" "Velora.Torrent"
    DeleteRegKey HKCU "Software\Velora\Capabilities"
    DeleteRegKey /ifempty HKCU "Software\Velora"
    DeleteRegValue HKCU "Software\RegisteredApplications" "Velora"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro VELORA_CLOSE_RUNNING
!macroend
