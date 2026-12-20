#!/usr/bin/env bash
# The native dispatch path, measured through the CLI: a DEX-declared native method reached from Java, both
# call paths, and the two causes of UnsatisfiedLinkError kept apart (docs/DECISIONS.md entry 270).
#
# Four observations, each printed by the guest itself:
#   library  a library that cannot exist, caught in Java, reports the type and a message naming the file
#   symbol   the native method with nothing loaded, reports the type and a message naming the symbol and method
#   direct   the native method through the invoke path, with the library loaded
#   byname   the same through the name-based resolution path, with the library loaded
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
work=target/native-dispatch-row
mkdir -p "$work"

bash scripts/native-dispatch-fixtures.sh --check > "$work/fixtures.log" 2>&1 || {
  echo "native dispatch: the fixtures did not build or the checked-in dex is stale:"; cat "$work/fixtures.log"; exit 1; }
python3 - "$work" <<'PY'
import sys, pathlib
hexes = pathlib.Path("fixtures/native-dispatch/classes.dex.hex").read_text().strip()
pathlib.Path(sys.argv[1], "classes.dex").write_bytes(bytes.fromhex(hexes))
PY
dex="$work/classes.dex"
so=target/native-dispatch/libnativeprobe.so

cargo run -q -p anyandroid-cli -- run-dex "$dex" 'Lanyandroid/fixture/Main;' > "$work/bare.txt" 2>&1 || true
cargo run -q -p anyandroid-cli -- run-dex --native-library "$so" "$dex" 'Lanyandroid/fixture/Main;' > "$work/loaded.txt" 2>&1 || {
  echo "native dispatch: the loaded run did not complete:"; head -5 "$work/loaded.txt"; exit 1; }

bare_no_lib=$(grep -c "^symbol-bare throwable java.lang.UnsatisfiedLinkError no Java_anyandroid_fixture_NativeProbe_probeAdd in any loaded library: anyandroid.fixture.NativeProbe.probeAdd(int, int); no library was ever requested$" "$work/bare.txt" || true)
lib_bare=$(grep -c "^library throwable java.lang.UnsatisfiedLinkError no libdefinitely_not_here.so in java.library.path: " "$work/bare.txt" || true)
after_named=$(grep -c "^symbol-after throwable java.lang.UnsatisfiedLinkError no Java_anyandroid_fixture_NativeProbe_probeAdd in any loaded library: anyandroid.fixture.NativeProbe.probeAdd(int, int); the load of definitely_not_here failed (" "$work/bare.txt" || true)
lib_loaded=$(grep -c "^library throwable java.lang.UnsatisfiedLinkError no libdefinitely_not_here.so in java.library.path: " "$work/loaded.txt" || true)
after_loaded=$(grep -c "^symbol-after value 14$" "$work/loaded.txt" || true)
direct=$(grep -c "^direct 14$" "$work/loaded.txt" || true)
byname=$(grep -c "^byname 14$" "$work/loaded.txt" || true)

[ "$bare_no_lib" = 1 ] || { echo "native dispatch: with nothing asked for, the symbol message did not say no library was ever requested"; head -3 "$work/bare.txt"; exit 1; }
[ "$lib_bare" = 1 ] || { echo "native dispatch: the missing library was not caught with the expected type and message"; head -3 "$work/bare.txt"; exit 1; }
[ "$after_named" = 1 ] || { echo "native dispatch: after a failed load, the symbol message did not name the library and the reason"; head -4 "$work/bare.txt"; exit 1; }
[ "$lib_loaded" = 1 ] || { echo "native dispatch: a failed load of another library changed the missing-library answer"; head -3 "$work/loaded.txt"; exit 1; }
[ "$after_loaded" = 1 ] || { echo "native dispatch: the symbol was not found after the library was loaded"; head -4 "$work/loaded.txt"; exit 1; }
[ "$direct" = 1 ] || { echo "native dispatch: the invoke path did not return 14"; exit 1; }
[ "$byname" = 1 ] || { echo "native dispatch: the name-based path did not return 14"; exit 1; }

bare_msg=$(grep -m1 "^symbol-bare" "$work/bare.txt")
after_msg=$(grep -m1 "^symbol-after" "$work/bare.txt")
[ "$bare_msg" != "$after_msg" ] || { echo "native dispatch: the two symbol messages are identical, so a failed load is invisible"; exit 1; }
echo "$bare_msg"
echo "$after_msg"

echo "native dispatch: a library that cannot exist is caught in Java as java.lang.UnsatisfiedLinkError naming the file"
echo "native dispatch: the native method with nothing asked for names the symbol and the method, and says no library was ever requested"
echo "native dispatch: after a failed load the same symbol message names the library and the reason, so the two states differ"
echo "native dispatch: with the library loaded the invoke path returns 14 and the name-based path returns 14"
echo "native dispatch: a failed load of another library leaves the loaded one working, before and after"
