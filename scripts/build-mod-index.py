#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
#
# Builds the local index of mods that Deck16 searches: one SQLite file with
# full-text search over everything from the Unreal Archive and GameBanana,
# so that one search finds all of it, at once and without asking any site
# while the user types.
#
#   scripts/build-mod-index.py <unreal-archive-data folder> <index file> [<ModDB pictures>]
#   git clone --depth 1 https://github.com/unreal-archive/unreal-archive-data
#
# GameBanana is read through its open interface, slowly; what it marks for
# grown-ups comes along with a mark, and the user's filter decides. ModDB
# refuses programs, so its large mods come from a list kept by hand,
# scripts/mod-index/moddb.json. NaliCity is not read yet.

import json
import os
import re
import sqlite3
import sys
import time
import urllib.request

SITE = "https://unrealarchive.org/"
PICTURES = "https://unreal-archive-img.s3.sgp.io.cloud.ovh.net/"
GAMES = {
    "Unreal": "unreal",
    "Unreal Tournament": "ut99",
    "Unreal Tournament 2003": "ut2003",
    "Unreal Tournament 2004": "ut2004",
    "Unreal Tournament 3": "ut3",
    "Unreal 2": "unreal2",
}
SLUGS = {
    "unreal": "unreal",
    "ut99": "unreal-tournament",
    "ut2003": "unreal-tournament-2003",
    "ut2004": "unreal-tournament-2004",
    "ut3": "unreal-tournament-3",
    "unreal2": "unreal-2",
}
KINDS = {
    "MAP": ("map", "maps"),
    "MAP_PACK": ("pack", "mappacks"),
    "MUTATOR": ("mutator", "mutators"),
    "SKIN": ("skin", "skins"),
    "MODEL": ("model", "models"),
    "VOICE": ("voice", "voices"),
}
GAMEBANANA = {31: "ut2004", 36: "ut99", 184: "ut3", 37: "ut2003"}
GB_KINDS = {"skins": "skin", "maps": "map", "models": "model", "mutators": "mutator", "game modes": "gametype"}

FIELD = re.compile(r'^([a-zA-Z]+): "((?:[^"\\]|\\.)*)"\s*$')


ESCAPES = {"n": "\n", "t": "\t", '"': '"', "\\": "\\", "/": "/"}


def unquote(value):
    """The text of a double-quoted YAML value."""
    if "\\" not in value:
        return value

    def one(match):
        code = match.group(1)
        if code[0] in "ux" and len(code) > 1:
            return chr(int(code[1:], 16))
        return ESCAPES.get(code, code)

    return re.sub(r"\\(u[0-9a-fA-F]{4}|x[0-9a-fA-F]{2}|.)", one, value)


def slug(text):
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")


def read_entry(path, content_root):
    fields = {}
    image = None
    titles = []
    with open(path, encoding="utf-8", errors="replace") as file:
        lines = file.read().splitlines()
    for i, line in enumerate(lines):
        match = FIELD.match(line)
        if match:
            fields.setdefault(match.group(1), unquote(match.group(2)))
            continue
        stripped = line.strip()
        if image is None and stripped.startswith('url: "' + PICTURES):
            if i > 0 and 'name: "' in lines[i - 1] and "IMAGE" in (lines[i - 2] if i > 1 else ""):
                image = stripped[6:-1]
        if stripped.startswith('title: "'):
            titles.append(unquote(stripped[8:-1]))
    kind = KINDS.get(fields.get("contentType", ""))
    game = GAMES.get(fields.get("game", ""))
    if not kind or not game or fields.get("deleted") == "true":
        return None
    relative = os.path.relpath(path, content_root).split(os.sep)
    # <game>/<Type>/[<gametype>/]<Letter>/<a>/<b>/<hash>/<file>.yml
    letter = relative[-5] if len(relative) >= 6 else ""
    stem = os.path.basename(path)[:-4]
    stem = re.sub(r"_\[([0-9a-f]{8})\]$", r"_\1", stem)
    parts = [SLUGS[game], kind[1]]
    if kind[0] in ("map", "pack"):
        parts.append(slug(fields.get("gametype") or "mixed") or "mixed")
    parts += [letter, f"{stem}.html"]
    page = "/".join(parts)
    picture = None
    if image:
        picture = "i/" + image[len(PICTURES):]
    return {
        "game": game,
        "kind": kind[0],
        "name": fields.get("name", ""),
        "author": fields.get("author", ""),
        "date": fields.get("releaseDate", ""),
        "description": "" if fields.get("description") == "None" else fields.get("description", ""),
        "page": page,
        "link": SITE + page,
        "picture": picture,
        "source": "unrealarchive",
        "words": " ".join(dict.fromkeys(titles)),
        "size": int(fields.get("fileSize") or 0) if (fields.get("fileSize") or "0").isdigit() else 0,
        "sha1": fields.get("hash", ""),
        "adult": 0,
    }


def unreal_archive(root):
    content = os.path.join(root, "content")
    for folder, _, files in os.walk(content):
        for name in files:
            if name.endswith(".yml"):
                entry = read_entry(os.path.join(folder, name), content)
                if entry:
                    yield entry


def fetch(address):
    request = urllib.request.Request(address, headers={"User-Agent": "Deck16 mod index"})
    with urllib.request.urlopen(request, timeout=30) as answer:
        return json.load(answer)


def gamebanana():
    for game_id, game in GAMEBANANA.items():
        page = 1
        while True:
            data = fetch(f"https://gamebanana.com/apiv11/Game/{game_id}/Subfeed?_nPage={page}&_sSort=default")
            for record in data.get("_aRecords", []):
                if record.get("_sModelName") != "Mod":
                    continue
                # Nothing outdated or without a file to fetch. What is for
                # grown-ups stays, marked: the user decides with one filter.
                name = record.get("_sName", "")
                if record.get("_bIsObsolete") or not record.get("_bHasFiles"):
                    continue
                adult = bool(
                    record.get("_bHasContentRatings")
                    or record.get("_sInitialVisibility") != "show"
                    or re.search(r"nsfw|18\+|hentai|nude|xxx", name, re.IGNORECASE)
                )
                images = (record.get("_aPreviewMedia") or {}).get("_aImages") or []
                picture = None
                for image in images:
                    if image.get("_sBaseUrl", "").startswith("https://images.gamebanana.com/img/ss/mods"):
                        picture = "g/" + image["_sFile"]
                        break
                category = ((record.get("_aRootCategory") or {}).get("_sName") or "").lower()
                # Only what Deck16 can sort.
                if category not in GB_KINDS:
                    continue
                yield {
                    "game": game,
                    "kind": GB_KINDS[category],
                    "name": record.get("_sName", ""),
                    "author": (record.get("_aSubmitter") or {}).get("_sName", ""),
                    "date": time.strftime("%Y-%m", time.gmtime(record.get("_tsDateAdded", 0))),
                    "description": "",
                    "page": f"gb/{record.get('_idRow', 0)}",
                    "link": record.get("_sProfileUrl", ""),
                    "picture": picture,
                    "source": "gamebanana",
                    "words": "",
                    "size": 0,
                    "sha1": "",
                    "adult": int(adult),
                    "likes": record.get("_nLikeCount", 0),
                    "views": record.get("_nViewCount", 0),
                }
            if data.get("_aMetadata", {}).get("_bIsComplete", True) or not data.get("_aRecords"):
                break
            page += 1
            # Gently: one question a second.
            time.sleep(1)


def moddb(pictures=None):
    """The list kept by hand. `pictures` is a folder with a picture per mod,
    `<slug>.jpg` or `.png`, which comes with the app beside the index."""
    have = {}
    if pictures and os.path.isdir(pictures):
        for name in sorted(os.listdir(pictures)):
            stem, _, ending = name.rpartition(".")
            if ending in ("jpg", "png"):
                have.setdefault(stem, name)
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "mod-index", "moddb.json"), encoding="utf-8") as file:
        for mod in json.load(file)["mods"]:
            yield {
                "game": mod["game"],
                "kind": mod["kind"],
                "name": mod["name"],
                "author": mod["author"],
                "date": mod["date"],
                "description": mod["description"],
                "page": f"md/{mod['slug']}",
                "link": f"https://www.moddb.com/mods/{mod['slug']}",
                "picture": f"m/{have[mod['slug']]}" if mod["slug"] in have else None,
                "source": "moddb",
                "words": "",
                "size": 0,
                "sha1": "",
                "adult": 0,
            }


def key(name):
    return re.sub(r"[^a-z0-9]", "", name.lower())


def main():
    if len(sys.argv) not in (3, 4):
        sys.exit("usage: build-mod-index.py <unreal-archive-data> <index file> [<ModDB pictures>]")
    root, target = sys.argv[1:3]
    moddb_pictures = sys.argv[3] if len(sys.argv) == 4 else None
    started = time.time()
    entries = list(unreal_archive(root))
    print(f"Unreal Archive: {len(entries)} entries", file=sys.stderr)
    by_name = {}
    for entry in entries:
        by_name.setdefault((entry["game"], key(entry["name"])), entry)
        entry["score"] = (2.0 if entry["picture"] else 0.0) + (0.5 if entry["description"] else 0.0)
    banana = 0
    for record in gamebanana():
        match = by_name.get((record["game"], key(record["name"])))
        popularity = record["likes"] * 3 + record["views"] / 500
        if match:
            # One thing on two sites is one entry, with the picture of the
            # other site if it had none.
            match["score"] += popularity
            if not match["picture"] and record["picture"]:
                match["picture"] = record["picture"]
            continue
        record["score"] = 1.0 + popularity + (2.0 if record["picture"] else 0.0)
        entries.append(record)
        banana += 1
    print(f"GameBanana: {banana} more", file=sys.stderr)
    # The large mods of ModDB, chosen by hand. One the archive has as well
    # stays the archive's, where Deck16 can fetch it, and rises; the others
    # come in high, with the archive's picture of the same name if any.
    pictures = {}
    for entry in entries:
        if entry["picture"]:
            pictures.setdefault((entry["game"], key(entry["name"])), entry["picture"])
            pictures.setdefault((None, key(entry["name"])), entry["picture"])
    curated = 0
    for record in moddb(moddb_pictures):
        name = key(record["name"])
        match = by_name.get((record["game"], name))
        if match and match["source"] == "unrealarchive":
            match["score"] += 20
            match["description"] = match["description"] or record["description"]
            continue
        record["picture"] = record["picture"] or pictures.get((record["game"], name)) or pictures.get((None, name))
        record["score"] = 25.0
        entries.append(record)
        curated += 1
    print(f"ModDB by hand: {curated} more", file=sys.stderr)

    temporary = target + ".tmp"
    if os.path.exists(temporary):
        os.remove(temporary)
    os.makedirs(os.path.dirname(os.path.abspath(target)), exist_ok=True)
    db = sqlite3.connect(temporary)
    db.executescript("""
        CREATE TABLE entries (
            id INTEGER PRIMARY KEY, game TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL,
            author TEXT NOT NULL, date TEXT NOT NULL, description TEXT NOT NULL, page TEXT,
            link TEXT NOT NULL, picture TEXT, source TEXT NOT NULL, score REAL NOT NULL,
            size INTEGER NOT NULL, sha1 TEXT NOT NULL, words TEXT NOT NULL,
            adult INTEGER NOT NULL
        );
        CREATE VIRTUAL TABLE search USING fts5(
            name, author, words, description, content='entries', content_rowid='id',
            tokenize='unicode61 remove_diacritics 2', prefix='2 3'
        );
        CREATE TABLE about (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    """)
    entries.sort(key=lambda entry: -entry["score"])
    db.executemany(
        "INSERT INTO entries (game, kind, name, author, date, description, page, link, picture, source, score, size, sha1, words, adult)"
        " VALUES (:game, :kind, :name, :author, :date, :description, :page, :link, :picture, :source, :score, :size, :sha1, :words, :adult)",
        entries,
    )
    db.execute("INSERT INTO search (rowid, name, author, words, description) SELECT id, name, author, words, description FROM entries")
    db.execute("CREATE INDEX by_game ON entries (game, kind, score DESC)")
    db.execute("CREATE INDEX by_score ON entries (score DESC)")
    db.execute("INSERT INTO about VALUES ('built', ?), ('entries', ?)", (time.strftime("%Y-%m-%d"), str(len(entries))))
    db.commit()
    db.execute("VACUUM")
    db.close()
    os.replace(temporary, target)
    print(f"{len(entries)} entries in {time.time() - started:.0f} s: {target}", file=sys.stderr)


if __name__ == "__main__":
    main()
