; Mediacentrum voor Windows: installeert voor de huidige gebruiker, zonder beheerdersrechten.
; makensis -DVERSIE=0.2.0 -DBRON=map-met-de-app installer.nsi
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!define SLEUTEL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Mediacentrum"
Name "Mediacentrum"
OutFile "Mediacentrum-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Mediacentrum"
InstallDirRegKey HKCU "Software\Mediacentrum" "Map"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${VERSIE}.0"
VIAddVersionKey /LANG=1043 "ProductName" "Mediacentrum"
VIAddVersionKey /LANG=1043 "FileDescription" "Mediacentrum installeren"
VIAddVersionKey /LANG=1043 "FileVersion" "${VERSIE}"
VIAddVersionKey /LANG=1043 "LegalCopyright" "Tim van Bergen"
!define MUI_ICON "Mediacentrum.ico"
!define MUI_UNICON "Mediacentrum.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Mediacentrum.exe"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Dutch"

Section
  ; Bij bijwerken sluit de app zichzelf af; daar wachten we op (hooguit 30 seconden).
  StrCpy $0 0
  wacht:
    IfFileExists "$INSTDIR\Mediacentrum.exe" 0 vrij
    ClearErrors
    FileOpen $1 "$INSTDIR\Mediacentrum.exe" a
    IfErrors 0 dicht
    IntOp $0 $0 + 1
    IntCmp $0 60 open
    Sleep 500
    Goto wacht
  open:
    MessageBox MB_OK|MB_ICONEXCLAMATION "Mediacentrum is nog open. Sluit de app en probeer het opnieuw." /SD IDOK
    SetErrorLevel 2
    Quit
  dicht:
    FileClose $1
  vrij:
  SetOutPath "$INSTDIR"
  File "${BRON}\*.*"
  WriteUninstaller "$INSTDIR\Verwijderen.exe"
  CreateShortcut "$SMPROGRAMS\Mediacentrum.lnk" "$INSTDIR\Mediacentrum.exe"
  ; Alleen de eerste keer op het bureaublad, zodat een weggegooide snelkoppeling wegblijft.
  ReadRegStr $2 HKCU "Software\Mediacentrum" "Map"
  StrCmp $2 "" 0 +2
  CreateShortcut "$DESKTOP\Mediacentrum.lnk" "$INSTDIR\Mediacentrum.exe"
  WriteRegStr HKCU "Software\Mediacentrum" "Map" "$INSTDIR"
  WriteRegStr HKCU "${SLEUTEL}" "DisplayName" "Mediacentrum"
  WriteRegStr HKCU "${SLEUTEL}" "DisplayVersion" "${VERSIE}"
  WriteRegStr HKCU "${SLEUTEL}" "Publisher" "Tim van Bergen"
  WriteRegStr HKCU "${SLEUTEL}" "DisplayIcon" "$INSTDIR\Mediacentrum.exe"
  WriteRegStr HKCU "${SLEUTEL}" "URLInfoAbout" "https://mediacentrum.timvanbergen.nl"
  WriteRegStr HKCU "${SLEUTEL}" "UninstallString" '"$INSTDIR\Verwijderen.exe"'
  WriteRegStr HKCU "${SLEUTEL}" "QuietUninstallString" '"$INSTDIR\Verwijderen.exe" /S'
  WriteRegDWORD HKCU "${SLEUTEL}" "NoModify" 1
  WriteRegDWORD HKCU "${SLEUTEL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $3 $4 $5
  WriteRegDWORD HKCU "${SLEUTEL}" "EstimatedSize" $3
  ${GetParameters} $6
  ClearErrors
  ${GetOptions} $6 "/OPNIEUW" $7
  IfErrors +2
  Exec '"$INSTDIR\Mediacentrum.exe"'
SectionEnd

Section Uninstall
  ; Alleen wat de installer heeft neergezet; logins en instellingen in %APPDATA% blijven staan.
  Delete "$INSTDIR\Mediacentrum.exe"
  Delete "$INSTDIR\*.dll"
  Delete "$INSTDIR\LICENTIES.txt"
  Delete "$INSTDIR\Verwijderen.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Mediacentrum.lnk"
  Delete "$DESKTOP\Mediacentrum.lnk"
  DeleteRegKey HKCU "${SLEUTEL}"
  DeleteRegKey HKCU "Software\Mediacentrum"
SectionEnd
