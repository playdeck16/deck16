# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) The Deck16 Authors
#
# Builds Unreal Championship 2 from the user's disc with uc2-recomp. Written
# into the port's folder by Deck16 and run by the Python of the
# UnrealChampionshipPC release, whose compiler builds the game too: the
# port's own setup wants PowerShell, Git and Visual Studio. Steps and
# options as in the port's docs/BUILDING.md and CMakeLists.txt.
#
#     python uc2.py <disc image>
#
# Says how far it is in lines "deck16-step <part> <share>", and
# "deck16-refused <why>" for a disc that is not the right one.
import concurrent.futures as cf
import hashlib
import json
import os
import re
import subprocess
import sys
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parent
RUNTIME = ROOT / "runtime"
sys.path.insert(0, str(RUNTIME))
import xiso  # noqa: E402  (beside the Python, from the same release)

TOOLKIT = ROOT / "third_party" / "xboxrecomp"
ASSETS = ROOT / "assets"
BUILD = ROOT / "build"
XBE = ASSETS / "default.xbe"
# The release the port's hooks were made for (docs/BUILDING.md).
XBE_SHA1 = "1f6e3417b6a912b5d3503593fd54d9b7a92c4bd0"
EXTRA = "XMV,D3DX,DSOUND,XNET,XONLINE,WMADEC,XACTENG,XGRPH,D3D,XPP"
LIBS = ("kernel", "audio", "usb", "apu", "video", "d3d", "input", "nv2a", "platform")
NOT_WINDOWS = {"d3d8_gl.c", "keyboard_sdl.c", "win32_compat.c", "fb_present_sdl.c"}
DEFINES = ["-DNOMINMAX", "-DWIN32_LEAN_AND_MEAN", "-D_WIN32_WINNT=0x0A00", "-DWINVER=0x0A00",
           "-DNTDDI_VERSION=0x0A00000C", "-DNDEBUG"]
FLAGS = ["-std=gnu11", "-fms-extensions", "-fno-strict-aliasing", "-fwrapv", "-fno-delete-null-pointer-checks",
         "-ffp-contract=off", "-w", "-Wno-implicit-function-declaration", "-Wno-int-conversion"]
LINK = ["d3d11", "d3dcompiler", "dxgi", "dxguid", "xinput1_4", "winmm", "dbghelp", "bcrypt", "ws2_32", "iphlpapi",
        "xaudio2_8", "hid", "setupapi", "mfplay", "mfplat", "mfreadwrite", "mfuuid", "mf", "ole32", "oleaut32", "uuid",
        "user32", "gdi32", "shell32", "advapi32", "kernel32", "m"]
# MinGW's headers make __forceinline something the code's "static" cannot
# go with; Windows's own headers are read first, with the one they expect.
COMPAT = """#ifndef DECK16_MINGW_COMPAT_H
#define DECK16_MINGW_COMPAT_H
#ifndef RC_INVOKED
#include <winsock2.h>
#include <windows.h>
#include <intrin.h>
#undef __forceinline
#define __forceinline __inline__ __attribute__((__always_inline__))
#endif
#endif
"""
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


class Failed(RuntimeError):
    pass


def step(part, share):
    print(f"deck16-step {part} {share:.4f}", flush=True)


def log(line):
    print("deck16-log", str(line).replace("\n", " "), flush=True)


def refuse(why):
    print("deck16-refused", why, flush=True)
    sys.exit(3)


def extract(iso):
    try:
        image = xiso.XIso(iso)
        entries = [entry for entry in image.walk() if not entry[1]]
    except Exception as error:  # noqa: BLE001
        refuse(f"not an Xbox disc image ({type(error).__name__}: {error})")
    program = [entry for entry in entries if entry[0].lower() == "default.xbe"]
    if not program:
        refuse("no default.xbe on the disc")
    image.f.seek(image.base + program[0][2] * xiso.SECTOR)
    if hashlib.sha1(image.f.read(program[0][3])).hexdigest() != XBE_SHA1:
        refuse("not the Unreal Championship 2 disc the port was made for")
    total, done = sum(entry[3] for entry in entries) or 1, 0
    for path, _, start, size in entries:
        target = ASSETS.joinpath(*path.split("/"))
        if not (target.is_file() and target.stat().st_size == size):
            image.extract_file(start, size, str(target))
        done += size
        step("extract", done / total)


def translate():
    done = BUILD / "translated.ok"
    generated = ROOT / "src" / "recomp" / "gen"
    # Done only while what it made is there: Deck16 removes a built port's
    # code, and a port that is built again has to be translated again.
    if done.exists() and any(generated.glob("*.c")):
        return
    done.unlink(missing_ok=True)
    BUILD.mkdir(parents=True, exist_ok=True)
    generated.mkdir(parents=True, exist_ok=True)
    functions = BUILD / "functions_eh.json"
    xbe = str(XBE)
    # Where each stage ends, as a share of the time: the analysis is most of it.
    stages = [
        (0.02, ["-m", "tools.xbe_parser", xbe, "--json", str(ASSETS / "default_analysis.json")]),
        (0.60, ["-m", "tools.disasm", xbe, "--text-only", "--force", "-v", "--extra-sections", EXTRA]),
        (0.62, ["-m", "tools.func_id", xbe, "-v"]),
        (0.63, ["-m", "tools.abi_analysis", xbe, "-v"]),
        (0.64, [str(ROOT / "tools" / "add_eh_entries.py"), "tools/disasm/output/functions.json", str(functions)]),
        (1.00, ["-m", "tools.recomp", xbe, "--all", "--split", "250", "--game-name", "Unreal Championship 2",
                "--gen-dir", str(generated), "--functions", str(functions),
                "--exclude-manual", str(ROOT / "src" / "recomp_manual.c")]),
    ]
    with open(BUILD / "translate.log", "w", encoding="utf-8") as out:
        for end, arguments in stages:
            code = subprocess.run([sys.executable, "-X", "utf8", "-u", *arguments], cwd=TOOLKIT,
                                  stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT,
                                  creationflags=NO_WINDOW).returncode
            if code:
                raise Failed(f"translating stopped at {arguments[1]} with {code}")
            step("translate", end)
    done.write_text("ok")


# --- sound registers
# The game sets its voices in the registers of the console's sound chip, in a
# fight some 27,000 times a second, and in the port each access is a fault
# that is caught and decoded: a third of the game's main thread under a
# translator of x86. The functions that do it are those of its sound library
# and the few elsewhere that name a register by its address. Their accesses
# go through accessors that ask the model of the chip directly when the
# address is a register (recomp_apu_*, laid into the toolkit by Deck16), and
# read or write memory as before when it is not. The model sees the same
# reads and writes in the same order; what is not taken here still faults.
# Only what the port traps, which its own code says (trapped() below): the
# registers and the voice processor. The memories of the chip's two signal
# processors above them are plain memory in the port, and an access to them
# that went to the model would be lost: it drops what is written there and
# reads nought, and the game then resets the processor without end.
CHIP = 0xFE800000
SOUND = (CHIP, CHIP)
ACCESSORS = """/* Written by Deck16 beside the generated code. The functions of the game that
 * drive the sound chip of the console reach its registers through these: an
 * address among the registers goes to the model of the chip (recomp_apu_*,
 * in the toolkit's apu_mmio_hook.c), any other to memory as before. Without
 * them every such access is a fault that the port catches and decodes. */
#ifndef DECK16_APU_H
#define DECK16_APU_H

extern int recomp_apu_direct(void);
extern uint32_t recomp_apu_read(uint32_t xbox_va, int size);
extern void recomp_apu_write(uint32_t xbox_va, uint32_t value, int size);

/* The registers and the voice processor, 0xFE800000 to 0xFE82FFFF: what the port traps
 * (APU_TRAP_BYTES in the toolkit's xbox_memory_layout.c). The memories of the two
 * signal processors above them are plain memory there and stay so here: the model
 * drops what is written to them and reads nought. */
#define APU_AT(va) ((uint32_t)(va) - 0xFE800000u < TRAPPED_BYTESu && recomp_apu_direct())

static inline uint8_t APU_R8(uint32_t va)
{
    return APU_AT(va) ? (uint8_t)recomp_apu_read(va, 1) : MEM8(va);
}

static inline uint16_t APU_R16(uint32_t va)
{
    return APU_AT(va) ? (uint16_t)recomp_apu_read(va, 2) : MEM16(va);
}

static inline uint32_t APU_R32(uint32_t va)
{
    return APU_AT(va) ? recomp_apu_read(va, 4) : MEM32(va);
}

static inline void APU_W8(uint32_t va, uint8_t value)
{
    if (APU_AT(va)) recomp_apu_write(va, value, 1); else MEM8(va) = value;
}

static inline void APU_W16(uint32_t va, uint16_t value)
{
    if (APU_AT(va)) recomp_apu_write(va, value, 2); else MEM16(va) = value;
}

static inline void APU_W32(uint32_t va, uint32_t value)
{
    if (APU_AT(va)) recomp_apu_write(va, value, 4); else MEM32(va) = value;
}

#endif
"""
FUNCTION = re.compile(r"^void (sub_[0-9A-F]{8})\(void\)\n\{\n.*?^\}\n", re.S | re.M)
NAMED = re.compile(r"0x[0-9A-Fa-f]{8}u")
ACCESS = re.compile(r"\bMEM(8|16|32)\(")
WHOLE = re.compile(r"\bMEM(?:8|16|32)\((-?\d+)\)")
STACK = re.compile(r"(ebp|esp)( [+-] -?(0x[0-9A-Fa-f]+|\d+)u?)?")
FIXED = re.compile(r"0x[0-9A-Fa-f]+u?|-?\d+")
COMMENT = re.compile(r"/\*.*?\*/", re.S)
HANDED = re.compile(r"\bAPU_([RW])(8|16|32)\(")
SPACES = re.compile(r"[ \t]+")


class Unknown(ValueError):
    pass


def in_sound(number):
    return SOUND[0] <= number % 2 ** 32 < SOUND[1]


def names_sound(text):
    # As the generator writes an address, in sixteens, or as the address of
    # an access, which it also writes as a number below nought.
    code = COMMENT.sub("", text)
    return (any(in_sound(int(found.group(0)[:-1], 16)) for found in NAMED.finditer(code))
            or any(in_sound(int(found.group(1))) for found in WHOLE.finditer(code)))


def closing(text, start):
    depth = 1
    for at in range(start, len(text)):
        if text[at] == "(":
            depth += 1
        elif text[at] == ")":
            depth -= 1
            if not depth:
                return at
    raise Unknown("an access that does not close")


def statement_end(text, start):
    depth = 0
    for at in range(start, len(text)):
        if text[at] in "([{":
            depth += 1
        elif text[at] in ")]}":
            depth -= 1
            if depth < 0:
                break
        elif text[at] == "," and not depth:
            break
        elif text[at] == ";" and not depth:
            return at
    raise Unknown("a write that is not a statement of its own")


def handed(code):
    # A piece of code without comments. The stack and fixed addresses
    # outside the chip stay as they are.
    out, at = [], 0
    while True:
        found = ACCESS.search(code, at)
        if not found:
            out.append(code[at:])
            return "".join(out)
        end = closing(code, found.end())
        address, after = code[found.end():end], code[end + 1:]
        before = code[:found.start()].rstrip()
        if re.match(r"\s*(\+\+|--|[-+*/%&|^]=|<<=|>>=)", after) or before.endswith("&"):
            raise Unknown("an access that is neither read nor plainly written")
        write = re.match(r"\s*=(?!=)\s*", after)
        if STACK.fullmatch(address) or (FIXED.fullmatch(address) and not in_sound(int(address.rstrip("u"), 0))):
            out.append(code[at:end + 1])
            at = end + 1
            continue
        out.append(code[at:found.start()])
        bits = found.group(1)
        if write:
            if before and before[-1] not in ";{}):":
                raise Unknown("a write in the middle of a statement")
            value = end + 1 + write.end()
            stop = statement_end(code, value)
            out.append(f"APU_W{bits}({handed(address)}, {handed(code[value:stop])});")
            at = stop + 1
        else:
            out.append(f"APU_R{bits}({handed(address)})")
            at = end + 1


def handed_back(text):
    # The other way: what the check below holds against the original.
    while True:
        found = HANDED.search(text)
        if not found:
            return text
        end = closing(text, found.end())
        inner = text[found.end():end]
        if found.group(1) == "R":
            text = f"{text[:found.start()]}MEM{found.group(2)}({inner}){text[end + 1:]}"
            continue
        depth, comma = 0, 0
        for at, char in enumerate(inner):
            if char in "([{":
                depth += 1
            elif char in ")]}":
                depth -= 1
            elif char == "," and not depth:
                comma = at
                break
        text = f"{text[:found.start()]}MEM{found.group(2)}({inner[:comma]}) = {inner[comma + 2:]}{text[end + 1:]}"


def function_handed(body):
    out, at = [], 0
    for comment in COMMENT.finditer(body):
        out += [handed(body[at:comment.start()]), comment.group(0)]
        at = comment.end()
    return "".join([*out, handed(body[at:])])


def sound_functions(text, library):
    # The text of a generated file with the accesses of its sound functions
    # handed over, and the functions left alone: for a form not known here,
    # or because the check did not hold. Nothing but the spelling of
    # accesses may change, and a second time must change nothing: a build
    # that stopped goes on.
    left = []

    def one(found):
        body = found.group(0)
        if not (library[0] <= int(found.group(1)[4:], 16) < library[1] or names_sound(body)):
            return body
        try:
            new = function_handed(body)
            if new != body and (SPACES.sub(" ", handed_back(new)) != SPACES.sub(" ", handed_back(body))
                                or function_handed(new) != new):
                raise Unknown("the check did not hold")
        except Unknown as why:
            left.append(f"{found.group(1)}: {why}")
            return body
        return new
    return FUNCTION.sub(one, text), left


def trapped():
    # How much of the chip the port traps, from the place where it arms the
    # trap. Anything else than one plain number of whole pages within the
    # chip's 512K is not the code this was written for.
    for kit in ("third_party/xboxrecomp", "tools/xboxrecomp"):
        layout = ROOT / kit / "src" / "kernel" / "xbox_memory_layout.c"
        if layout.is_file():
            said = re.findall(r"\bAPU_TRAP_BYTES\s*=\s*(0x[0-9A-Fa-f]+)\b", layout.read_text(encoding="utf-8", errors="replace"))
            if len(set(said)) != 1:
                raise Unknown("how much of the sound chip the port traps is not said once")
            size = int(said[0], 16)
            if not 0 < size <= 0x80000 or size % 0x1000:
                raise Unknown(f"the port traps {size:#x} bytes of the sound chip")
            return size
    raise Unknown("the port's memory layout is not where it was")


def sound_without_faults():
    global SOUND
    size = trapped()
    SOUND = (CHIP, CHIP + size)
    generated = ROOT / "src" / "recomp" / "gen"
    library = (0, 0)
    analysis = json.loads((ASSETS / "default_analysis.json").read_text(encoding="utf-8"))
    for section in analysis.get("sections", []):
        if section.get("name") == "DSOUND":
            start = int(section["virtual_addr"], 16)
            library = (start, start + int(section["virtual_size"]))
    (generated / "deck16_apu.h").write_bytes(ACCESSORS.replace("TRAPPED_BYTES", f"0x{size:08X}").encode("utf-8"))
    first, ours = '#include "recomp_funcs.h"\n', '#include "deck16_apu.h"\n'
    files = functions = 0
    for path in sorted(generated.glob("recomp_[0-9]*.c")):
        written = path.read_bytes().decode("utf-8")
        text = written.replace("\r\n", "\n")
        new, left = sound_functions(text, library)
        for line in left:
            log(f"sound registers, left as it was: {line}")
        if not HANDED.search(new):
            continue
        if ours not in new:
            if new.count(first) != 1:
                log(f"sound registers, {path.name} left as it was: it does not begin as expected")
                continue
            new = new.replace(first, first + ours)
        files += 1
        functions += sum(1 for found in FUNCTION.finditer(new) if HANDED.search(found.group(0)))
        if new != text:
            path.write_bytes((new.replace("\n", "\r\n") if "\r\n" in written else new).encode("utf-8"))
    log(f"sound registers without a fault: {functions} functions in {files} files, {size:#x} bytes of the chip")
# --- sound registers end


def memory_gb():
    import ctypes

    class Status(ctypes.Structure):
        _fields_ = [("length", ctypes.c_ulong), ("load", ctypes.c_ulong)] + [
            (f"v{i}", ctypes.c_ulonglong) for i in range(7)]
    status = Status(length=ctypes.sizeof(Status))
    ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status))
    return status.v1 / 2 ** 30


def run(command, what):
    result = subprocess.run([str(part) for part in command], cwd=ROOT, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, creationflags=NO_WINDOW)
    if result.returncode:
        raise Failed(f"{what}: {result.stdout.decode('utf-8', 'replace')[-1500:]}")


def compile_game():
    clang = RUNTIME / "llvm-mingw" / "bin"
    objects_dir = BUILD / "game" / "obj"
    objects_dir.mkdir(parents=True, exist_ok=True)
    (objects_dir / "deck16_compat.h").write_text(COMPAT)
    version = (ROOT / "tools" / "version.txt").read_text().strip()
    if version.startswith("$Format") or not version:
        version = "unknown"
    (objects_dir / "version.h").write_text(f'#define UCC2_VERSION "{version}"\n')
    source = TOOLKIT / "src"
    own = [(path, "-O3") for path in (*sorted((ROOT / "src").glob("*.c")),
                                      *sorted((ROOT / "src" / "recomp" / "gen").glob("*.c")))]
    kit = [(path, "-O2") for lib in LIBS for path in sorted((source / lib).glob("*.c")) if path.name not in NOT_WINDOWS]
    includes = [ROOT / "src", ROOT / "src" / "recomp", objects_dir, TOOLKIT / "include", source,
                *(source / lib for lib in LIBS)]
    common = [clang / "clang.exe", "--target=x86_64-w64-mingw32", *DEFINES, *FLAGS,
              *(f"-I{folder}" for folder in includes), "-include", objects_dir / "deck16_compat.h"]
    todo, objects = [], []
    for path, level in own + kit:
        target = objects_dir / f"{path.parent.name}_{path.stem}.o"
        objects.append(target)
        if not target.exists():
            todo.append((path, level, target))
    todo.sort(key=lambda item: -item[0].stat().st_size)
    total, lock = len(objects), threading.Lock()
    done = total - len(todo)
    step("compile", done / total)

    def one(item):
        nonlocal done
        path, level, target = item
        part = target.with_suffix(".part")
        run([*common, level, "-c", "-o", part, path], f"compiling {path.name}")
        os.replace(part, target)
        with lock:
            done += 1
            step("compile", done / total * 0.97)

    # A generated file takes up to about 1 GB while it compiles.
    jobs = max(1, min(os.cpu_count() or 4, int(memory_gb())))
    with cf.ThreadPoolExecutor(jobs) as pool:
        for future in cf.as_completed([pool.submit(one, item) for item in todo]):
            future.result()

    def quoted(paths):
        return "\n".join('"' + str(path).replace("\\", "/") + '"' for path in paths)
    # The toolkit as a library: only what the game uses is linked.
    library = objects_dir / "libtoolkit.a"
    library.unlink(missing_ok=True)
    answers = objects_dir / "link.rsp"
    answers.write_text(quoted(objects[len(own):]), encoding="utf-8")
    run([clang / "llvm-ar.exe", "qcs", library, f"@{answers}"], "joining the toolkit")
    answers.write_text(quoted([*objects[:len(own)], library]), encoding="utf-8")
    # The toolkit asks for "xaudio2" in its code, as Visual Studio names it;
    # llvm-mingw has it as xaudio2_8, the one Windows 10 brings.
    alias = objects_dir / "libxaudio2.a"
    alias.write_bytes((RUNTIME / "llvm-mingw" / "x86_64-w64-mingw32" / "lib" / "libxaudio2_8.a").read_bytes())
    program = BUILD / "game" / "ucc2_recomp.exe"
    run([clang / "clang.exe", "--target=x86_64-w64-mingw32", "-mwindows", f"-L{objects_dir}", "-o", program, f"@{answers}",
         *(f"-l{name}" for name in LINK)], "linking the game")
    step("compile", 1.0)


def main():
    extract(sys.argv[1])
    try:
        translate()
        try:
            # Only faster, never needed: whatever goes wrong here, each file
            # is still whole, and the game is built as it always was.
            sound_without_faults()
        except Exception as error:
            log(f"sound registers, left as they were: {error!r}")
        compile_game()
    except Failed as error:
        log(error)
        sys.exit(1)


if __name__ == "__main__":
    main()
