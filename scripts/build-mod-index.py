#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
#
# Builds the local index of mods that Deck16 searches: one SQLite file with
# full-text search over everything from the Unreal Archive, UT Custom Content
# and GameBanana,
# so that one search finds all of it, at once and without asking any site
# while the user types.
#
#   scripts/build-mod-index.py <unreal-archive-data folder> <index file> [<ModDB pictures>]
#   scripts/build-mod-index.py --refresh <unreal-archive-data folder> <index file>
#   scripts/build-mod-index.py --utcc <index file>
#   git clone --depth 1 https://github.com/unreal-archive/unreal-archive-data
#
# The second form asks no site: it adds to an index that is there the large
# mods of the archive, and which mod brings the packages that others lack.
#
# The third one reads only UT Custom Content again, where the mods for the
# Unreal Tournament of 2014 are: three lists, and nothing more is asked.
#
# GameBanana is read through its open interface, slowly; what it marks for
# grown-ups comes along with a mark, and the user's filter decides. ModDB
# refuses programs, so its large mods come from a list kept by hand,
# scripts/mod-index/moddb.json. NaliCity is not read yet.

import collections
import json
import os
import re
import sqlite3
import sys
import time
import urllib.request

SITE = "https://unrealarchive.org/"
# How high the large mods of the archive stand among everything.
LARGE = 20.0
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


UTCC = "https://utcustomcontent.com/"
UTCC_KINDS = {"MAP": "map", "MUTATOR": "mutator", "GAMEMODE": "gametype"}


def utcc():
    """Everything for the Unreal Tournament of 2014, as crates/core/src/mods/utcc.rs
    reads it. What came with the game is no mod."""
    for content, kind in UTCC_KINDS.items():
        for thing in fetch(f"{UTCC}content/all?type={content}")["content"]:
            if thing.get("stock"):
                continue
            image = thing.get("image") or ""
            own = image.startswith("/ct-image/")
            picture = "c/" + image[len("/ct-image/"):].replace(".thumb.", ".media.") if own else None
            modes = [mode.get("name", "") for mode in thing.get("gametypes") or []]
            updated = thing.get("lastUpdate") or thing.get("addDate") or 0
            yield {
                "game": "ut4",
                "kind": kind,
                "name": thing["name"].strip(),
                "author": (thing.get("creator") or "").strip(),
                "date": time.strftime("%Y-%m", time.gmtime((thing.get("addDate") or 0) / 1000)),
                "description": ", ".join(modes),
                "page": f"cc/{thing['id']}",
                "link": f"{UTCC}map/{thing['id']}",
                "picture": picture,
                "source": "utcc",
                "words": " ".join(mode.get("code", "") for mode in thing.get("gametypes") or []),
                "size": 0,
                "sha1": "",
                "adult": 0,
                # With a picture first, and of those what was worked on last.
                "score": 1.0 + (2.0 if own else 0.0) + max(0, updated / 1000 - 1483228800) / 400_000_000,
            }


def refresh_utcc(target):
    db = sqlite3.connect(target)
    entries = list(utcc())
    columns = "name, author, words, description"
    db.execute(f"INSERT INTO search (search, rowid, {columns}) SELECT 'delete', id, {columns} FROM entries WHERE source = 'utcc'")
    db.execute("DELETE FROM entries WHERE source = 'utcc'")
    for entry in entries:
        new = db.execute(INSERT, entry).lastrowid
        db.execute(f"INSERT INTO search (rowid, {columns}) SELECT id, {columns} FROM entries WHERE id = ?", (new,))
    db.commit()
    db.execute("VACUUM")
    db.close()
    print(f"UT Custom Content: {len(entries)} entries", file=sys.stderr)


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


def read_game_types(root):
    """The large mods, which the archive keeps in a folder of their own: one
    entry each, and of every release its SHA-1, its size and its packages."""
    base = os.path.join(root, "gametypes")
    for title, game in GAMES.items():
        folder = os.path.join(base, title)
        for name in sorted(os.listdir(folder)) if os.path.isdir(folder) else []:
            path = os.path.join(folder, name, "gametype.yml")
            if not os.path.isfile(path):
                continue
            with open(path, encoding="utf-8", errors="replace") as file:
                # A long text goes on in the next line.
                text = re.sub(r"\\\n\s*(\\ )?", lambda m: " " if m.group(1) else "", file.read())
            fields = {}
            releases = []
            date, part, piece = "", "", ""
            for line in text.splitlines():
                match = re.match(r'( *)(?:- )?(\w+): ?"?(.*?)"?$', line)
                if not match:
                    continue
                depth, field, value = len(match.group(1)), match.group(2), unquote(match.group(3))
                if line[0] not in " -":
                    part = field
                    fields.setdefault(field, value)
                elif part == "releases":
                    if field == "releaseDate":
                        # Some have the month first.
                        date = max(date, re.sub(r"^(\d\d)-(\d{4})$", r"\2-\1", value))
                    # A file of the release, and the files in that.
                    elif field == "originalFilename":
                        releases.append({"sha1": "", "size": 0, "brings": set()})
                    elif releases and field == "hash" and depth == 4:
                        releases[-1]["sha1"] = value
                    elif releases and field == "fileSize" and depth == 4:
                        releases[-1]["size"] = int(value)
                    elif releases and field == "name" and depth == 4 and "." in value:
                        piece = value.replace("\\", "/").rsplit("/", 1)[-1].lower()
                    elif releases and field == "hash" and depth == 6 and piece:
                        releases[-1]["brings"].add((piece.rsplit(".", 1)[0], value))
                        piece = ""
            if fields.get("deleted") == "true" or not releases:
                continue
            first = fields["name"][:1].upper()
            place = f"{SLUGS[game]}/gametypes/{first if first.isalpha() else '0'}/{name}"
            picture = fields.get("titleImage") or fields.get("bannerImage")
            yield {
                "game": game,
                "kind": "gametype",
                "name": fields["name"],
                "author": fields.get("author", ""),
                "date": date,
                "description": fields.get("description", ""),
                "page": f"{place}/index.html",
                "link": f"{SITE}{place}/index.html",
                "picture": f"s/{place}/{picture}" if picture and picture != "null" else None,
                "source": "unrealarchive",
                "words": "",
                "size": releases[0]["size"],
                "sha1": releases[0]["sha1"],
                "adult": 0,
                "releases": releases,
            }


def read_pieces(path):
    """Of one entry: its SHA-1, its kind, its size, its packages with their
    sums, and the packages it lacks."""
    sha1 = kind = part = name = state = ""
    size = 0
    brings, lacks = set(), set()
    with open(path, encoding="utf-8", errors="replace") as file:
        for line in file:
            line = line.rstrip("\n")
            if line and line[0] not in " -":
                part, _, value = line.partition(":")
                value = value.strip().strip('"')
                if part == "hash":
                    sha1 = value
                elif part == "contentType":
                    kind = value
                elif part == "fileSize" and value.isdigit():
                    size = int(value)
                elif part == "deleted" and value == "true":
                    return None
                continue
            field, _, value = line.strip().lstrip("- ").partition(": ")
            value = unquote(value.strip('"'))
            if part == "files":
                if field == "name":
                    name = value.replace("\\", "/").rsplit("/", 1)[-1].lower()
                elif field == "hash" and "." in name:
                    brings.add((name.rsplit(".", 1)[0], value))
            elif part == "dependencies":
                if field == "status":
                    state = value
                elif field == "name" and state == "MISSING":
                    lacks.add(value.lower())
    return sha1, kind, size, brings, lacks - {package for package, _ in brings}


def add_pieces(db, root):
    """Notes for every package that some mod lacks the one download to get it
    from: best a mod called like the package, then one with the version most
    others bring, small, and better no map."""
    ids = {}
    for entry, page, sha1, name in db.execute("SELECT id, page, sha1, name FROM entries WHERE source = 'unrealarchive'"):
        ids[page] = ids[sha1] = (entry, key(name))
    bringing = collections.defaultdict(list)
    lacking = set()

    def note(game, sha1, size, is_map, brings, entry, name):
        for package, version in brings:
            named = len(package) > 4 and name.startswith(key(package))
            bringing[game, package].append((not named, version, is_map, size, entry, sha1))

    for title, game in GAMES.items():
        for folder, _, files in os.walk(os.path.join(root, "content", title)):
            for name in files:
                found = name.endswith(".yml") and read_pieces(os.path.join(folder, name))
                if not found or found[0] not in ids:
                    continue
                sha1, kind, size, brings, lacks = found
                lacking.update((game, package) for package in lacks)
                note(game, sha1, size, kind.startswith("MAP"), brings, *ids[sha1])
    for mod in read_game_types(root):
        if mod["page"] in ids:
            for release in mod["releases"]:
                note(mod["game"], release["sha1"], release["size"], False, release["brings"], *ids[mod["page"]])
    rows = []
    for game, package in sorted(lacking & bringing.keys()):
        all_of_it = bringing[game, package]
        common = collections.Counter(version for _, version, *_ in all_of_it).most_common(1)[0][0]
        *_, size, entry, sha1 = min(
            # A map comes along for nothing, so it counts as two megabytes more.
            (unnamed, version != common, size + 2_000_000 * is_map, size, entry, sha1)
            for unnamed, version, is_map, size, entry, sha1 in all_of_it
        )
        rows.append((game, package, entry, sha1, size))
    db.executescript("""
        DROP TABLE IF EXISTS pieces;
        CREATE TABLE pieces (
            game TEXT NOT NULL, package TEXT NOT NULL, entry INTEGER NOT NULL,
            sha1 TEXT NOT NULL, size INTEGER NOT NULL, PRIMARY KEY (game, package)
        ) WITHOUT ROWID;
    """)
    db.executemany("INSERT INTO pieces VALUES (?, ?, ?, ?, ?)", rows)
    db.commit()
    print(f"{len(rows)} of {len(lacking)} packages that others lack", file=sys.stderr)


INSERT = (
    "INSERT INTO entries (game, kind, name, author, date, description, page, link, picture, source, score, size, sha1, words, adult)"
    " VALUES (:game, :kind, :name, :author, :date, :description, :page, :link, :picture, :source, :score, :size, :sha1, :words, :adult)"
)


def refresh(root, target):
    """Adds to an index that is there what comes from the archive's data
    alone: the large mods, and where to get what others lack."""
    db = sqlite3.connect(target)
    there = {page for (page,) in db.execute("SELECT page FROM entries WHERE source = 'unrealarchive'")}
    for mod in read_game_types(root):
        if mod["page"] in there:
            continue
        # The same one from a list kept by hand gives way, with its place.
        score = LARGE + (2.0 if mod["picture"] else 0.0)
        for entry, name, points in db.execute(
            "SELECT id, name, score FROM entries WHERE game = ? AND source = 'moddb'", (mod["game"],)
        ).fetchall():
            if key(name) == key(mod["name"]):
                db.execute(
                    "INSERT INTO search (search, rowid, name, author, words, description)"
                    " SELECT 'delete', id, name, author, words, description FROM entries WHERE id = ?", (entry,))
                db.execute("DELETE FROM entries WHERE id = ?", (entry,))
                score = max(score, points)
        new = db.execute(INSERT, {**mod, "score": score}).lastrowid
        db.execute(
            "INSERT INTO search (rowid, name, author, words, description)"
            " SELECT id, name, author, words, description FROM entries WHERE id = ?", (new,))
    add_pieces(db, root)
    db.execute("VACUUM")
    db.close()


def key(name):
    return re.sub(r"[^a-z0-9]", "", name.lower())


def main():
    if len(sys.argv) == 4 and sys.argv[1] == "--refresh":
        refresh(*sys.argv[2:])
        return
    if len(sys.argv) == 3 and sys.argv[1] == "--utcc":
        refresh_utcc(sys.argv[2])
        return
    if len(sys.argv) not in (3, 4):
        sys.exit("usage: build-mod-index.py <unreal-archive-data> <index file> [<ModDB pictures>]")
    root, target = sys.argv[1:3]
    moddb_pictures = sys.argv[3] if len(sys.argv) == 4 else None
    started = time.time()
    entries = [*unreal_archive(root), *read_game_types(root)]
    print(f"Unreal Archive: {len(entries)} entries", file=sys.stderr)
    by_name = {}
    for entry in entries:
        by_name.setdefault((entry["game"], key(entry["name"])), entry)
        entry["score"] = (2.0 if entry["picture"] else 0.0) + (
            LARGE if entry["kind"] == "gametype" else 0.5 if entry["description"] else 0.0)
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
    there = len(entries)
    entries.extend(utcc())
    print(f"UT Custom Content: {len(entries) - there} more", file=sys.stderr)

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
    db.executemany(INSERT, entries)
    db.execute("INSERT INTO search (rowid, name, author, words, description) SELECT id, name, author, words, description FROM entries")
    db.execute("CREATE INDEX by_game ON entries (game, kind, score DESC)")
    db.execute("CREATE INDEX by_score ON entries (score DESC)")
    db.execute("INSERT INTO about VALUES ('built', ?), ('entries', ?)", (time.strftime("%Y-%m-%d"), str(len(entries))))
    db.commit()
    add_pieces(db, root)
    db.execute("VACUUM")
    db.close()
    os.replace(temporary, target)
    print(f"{len(entries)} entries in {time.time() - started:.0f} s: {target}", file=sys.stderr)


if __name__ == "__main__":
    main()
