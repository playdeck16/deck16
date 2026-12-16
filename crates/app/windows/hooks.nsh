; SPDX-License-Identifier: GPL-3.0-only
;
; Unreal and UT2004 need Microsoft's Visual C++ runtime, which a fresh
; Windows does not have. The maintainers' own installers bring it along, too.
; scripts/build-windows.sh fetches the file.

; Outside the macro, where this still means the directory of this file.
!define DECK16_HOOKS "${__FILEDIR__}"

!macro NSIS_HOOK_POSTINSTALL
  SetRegView 64
  ReadRegDWORD $0 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64" "Installed"
  ${If} $0 != 1
    InitPluginsDir
    File "/oname=$PLUGINSDIR\vc_redist.x64.exe" "${DECK16_HOOKS}/../../../target/windows/vc_redist.x64.exe"
    ; Asks for the administrator's consent. Without it Deck16 works all the
    ; same, only those two games do not start.
    ExecShellWait "" "$PLUGINSDIR\vc_redist.x64.exe" "/install /passive /norestart"
  ${EndIf}
!macroend
