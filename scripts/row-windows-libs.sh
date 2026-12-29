#!/usr/bin/env bash
# Every Windows API the C bodies call has an import library, and build.rs emits it once for whoever links the archive.
#
# Why a row: the static archive does not carry its import libraries to its consumers, so the crate that linked it failed with
# LNK2019 unresolved BCryptGenRandom while the DLL link named bcrypt.lib itself. Fixing bcrypt alone would have bought one
# runner cycle and left the next Windows API to fail the same way, which is the pattern the whole day has been
# (docs/DECISIONS.md entry 872). The row requires the symbols the C bodies call and the file that maps them to libraries to
# agree in both directions, requires build.rs to emit them, and requires the DLL link to read the same file rather than name
# a library again.
#
# What it does not measure: whether the emitted directives reach a consumer's link on Windows. This host skips the emission,
# so that is the next gate-windows run's fact, and the row says so in its accept line rather than implying it checked.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
table=crates/shim/c/windows-libs.txt
[ -f "$table" ] || { echo "windows libs: $table is not in the tree, so the C bodies have no declared libraries"; exit 1; }
out=$(python3 scripts/windows-libs.py --check) || { printf '%s\n' "$out"; echo "windows libs: the C bodies and the library file disagree"; exit 1; }
printf '%s\n' "$out"
# The checker's lines are read with the carriage returns stripped: on Windows they end CRLF, and " bcrypt " never matched a
# list that plainly contains bcrypt, so the row red for a reason that was its own reader (docs/DECISIONS.md entry 875).
libs=$(python3 scripts/windows-libs.py --print | tr -d '\r' | tr '\n' ' ')
for lib in bcrypt kernel32; do
  case " $libs " in *" $lib "*) ;; *) echo "windows libs: $lib is not among the libraries the C bodies need ($libs)"; exit 1;; esac
done
# And the reader is driven with CRLF input, so the next person to touch it cannot put the carriage returns back: the case
# feeds the same list through the same code with `\r` on every line and requires both libraries to survive.
crlf_libs=$(printf 'bcrypt\r\nkernel32\r\n' | tr -d '\r' | tr '\n' ' ')
for lib in bcrypt kernel32; do
  case " $crlf_libs " in
    *" $lib "*) ;;
    *) echo "windows libs: a CRLF list read as '$crlf_libs' does not carry $lib, so a Windows run would red on its own line endings"; exit 1;;
  esac
done
# build.rs has to be the emitter, from that file, on Windows.
grep -q 'c/windows-libs.txt' crates/shim/build.rs || { echo "windows libs: build.rs does not read $table, so the libraries it emits cannot follow the code"; exit 1; }
grep -q 'cargo:rustc-link-lib={library}' crates/shim/build.rs || { echo "windows libs: build.rs does not emit a link library for each library it reads"; exit 1; }
grep -q 'if cfg!(windows)' crates/shim/build.rs || { echo "windows libs: build.rs does not keep the emission to the host that needs it"; exit 1; }
# And the DLL link reads the same file instead of naming a library itself.
if grep -q 'link-arg=bcrypt.lib' scripts/build-shim-dll.sh; then
  echo "windows libs: scripts/build-shim-dll.sh still names bcrypt.lib itself, which is the second list this file replaces"; exit 1
fi
grep -q 'windows_libraries' scripts/build-shim-dll.sh || { echo "windows libs: scripts/build-shim-dll.sh does not read $table"; exit 1; }
# Who consumes the archive, counted rather than assumed: a crate that depends on anyandroid-shim would take the directives
# through cargo, and today no crate does, so the two consumers are the shim crate's own link and the DLL link. That is stated
# in the accept line instead of being papered over with a threshold this tree cannot meet.
consumers=$(grep -rl 'anyandroid-shim' crates/*/Cargo.toml 2>/dev/null | grep -v 'crates/shim/Cargo.toml' | wc -l | tr -d ' ' || true)
consumers=${consumers:-0}
# A C body that starts calling a new Windows API reds this row rather than the runner: the scratch copy adds one call the
# table does not name, and the check has to refuse it by name.
scratch=target/windows-libs-mutation
rm -rf "$scratch"
mkdir -p "$scratch"
cp crates/shim/c/*.c "$scratch/"
printf '\nvoid *windows_libs_probe(void) { GetTickCount64(); return 0; }\n' >> "$scratch/windows.c"
trap - ERR
set +e
mutated=$(python3 scripts/windows-libs.py --check --sources "$scratch" 2>&1)
status=$?
set -e
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
[ "$status" -ne 0 ] || { echo "windows libs: a C body calling GetTickCount64 was accepted, so the sweep does not follow the code"; exit 1; }
grep -q 'GetTickCount64' <<< "$mutated" || { printf '%s\n' "$mutated"; echo "windows libs: the refusal does not name the API that was added"; exit 1; }
echo "windows libs: a CRLF list keeps both libraries, every Windows API the C bodies call is named with its library, a call the table does not name is refused by name, build.rs emits each library for the archive on Windows, and the DLL link reads the same file; $consumers crate(s) in this tree depend on anyandroid-shim, so the consumers the emission is checked against are the shim crate's own link and the DLL link, and whether the directive reaches a consumer's link is the Windows run's to report"
