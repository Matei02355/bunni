; Only register this user's native host. Browser installation stays user-controlled.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Google\Chrome\NativeMessagingHosts\io.bunni" "" "$INSTDIR\io.bunni.json"
  WriteRegStr HKCU "Software\Microsoft\Edge\NativeMessagingHosts\io.bunni" "" "$INSTDIR\io.bunni.json"
  WriteRegStr HKCU "Software\Chromium\NativeMessagingHosts\io.bunni" "" "$INSTDIR\io.bunni.json"
  WriteRegStr HKCU "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\io.bunni" "" "$INSTDIR\io.bunni.json"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\io.bunni"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\io.bunni"
  DeleteRegKey HKCU "Software\Chromium\NativeMessagingHosts\io.bunni"
  DeleteRegKey HKCU "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\io.bunni"
!macroend
