#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Makes the small setups in testdata/setups with NSIS (makensis, version 3).

Of what makensis writes only our own data is kept. The program in front of
it, which belongs to NSIS, is left away: Deck16 never runs it, and a file
that begins like a program is all its reader asks for. So nothing in
testdata/setups can be started.

    python3 testdata/gen/make_setups.py
"""

import hashlib
import os
import pathlib
import subprocess
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
OUT = HERE.parent / "setups"
MARK = b"\xef\xbe\xad\xdeNullsoftInst"

SCRIPT = r"""
Name "Cool"
OutFile "${OUT}"
InstallDir "$PROGRAMFILES\Game"
Page directory
Page instfiles
Function .onInit
  InitPluginsDir
  File "/oname=$PLUGINSDIR\skin.dll" pay/Cool/readme.txt
FunctionEnd
Section "Main"
  SetOutPath "$INSTDIR"
  File /r "pay/Cool"
  SetOutPath "$INSTDIR\Cool\..\${NAME} $$5"
  File pay/Cool/readme.txt
  SetOutPath "$TEMP"
  File "/oname=junk.u" pay/Cool/readme.txt
  File "/oname=$INSTDIR\System\Beside.int" pay/Cool/System/Cool.int
  WriteUninstaller "$INSTDIR\un.exe"
SectionEnd
Section "Uninstall"
  Delete "$INSTDIR\un.exe"
SectionEnd
"""


def noise(count: int) -> bytes:
    """Bytes that no packer makes smaller, the same every time."""
    parts = [hashlib.sha256(bytes([i % 256, i // 256])).digest() for i in range(count // 32)]
    return b"".join(parts)


FILES = {
    "UT2K4Mod.ini": b"[MOD]\r\nModTitle=Cool\r\n",
    "readme.txt": b"Read me\r\n",
    "empty.txt": b"",
    "System/Cool.u": b"\xc1\x83\x2a\x9e\x80\x00\x1d\x00" + noise(3200),
    "System/Cool.int": b"[Public]\r\n" + b"Object=(Class=Class)\r\n" * 200,
    "Maps/DM-Cool.ut2": b"\xc1\x83\x2a\x9e\x80\x00\x1d\x00" + b"aaaaaaaaab" * 3000 + noise(320),
}


def main() -> None:
    OUT.mkdir(exist_ok=True)
    env = {**os.environ, "LC_ALL": "en_US.UTF-8"}
    with tempfile.TemporaryDirectory() as folder:
        work = pathlib.Path(folder)
        for name, content in FILES.items():
            path = work / "pay" / "Cool" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
        (work / "setup.nsi").write_text(SCRIPT, encoding="utf-8")
        kinds = {"stored": "SetCompress off"}
        for packer in ("zlib", "bzip2", "lzma"):
            kinds[packer] = f"SetCompressor {packer}"
            kinds[f"{packer}-solid"] = f"SetCompressor /SOLID {packer}"
        for kind, command in kinds.items():
            for text, wide in (("ansi", "false"), ("unicode", "true")):
                made = work / "made.exe"
                name = "Help" if wide == "false" else "Hélp ☃"
                subprocess.run(
                    ["makensis", "-V1", "-INPUTCHARSET", "UTF8", f"-DOUT={made}", f"-DNAME={name}",
                     f"-XUnicode {wide}", f"-X{command}", "setup.nsi"],
                    cwd=work, env=env, check=True,
                )
                data = made.read_bytes()
                begin = data.index(MARK) - 4
                front = b"MZ" + b"\0" * 510
                (OUT / f"{kind}-{text}.exe").write_bytes(front + data[begin:])


if __name__ == "__main__":
    main()
