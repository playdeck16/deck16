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
key="testdata/keys/TEST-ONLY-catalog-signing.key"

note "This build"
"$release" version

note "The catalog is read and verified"
expect 0 "Catalog accepted." "debug build accepts the test-signed example catalog" \
    "$debug" catalog verify "$signed"
expect 0 "ut99: Unreal Tournament" "the example catalog contains UT99" \
    "$debug" catalog verify "$signed"
for system in macos windows linux; do
    expect 0 "$system:" "UT99 is described for $system" "$debug" catalog verify "$signed"
done

note "A release build rejects the test key"
expect 3 "error [test-key-rejected]" "release build rejects the test-signed catalog" \
    "$release" catalog verify "$signed"

note "A release build accepts a catalog signed with the real keys"
# Such a catalog is never committed. The maintainer creates one with
# deck16-sign (docs/signing.md); the check runs only where it exists.
if [ -f local/catalog.signed.json ]; then
    expect 0 "Catalog accepted." "release build accepts the production-signed catalog" \
        "$release" catalog verify local/catalog.signed.json
    expect 0 "signed by:       catalog-2026-" "it names the production key that signed it" \
        "$release" catalog verify local/catalog.signed.json
else
    echo "SKIP  no local/catalog.signed.json on this machine"
fi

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
"$sign" sign --test-key "$key" --in "$work/newer.json" --out "$work/newer.signed.json" > /dev/null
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

note "libarchive and unshield unpack a test file each"
expect 0 "Unpacked 4 file(s)" "libarchive unpacks the test ISO image" \
    "$release" extract testdata/archives/deck16-test.iso "$work/iso"
expect 0 "Unpacked 4 file(s)" "unshield unpacks the test InstallShield cabinet" \
    "$release" unshield testdata/iscab/data1.cab "$work/cab"
expect 0 "a0d4fda9de3bca4f18ef09a2b4a8de2a4703696fe017ec70a51419ac69fc2dad" \
    "the unpacked file has the expected SHA-256 (ISO)" \
    "$release" extract testdata/archives/deck16-test.iso "$work/iso2"
expect 0 "a0d4fda9de3bca4f18ef09a2b4a8de2a4703696fe017ec70a51419ac69fc2dad" \
    "the unpacked file has the expected SHA-256 (cabinet)" \
    "$release" unshield testdata/iscab/data1.cab "$work/cab2"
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
