; SPDX-License-Identifier: GPL-3.0-only
;
; The look of the installer: the dark of Deck16 with its cyan. Tauri includes
; the hooks before it puts the pages together, so the colours, the pictures
; and the functions for the pages can be set here. The pictures come from
; packaging/windows.

!define DECK16_DARK "0A0D12"
!define DECK16_FIELD "141A22"
!define DECK16_TEXT "E4EAEE"
!define DECK16_QUIET "7F8B97"
!define DECK16_CYAN "46D3EA"

!define MUI_BGCOLOR "${DECK16_DARK}"
!define MUI_TEXTCOLOR "${DECK16_TEXT}"
!define MUI_UNICON "${TAURIDIR}/icons/icon.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${TAURIDIR}/windows/header-100.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "${TAURIDIR}/windows/header-100.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${TAURIDIR}/windows/side-100.bmp"
!define MUI_INSTFILESPAGE_COLORS "${DECK16_CYAN} ${DECK16_FIELD}"
!define MUI_INSTFILESPAGE_PROGRESSBAR "colored smooth"
!define MUI_CUSTOMFUNCTION_GUIINIT Deck16Window

; Colours every page that is there and everything on it. The one before may
; still be there when the next one is shown. Ticks, dots and frames drop the look
; of Windows, which would write black on the dark. Buttons take the dark one
; that Windows 10 and later has; older ones keep theirs.
Function Deck16Page
  ; Windows writes the text at the bottom twice, one of them in white.
  Push $R9
  GetDlgItem $R9 $HWNDPARENT 1028
  ShowWindow $R9 ${SW_HIDE}
  GetDlgItem $R9 $HWNDPARENT 1256
  ShowWindow $R9 ${SW_HIDE}
  Pop $R9
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $0 0
  ${For} $4 1 8
  FindWindow $0 "#32770" "" $HWNDPARENT $0
  ${If} $0 P= 0
    ${ExitFor}
  ${EndIf}
  SetCtlColors $0 "${DECK16_TEXT}" "${DECK16_DARK}"
  StrCpy $1 0
  ${Do}
    FindWindow $1 "" "" $0 $1
    ${If} $1 P= 0
      ${ExitDo}
    ${EndIf}
    System::Call 'user32::GetClassNameW(p r1, w .r2, i 64)'
    ${If} $2 == "Button"
      System::Call 'user32::GetWindowLongW(p r1, i -16) i .r3'
      IntOp $3 $3 & 0xF
      ${If} $3 < 2
        System::Call 'uxtheme::SetWindowTheme(p r1, w "DarkMode_Explorer", p 0)'
      ${Else}
        System::Call 'uxtheme::SetWindowTheme(p r1, w " ", w " ")'
        SetCtlColors $1 "${DECK16_TEXT}" "${DECK16_DARK}"
      ${EndIf}
    ${ElseIf} $2 == "Edit"
      SetCtlColors $1 "${DECK16_TEXT}" "${DECK16_FIELD}"
    ${ElseIf} $2 == "Static"
      SetCtlColors $1 "${DECK16_TEXT}" "${DECK16_DARK}"
    ${ElseIf} $2 == "SysListView32"
      System::Call 'uxtheme::SetWindowTheme(p r1, w "DarkMode_Explorer", p 0)'
    ${ElseIf} $2 == "msctls_progress32"
      System::Call 'uxtheme::SetWindowTheme(p r1, w " ", w " ")'
      SendMessage $1 0x409 0 0xEAD346  ; PBM_SETBARCOLOR, blue green red
      SendMessage $1 0x2001 0 0x221A14 ; PBM_SETBKCOLOR
    ${EndIf}
  ${Loop}
  System::Call 'user32::InvalidateRect(p r0, p 0, i 1)'
  ${Next}
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; The window around the pages, with the pictures in the size of the screen.
Function Deck16Window
  Push $0
  Push $1
  ; Dark menus and buttons, and the title bar. Windows that know neither
  ; answer with an error, which is fine.
  System::Call 'uxtheme::#135(i 2)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
  SetCtlColors $HWNDPARENT "${DECK16_TEXT}" "${DECK16_DARK}"
  ${For} $1 1 3
    GetDlgItem $0 $HWNDPARENT $1
    System::Call 'uxtheme::SetWindowTheme(p r0, w "DarkMode_Explorer", p 0)'
  ${Next}
  ; The white lines above the buttons and below the header: no height.
  !macro DECK16_NO_LINE id
    GetDlgItem $0 $HWNDPARENT ${id}
    System::Call 'user32::SetWindowPos(p r0, p 0, i 0, i 0, i 0, i 0, i 0x16)'
  !macroend
  !insertmacro DECK16_NO_LINE 1035
  !insertmacro DECK16_NO_LINE 1036
  !insertmacro DECK16_NO_LINE 1045
  ; The line of small print at the bottom.
  GetDlgItem $0 $HWNDPARENT 1028
  SetCtlColors $0 "${DECK16_QUIET}" "${DECK16_DARK}"
  GetDlgItem $0 $HWNDPARENT 1256
  SetCtlColors $0 "${DECK16_QUIET}" "${DECK16_DARK}"

  InitPluginsDir
  System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .r0'
  ${If} $0 > 168
    File "/oname=$PLUGINSDIR\modern-wizard.bmp" "${TAURIDIR}/windows/side-200.bmp"
    File "/oname=$PLUGINSDIR\modern-header.bmp" "${TAURIDIR}/windows/header-200.bmp"
  ${ElseIf} $0 > 108
    File "/oname=$PLUGINSDIR\modern-wizard.bmp" "${TAURIDIR}/windows/side-150.bmp"
    File "/oname=$PLUGINSDIR\modern-header.bmp" "${TAURIDIR}/windows/header-150.bmp"
  ${EndIf}
  SetBrandingImage /IMGID=1046 /RESIZETOFIT "$PLUGINSDIR\modern-header.bmp"
  Pop $1
  Pop $0
FunctionEnd

; A page forgets its function for showing after it is made. So the pages that
; Tauri asks for bring theirs along.
!macroundef MUI_PAGE_DIRECTORY
!macro MUI_PAGE_DIRECTORY
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW Deck16Page
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_DIRECTORY
!macroend
!macroundef MUI_PAGE_INSTFILES
!macro MUI_PAGE_INSTFILES
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW Deck16Page
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES
!macroend
!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW Deck16Page
!macroend

; The page that finds an older Deck16 is Tauri's own. The last thing it does
; before it shows itself is to choose the first dot.
!undef NSD_SetFocus
!define NSD_SetFocus "!insertmacro DECK16_FOCUS "
!macro DECK16_FOCUS window
  Call Deck16Page
  SendMessage $HWNDPARENT ${WM_NEXTDLGCTL} ${window} 1
!macroend
