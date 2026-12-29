; Instalador de DUX para Windows x64.
; Instalación por usuario (sin administrador) en %LOCALAPPDATA%\Programs\DUX.
; Los datos de la aplicación viven aparte, en %LOCALAPPDATA%\DUX, y solo se borran si
; el usuario lo pide al desinstalar (en modo silencioso se conservan siempre).
;
; Lo compila scripts\package.ps1 con estos defines:
;   /DVERSION=<version> /DSTAGE=<carpeta preparada> /DOUTFILE=<exe> /DICON=<ico> /DRESOURCES=<resources>

Unicode true
ManifestDPIAware true

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "Sections.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "nsDialogs.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef STAGE
  !error "Falta /DSTAGE=<carpeta preparada por scripts\package.ps1>"
!endif
!ifndef OUTFILE
  !define OUTFILE "DUX-${VERSION}-x64-setup.exe"
!endif
!ifndef ICON
  !define ICON "resources\dux.ico"
!endif
!ifndef RESOURCES
  !define RESOURCES "resources"
!endif

!define PRODUCT "DUX"
!define PUBLISHER "EDAKZIN"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\DUX"
!define APPKEY "Software\DUX"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define RUNVALUE "DUX"

Name "${PRODUCT}"
BrandingText "${PRODUCT} ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
InstallDirRegKey HKCU "${APPKEY}" "InstallDir"
RequestExecutionLevel user

!ifdef NOCOMPRESS
  SetCompressor /SOLID zlib
!else
  SetCompressor /SOLID lzma
  SetCompressorDictSize 32
!endif

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${PRODUCT}"
VIAddVersionKey /LANG=1033 "FileDescription" "DUX installer"
VIAddVersionKey /LANG=1033 "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Copyright (C) 2026 EDAKZIN"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\dux.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(runApp)"
!define MUI_FINISHPAGE_NOAUTOCLOSE

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${STAGE}\docs\LICENSE"
Page custom PageReinstall PageLeaveReinstall
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "English"

; Estado del instalador.
Var PrevVersion
Var RelOne
Var RelTwo
Var Choice
Var UpdateMode
Var VerCmp
Var ConfigAuto

; Textos (después de MUI_LANGUAGE para que NSIS los asigne al idioma correcto).
LangString runApp ${LANG_SPANISH} "Iniciar DUX"
LangString runApp ${LANG_ENGLISH} "Launch DUX"

LangString secApp ${LANG_SPANISH} "Aplicación DUX"
LangString secApp ${LANG_ENGLISH} "DUX application"
LangString descApp ${LANG_SPANISH} "Programa, sidecars y documentos de licencias (obligatorio)."
LangString descApp ${LANG_ENGLISH} "Program, sidecars and license documents (required)."

LangString secDesktop ${LANG_SPANISH} "Acceso directo en el escritorio"
LangString secDesktop ${LANG_ENGLISH} "Desktop shortcut"
LangString descDesktop ${LANG_SPANISH} "Crea un acceso directo a DUX en el escritorio."
LangString descDesktop ${LANG_ENGLISH} "Creates a DUX shortcut on the desktop."

LangString secAuto ${LANG_SPANISH} "Iniciar DUX con Windows"
LangString secAuto ${LANG_ENGLISH} "Start DUX with Windows"
LangString descAuto ${LANG_SPANISH} "Abre DUX al iniciar sesión. Se puede cambiar en Ajustes."
LangString descAuto ${LANG_ENGLISH} "Launches DUX at sign-in. Can be changed in Settings."

LangString secFps ${LANG_SPANISH} "Permitir captura de FPS sin administrador"
LangString secFps ${LANG_ENGLISH} "Allow FPS capture without administrator"
LangString descFps ${LANG_SPANISH} "Añade tu usuario al grupo Usuarios de registro de rendimiento para que PresentMon (respaldo de FPS) funcione sin administrador. Pide permiso de administrador una vez."
LangString descFps ${LANG_ENGLISH} "Adds your user to the Performance Log Users group so PresentMon (FPS fallback) works without administrator. Asks for administrator permission once."

LangString need64 ${LANG_SPANISH} "DUX necesita Windows de 64 bits."
LangString need64 ${LANG_ENGLISH} "DUX requires 64-bit Windows."

LangString duxRunning ${LANG_SPANISH} "DUX está abierto. Ciérralo y pulsa Reintentar para continuar."
LangString duxRunning ${LANG_ENGLISH} "DUX is running. Close it and click Retry to continue."

LangString reTitle ${LANG_SPANISH} "DUX ya está instalado"
LangString reTitle ${LANG_ENGLISH} "DUX is already installed"
LangString reSubtitle ${LANG_SPANISH} "Elige cómo instalar esta versión."
LangString reSubtitle ${LANG_ENGLISH} "Choose how to install this version."
LangString reSame ${LANG_SPANISH} "DUX ya está instalado en este equipo. ¿Quieres reinstalarlo? Tus datos no se tocan."
LangString reSame ${LANG_ENGLISH} "DUX is already installed on this PC. Do you want to reinstall it? Your data is kept."
LangString reOlder ${LANG_SPANISH} "Hay una versión anterior instalada. Puedes actualizar sin desinstalar y conservar tus datos."
LangString reOlder ${LANG_ENGLISH} "An older version is installed. You can update without uninstalling and keep your data."
LangString reNewer ${LANG_SPANISH} "La versión instalada es más reciente que esta. No se recomienda instalarla encima."
LangString reNewer ${LANG_ENGLISH} "The installed version is newer than this one. Installing over it is not recommended."
LangString reUnknown ${LANG_SPANISH} "desconocida"
LangString reUnknown ${LANG_ENGLISH} "unknown"
LangString reUpdate ${LANG_SPANISH} "Actualizar sin desinstalar (recomendado)"
LangString reUpdate ${LANG_ENGLISH} "Update without uninstalling (recommended)"
LangString reReinstall ${LANG_SPANISH} "Reinstalar (recomendado)"
LangString reReinstall ${LANG_ENGLISH} "Reinstall (recommended)"
LangString reUninstallFirst ${LANG_SPANISH} "Desinstalar antes de instalar"
LangString reUninstallFirst ${LANG_ENGLISH} "Uninstall before installing"
LangString reInstallAnyway ${LANG_SPANISH} "Instalar esta versión de todos modos"
LangString reInstallAnyway ${LANG_ENGLISH} "Install this version anyway"
LangString reDontInstall ${LANG_SPANISH} "No instalar y salir"
LangString reDontInstall ${LANG_ENGLISH} "Do not install and exit"
LangString uninstallFailed ${LANG_SPANISH} "No se pudo desinstalar la versión anterior. Ciérrala o desinstálala desde Aplicaciones instaladas e inténtalo de nuevo."
LangString uninstallFailed ${LANG_ENGLISH} "Could not uninstall the previous version. Close it or uninstall it from Installed apps and try again."

LangString keepData ${LANG_SPANISH} "¿Deseas conservar tus datos? La configuración, los módulos y los registros se conservarán para una futura reinstalación."
LangString keepData ${LANG_ENGLISH} "Do you want to keep your data? Settings, modules and logs will be kept for a future reinstall."

LangString perfAdded ${LANG_SPANISH} "Tu usuario se añadió a Usuarios de registro de rendimiento."
LangString perfAdded ${LANG_ENGLISH} "Your user was added to Performance Log Users."
LangString perfAlready ${LANG_SPANISH} "Tu usuario ya pertenecía a Usuarios de registro de rendimiento."
LangString perfAlready ${LANG_ENGLISH} "Your user was already in Performance Log Users."
LangString perfFailed ${LANG_SPANISH} "No se pudo añadir tu usuario a Usuarios de registro de rendimiento. La captura de FPS de respaldo (PresentMon) podría pedir administrador."
LangString perfFailed ${LANG_ENGLISH} "Could not add your user to Performance Log Users. PresentMon FPS fallback may require administrator."

; Lee "Iniciar con Windows" del config.toml del usuario (si existe).
; Deja en $ConfigAuto "true", "false" o "" (sin clave o sin archivo).
Function ReadConfigStartWithWindows
  StrCpy $ConfigAuto ""
  StrCpy $3 ""
  ClearErrors
  FileOpen $0 "$LOCALAPPDATA\DUX\config.toml" r
  IfErrors rcfg_done
  rcfg_loop:
    FileRead $0 $1
    IfErrors rcfg_close
    StrCpy $2 $1 1
    ${If} $2 == "#"
      Goto rcfg_loop
    ${EndIf}
    StrCpy $2 $1 9
    ${If} $2 == "[general]"
      StrCpy $3 "general"
      Goto rcfg_loop
    ${EndIf}
    StrCpy $2 $1 1
    ${If} $2 == "["
      StrCpy $3 ""
      Goto rcfg_loop
    ${EndIf}
    ${If} $3 == "general"
      StrCpy $2 $1 18
      ${If} $2 == "start_with_windows"
        System::Call 'shlwapi::StrStrIW(w r1, w "false") p .r2'
        ${If} $2 <> 0
          StrCpy $ConfigAuto "false"
        ${Else}
          System::Call 'shlwapi::StrStrIW(w r1, w "true") p .r2'
          ${If} $2 <> 0
            StrCpy $ConfigAuto "true"
          ${EndIf}
        ${EndIf}
        Goto rcfg_close
      ${EndIf}
    ${EndIf}
    Goto rcfg_loop
  rcfg_close:
    FileClose $0
  rcfg_done:
FunctionEnd

Section "$(secApp)" SEC_APP
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "${STAGE}\dux.exe"
  SetOutPath "$INSTDIR\bin"
  File /r "${STAGE}\bin\*.*"
  SetOutPath "$INSTDIR\docs"
  File /r "${STAGE}\docs\*.*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "${APPKEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${APPKEY}" "Version" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\dux.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"

  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\dux.exe"
SectionEnd

Section "$(secDesktop)" SEC_DESKTOP
  CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\dux.exe"
SectionEnd

Section "$(secAuto)" SEC_AUTOSTART
  WriteRegStr HKCU "${RUNKEY}" "${RUNVALUE}" '"$INSTDIR\dux.exe"'
SectionEnd

Section /o "$(secFps)" SEC_FPS
  ReadEnvStr $2 USERDOMAIN
  ReadEnvStr $3 USERNAME
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "${RESOURCES}\perf-log-users.ps1"
  File "${RESOURCES}\perf-log-users-run.ps1"
  nsExec::ExecToStack '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "$PLUGINSDIR\perf-log-users-run.ps1" -Action add -Target "$2\$3"'
  Pop $0
  Pop $1
  SetOutPath "$INSTDIR"
  ${If} $0 == "0"
    WriteRegDWORD HKCU "${APPKEY}" "PerfLogUsersAdded" 1
    DetailPrint "$(perfAdded)"
  ${ElseIf} $0 == "3"
    DetailPrint "$(perfAlready)"
  ${Else}
    ${IfNot} ${Silent}
      MessageBox MB_OK|MB_ICONEXCLAMATION "$(perfFailed)"
    ${EndIf}
  ${EndIf}
SectionEnd

; Sección oculta: quita accesos directos e inicio automático si se desmarcaron sus casillas.
Section "-Opciones" SEC_CLEANUP
  SectionIn RO
  SectionGetFlags ${SEC_DESKTOP} $0
  IntOp $0 $0 & ${SF_SELECTED}
  ${If} $0 = 0
    Delete "$DESKTOP\${PRODUCT}.lnk"
  ${EndIf}
  SectionGetFlags ${SEC_AUTOSTART} $0
  IntOp $0 $0 & ${SF_SELECTED}
  ${If} $0 = 0
    ReadRegStr $1 HKCU "${RUNKEY}" "${RUNVALUE}"
    ${If} $1 == '"$INSTDIR\dux.exe"'
      DeleteRegValue HKCU "${RUNKEY}" "${RUNVALUE}"
    ${EndIf}
  ${EndIf}
SectionEnd

Function .onInit
  SetShellVarContext current
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(need64)"
    Abort
  ${EndIf}
  ${GetOptions} $CMDLINE "/UPDATE" $0
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  ; Inicio con Windows: si DUX ya guardó su ajuste en config.toml manda ese valor (el
  ; usuario pudo dejarlo en No); si no hay config, en una instalación nueva va marcado y
  ; en una actualización se respeta si ya existía el valor Run.
  Call ReadConfigStartWithWindows
  ${If} $ConfigAuto == "false"
    SectionGetFlags ${SEC_AUTOSTART} $0
    IntOp $0 $0 & ${SECTION_OFF}
    SectionSetFlags ${SEC_AUTOSTART} $0
  ${ElseIf} $ConfigAuto == "true"
    ; Se queda marcada y al instalar se reescribe el valor Run.
  ${Else}
    ReadRegStr $0 HKCU "${UNINSTKEY}" "InstallLocation"
    ${If} $0 != ""
      ReadRegStr $1 HKCU "${RUNKEY}" "${RUNVALUE}"
      ${If} $1 == ""
        SectionGetFlags ${SEC_AUTOSTART} $0
        IntOp $0 $0 & ${SECTION_OFF}
        SectionSetFlags ${SEC_AUTOSTART} $0
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Call CheckDuxNotRunning
FunctionEnd

; Comprueba si DUX está abierto (mutex de instancia única). En modo silencioso lo cierra.
Function CheckDuxNotRunning
  check_loop:
    System::Call 'kernel32::OpenMutexW(i 0x00100000, i 0, w "Local\DUX.SingleInstance") p .r0'
    ${If} $0 = 0
      Return
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r0)'
    ${If} ${Silent}
      nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM dux.exe'
      Pop $0
      Pop $1
      Sleep 600
      Return
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(duxRunning)" IDCANCEL cancel
    Goto check_loop
  cancel:
    Abort
FunctionEnd

; Compara dos versiones con el orden lógico de Windows ("1.9" < "1.10" < "1.31.0").
; Entrada: $0 = versión instalada, $1 = versión nueva. Salida: $VerCmp (<0, 0, >0).
Function CompareVersions
  System::Call 'shlwapi::StrCmpLogicalW(w r0, w r1) i .r2'
  StrCpy $VerCmp $2
FunctionEnd

; Página de reinstalación/actualización: solo aparece si ya hay una instalación previa.
Function PageReinstall
  ; En modo silencioso no se muestra la página: se instala encima sin desinstalar antes.
  ${If} ${Silent}
    Abort
  ${EndIf}
  ReadRegStr $PrevVersion HKCU "${UNINSTKEY}" "DisplayVersion"
  ReadRegStr $0 HKCU "${UNINSTKEY}" "UninstallString"
  ${If} $PrevVersion == ""
  ${AndIf} $0 == ""
    Abort
  ${EndIf}
  ${If} $PrevVersion == ""
    StrCpy $PrevVersion "$(reUnknown)"
  ${EndIf}
  StrCpy $0 "$PrevVersion"
  StrCpy $1 "${VERSION}"
  Call CompareVersions
  ${If} $VerCmp = 0
    StrCpy $R4 "$(reSame) ($PrevVersion)"
    StrCpy $R5 "$(reReinstall)"
    StrCpy $R6 "$(reUninstallFirst)"
    StrCpy $Choice 1
  ${ElseIf} $VerCmp < 0
    StrCpy $R4 "$(reOlder) ($PrevVersion -> ${VERSION})"
    StrCpy $R5 "$(reUpdate)"
    StrCpy $R6 "$(reUninstallFirst)"
    StrCpy $Choice 1
  ${Else}
    StrCpy $R4 "$(reNewer) ($PrevVersion -> ${VERSION})"
    StrCpy $R5 "$(reInstallAnyway)"
    StrCpy $R6 "$(reDontInstall)"
    StrCpy $Choice 2
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "$(reTitle)" "$(reSubtitle)"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 36u "$R4"
  Pop $0
  ${NSD_CreateRadioButton} 10u 46u -10u 12u "$R5"
  Pop $RelOne
  ${NSD_CreateRadioButton} 10u 66u -10u 12u "$R6"
  Pop $RelTwo
  ${If} $Choice = 1
    ${NSD_Check} $RelOne
  ${Else}
    ${NSD_Check} $RelTwo
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function PageLeaveReinstall
  ; En modo silencioso el callback de salida también se ejecuta sin controles creados:
  ; se instala encima (actualización) y no se intenta desinstalar nada.
  ${If} ${Silent}
    StrCpy $UpdateMode 1
    Return
  ${EndIf}
  ${NSD_GetState} $RelOne $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $Choice 1
  ${Else}
    StrCpy $Choice 2
  ${EndIf}
  ; Instalada una versión más reciente: instalar encima o salir.
  ${If} $VerCmp > 0
    ${If} $Choice = 1
      StrCpy $UpdateMode 1
    ${Else}
      Quit
    ${EndIf}
    Return
  ${EndIf}
  ; Misma versión o actualización: reinstalar/actualizar encima sin desinstalar.
  ${If} $Choice = 1
    StrCpy $UpdateMode 1
    Return
  ${EndIf}
  ; Desinstalar antes la versión anterior en silencio (conserva los datos del usuario).
  HideWindow
  ClearErrors
  ExecWait '"$INSTDIR\uninstall.exe" /S' $0
  ${IfThen} ${Errors} ${|} StrCpy $0 2 ${|}
  BringToFront
  StrCpy $UpdateMode 0
  ${If} $0 <> 0
    MessageBox MB_ICONEXCLAMATION "$(uninstallFailed)"
    Abort
  ${EndIf}
FunctionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_APP} "$(descApp)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_DESKTOP} "$(descDesktop)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_AUTOSTART} "$(descAuto)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_FPS} "$(descFps)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.onInit
  SetShellVarContext current
  Call un.CheckDuxNotRunning
FunctionEnd

Function un.CheckDuxNotRunning
  check_loop:
    System::Call 'kernel32::OpenMutexW(i 0x00100000, i 0, w "Local\DUX.SingleInstance") p .r0'
    ${If} $0 = 0
      Return
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r0)'
    ${If} ${Silent}
      nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM dux.exe'
      Pop $0
      Pop $1
      Sleep 600
      Return
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(duxRunning)" IDCANCEL cancel
    Goto check_loop
  cancel:
    Abort
FunctionEnd

Section "Uninstall"
  ; Si el instalador añadió al usuario al grupo de rendimiento, quitarlo (pide UAC una vez).
  ReadRegDWORD $0 HKCU "${APPKEY}" "PerfLogUsersAdded"
  ${If} $0 = 1
    ReadEnvStr $2 USERDOMAIN
    ReadEnvStr $3 USERNAME
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    File "${RESOURCES}\perf-log-users.ps1"
    File "${RESOURCES}\perf-log-users-run.ps1"
    nsExec::ExecToStack '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "$PLUGINSDIR\perf-log-users-run.ps1" -Action remove -Target "$2\$3"'
    Pop $0
    Pop $1
  ${EndIf}

  Delete "$DESKTOP\${PRODUCT}.lnk"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  ReadRegStr $0 HKCU "${RUNKEY}" "${RUNVALUE}"
  ${If} $0 == '"$INSTDIR\dux.exe"'
    DeleteRegValue HKCU "${RUNKEY}" "${RUNVALUE}"
  ${EndIf}
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKCU "${APPKEY}"

  Delete "$INSTDIR\dux.exe"
  RMDir /r "$INSTDIR\bin"
  RMDir /r "$INSTDIR\docs"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  ; Datos en %LOCALAPPDATA%\DUX: en modo silencioso se conservan siempre.
  ${IfNot} ${Silent}
    MessageBox MB_YESNO|MB_ICONQUESTION "$(keepData)" IDYES keep_data
    RMDir /r "$LOCALAPPDATA\${PRODUCT}"
    keep_data:
  ${EndIf}
SectionEnd
