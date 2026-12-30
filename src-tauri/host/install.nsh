; The installer and the Preferences switch use the same per-user entry.
!define BUNNI_RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

!macro NSIS_HOOK_POSTINSTALL
  ; Both entries are empty on the first install or an upgrade from 2.1.
  ; A missing Run value on later updates means the user switched startup off.
  Push $R0
  Push $R1
  Push $R2
  ReadRegStr $R0 HKCU "${MANUPRODUCTKEY}" "StartupCommand"
  ReadRegStr $R1 HKCU "${BUNNI_RUN_KEY}" "${PRODUCTNAME}"
  StrCpy $R2 '"$INSTDIR\${MAINBINARYNAME}.exe" --tray'
  ${If} $R1 == $R0
  ${AndIf} $R1 != $R2
    StrLen $R1 $R2
    ${If} $R1 <= 260
      WriteRegStr HKCU "${BUNNI_RUN_KEY}" "${PRODUCTNAME}" "$R2"
    ${EndIf}
  ${EndIf}
  WriteRegStr HKCU "${MANUPRODUCTKEY}" "StartupCommand" "$R2"
  Pop $R2
  Pop $R1
  Pop $R0
  ClearErrors

  WriteRegStr HKCU "Software\Google\Chrome\NativeMessagingHosts\io.bunni" "" "$INSTDIR\io.bunni.json"
  WriteRegStr HKCU "Software\Microsoft\Edge\NativeMessagingHosts\io.bunni" "" "$INSTDIR\io.bunni.json"
  WriteRegStr HKCU "Software\Chromium\NativeMessagingHosts\io.bunni" "" "$INSTDIR\io.bunni.json"
  WriteRegStr HKCU "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\io.bunni" "" "$INSTDIR\io.bunni.json"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Tauri removes the matching Run value on a full uninstall.
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "StartupCommand"
  ${EndIf}
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\io.bunni"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\io.bunni"
  DeleteRegKey HKCU "Software\Chromium\NativeMessagingHosts\io.bunni"
  DeleteRegKey HKCU "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\io.bunni"
!macroend
