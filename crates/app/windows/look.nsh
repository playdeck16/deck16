; SPDX-License-Identifier: GPL-3.0-only
;
; The pages of the installer: what to install, the bar, done. NSIS and Tauri
; do the work behind them as before. packaging/windows/look.c paints them in
; the look of Deck16; if it is missing there, they are plain but complete.
;
; Tauri includes the hooks before it puts its pages together, with the macros
; of "Modern UI". So these macros become the pages of Deck16 here. They are
; used once all names of Tauri are known, which is why the functions are
; inside of them.

!include "${__FILEDIR__}/words.nsh"
!addplugindir /x86-unicode "${__FILEDIR__}/../../../target/windows/plugins"
ReserveFile /plugin look.dll
ReserveFile /plugin nsDialogs.dll

; The kinds of things on a page, in the order of look.c.
!define LOOK_HIDDEN 0
!define LOOK_TITLE 1
!define LOOK_WORDS 2
!define LOOK_SMALL 3
!define LOOK_SECONDARY 5
!define LOOK_TICK 6
!define LOOK_BAR 7
!define LOOK_FIELD 8
!define LOOK_LIST 9
!define LOOK_PERCENT 10
!define LOOK_WRONG 11

!define MUI_UNICON "${TAURIDIR}/icons/icon.ico"
!define MUI_CUSTOMFUNCTION_GUIINIT Deck16Window
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.Deck16Window

Var Deck16Page
Var Deck16Title
Var Deck16Words
Var Deck16Folder
Var Deck16Wrong
Var Deck16Tick
Var Deck16Icon
Var Deck16There
Var Deck16Told

Function Deck16Window
  look::window
FunctionEnd
Function un.Deck16Window
  look::window
FunctionEnd

; The two buttons at the foot.
!macro DECK16_BUTTONS first second
  Push $0
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:${first}"
  GetDlgItem $0 $HWNDPARENT 2
  SendMessage $0 ${WM_SETTEXT} 0 "STR:${second}"
  Pop $0
!macroend

; The heading of a page and what stands below it.
!macro DECK16_HEAD title words
  nsDialogs::Create 1018
  Pop $Deck16Page
  look::page $Deck16Page
  ${NSD_CreateLabel} 0 0 1 1 "${title}"
  Pop $Deck16Title
  look::put $Deck16Title ${LOOK_TITLE} 0 12 388 42
  ${NSD_CreateLabel} 0 0 1 1 "${words}"
  Pop $0
  look::put $0 ${LOOK_WORDS} 0 62 388 66
!macroend

; The line for what is in the way.
!macro DECK16_WRONG at
  ${NSD_CreateLabel} 0 0 1 1 ""
  Pop $Deck16Wrong
  look::put $Deck16Wrong ${LOOK_WRONG} 0 ${at} 388 42
!macroend

; An open Deck16 has to be closed. Whoever clicks again after reading so
; agrees; see DECK16_CLOSE.
!macro DECK16_RUNNING
  ${If} $Deck16Told != 1
    nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 0
      StrCpy $Deck16Told 1
      ${NSD_SetText} $Deck16Wrong "$(deck16Running)"
      Abort
    ${EndIf}
  ${EndIf}
!macroend

; What was set for the page of Tauri that is not there.
!macro DECK16_FORGET
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_PRE
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_SHOW
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_LEAVE
!macroend

; ------------------------------------------------------------ what and where

!macroundef MUI_PAGE_WELCOME
!macro MUI_PAGE_WELCOME
  !insertmacro MUI_PAGE_INIT
  !insertmacro DECK16_FORGET
  Page custom Deck16Start Deck16StartLeave

  Function Deck16Start
    ${If} $PassiveMode = 1
      Abort
    ${EndIf}
    ReadRegStr $Deck16There SHCTX "${UNINSTKEY}" "UninstallString"
    ${If} $Deck16There == ""
      !insertmacro DECK16_HEAD "$(deck16Hello)" "$(deck16Words)"
      ${NSD_CreateLabel} 0 0 1 1 "$(deck16Folder)"
      Pop $0
      look::put $0 ${LOOK_SMALL} 0 144 388 20
      ${NSD_CreateLabel} 0 0 1 1 "$INSTDIR"
      Pop $Deck16Folder
      look::put $Deck16Folder ${LOOK_FIELD} 0 168 276 38
      ${NSD_CreateButton} 0 0 1 1 "$(deck16Change)"
      Pop $0
      ${NSD_OnClick} $0 Deck16Choose
      look::put $0 ${LOOK_SECONDARY} 286 168 102 38
      !insertmacro DECK16_WRONG 212
      ${If} $Deck16Icon == ""
        StrCpy $Deck16Icon 1
      ${EndIf}
    ${Else}
      ; It goes where Deck16 is. The icon stays as it was.
      !insertmacro DECK16_HEAD "$(deck16Again)" "$(deck16AgainWords)"
      !insertmacro DECK16_WRONG 184
      ${If} $Deck16Icon == ""
        StrCpy $Deck16Icon 0
        ${If} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
          StrCpy $Deck16Icon 1
        ${EndIf}
      ${EndIf}
    ${EndIf}
    ${NSD_CreateCheckBox} 0 0 1 1 "$(deck16Desktop)"
    Pop $Deck16Tick
    ${If} $Deck16Icon = 1
      ${NSD_Check} $Deck16Tick
    ${EndIf}
    ${If} $Deck16There == ""
      look::put $Deck16Tick ${LOOK_TICK} 0 254 388 28
    ${Else}
      look::put $Deck16Tick ${LOOK_TICK} 0 140 388 28
    ${EndIf}
    !insertmacro DECK16_BUTTONS "$(deck16Install)" "$(deck16Cancel)"
    look::ready
    nsDialogs::Show
  FunctionEnd

  Function Deck16Choose
    nsDialogs::SelectFolderDialog "$(deck16Folder)" "$INSTDIR"
    Pop $0
    ${If} $0 != "error"
      ; Always a folder of its own.
      ${GetFileName} "$0" $1
      ${If} $1 != "${PRODUCTNAME}"
        StrCpy $1 $0 1 -1
        ${If} $1 == "\"
          StrCpy $0 $0 -1
        ${EndIf}
        StrCpy $0 "$0\${PRODUCTNAME}"
      ${EndIf}
      StrCpy $INSTDIR $0
      ${NSD_SetText} $Deck16Folder "$INSTDIR"
      ${NSD_SetText} $Deck16Wrong ""
    ${EndIf}
  FunctionEnd

  Function Deck16StartLeave
    ${NSD_GetState} $Deck16Tick $Deck16Icon
    !insertmacro DECK16_RUNNING
    ClearErrors
    CreateDirectory "$INSTDIR"
    FileOpen $0 "$INSTDIR\deck16.tmp" w
    ${If} ${Errors}
      ${NSD_SetText} $Deck16Wrong "$(deck16NotThere)"
      Abort
    ${EndIf}
    FileClose $0
    Delete "$INSTDIR\deck16.tmp"
    ; Bytes would be too many for NSIS to count.
    System::Call 'kernel32::GetDiskFreeSpaceExW(w "$INSTDIR", *l .r0, p 0, p 0) i .r1'
    System::Int64Op $0 / 1048576
    Pop $0
    IntOp $2 ${ESTIMATEDSIZE} / 1024
    IntOp $2 $2 + 100
    ${If} $1 <> 0
    ${AndIf} $0 < $2
      ${NSD_SetText} $Deck16Wrong "$(deck16NoRoom)"
      Abort
    ${EndIf}
    ; Three pages on, to the bar. In between are Tauri's question whether to
    ; uninstall the old Deck16 first (it is replaced, as an update does it)
    ; and its page for the start menu, which nobody gets to see.
    SendMessage $HWNDPARENT 0x408 3 0
    Abort
  FunctionEnd
!macroend

!macroundef MUI_PAGE_DIRECTORY
!macro MUI_PAGE_DIRECTORY
  !insertmacro DECK16_FORGET
!macroend

; ------------------------------------------------------------------ the bar

; The page of NSIS itself, with only its bar. What it writes above that is not
; for everybody, so there is a line of ours instead.
!macro DECK16_LINE into kind text x y w h
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "${text}", i 0x50000000, i 0, i 0, i 1, i 1, p $mui.InstFilesPage, p 0, p 0, p 0) p .s'
  Pop ${into}
  look::put ${into} ${kind} ${x} ${y} ${w} ${h}
!macroend
!macro DECK16_WORK title
  look::page $mui.InstFilesPage
  !insertmacro DECK16_LINE $Deck16Title ${LOOK_TITLE} "${title}" 0 12 388 42
  !insertmacro DECK16_LINE $Deck16Words ${LOOK_WORDS} "$(deck16Moment)" 0 62 388 66
  !insertmacro DECK16_LINE $0 ${LOOK_PERCENT} "" 288 164 100 20
  look::put $mui.InstFilesPage.ProgressBar ${LOOK_BAR} 0 142 388 12
  ; Where the list would be, NSIS shows a download.
  look::put $mui.InstFilesPage.Log ${LOOK_HIDDEN} 0 196 388 120
  ; Until the files begin: Windows may have to get its WebView first.
  look::busy 1
  look::ready
!macroend

!macroundef MUI_PAGE_INSTFILES
!macro MUI_PAGE_INSTFILES
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW Deck16Work
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES

  Function Deck16Work
    !insertmacro DECK16_WORK "$(deck16Working)"
  FunctionEnd

  ; Says so, and shows what NSIS wrote down.
  Function .onInstFailed
    look::busy 0
    ${NSD_SetText} $Deck16Title "$(deck16Failed)"
    ${NSD_GetText} $mui.InstFilesPage.Text $0
    ${NSD_SetText} $Deck16Words "$0"
    look::put $mui.InstFilesPage.ProgressBar ${LOOK_HIDDEN} 0 0 0 0
    look::put $mui.InstFilesPage.Log ${LOOK_LIST} 0 142 388 174
    look::ready
  FunctionEnd
!macroend

!macroundef MUI_UNPAGE_INSTFILES
!macro MUI_UNPAGE_INSTFILES
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW un.Deck16Work
  !insertmacro MUI_UNPAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES

  Function un.Deck16Work
    !insertmacro DECK16_WORK "$(deck16Removing)"
  FunctionEnd
!macroend

; --------------------------------------------------------------------- done

!macroundef MUI_PAGE_FINISH
!macro MUI_PAGE_FINISH
  !insertmacro MUI_PAGE_INIT
  !insertmacro DECK16_FORGET
  Page custom Deck16Done Deck16DoneLeave

  Function Deck16Done
    ${If} $PassiveMode = 1
    ${OrIf} ${Abort}
      Abort
    ${EndIf}
    !insertmacro DECK16_HEAD "$(deck16Ready)" "$(deck16ReadyWords)"
    !insertmacro DECK16_BUTTONS "$(deck16Open)" "$(deck16Close)"
    GetDlgItem $0 $HWNDPARENT 2
    EnableWindow $0 1
    look::last
    look::ready
    BringToFront
    nsDialogs::Show
  FunctionEnd

  Function Deck16DoneLeave
    look::opened
    Pop $0
    ${If} $0 = 1
      Call RunMainBinary
    ${EndIf}
  FunctionEnd
!macroend

; ------------------------------------------------------------- uninstalling

!macroundef MUI_UNPAGE_CONFIRM
!macro MUI_UNPAGE_CONFIRM
  !insertmacro MUI_UNPAGE_INIT
  !insertmacro DECK16_FORGET
  UninstPage custom un.Deck16Start un.Deck16StartLeave

  Function un.Deck16Start
    ${If} $PassiveMode = 1
      Abort
    ${EndIf}
    !insertmacro DECK16_HEAD "$(deck16Remove)" "$(deck16RemoveWords)"
    ${NSD_CreateCheckBox} 0 0 1 1 "$(deck16Settings)"
    Pop $DeleteAppDataCheckbox
    ${If} $DeleteAppDataCheckboxState = 1
      ${NSD_Check} $DeleteAppDataCheckbox
    ${EndIf}
    look::put $DeleteAppDataCheckbox ${LOOK_TICK} 0 140 388 28
    !insertmacro DECK16_WRONG 184
    !insertmacro DECK16_BUTTONS "$(deck16Uninstall)" "$(deck16Cancel)"
    look::ready
    nsDialogs::Show
  FunctionEnd

  Function un.Deck16StartLeave
    ${NSD_GetState} $DeleteAppDataCheckbox $DeleteAppDataCheckboxState
    !insertmacro DECK16_RUNNING
  FunctionEnd
!macroend
