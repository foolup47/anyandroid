#!/usr/bin/env bash
# The PE reader works, and fails for the right reasons (docs/DECISIONS.md entry 323).
#
# Why a synthetic image: the Windows census reads a PE's import directory and the export directories of the libraries it
# imports, and this host has no Windows toolchain and no PE to read. The builder writes a PE with one section holding
# only those tables, so what is under test is this tree's parse and not a compiler's layout. Every case below is a
# different answer the reader must give, including the two that are failures: a library the image imports that the
# system directory does not hold, and a census where the platform provides nothing - the state entry 321 found, which
# must never pass quietly.
set -euo pipefail
cd "$(dirname "$0")/.."

work=target/windows-pe
rm -rf "$work"
mkdir -p "$work/sys" "$work/empty"

python3 scripts/make-synthetic-pe.py import "$work/image.exe" KERNEL32.dll Sleep GetLastError > /dev/null
python3 scripts/make-synthetic-pe.py export "$work/sys/KERNEL32.dll" Sleep GetLastError CloseHandle > /dev/null
printf 'Sleep\nGetLastError\nprintf\n' > "$work/guest.txt"

echo "$(python3 scripts/windows-pe.py imports "$work/image.exe")"
grep -qxF 'windows-pe: imports KERNEL32.dll: 2 name(s)' <(python3 scripts/windows-pe.py imports "$work/image.exe") || {
  echo "windows-pe reader: the import directory was not read as two names"; exit 1; }

grep -qxF 'windows-pe: exports 3 name(s) by name, and ordinal-only exports are not read' <(python3 scripts/windows-pe.py exports "$work/sys/KERNEL32.dll") || {
  echo "windows-pe reader: the export directory was not read as three names"; exit 1; }
python3 scripts/windows-pe.py exports "$work/sys/KERNEL32.dll" --json | grep -qxF '{"names": ["Sleep", "GetLastError", "CloseHandle"], "ordinals": []}' || {
  echo "windows-pe reader: the exported names came back wrong, which is what a wrong name-table offset looks like"; exit 1; }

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
out=$(python3 scripts/windows-pe.py census "$work/image.exe" --system-dir "$work/sys" --guest "$work/guest.txt" --baseline <(printf 'Sleep\n')) ; rc=$?
set -e
[ "$rc" = 1 ] || { echo "windows-pe reader: a baseline missing a provided name passed with exit $rc"; exit 1; }
grep -qxF 'windows-pe: the platform provides GetLastError and the baseline does not list it' <<< "$out" || {
  echo "windows-pe reader: a name the baseline lacks was not named"; echo "$out"; exit 1; }
echo "$(grep -m1 'the platform provides' <<< "$out")"

set +e
out=$(python3 scripts/windows-pe.py census "$work/image.exe" --system-dir "$work/sys" --guest "$work/guest.txt" --baseline <(printf 'Sleep\nGetLastError\nCloseHandle\n')) ; rc=$?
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
out=$(cargo run -q -p anyandroid-native --example hostresolve -- index "$work/guest.txt" --system-dir "$work/sys") || {
  echo "windows-pe reader: the index over the synthetic system directory failed:"; echo "$out"; exit 1; }
echo "$out" | grep -v ' provided by ' || true
grep -q 'host-resolve: index read 1 DLL(s) from ' <<< "$out" || {
  echo "windows-pe reader: the index did not report what it read"; echo "$out"; exit 1; }
grep -qxF 'host-resolve: Sleep provided by KERNEL32.dll' <<< "$out" || {
  echo "windows-pe reader: the index did not attribute Sleep to the library that exports it"; echo "$out"; exit 1; }
grep -qxF 'host-resolve: 3 census name(s), provided by the platform 2, not provided 1' <<< "$out" || {
  echo "windows-pe reader: the index counted the wrong number of provided names"; echo "$out"; exit 1; }

echo "windows-pe reader: the import and export directories are read, drift is named in both directions, and both failures fail"
