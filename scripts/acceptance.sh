#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Runs the acceptance checks of build step 1a with the real binaries and
# prints what happened. Works on macOS, Linux and Windows (Git Bash).
#
#   scripts/acceptance.sh
#
# Every check prints PASS or FAIL; the script exits with 1 if any failed.

set -u
cd "$(dirname "$0")/.."

failures=0
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

note() { printf '\n== %s\n' "$1"; }

# expect <exit code> <text that must appear> <label> <command...>
# expect_line <regular expression for one whole line> <label> <command...>
expect_line() {
    local want="$1" label="$2"
    shift 2
    local output
    if output="$("$@" 2>&1)" && printf '%s\n' "$output" | grep -qE -- "$want"; then
        printf 'PASS  %s\n' "$label"
    else
        printf 'FAIL  %s (no line matching "%s")\n' "$label" "$want"
        printf '%s\n' "$output" | sed 's/^/      /'
        failures=$((failures + 1))
    fi
}

expect() {
    local want_code="$1" want_text="$2" label="$3"
    shift 3
    local output code
    output="$("$@" 2>&1)"
    code=$?
    if [ "$code" -eq "$want_code" ] && printf '%s' "$output" | grep -qF -- "$want_text"; then
        printf 'PASS  %s\n' "$label"
    else
        printf 'FAIL  %s (exit code %s, wanted %s and the text "%s")\n' \
            "$label" "$code" "$want_code" "$want_text"
        printf '%s\n' "$output" | sed 's/^/      /'
        failures=$((failures + 1))
    fi
}

note "Building (debug and release)"
cargo build --quiet --locked -p deck16-cli -p deck16-sign || exit 1
cargo build --quiet --locked --release -p deck16-cli || exit 1

exe=""
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) exe=".exe" ;; esac
debug="target/debug/deck16-cli$exe"
release="target/release/deck16-cli$exe"
sign="target/debug/deck16-sign$exe"
signed="testdata/catalog/catalog.test-signed.json"
multi="testdata/catalog/catalog.multi.test-signed.json"
key="testdata/keys/TEST-ONLY-catalog-signing.key"

note "This build"
"$release" version

note "The catalog is read and verified"
expect 0 "Catalog accepted." "debug build accepts the test-signed example catalog" \
    "$debug" catalog verify "$signed"
expect 0 "ut99: Unreal Tournament" "the example catalog contains UT99" \
    "$debug" catalog verify "$signed"
# The line must say "available". A system the catalog merely mentions, or
# marks as unsupported, reads "not available (reason)" and fails here.
for system in macos windows linux; do
    expect_line "^ +$system: +available\$" "UT99 is available for $system" \
        "$debug" catalog verify "$signed"
done

note "A release build rejects the test key"
expect 3 "error [test-key-rejected]" "release build rejects the test-signed catalog" \
    "$release" catalog verify "$signed"

# The release binary must not even contain the public test key. The debug
# binary does contain it, which shows that the search finds it when present.
test_key_hex="d816a22072c34810326c451a6a2fe02b018cefdf8901b293a1aca66a0449b6f2"
contains_test_key() { od -An -v -tx1 "$1" | tr -d ' \n' | grep -qF "$test_key_hex"; }
if contains_test_key "$debug"; then
    echo "PASS  the search finds the test key in the debug binary"
else
    echo "FAIL  the search does not find the test key in the debug binary (the check is blind)"
    failures=$((failures + 1))
fi
if contains_test_key "$release"; then
    echo "FAIL  the release binary contains the public test key"
    failures=$((failures + 1))
else
    echo "PASS  the release binary does not contain the public test key"
fi

note "A release build accepts a catalog signed with the real keys"
# Every catalog the maintainer has signed is kept in catalog/signed/
# (docs/signing.md). The newest one is what a release build ships with.
newest_signed="$(ls catalog/signed/catalog-*.signed.json | sort | tail -1)"
expect 0 "Catalog accepted." "release build accepts the production-signed catalog" \
    "$release" catalog verify "$newest_signed"
expect 0 "signed by:       catalog-" "it names the production key that signed it" \
    "$release" catalog verify "$newest_signed"

note "A tampered catalog is rejected"
# Swap two characters inside the signed content.
sed 's/"payload": "\(....\)\(.\)\(.\)/"payload": "\1\3\2/' "$signed" > "$work/tampered.json"
if cmp -s "$signed" "$work/tampered.json"; then
    # The two characters happened to be equal; replace one instead.
    sed 's/"payload": "\(....\)./"payload": "\1#/' "$signed" > "$work/tampered.json"
fi
expect 3 "error [bad-signature]" "tampered catalog is rejected" \
    "$debug" catalog verify "$work/tampered.json"

note "An older catalog is rejected"
expect 3 "error [rollback]" "catalog below the remembered sequence number is rejected" \
    "$debug" catalog verify "$signed" --min-sequence 2
sed 's/"sequence": 1,/"sequence": 5,/' catalog/catalog.json > "$work/newer.json"
"$sign" sign --test-key "$key" --previous "$signed" \
    --in "$work/newer.json" --out "$work/newer.signed.json" > /dev/null
expect 2 "required" "the signing tool insists on the previous catalog" \
    "$sign" sign --test-key "$key" --in "$work/newer.json" --out "$work/no-previous.json"
expect 1 "--first is only for the very first catalog" "the signing tool accepts --first for sequence 1 only" \
    "$sign" sign --test-key "$key" --first --in "$work/newer.json" --out "$work/first.json"
expect 1 "is not higher than the previous catalog" "the signing tool refuses to go back in sequence" \
    "$sign" sign --test-key "$key" --previous "$work/newer.signed.json" \
    --in catalog/catalog.json --out "$work/back.json"
expect 0 "Catalog accepted." "newer catalog (sequence 5) is accepted and remembered" \
    "$debug" catalog verify "$work/newer.signed.json" --state "$work/state.json"
expect 3 "error [rollback]" "the older catalog (sequence 1) is rejected afterwards" \
    "$debug" catalog verify "$signed" --state "$work/state.json"

note "A too-new catalog is rejected"
# The signing tool refuses to sign a catalog that its own build would not
# accept, so these two envelopes are made inside the test suite
# (crates/cli/tests/cli.rs) and checked with the real binary there.
expect 0 "test result: ok" "catalog that needs a newer app is rejected (test suite)" \
    cargo test --quiet --locked -p deck16-cli --test cli catalog_that_needs_a_newer_app_is_rejected
expect 0 "test result: ok" "catalog with a newer schema version is rejected (test suite)" \
    cargo test --quiet --locked -p deck16-cli --test cli catalog_with_a_newer_schema_is_rejected

note "The app starts with a catalog and is never locked out by its own record"
app="$work/app-data"
expect 0 "source:          bundled" "a fresh installation starts with the built-in catalog (release build)" \
    "$release" --data-dir "$app" catalog start
expect 0 "ut99: Unreal Tournament" "the built-in catalog lists UT99 for this machine (release build)" \
    "$release" --data-dir "$app" games
expect 3 "error [test-key-rejected]" "a release build does not accept a test-signed catalog from outside" \
    "$release" --data-dir "$app" catalog accept "$multi"
expect 0 "Kept as" "a newer catalog from outside is accepted and kept (debug build, test key)" \
    "$debug" --data-dir "$app" catalog accept "$multi"
expect 0 "source:          stored" "the next start uses the kept copy" \
    "$debug" --data-dir "$app" catalog start
expect 3 "error [rollback]" "an older catalog from outside is refused afterwards" \
    "$debug" --data-dir "$app" catalog accept "$signed"
rm "$app/catalog.signed.json"
expect 0 "note [older-than-accepted]" "with the copy gone the app still starts, on its built-in catalog, and says so" \
    "$debug" --data-dir "$app" catalog start
expect 0 "record before:   sequence 7" "the record keeps the higher number" \
    "$debug" --data-dir "$app" catalog start
# A release build meets the copy a debug build left behind: not used.
"$debug" --data-dir "$app" catalog accept "$multi" > /dev/null
expect 0 "note [stored-copy-rejected]" "a release build does not use a kept copy signed with the test key" \
    "$release" --data-dir "$app" catalog start

note "Each game is judged for the machine by the core"
games_for() { "$debug" --data-dir "$work/nowhere" --built-in-catalog "$multi" games --os "$1" --arch "$2"; }
expect 0 "available:       no, exists for Windows only [windows-only]" \
    "a Windows-only game is not available on a Mac, with the reason" games_for macos arm64
expect 0 "runs through emulation" "an Intel-only game runs on an Apple silicon Mac through emulation" \
    games_for macos arm64
expect 0 "[no-build-for-this-processor]" "a game without a build for the processor says so" \
    games_for linux arm64
expect 0 "[not-offered]" "a reason key this build does not know becomes \"not offered\"" \
    games_for linux arm64
if games_for windows x86_64 | grep -q "available:       no"; then
    echo "FAIL  on 64-bit Windows all three test games are available"
    failures=$((failures + 1))
else
    echo "PASS  on 64-bit Windows all three test games are available"
fi
if [ -e "$work/nowhere" ]; then
    echo "FAIL  looking at the games leaves no trace"
    failures=$((failures + 1))
else
    echo "PASS  looking at the games leaves no trace"
fi

note "Settings, log and diagnostics live in the core"
expect 0 "language:  de" "a setting is stored" \
    "$release" --data-dir "$app" settings set language de
expect 0 "language:  de" "and read back by a later call" \
    "$release" --data-dir "$app" settings show
expect 1 "error [invalid-setting-value]" "a wrong value is refused" \
    "$release" --data-dir "$app" settings set language deutsch
# The home directory as the system itself names it (Windows: not the /c/...
# form that Git Bash shows).
home_dir="${USERPROFILE:-$HOME}"
expect 0 "acceptance-check" "a log entry is written" \
    "$release" --data-dir "$app" log add warning acceptance-check "written by scripts/acceptance.sh in $home_dir"
expect 0 "written by scripts/acceptance.sh in ~" "the log does not carry the home directory" \
    "$release" --data-dir "$app" log show
expect 0 "acceptance-check" "the diagnostics report shows build, catalog, settings and log" \
    "$release" --data-dir "$app" diagnostics
expect 0 "Why a game cannot be used (4):" "every code the core reports can be listed" \
    "$release" codes
expect 0 "test result: ok" "every such code has a wording in the command line tool (test suite)" \
    cargo test --quiet --locked -p deck16-cli --bin deck16-cli every_code_has_a_wording

note "The paper copy of a key backup can be turned back into the file"
# macOS only: the scripts use the system's own QR code generator and reader.
# The backup is a throwaway key nobody trusts; no passphrase is needed here.
if [ "$(uname -s)" = "Darwin" ]; then
    test_backup="testdata/keys/TEST-ONLY-key.backup"
    expect 0 "Wrote $work/page.html" "the page is written (its QR code is read back against the file first)" \
        scripts/paper-backup.sh "$test_backup" "$work/page.html" "Test key"
    sed -n 's/.*src="data:image\/png;base64,\([^"]*\)".*/\1/p' "$work/page.html" \
        | base64 --decode > "$work/qr.png"
    expect 0 "SAME" "the QR code on the page gives back the file, byte for byte" \
        scripts/paper-restore.sh --photo "$work/qr.png" "$work/from-paper.backup" "$test_backup"
    printf 'no code here' > "$work/empty.txt"
    expect 1 "" "a picture without a code is refused and nothing is written" \
        scripts/paper-restore.sh --photo "$work/empty.txt" "$work/from-nothing.backup"
    if [ -e "$work/from-nothing.backup" ]; then
        echo "FAIL  a failed restore must not leave a file"
        failures=$((failures + 1))
    fi
else
    echo "SKIP  the paper scripts need macOS"
fi

note "libarchive and unshield unpack a test file each"
# unshield only opens cabinets whose SHA-256 is known. The expected values
# are in the fixture manifest.
cab_expect=()
while read -r name sha; do
    cab_expect+=(--expect "$name=$sha")
done < <(awk '
    /"iscab": \[/ { on = 1; next }
    on && /\]/ { exit }
    on && /"name"/ { gsub(/[",]/, ""); name = $2 }
    on && /"sha256"/ { gsub(/[",]/, ""); print name, $2 }
' testdata/fixtures.json)
expect 0 "Unpacked 4 file(s)" "libarchive unpacks the test ISO image" \
    "$release" extract testdata/archives/deck16-test.iso "$work/iso"
expect 0 "Unpacked 4 file(s)" "unshield unpacks the test InstallShield cabinet" \
    "$release" unshield testdata/iscab "$work/cab" "${cab_expect[@]}"
expect 0 "a0d4fda9de3bca4f18ef09a2b4a8de2a4703696fe017ec70a51419ac69fc2dad" \
    "the unpacked file has the expected SHA-256 (ISO)" \
    "$release" extract testdata/archives/deck16-test.iso "$work/iso2"
expect 0 "a0d4fda9de3bca4f18ef09a2b4a8de2a4703696fe017ec70a51419ac69fc2dad" \
    "the unpacked file has the expected SHA-256 (cabinet)" \
    "$release" unshield testdata/iscab "$work/cab2" "${cab_expect[@]}"
mkdir "$work/damaged"
cp testdata/iscab/data1.cab "$work/damaged/"
# A header cut short, which would crash unshield if it ever got to read it.
head -c 200 testdata/iscab/data1.hdr > "$work/damaged/data1.hdr"
expect 4 "error [checksum-mismatch]" "a damaged cabinet header is refused before unshield reads it" \
    "$release" unshield "$work/damaged" "$work/cab3" "${cab_expect[@]}"
expect 4 "error [unsafe-path]" "an archive that tries to leave the destination is refused" \
    "$release" extract testdata/archives/hostile-parent-dir.zip "$work/hostile"

note "Data directory"
"$release" paths

note "Result"
if [ "$failures" -eq 0 ]; then
    echo "All acceptance checks passed."
else
    echo "$failures check(s) FAILED."
    exit 1
fi
