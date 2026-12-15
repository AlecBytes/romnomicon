; Tauri runs its WebView2 section before NSIS_HOOK_PREINSTALL. Catch both
; bootstrapper aborts and a successful exit without a registered runtime.
Var RuntimeReady

Function .onInstFailed
  ${If} $RuntimeReady != 1
    MessageBox MB_OK|MB_ICONSTOP "ROMnomicon requires Microsoft Edge WebView2. Check your internet connection and run Setup again. If downloads are restricted, ask your administrator to install the Evergreen Runtime." /SD IDOK
  ${EndIf}
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    Abort "WebView2 is unavailable. Connect to the internet and retry Setup."
  ${EndIf}
  StrCpy $RuntimeReady 1
!macroend
