; Las pantallas del programa se dibujan con WebView2, que Windows 11 y casi todos los 10 ya traen. Si
; falta, se baja de Microsoft; sin internet se avisa, porque el programa no abriría.
!define WEBVIEW2 "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!macro readWebView2
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\${WEBVIEW2}" "pv"
  ${if} $0 == ""
    ReadRegStr $0 HKCU "Software\${WEBVIEW2}" "pv"
  ${endif}
!macroend

!macro installWebView2
  !insertmacro readWebView2
  ${if} $0 == ""
  ${orIf} $0 == "0.0.0.0"
    DetailPrint "Instalando WebView2 de Microsoft..."
    inetc::get /SILENT "https://go.microsoft.com/fwlink/p/?LinkId=2124703" "$PLUGINSDIR\webview2.exe" /END
    Pop $0
    ${if} $0 == "OK"
      ExecWait '"$PLUGINSDIR\webview2.exe" /silent /install'
    ${endif}
    !insertmacro readWebView2
    ${if} $0 == ""
    ${orIf} $0 == "0.0.0.0"
      MessageBox MB_OK|MB_ICONEXCLAMATION "A esta PC le falta WebView2, un componente de Windows, y no se pudo descargar.$\r$\n$\r$\nConectala a internet y volvé a instalar CEFLYRICS: sin eso el programa no abre." /SD IDOK
    ${endif}
  ${endif}
!macroend

; Una actualización corre sin ventanas. Sin este cartel parece que no pasa nada, y quien vuelve a abrir
; el programa lo deja en uso justo cuando hay que reemplazarlo.
!macro customInit
  ${if} ${isUpdated}
  ${andIf} ${Silent}
    InitPluginsDir
    ; 76 es el renglón de arriba; en cada uno entra poco más que esto.
    Banner::show /set 76 "Actualizando CEFLYRICS a la ${VERSION}..." "No lo abras todavía."
  ${endIf}
!macroend

; Si el programa está en uso, la plantilla reintenta un rato y sigue de largo con el .exe viejo. Acá se
; mira qué versión quedó y, si no es la nueva, se cierra el programa y se copia de nuevo.
!macro ensureNewVersion
  StrCpy $R5 0
  ${do}
    ClearErrors
    GetDLLVersion "$appExe" $R7 $R8
    ${if} ${Errors}
      StrCpy $R9 ""
    ${else}
      IntOp $R6 $R7 >> 16
      IntOp $R7 $R7 & 0xFFFF
      IntOp $R8 $R8 >> 16
      StrCpy $R9 "$R6.$R7.$R8"
    ${endIf}
    ${if} $R9 == "${VERSION}"
      ${exitDo}
    ${endIf}
    ${if} $R5 >= 5
      MessageBox MB_OK|MB_ICONEXCLAMATION "No se pudo reemplazar CEFLYRICS porque está en uso.$\r$\n$\r$\nReiniciá la PC y volvé a instalarlo. Tus canciones y medios no se tocaron."
      ${exitDo}
    ${endIf}
    IntOp $R5 $R5 + 1
    !insertmacro KILL_PROCESS "${APP_EXECUTABLE_FILENAME}" 1
    Sleep 1000
    SetOutPath $INSTDIR
    Nsis7z::Extract "$PLUGINSDIR\app-$packageArch.7z"
  ${loop}
!macroend

; Sin esta regla, si nadie responde el aviso de Windows la app queda bloqueada en silencio y las
; teles no llegan. Se borra primero lo que hubiera con ese nombre, porque un bloqueo le gana a un
; permiso. Vale para cualquier perfil de red: muchas PC tienen la red marcada como pública.
!macro customInstall
  !insertmacro ensureNewVersion
  !insertmacro installWebView2
  nsExec::Exec 'netsh advfirewall firewall delete rule name="CEFLYRICS"'
  Pop $0
  ; Con este nombre quedaban bloqueos de cuando el programa se escribía con i.
  nsExec::Exec 'netsh advfirewall firewall delete rule name="CEFLIRICS"'
  Pop $0
  nsExec::Exec 'netsh advfirewall firewall add rule name="CEFLYRICS" dir=in action=allow protocol=TCP profile=any enable=yes program="$INSTDIR\CEFLYRICS.exe"'
  Pop $0

  ${if} ${isUpdated}
  ${andIf} ${Silent}
    Banner::destroy
    ; Hubo que cerrarle el programa a alguien: se le devuelve abierto.
    ${if} $R5 > 0
    ${andIfNot} ${isForceRun}
      ${StdUtils.ExecShellAsUser} $0 "$launchLink" "open" "--updated"
    ${endIf}
  ${endIf}
!macroend

!macro customUnInstall
  nsExec::Exec 'netsh advfirewall firewall delete rule name="CEFLYRICS"'
  Pop $0
  ; El acceso directo del escritorio lo crea la casilla del final: al desinstalar se borra, y al
  ; actualizar queda donde está.
  ${ifNot} ${isKeepShortcuts}
    WinShell::UninstShortcut "$oldDesktopLink"
    Delete "$oldDesktopLink"
  ${endIf}
  ; La casilla "Abrir con Windows": sin el programa quedaría apuntando a nada. Al instalar encima se deja.
  ${ifNot} ${isUpdated}
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "CEFLYRICS"
  ${endIf}
!macroend

!macro customWelcomePage
  !define MUI_WELCOMEPAGE_TITLE "Bienvenido a CEFLYRICS"
  !define MUI_WELCOMEPAGE_TEXT "Versículos, letras, fotos, videos y temporizadores en el proyector, en las teles y en tu celular, sin necesidad de internet.$\r$\n$\r$\nEl programa ya trae todo lo que necesita: no hay que instalar nada más.$\r$\n$\r$\nTocá Siguiente para empezar."
  !insertmacro MUI_PAGE_WELCOME
!macroend

; La página final de siempre, con una casilla más para el acceso directo del escritorio.
!macro customFinishPage
  Function StartApp
    ${if} ${isUpdated}
      StrCpy $1 "--updated"
    ${else}
      StrCpy $1 ""
    ${endif}
    ${StdUtils.ExecShellAsUser} $0 "$launchLink" "open" "$1"
  FunctionEnd

  Function CreateDesktopLink
    CreateShortCut "$newDesktopLink" "$appExe" "" "$appExe" 0 "" "" "${APP_DESCRIPTION}"
    ClearErrors
    WinShell::SetLnkAUMI "$newDesktopLink" "${APP_ID}"
    System::Call 'Shell32::SHChangeNotify(i 0x8000000, i 0, i 0, i 0)'
  FunctionEnd

  !define MUI_FINISHPAGE_RUN
  !define MUI_FINISHPAGE_RUN_FUNCTION "StartApp"
  !define MUI_FINISHPAGE_SHOWREADME ""
  !define MUI_FINISHPAGE_SHOWREADME_TEXT "Crear un acceso directo en el escritorio"
  !define MUI_FINISHPAGE_SHOWREADME_FUNCTION "CreateDesktopLink"
  !insertmacro MUI_PAGE_FINISH
!macroend
