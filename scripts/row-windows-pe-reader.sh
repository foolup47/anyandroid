#!/usr/bin/env bash
# The PE reader works, and fails for the right reasons (docs/DECISIONS.md entry 323).
#
# Why a synthetic image: the Windows census reads a PE's import directory and the export directories of the libraries it
# imports, and this host has no Windows toolchain and no PE to read. The builder writes a PE with one section holding
# only those tables, so what is under test is this tree's parse and not a compiler's layout. Every case below is a
# different answer the reader must give, including the two that are failures: a library the image imports that the
# system directory does not hold, and a census where the platform provides nothing - the state entry 321 found, which
# must never pass quietly.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

work=target/windows-pe
rm -rf "$work"
mkdir -p "$work/sys" "$work/empty"

python3 scripts/make-synthetic-pe.py import "$work/image.exe" KERNEL32.dll Sleep GetLastError > /dev/null
python3 scripts/make-synthetic-pe.py export "$work/sys/KERNEL32.dll" Sleep GetLastError CloseHandle > /dev/null
# A second provider of a name the routed library also exports: the attribution has to keep both, or a name ucrtbase
# provides gets counted as unrouted because a library earlier in the walk answered it first (entry 333).
python3 scripts/make-synthetic-pe.py export "$work/sys/MSVCR120.dll" Sleep printf > /dev/null
printf 'Sleep\nGetLastError\nprintf\n' > "$work/guest.txt"

echo "$(python3 scripts/windows-pe.py imports "$work/image.exe")"
python3 scripts/windows-pe.py imports "$work/image.exe" > "$work/imports.txt" || {
  echo "windows-pe reader: the reader failed on the synthetic image"; exit 1; }
grep -qxF 'windows-pe: imports KERNEL32.dll: 2 name(s)' "$work/imports.txt" || {
  echo "windows-pe reader: the import directory was not read as two names"; exit 1; }

python3 scripts/windows-pe.py exports "$work/sys/KERNEL32.dll" > "$work/exports.txt" || {
  echo "windows-pe reader: the reader failed on the synthetic library"; exit 1; }
grep -qxF 'windows-pe: exports 3 name(s) by name, and ordinal-only exports are not read' "$work/exports.txt" || {
  echo "windows-pe reader: the export directory was not read as three names"; exit 1; }
exports_json=$(python3 scripts/windows-pe.py exports "$work/sys/KERNEL32.dll" --json)
grep -qxF '{"names": ["Sleep", "GetLastError", "CloseHandle"], "ordinals": []}' <<< "$exports_json" || {
  echo "windows-pe reader: the exported names came back wrong, which is what a wrong name-table offset looks like"; exit 1; }

# The loader's own reader, on a host that cannot load a PE image: `crates/native/src/pe.rs` is what answers a guest's names
# from a PE shim, and the half of it a Linux host can run is the read of the export directory. The image is laid out the way a
# loader maps it - SizeOfImage bytes, the section at its RVA - so the directory's RVAs address the same bytes a Windows loader
# would have mapped (docs/DECISIONS.md entry 529).
export PATH="$HOME/.cargo/bin:$PATH"
rust_reader=$(cargo run -q -p anyandroid-native --example pe_exports -- "$work/sys/KERNEL32.dll" 2>&1) || {
  echo "windows-pe reader: the loader's own PE export reader failed on the synthetic library:"
  echo "$rust_reader"; exit 1; }
printf '%s\n' "$rust_reader"
grep -qxF 'pe exports: the directory names itself synthetic.dll and lists 3 name(s), 3 of them addresses in this image and 0 forwarders' <<< "$rust_reader" || {
  echo "windows-pe reader: the loader's reader did not count the synthetic library's exports as three addresses"; exit 1; }
# The comparison is over the whole row, not the name alone: the name list passed over the field this fixture got wrong - it
# wrote no ordinal table, so every name read back ordinal 4172 - and a comparison that skips the ordinal skips the defect
# (docs/DECISIONS.md entries 529 and 530).
sed -n 's/^pe exports: \([A-Za-z_][A-Za-z0-9_@?$]*\) ordinal \([0-9]*\) at rva 0x\([0-9a-f]*\)$/pe-exports: table \1 ordinal \2 rva 0x\3/p' <<< "$rust_reader" | sort > "$work/rust-exports.txt"
python3 scripts/pe-exports.py "$work/sys/KERNEL32.dll" --table | grep '^pe-exports: table ' | sort > "$work/python-exports.txt"
if ! diff -u "$work/python-exports.txt" "$work/rust-exports.txt"; then
  echo "windows-pe reader: the two readers disagree about a name, its ordinal or its address, which is what a wrong ordinal table or a wrong address table looks like"; exit 1
fi
[ "$(wc -l < "$work/rust-exports.txt")" = 3 ] && grep -q 'ordinal 2 rva 0x' "$work/rust-exports.txt" || {
  echo "windows-pe reader: the loader's reader did not print an ordinal and an address for each name, so the comparison would be over names alone"; exit 1; }
echo "windows-pe reader: the loader's reader and scripts/pe-exports.py agree on the same $(wc -l < "$work/rust-exports.txt") names, their ordinals and their addresses"
# A forwarder, which no fixture had before (docs/DECISIONS.md entry 535): a name whose address-table entry points at a string
# inside the export directory's own extent. The reader has to list it and say what it forwards to, because a forwarder that is
# marked and skipped leaves the name unanswered for a guest that asks, and the count alone cannot tell a forwarder from an
# address.
python3 scripts/make-synthetic-pe.py forward "$work/forwarding.dll" forwarded_name ucrtbase.wcslen > /dev/null
forward_out=$(cargo run -q -p anyandroid-native --example pe_exports -- "$work/forwarding.dll" 2>&1) || {
  echo "windows-pe reader: the loader's reader failed on an image with one forwarder:"; echo "$forward_out"; exit 1; }
grep -qxF 'pe exports: the directory names itself synthetic.dll and lists 1 name(s), 0 of them addresses in this image and 1 forwarders' <<< "$forward_out" || {
  echo "windows-pe reader: the forwarder was counted as an address, so a name that is not this image's definition is answered as if it were"; echo "$forward_out"; exit 1; }
grep -qxF 'pe exports: forwarded_name ordinal 0 at rva 0x1041 (a forwarder to ucrtbase.wcslen)' <<< "$forward_out" || {
  echo "windows-pe reader: the forwarder's target was not read out of the image, so following one would have nothing to follow"; echo "$forward_out"; exit 1; }
echo "windows-pe reader: a forwarder export is listed with its target (ucrtbase.wcslen), not counted as an address in the image"

# A forwarder whose slot holds an empty string: the reader has to say the entry names no target, which is the first of the
# loader's four causes and the only one it can be made to reach from an image (docs/DECISIONS.md entry 536).
python3 scripts/make-synthetic-pe.py forward "$work/forwarding-empty.dll" forwarded_name "" > /dev/null
empty_out=$(cargo run -q -p anyandroid-native --example pe_exports -- "$work/forwarding-empty.dll" 2>&1) || {
  echo "windows-pe reader: the loader's reader failed on a forwarder with no target:"; echo "$empty_out"; exit 1; }
grep -qxF 'pe exports: forwarded_name ordinal 0 at rva 0x1041 (a forwarder with no target)' <<< "$empty_out" || {
  echo "windows-pe reader: an empty forwarder string was read as a target, so the loader's first cause could never fire"; echo "$empty_out"; exit 1; }
echo "windows-pe reader: a forwarder whose slot holds an empty string is named as a forwarder with no target"

# And it refuses an image with no export directory rather than reading it as zero names: a reader that answers zero is the
# shape this tree keeps finding (docs/DECISIONS.md entry 529).
set +e
rust_absent=$(cargo run -q -p anyandroid-native --example pe_exports -- "$work/image.exe" 2>&1); rust_rc=$?
set -e
[ "$rust_rc" = 1 ] || { echo "windows-pe reader: an image with no export directory exited $rust_rc, not 1:"; echo "$rust_absent"; exit 1; }
grep -qF 'has no export directory: data directory 0 is zero' <<< "$rust_absent" || {
  echo "windows-pe reader: an image with no export directory was not refused for that reason:"; echo "$rust_absent"; exit 1; }
echo "$(grep -m1 'has no export directory' <<< "$rust_absent")"

# The census, against a baseline that agrees with it.
printf 'Sleep\nGetLastError\n' > "$work/baseline.txt"
out=$(python3 scripts/windows-pe.py census "$work/image.exe" --system-dir "$work/sys" --guest "$work/guest.txt" --baseline "$work/baseline.txt") || {
  echo "windows-pe reader: a census the baseline agrees with failed:"; echo "$out"; exit 1; }
echo "$out"
grep -qxF 'windows-pe: guest census 3 name(s), provided by the platform 2, trapped here 1' <<< "$out" || {
  echo "windows-pe reader: the census counted the wrong number of provided names"; exit 1; }
grep -qxF 'windows-pe: the baseline and the measurement agree on 2 name(s)' <<< "$out" || {
  echo "windows-pe reader: the baseline comparison did not say it agreed"; exit 1; }

# Drift, in both directions, each named rather than summarised.
set +e
# A real file, not a process substitution: `<(printf ...)` is a path under /proc on Linux and does not exist on
# Windows, so the case failed there for a missing baseline rather than for the drift it tests (docs/DECISIONS.md entry
# 336).
printf 'Sleep\n' > "$work/baseline-short.txt"
out=$(python3 scripts/windows-pe.py census "$work/image.exe" --system-dir "$work/sys" --guest "$work/guest.txt" --baseline "$work/baseline-short.txt") ; rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: a baseline missing a provided name passed with exit $rc"; exit 1; }
grep -qxF 'windows-pe: the platform provides GetLastError and the baseline does not list it' <<< "$out" || {
  echo "windows-pe reader: a name the baseline lacks was not named"; echo "$out"; exit 1; }
echo "$(grep -m1 'the platform provides' <<< "$out")"

set +e
printf 'Sleep\nGetLastError\nCloseHandle\n' > "$work/baseline-long.txt"
out=$(python3 scripts/windows-pe.py census "$work/image.exe" --system-dir "$work/sys" --guest "$work/guest.txt" --baseline "$work/baseline-long.txt") ; rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: a baseline claiming an unprovided name passed with exit $rc"; exit 1; }
grep -qxF 'windows-pe: the baseline lists CloseHandle and the measurement does not find it provided' <<< "$out" || {
  echo "windows-pe reader: a baseline entry the measurement does not support was not named"; echo "$out"; exit 1; }
echo "$(grep -m1 'the baseline lists' <<< "$out")"

# A library the image imports that the directory does not hold: a hard error naming the library, not a census of zero.
set +e
out=$(python3 scripts/windows-pe.py census "$work/image.exe" --system-dir "$work/empty" --guest "$work/guest.txt") ; rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: a system directory holding none of the imported libraries passed with exit $rc"; exit 1; }
grep -qxF "windows-pe: $work/image.exe: the system directory $work/empty holds no KERNEL32.dll" <<< "$out" || {
  echo "windows-pe reader: a missing library was not named"; echo "$out"; exit 1; }
echo "$(grep -m1 'holds no' <<< "$out")"

# A census where the platform provides nothing: the state entry 321 found, and it must fail.
printf 'printf\n' > "$work/absent-guest.txt"
set +e
out=$(python3 scripts/windows-pe.py census "$work/image.exe" --system-dir "$work/sys" --guest "$work/absent-guest.txt") ; rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: a census the platform provides nothing for passed with exit $rc"; exit 1; }
grep -q 'the platform provides none of the census.s names' <<< "$out" || {
  echo "windows-pe reader: a zero-provided census was not called out"; echo "$out"; exit 1; }

# The comparison the Windows row uses, exercised here: the loader's answer against the baseline, both directions and
# the zero refusal. On Windows the names come from the platform's own LoadLibrary and GetProcAddress, and this is the
# half of that row that can run anywhere.
printf 'Sleep\nGetLastError\n' > "$work/provided.txt"
out=$(python3 scripts/windows-pe.py compare --provided "$work/provided.txt" --baseline "$work/baseline.txt") || {
  echo "windows-pe reader: a provided list the baseline agrees with failed:"; echo "$out"; exit 1; }
grep -qxF 'windows-pe: the baseline and the measurement agree on 2 name(s)' <<< "$out" || {
  echo "windows-pe reader: the comparison did not say it agreed"; echo "$out"; exit 1; }

printf 'Sleep\n' > "$work/provided-short.txt"
set +e
out=$(python3 scripts/windows-pe.py compare --provided "$work/provided-short.txt" --baseline "$work/baseline.txt"); rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: a provided list missing a baseline name passed with exit $rc"; exit 1; }
grep -qxF 'windows-pe: the baseline lists GetLastError and the measurement does not find it provided' <<< "$out" || {
  echo "windows-pe reader: the comparison did not name the unsupported baseline entry"; echo "$out"; exit 1; }

printf '' > "$work/provided-none.txt"
set +e
out=$(python3 scripts/windows-pe.py compare --provided "$work/provided-none.txt" --baseline "$work/baseline.txt"); rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: a provided list with nothing in it passed with exit $rc"; exit 1; }
grep -q 'the loader provided none of the census.s names' <<< "$out" || {
  echo "windows-pe reader: a zero-provided comparison was not called out"; echo "$out"; exit 1; }

# The index the Windows row uses, against a system directory built here: the Rust helper reads export tables from
# files, so it can be measured on any host with a PE in it (docs/DECISIONS.md entry 331).
export PATH="$HOME/.cargo/bin:$PATH"
printf 'kernel32.dll\tthe provider this test builds\n' > "$work/routed.txt"
out=$(cargo run -q -p anyandroid-native --example hostresolve -- index "$work/guest.txt" \
        --system-dir "$work/sys" --routed "$work/routed.txt") || {
  echo "windows-pe reader: the index over the synthetic system directory failed:"; echo "$out"; exit 1; }
echo "$out" | grep -v ' provided by ' || true
grep -q 'host-resolve: index read 2 DLL(s) from ' <<< "$out" || {
  echo "windows-pe reader: the index did not report what it read"; echo "$out"; exit 1; }
grep -qxF 'host-resolve: Sleep provided by KERNEL32.dll' <<< "$out" || {
  echo "windows-pe reader: the index did not attribute Sleep to the library that exports it"; echo "$out"; exit 1; }
grep -qxF 'host-resolve: 3 census name(s): routed 2, provided only by libraries this port does not route to 1, provided by nothing 0' <<< "$out" || {
  echo "windows-pe reader: the index counted the wrong number of provided names"; echo "$out"; exit 1; }
grep -qxF 'host-resolve: Sleep is also exported by MSVCR120.dll, which this port does not route to' <<< "$out" || {
  echo "windows-pe reader: a name exported by both a routed and an unrouted library lost its second provider"; echo "$out"; exit 1; }
grep -qxF 'host-resolve: provider MSVCR120.dll answers 2 census name(s)' <<< "$out" || {
  echo "windows-pe reader: the per-provider count suppressed a duplicate"; echo "$out"; exit 1; }

# A library outside the routed set: the same names are found and reported as not routed, which is the difference
# between "the platform exports this" and "this port would forward a guest's call to it" (docs/DECISIONS.md entry 332).
printf 'someother.dll\ta library this test does not route to\n' > "$work/routed-none.txt"
out=$(cargo run -q -p anyandroid-native --example hostresolve -- index "$work/guest.txt" \
        --system-dir "$work/sys" --routed "$work/routed-none.txt") || {
  echo "windows-pe reader: the index failed with a routed list that excludes the provider:"; echo "$out"; exit 1; }
grep -qxF 'host-resolve: Sleep provided by KERNEL32.dll, which this port does not route to' <<< "$out" || {
  echo "windows-pe reader: a name from an unrouted library was not reported as unrouted"; echo "$out"; exit 1; }
grep -qxF 'host-resolve: 3 census name(s): routed 0, provided only by libraries this port does not route to 3, provided by nothing 0' <<< "$out" || {
  echo "windows-pe reader: the routed and unrouted counts are wrong"; echo "$out"; exit 1; }
# With every provided name outside the routed set the block is empty, and an empty block is refused rather than read as
# a census that found nothing.
set +e
blocked=$(python3 scripts/routed-block.py <<< "$out"); rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: an empty routed block passed with exit $rc"; exit 1; }
grep -q 'the block is empty' <<< "$blocked" || { echo "windows-pe reader: an empty block was not named as empty"; exit 1; }

# The block reader the Windows row uses, and the defect it was written for: the index's own summary line used to be
# read as a name because the row parsed the prose (docs/DECISIONS.md entry 332).
cat > "$work/block.log" <<'BLOCK'
host-resolve: index read 2 DLL(s) from x in 1 ms, holding 3 name(s)
host-resolve: Sleep provided by KERNEL32.dll
host-resolve: 3 census name(s), platform provides 2, routed 2, not routed 0, not provided 1
host-resolve: routed-begin
GetLastError
Sleep
host-resolve: routed-end
BLOCK
python3 scripts/routed-block.py < "$work/block.log" > "$work/block-names.txt" || {
  echo "windows-pe reader: a well-formed block was refused"; exit 1; }
grep -qxF 'Sleep' "$work/block-names.txt" || { echo "windows-pe reader: the block reader lost a name"; exit 1; }

sed 's/^host-resolve: routed-begin$/host-resolve: routed-begin\nthe platform provides 823 census name(s),/' \
  "$work/block.log" > "$work/block-bad.log"
set +e
out=$(python3 scripts/routed-block.py < "$work/block-bad.log"); rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: a prose line inside the block passed with exit $rc"; exit 1; }
grep -q 'is inside the block and is not a name' <<< "$out" || {
  echo "windows-pe reader: a prose line inside the block was not named"; echo "$out"; exit 1; }

sed '/routed-end/d' "$work/block.log" > "$work/block-open.log"
set +e
out=$(python3 scripts/routed-block.py < "$work/block-open.log"); rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: an unclosed block passed with exit $rc"; exit 1; }

echo "windows-pe reader: the import and export directories are read, drift is named in both directions, and both failures fail"
