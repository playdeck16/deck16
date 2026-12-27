; SPDX-License-Identifier: GPL-3.0-only
;
; Unreal and UT2004 need Microsoft's Visual C++ runtime, which a fresh
; Windows does not have. It is fetched from Microsoft during the installation,
; which keeps the installer small. scripts/build-windows.sh writes the address
; and the checksum of the file it has looked at into runtime.nsh.

!include "${__FILEDIR__}/../../../target/windows/runtime.nsh"
!include "${__FILEDIR__}/look.nsh"

; Leaves the SHA-256 of a file in $0, in small letters, or something else if
; the file cannot be read. Uses $1 to $6.
!macro DECK16_SHA256 file
  StrCpy $0 ""
  System::Call 'kernel32::CreateFileW(w "${file}", i 0x80000000, i 1, p 0, i 3, i 0, p 0) p .r1'
  System::Call 'kernel32::GetFileSize(p r1, p 0) i .r2'
  System::Call 'kernel32::CreateFileMappingW(p r1, p 0, i 2, i 0, i 0, p 0) p .r3'
  System::Call 'kernel32::MapViewOfFile(p r3, i 4, i 0, i 0, p 0) p .r4'
  ${If} $4 P<> 0
    ; 24 is PROV_RSA_AES, 0x800C is CALG_SHA_256.
    System::Call 'advapi32::CryptAcquireContextW(*p .r5, p 0, p 0, i 24, i 0xF0000000) i'
    System::Call 'advapi32::CryptCreateHash(p r5, i 0x800C, p 0, i 0, *p .r6) i'
    System::Call 'advapi32::CryptHashData(p r6, p r4, i r2, i 0) i'
    System::Call '*(&i32) p .r2'
    System::Call 'advapi32::CryptGetHashParam(p r6, i 2, p r2, *i 32, i 0) i'
    System::Call 'advapi32::CryptDestroyHash(p r6)'
    System::Call 'advapi32::CryptReleaseContext(p r5, i 0)'
    ; The 32 bytes as text, one after the other.
    StrCpy $5 0
    ${DoWhile} $5 < 32
      IntPtrOp $6 $2 + $5
      System::Call '*$6(&i1 .r6)'
      IntOp $6 $6 & 0xFF
      IntFmt $6 "%02x" $6
      StrCpy $0 "$0$6"
      IntOp $5 $5 + 1
    ${Loop}
    System::Free $2
    System::Call 'kernel32::UnmapViewOfFile(p r4)'
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r3)'
  System::Call 'kernel32::CloseHandle(p r1)'
!macroend

; Closes a Deck16 that is open, after asking. Tauri does the same, but gives
; up if anybody else has the program open too, and on a Windows for ARM the
; part that translates programs always has. It lets go once Deck16 has ended.
!macro DECK16_CLOSE
  nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 0
    ${IfNot} ${Silent}
    ${AndIf} $PassiveMode != 1
      nsis_tauri_utils::StrReplace "$(appRunningOkKill)" "{{product_name}}" "${PRODUCTNAME}"
      Pop $0
      ${IfNot} ${Cmd} `MessageBox MB_OKCANCEL "$0" IDOK`
        nsis_tauri_utils::StrReplace "$(appRunning)" "{{product_name}}" "${PRODUCTNAME}"
        Pop $0
        Abort "$0"
      ${EndIf}
    ${EndIf}
    nsis_tauri_utils::KillProcessCurrentUser "${MAINBINARYNAME}.exe"
    Pop $0
    Sleep 1500
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro DECK16_CLOSE
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro DECK16_CLOSE
!macroend

!macro NSIS_HOOK_POSTINSTALL
  SetRegView 64
  ReadRegDWORD $0 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64" "Installed"
  ${If} $0 != 1
    InitPluginsDir
    NSISdl::download "${DECK16_RUNTIME_URL}" "$PLUGINSDIR\vc_redist.x64.exe"
    Pop $0
    ${If} $0 == "success"
      ; Only the very file the build has seen may run.
      !insertmacro DECK16_SHA256 "$PLUGINSDIR\vc_redist.x64.exe"
      ${If} $0 == "${DECK16_RUNTIME_SHA256}"
        ; Asks for the administrator's consent. Without it Deck16 works all
        ; the same, only those two games do not start.
        ExecShellWait "" "$PLUGINSDIR\vc_redist.x64.exe" "/install /passive /norestart"
      ${Else}
        DetailPrint "Visual C++ runtime: wrong checksum $0"
      ${EndIf}
    ${Else}
      DetailPrint "Visual C++ runtime: $0"
    ${EndIf}
  ${EndIf}
!macroend
