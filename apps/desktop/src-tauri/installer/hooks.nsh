; Tutio's additions to Tauri's NSIS installer (bundle.windows.nsis.installerHooks).
;
; A silent update (`/S /UPDATE`, what the app's updater runs as Tutio closes) skips a file it
; can't overwrite without a word and still ends with exit code 0: another program holding
; lib\libmpv-2.dll open (a virus scan, a backup tool) left the new Tutio.exe beside the old
; library, and the update counted as done. Checked on 2026-12-19 with tauri-cli 2.13.
;
; So, before anything is copied:
; 1. A Tutio still running from this folder is closed first, as the installer's own check does
;    right after this hook (a Tutio that played a video holds lib\libmpv-2.dll itself).
; 2. Then wait (up to 30 s) until everything it replaces can be written: Tutio.exe, the files in
;    lib\ and the uninstaller (an old one left behind makes Tutio take a good update for half of
;    one, and install it again as it opens: src/installs.rs). If one stays locked, stop the
;    update there, with nothing changed: Tutio still starts as the old version, sees the
;    update didn't go through, and tries again later. When the person asked for it ("Restart
;    and update", `/R`), or wants Tutio open (3), the old Tutio opens again instead of nothing.
;
; And after everything is in place:
; 3. Tutio opened by the person while this works would lock the files being replaced: that copy
;    only leaves a note, `reopen`, and ends (src/installs.rs). Whoever finds the note opens
;    Tutio when done. The app clears it at its next start: nothing is deleted here.
;
; `--after-update` tells that Tutio the installer is ending: it opens, whatever its notes say.
;
; And as Tutio is uninstalled (never in an update, which may run the old uninstaller):
; 4. stremio:// links, if the person had Windows open them with Tutio, go back to the program
;    that had them, or to none: what the switch in Settings does (src/links.rs).
; 5. What Tutio kept only for itself goes, whatever the "delete app data" box says: the film of a
;    torrent (gigabytes, when Tutio was closed by force with one open), subtitle files and update
;    packages. The library is in %APPDATA% and stays unless that box is ticked. Never the folder
;    around these three: it is also the WebView's.

!include LogicLib.nsh

; Adds one to $R3 when another program keeps FILE from being written. Uses $R2.
!macro TUTIO_COUNT_LOCKED FILE
  ${If} ${FileExists} "${FILE}"
    ; The installer overwrites read-only files anyway; only another program's lock counts.
    SetFileAttributes "${FILE}" NORMAL
    ClearErrors
    ; Opened for writing and closed at once: nothing is written.
    FileOpen $R2 "${FILE}" a
    ${If} ${Errors}
      IntOp $R3 $R3 + 1
    ${Else}
      FileClose $R2
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode = 1
  ${AndIf} ${FileExists} "$INSTDIR\lib\*.*"
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    Push $R0 ; find handle
    Push $R1 ; file name
    Push $R2 ; file handle
    Push $R3 ; locked files this round
    Push $R4 ; rounds
    StrCpy $R4 0
    tutio_locked_round:
      StrCpy $R3 0
      !insertmacro TUTIO_COUNT_LOCKED "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro TUTIO_COUNT_LOCKED "$INSTDIR\uninstall.exe"
      ClearErrors
      FindFirst $R0 $R1 "$INSTDIR\lib\*.*"
      ${DoWhile} $R1 != ""
        ${If} $R1 != "."
        ${AndIf} $R1 != ".."
        ${AndIfNot} ${FileExists} "$INSTDIR\lib\$R1\*.*"
          !insertmacro TUTIO_COUNT_LOCKED "$INSTDIR\lib\$R1"
        ${EndIf}
        ClearErrors
        FindNext $R0 $R1
        ${If} ${Errors}
          StrCpy $R1 ""
        ${EndIf}
      ${Loop}
      FindClose $R0
      ${If} $R3 > 0
        IntOp $R4 $R4 + 1
        ${If} $R4 >= 60
          ClearErrors
          ${GetOptions} $CMDLINE "/R" $R1
          ${IfNot} ${Errors}
          ${OrIf} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\updates\reopen"
            nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "--after-update"
            Pop $R1 ; its result, so the registers below come back as they were
          ${EndIf}
          Pop $R4
          Pop $R3
          Pop $R2
          Pop $R1
          Pop $R0
          DetailPrint "A file in $INSTDIR stays in use by another program: update stopped, nothing changed."
          SetErrorLevel 5
          Abort
        ${EndIf}
        Sleep 500
        Goto tutio_locked_round
      ${EndIf}
    Pop $R4
    Pop $R3
    Pop $R2
    Pop $R1
    Pop $R0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $UpdateMode = 1
  ${AndIf} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\updates\reopen"
    Push $R1
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "--after-update"
    Pop $R1 ; its result
    Pop $R1
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    Push $R0
    ReadRegStr $R0 HKCU "Software\Classes\stremio\shell\open\command" ""
    ${If} $R0 == "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
      ReadRegStr $R0 HKCU "Software\Classes\stremio\shell\open\command" "TutioBefore"
      ${If} $R0 == ""
        DeleteRegKey HKCU "Software\Classes\stremio"
      ${Else}
        WriteRegExpandStr HKCU "Software\Classes\stremio\shell\open\command" "" $R0
        DeleteRegValue HKCU "Software\Classes\stremio\shell\open\command" "TutioBefore"
      ${EndIf}
    ${EndIf}
    Pop $R0
    SetShellVarContext current
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}\torrents"
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}\subtitles"
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}\updates"
  ${EndIf}
!macroend
