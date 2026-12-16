#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Builds the artificial archives the tests unpack.

Nothing in here comes from a game. The files are generated from fixed seeds,
so no copyrighted data is committed (the unshield project tests against real
installers, which we cannot redistribute).

Run from the repository root:

    python3 testdata/gen/make_fixtures.py

It writes

    testdata/archives/   ISO image, zip, 7z, tar.bz2 and three hostile archives
    testdata/iscab/      InstallShield cabinet (data1.hdr + data1.cab)
    testdata/iscab-unsafe/   the same with a directory that tries to escape
    testdata/iscab-badmd5/   the same with one wrong checksum
    testdata/fixtures.json   what the tests expect to come out

The ISO image and the 7z archive are written by bsdtar (part of macOS and of
most Linux systems). Their bytes contain the time of creation, so running
this again changes those two files but not what they unpack to. Everything
else is byte for byte reproducible. The results are committed; the tests do
not need Python.

The InstallShield format is not documented. The layout below was taken from
reading unshield's parser (lib/libunshield.c, lib/file.c) and is only as
complete as that parser needs: version 6 header, one file group, one volume.
"""

import bz2
import hashlib
import io
import json
import os
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TESTDATA = os.path.join(ROOT, "testdata")

# A fixed time stamp for everything that stores one (2000-01-01 00:00 UTC).
FIXED_TIME = 946684800


def pseudo_random(seed: str, size: int) -> bytes:
    """Bytes that do not compress, made from a hash chain."""
    out = bytearray()
    block = seed.encode()
    while len(out) < size:
        block = hashlib.sha256(block).digest()
        out += block
    return bytes(out[:size])


def content_tree() -> "dict[str, bytes]":
    """Path with forward slashes -> bytes. Order matters for the cabinet."""
    text = (
        "[Deck16.Test]\r\n"
        "Purpose=Artificial test data, not part of any game\r\n"
        "Language=int\r\n"
    ).encode()
    # Larger than one 64 KiB block, half compressible and half not, so that
    # chunked reading and real decompression are both exercised.
    big = (b"Deck16 test map data. " * 4000)[:80_000] + pseudo_random("deck16-map", 70_000)
    return {
        "System/Deck16Test.ini": text,
        "Maps/DM-Deck16Test.unr": big,
        "Textures/Nested/Empty.utx": b"",
        "Help/ReadMe.txt": b"This file only exists to test unpacking.\n",
    }


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def expected_files(tree: "dict[str, bytes]") -> list:
    return [
        {"path": path, "size": len(data), "sha256": sha256(data)}
        for path, data in sorted(tree.items())
    ]


# --------------------------------------------------------------------------
# Archives for libarchive
# --------------------------------------------------------------------------


def write_tree(directory: str, tree: "dict[str, bytes]") -> None:
    for path, data in tree.items():
        target = os.path.join(directory, *path.split("/"))
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with open(target, "wb") as handle:
            handle.write(data)
    for current, _dirs, files in os.walk(directory):
        os.utime(current, (FIXED_TIME, FIXED_TIME))
        for name in files:
            os.utime(os.path.join(current, name), (FIXED_TIME, FIXED_TIME))


def bsdtar(fmt: str, output: str, tree: "dict[str, bytes]") -> None:
    with tempfile.TemporaryDirectory() as staging:
        write_tree(staging, tree)
        top_level = sorted({path.split("/")[0] for path in tree})
        subprocess.run(
            ["bsdtar", "-c", "--format", fmt, "--uid", "0", "--gid", "0", "-f", output]
            + ["-C", staging]
            + top_level,
            check=True,
        )


def make_zip(output: str, entries: list) -> None:
    """entries: (name, data, unix mode or None)."""
    with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, data, mode in entries:
            info = zipfile.ZipInfo(name, date_time=(2000, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3  # Unix, so that the mode below is honoured
            info.external_attr = (mode if mode is not None else 0o100644) << 16
            archive.writestr(info, data)


def make_tar(entries: list) -> bytes:
    """entries: tarfile.TarInfo with optional data. Returns the tar bytes."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w", format=tarfile.USTAR_FORMAT) as archive:
        for info, data in entries:
            info.mtime = FIXED_TIME
            info.uid = info.gid = 0
            info.uname = info.gname = ""
            archive.addfile(info, io.BytesIO(data) if data is not None else None)
    return buffer.getvalue()


def regular(name: str, data: bytes) -> tuple:
    info = tarfile.TarInfo(name)
    info.size = len(data)
    info.mode = 0o644
    return info, data


def make_archives(tree: "dict[str, bytes]") -> None:
    out = os.path.join(TESTDATA, "archives")
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)

    bsdtar("iso9660", os.path.join(out, "deck16-test.iso"), tree)
    bsdtar("7zip", os.path.join(out, "deck16-test.7z"), tree)
    make_zip(
        os.path.join(out, "deck16-test.zip"),
        [(path, data, None) for path, data in tree.items()],
    )
    tar = make_tar([regular(path, data) for path, data in tree.items()])
    with open(os.path.join(out, "deck16-test.tar.bz2"), "wb") as handle:
        handle.write(bz2.compress(tar, 9))

    # Hostile archives. Each must be refused or defused.
    make_zip(
        os.path.join(out, "hostile-parent-dir.zip"),
        [("ok.txt", b"fine\n", None), ("../escaped.txt", b"must never be written\n", None)],
    )
    with open(os.path.join(out, "hostile-absolute-path.tar"), "wb") as handle:
        info, data = regular("placeholder", b"must never be written\n")
        info.name = "/deck16-test-absolute.txt"
        handle.write(make_tar([(info, data)]))
    link = tarfile.TarInfo("link-to-outside")
    link.type = tarfile.SYMTYPE
    link.linkname = "../../outside"
    hard = tarfile.TarInfo("hard-link")
    hard.type = tarfile.LNKTYPE
    hard.linkname = "real.txt"
    with open(os.path.join(out, "links.tar"), "wb") as handle:
        handle.write(
            make_tar([regular("real.txt", b"a real file\n"), (link, None), (hard, None)])
        )


# --------------------------------------------------------------------------
# InstallShield cabinet for unshield
# --------------------------------------------------------------------------

CAB_SIGNATURE = 0x28635349
CAB_VERSION = 0x01006000  # unshield reads this as major version 6
COMMON_HEADER_SIZE = 20
VOLUME_HEADER_SIZE = 64
DESCRIPTOR_OFFSET = 0x200  # where the cabinet descriptor starts in data1.hdr
FILE_DESCRIPTOR_SIZE = 0x57
FLAG_COMPRESSED = 4
FLAG_INVALID = 8
CHUNK = 32 * 1024  # unshield unpacks each chunk into a 64 KiB buffer


def compress_chunks(data: bytes) -> bytes:
    """A 16-bit length followed by a complete raw deflate stream, per chunk."""
    out = bytearray()
    for start in range(0, len(data), CHUNK):
        deflater = zlib.compressobj(9, zlib.DEFLATED, -15)
        packed = deflater.compress(data[start : start + CHUNK]) + deflater.flush()
        assert 0 < len(packed) <= 0xFFFF
        out += struct.pack("<H", len(packed)) + packed
    return bytes(out)


def make_cabinet(directory: str, files: list) -> None:
    """files: dicts with dir (backslashes), name, data, compressed, and
    optionally invalid and bad_md5."""
    os.makedirs(directory, exist_ok=True)

    directories = []
    for entry in files:
        if entry["dir"] not in directories:
            directories.append(entry["dir"])

    # --- data1.cab: headers, then the data of every file -------------------
    data_start = COMMON_HEADER_SIZE + VOLUME_HEADER_SIZE
    body = bytearray()
    for entry in files:
        stored = compress_chunks(entry["data"]) if entry["compressed"] else entry["data"]
        entry["stored_size"] = len(stored)
        entry["offset"] = data_start + len(body)
        body += stored
    # unshield treats a file that starts exactly at the end of the volume as
    # missing, which would hit an empty last file.
    body += b"\0" * 16

    def common_header(descriptor_offset: int, descriptor_size: int) -> bytes:
        return struct.pack(
            "<5I", CAB_SIGNATURE, CAB_VERSION, 0, descriptor_offset, descriptor_size
        )

    first, last = files[0], files[-1]
    volume_header = struct.pack(
        "<16I",
        data_start, 0,
        0, len(files) - 1,
        first["offset"], 0,
        len(first["data"]), 0,
        first["stored_size"], 0,
        last["offset"], 0,
        len(last["data"]), 0,
        last["stored_size"], 0,
    )
    with open(os.path.join(directory, "data1.cab"), "wb") as handle:
        handle.write(common_header(0, 0) + volume_header + body)

    # --- data1.hdr ----------------------------------------------------------
    # All offsets below are relative to the cabinet descriptor unless noted.
    group_list_offset = 0x300
    group_descriptor_offset = 0x310
    group_name_offset = 0x340
    file_table_offset = 0x400

    # Inside the file table (offsets relative to file_table_offset):
    # one 32-bit slot per directory and per file, then the strings, then the
    # file descriptors.
    slots = len(directories) + len(files)
    strings = bytearray()
    string_base = slots * 4

    def add_string(text: str) -> int:
        offset = string_base + len(strings)
        strings.extend(text.encode("ascii") + b"\0")
        return offset

    directory_offsets = [add_string(name) for name in directories]
    name_offsets = [add_string(entry["name"]) for entry in files]
    descriptors_offset = string_base + len(strings)  # file_table_offset2

    descriptors = bytearray()
    for index, entry in enumerate(files):
        flags = (FLAG_COMPRESSED if entry["compressed"] else 0) | (
            FLAG_INVALID if entry.get("invalid") else 0
        )
        md5 = hashlib.md5(entry["data"]).digest()
        if entry.get("bad_md5"):
            md5 = bytes(16)
        descriptor = struct.pack(
            "<HQQQ16s16xIH12xIIBH",
            flags,
            len(entry["data"]),
            entry["stored_size"],
            entry["offset"],
            md5,
            name_offsets[index],
            directories.index(entry["dir"]),
            0,  # link_previous
            0,  # link_next
            0,  # link_flags
            1,  # volume
        )
        assert len(descriptor) == FILE_DESCRIPTOR_SIZE
        descriptors += descriptor

    table = bytearray()
    for offset in directory_offsets:
        table += struct.pack("<I", offset)
    table += b"\0" * (4 * len(files))  # unused by version 6
    table += strings + descriptors
    file_table_size = len(table)

    descriptor = bytearray(file_table_offset)
    struct.pack_into("<I", descriptor, 0x0C, file_table_offset)
    struct.pack_into("<I", descriptor, 0x14, file_table_size)
    struct.pack_into("<I", descriptor, 0x18, file_table_size)
    struct.pack_into("<I", descriptor, 0x1C, len(directories))
    struct.pack_into("<I", descriptor, 0x28, len(files))
    struct.pack_into("<I", descriptor, 0x2C, descriptors_offset)
    struct.pack_into("<I", descriptor, 0x3E, group_list_offset)  # first of 71 slots
    # File group list entry: name, descriptor, next.
    struct.pack_into(
        "<3I", descriptor, group_list_offset, group_name_offset, group_descriptor_offset, 0
    )
    # File group descriptor: name, 0x12 unknown bytes, first file, last file.
    struct.pack_into("<I", descriptor, group_descriptor_offset, group_name_offset)
    struct.pack_into(
        "<2I", descriptor, group_descriptor_offset + 4 + 0x12, 0, len(files) - 1
    )
    name = b"Deck16Test\0"
    descriptor[group_name_offset : group_name_offset + len(name)] = name
    descriptor += table

    header = bytearray(DESCRIPTOR_OFFSET)
    header[0:COMMON_HEADER_SIZE] = common_header(DESCRIPTOR_OFFSET, len(descriptor))
    with open(os.path.join(directory, "data1.hdr"), "wb") as handle:
        handle.write(header + descriptor)


def cabinet_files(tree: "dict[str, bytes]") -> list:
    files = []
    for path, data in tree.items():
        directory, _, name = path.rpartition("/")
        files.append(
            {
                # Real cabinets separate directories with backslashes.
                "dir": directory.replace("/", "\\"),
                "name": name,
                "data": data,
                # One file is stored without compression.
                "compressed": name != "ReadMe.txt",
            }
        )
    return files


def make_cabinets(tree: "dict[str, bytes]") -> None:
    for name in ("iscab", "iscab-unsafe", "iscab-badmd5"):
        shutil.rmtree(os.path.join(TESTDATA, name), ignore_errors=True)

    good = cabinet_files(tree)
    good.insert(
        1,
        {
            "dir": "System",
            "name": "Removed.dll",
            "data": b"this entry is marked invalid and must be skipped\n",
            "compressed": True,
            "invalid": True,
        },
    )
    make_cabinet(os.path.join(TESTDATA, "iscab"), good)

    unsafe = cabinet_files(tree)
    unsafe[0]["dir"] = "..\\Escaped"
    make_cabinet(os.path.join(TESTDATA, "iscab-unsafe"), unsafe)

    bad = cabinet_files(tree)
    bad[1]["bad_md5"] = True
    make_cabinet(os.path.join(TESTDATA, "iscab-badmd5"), bad)


def cabinet_checksums() -> "dict[str, list[dict[str, str]]]":
    sets = {}
    for name in ("iscab", "iscab-unsafe", "iscab-badmd5"):
        directory = os.path.join(TESTDATA, name)
        sets[name] = [
            {
                "name": file_name,
                "sha256": hashlib.sha256(
                    open(os.path.join(directory, file_name), "rb").read()
                ).hexdigest(),
            }
            for file_name in sorted(os.listdir(directory))
        ]
    return sets


def main() -> int:
    if shutil.which("bsdtar") is None:
        print("bsdtar is needed to write the ISO image and the 7z archive", file=sys.stderr)
        return 1
    tree = content_tree()
    make_archives(tree)
    make_cabinets(tree)
    manifest = {
        "comment": "Written by testdata/gen/make_fixtures.py. Do not edit by hand.",
        "files": expected_files(tree),
        "total_bytes": sum(len(data) for data in tree.values()),
        # SHA-256 of every cabinet file. unshield only opens files whose
        # checksum has been verified, so the tests need these.
        "cabinets": cabinet_checksums(),
    }
    with open(os.path.join(TESTDATA, "fixtures.json"), "w", newline="\n") as handle:
        json.dump(manifest, handle, indent=2)
        handle.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
