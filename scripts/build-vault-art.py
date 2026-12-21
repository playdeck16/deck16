#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Makes the pictures of The Vault that come with a private build.

Reads the scans in assets/vault and writes small WebP files to
assets/app-art/vault. Neither folder is part of the repository: the pictures
belong to others. The scans and where they are from are listed in the
Vault's texts and in crates/core/src/vault.json.

    scripts/build-vault-art.py            what is missing
    scripts/build-vault-art.py --all      everything again

Needs the Swift compiler and cwebp (brew install webp).
"""

import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCANS = ROOT / "assets/vault"
KIT = SCANS / "fansitekit"
OUT = ROOT / "assets/app-art/vault"

#: Height of a page of a book, of one side of a box, and the longest side of
#: a picture in a gallery and of the same on a card.
PAGE, SIDE, LARGE, SMALL = 1400, 1400, 1600, 560


def boxes():
    """name, scan, corners in pixels clockwise from the top left."""
    # The whole wrap of the PlayStation 2 case; its folds are worn white.
    ps2 = SCANS / "ut-ps2-usa__wrap.jpg"
    for name, left, right in [("back", 0, 3017), ("spine", 3017, 3339), ("front", 3339, 6423)]:
        yield f"case-ps2-{name}", ps2, [left, 0, right, 0, right, 4300, left, 4300]
    # That of the Xbox 360 lay a little askew on the scanner.
    x360 = SCANS / "ut3-x360-korea__wrap.tif"
    yield "case-ut3-korea-back", x360, [78, 244, 3143, 145, 3286, 4469, 228, 4567]
    yield "case-ut3-korea-spine", x360, [3143, 145, 3484, 134, 3627, 4458, 3286, 4469]
    yield "case-ut3-korea-front", x360, [3484, 134, 6547, 37, 6689, 4359, 3627, 4458]
    # The case of a CD: the booklet, and the card at the back whose two ends
    # are bent forward and are the spines.
    gold = SCANS / "serie-max/UnrealGoldSerieMAXScans-1.jpg"
    yield "case-max-front", gold, [1036, 390, 3858, 408, 3840, 3230, 1018, 3212]
    left_top, right_top, right_low, left_low = (797, 4556), (4323, 4626), (4286, 7390), (754, 7317)
    bend = 153 / 3533

    def between(a, b, share):
        return [a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share]

    top = [between(left_top, right_top, s) for s in (0, bend, 1 - bend, 1)]
    low = [between(left_low, right_low, s) for s in (0, bend, 1 - bend, 1)]
    yield "case-max-spine", gold, [*top[0], *top[1], *low[1], *low[0]]
    yield "case-max-back", gold, [*top[1], *top[2], *low[2], *low[1]]
    nbox = SCANS / "unreal2-msi-nbox-oem__front.png"
    yield "case-nbox-front", nbox, [0, 0, 2825, 0, 2825, 2834, 0, 2834]
    # The keep case inside the Anthology, one sheet as well.
    wrap = SCANS / "unreal-anthology-usa__case.jpg"
    for name, left, right in [("back", 0, 1317), ("spine", 1317, 1583), ("front", 1583, 2900)]:
        yield f"case-anthology-{name}", wrap, [left, 0, right, 0, right, 1850, left, 1850]


#: book: file, pages
BOOKS = {
    "unreal-en": ("manual-Unreal_Manual.pdf", 18),
    "unreal-de": ("manual-unreal-1998-german-manual.pdf", 32),
    "unreal-de-extra": ("unreal-manual-de__file.pdf", 1),
    "unreal-it": ("manual-unreal-manuale-ita.pdf", 17),
    "ut99-guide": ("ut99-manual__file.pdf", 127),
    "ut99-ps2": ("ut-ps2-manual__file.pdf", 24),
    "uc": ("uc1-manual__file.pdf", 18),
    "ut2003": ("ut2003-manual__file.pdf", 17),
    "unreal2": ("unreal2-manual__file.pdf", 19),
    "unreal2-oem": ("unreal2-oem-manual__file.pdf", 20),
    "ut3-ps3-korea": ("ut3-ps3-kr-manual__file.pdf", 44),
}

#: These have no file of their own here: their pages come from the Internet
#: Archive, once.
FAR_BOOKS = {
    "unreal-1990": ("vgmuseum_miscgame_unreal-manual", 7, 1500),
    "ut99-goty": ("manual_Unreal_Tournament", 41, 1000),
}

#: Pages of the splash screens worth showing: each picture once, no
#: variants that differ only in a logo.
SPLASH = [38, 35, 36, 30, 31, 32, 33, 34, 29, 28, 27, 9, 8, 7, 6, 14, 15, 18, 22, 10, 11, 12, 4, 2, 1]


def gallery():
    """name, file, part of it as shares or nothing."""
    for number, end in enumerate("png jpg png png png jpg png jpg png png png".split(), 1):
        yield f"proto-{number}", SCANS / f"unreal-prototypes__images{number:02}.{end}", None
    for number in range(1, 13):
        yield f"concept-{number}", SCANS / f"ut4-concept-art-2014__images{number:02}.jpg", None


def kit(folder: Path):
    """The figures and the painting of the box out of the fan site kit."""
    for file, name in [("Hi Res Fan Art.zip", "hi"), ("UT2004 art.zip", "art")]:
        subprocess.run(["unzip", "-qo", KIT / file, "-d", folder / name], check=True)
    # The white margin and the marks of the printer stay outside.
    yield "kit-cover", folder / "art/UNREAL_COVER_final.PSD", (0.031, 0.147, 0.928, 0.6)
    yield "kit-flap", folder / "art/unreal_flap_FinalCC.PSD", (0.055, 0.095, 0.877, 0.76)
    names = ["Aryss_Tamika_Thundercrash", "Jakob_Othello_Thundercrash", "Kane_Rae_Hellions", "Axon_Robots",
             "Enigma_Robots", "Cathode_Robots", "Xan Kriegor_Robots", "Skaarj Guardian"]
    for number, name in enumerate(names, 1):
        yield f"kit-{number}", folder / f"hi/{name}.tif", None


def booklet(tool: Path):
    """The Korean manual: every sheet lay a little elsewhere."""
    files = [SCANS / f"ut3-x360-kr-manual__p{number:04}.tif" for number in range(1, 22)]

    def edges(file):
        asked = subprocess.run([tool], input=f"paper\t{file}\n", text=True, capture_output=True, check=True)
        return [int(part) for part in asked.stdout.split()]

    with ThreadPoolExecutor(6) as pool:
        for number, (file, (left, top, right, low)) in enumerate(zip(files, pool.map(edges, files))):
            # The page beside the contents is as white as the scanner.
            if number == 1:
                left = right - 5460
            yield f"ut3-korea-manual_{number}", file, [left, top, right, top, right, low, left, low]


def main():
    again = "--all" in sys.argv
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        tool = work / "vault-art"
        subprocess.run(["swiftc", "-O", ROOT / "scripts/vault-art.swift", "-o", tool], check=True)
        jobs = []

        def add(name, quality, *job):
            """`job` with None where the picture goes."""
            if again or not (OUT / f"{name}.webp").exists():
                png = work / f"{name}.png"
                line = "\t".join(str(png if part is None else part) for part in job)
                jobs.append((name, quality, png, line))

        for name, scan, corners in boxes():
            add(f"{name}_show", 84, "quad", scan, None, SIDE, *corners)
            add(f"{name}_small", 78, "quad", scan, None, SMALL, *corners)
        for book, (file, pages) in BOOKS.items():
            for page in range(pages):
                add(f"{book}_{page}", 74, "pdf", SCANS / file, page, None, PAGE)
        for book, (item, pages, width) in FAR_BOOKS.items():
            for page in range(pages):
                if not again and (OUT / f"{book}_{page}.webp").exists():
                    continue
                kept = SCANS / f"{book}__p{page:04}.jpg"
                if not kept.exists():
                    address = f"https://archive.org/download/{item}/page/n{page}_w{width}.jpg"
                    subprocess.run(["curl", "-sfL", "-m", "90", "--retry", "3", "-o", kept, address], check=True)
                add(f"{book}_{page}", 78, "fit", kept, None, 1500)
        for number, page in enumerate(SPLASH, 1):
            add(f"splash-{number}_show", 84, "pdf", SCANS / "unreal-splash-screens__pdf.pdf", page, None, 900)
            add(f"splash-{number}_small", 78, "pdf", SCANS / "unreal-splash-screens__pdf.pdf", page, None, 330)
        pictures = list(gallery())
        if again or not (OUT / "kit-8_show.webp").exists():
            pictures += kit(work)
        for name, file, part in pictures:
            add(f"{name}_show", 84, "fit", file, None, LARGE, *(part or ()))
            add(f"{name}_small", 78, "fit", file, None, SMALL, *(part or ()))
        for still, video, second in [("cliffyb", "cliffyb-2002__video.mp4", 200),
                                     ("bonus-dvd", "ut2004-se-bonus-dvd__UT_2004_SPECIALEDITION_NTSC.mp4", 30)]:
            png = work / f"still-{still}.png"
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-ss", str(second), "-i", SCANS / video,
                            "-frames:v", "1", png], check=True)
            for size in ("show", "small"):
                add(f"{still}_{size}", 84, "fit", png, None, SMALL if size == "small" else LARGE)
        if again or not (OUT / "ut3-korea-manual_20.webp").exists():
            for name, scan, corners in booklet(tool):
                add(name, 76, "quad", scan, None, PAGE, *corners)

        def make(part):
            lines = "".join(f"{line}\n" for *_, line in part)
            subprocess.run([tool], input=lines, text=True, check=True)
            for name, quality, png, _ in part:
                subprocess.run(["cwebp", "-quiet", "-q", str(quality), "-m", "5", png, "-o", OUT / f"{name}.webp"],
                               check=True)
                png.unlink()

        with ThreadPoolExecutor(6) as pool:
            list(pool.map(make, [jobs[i:i + 6] for i in range(0, len(jobs), 6)]))
        print(f"{len(jobs)} pictures made")


main()
