#!/usr/bin/env bash
# Build the ELF shared objects the loader tests load. Not committed: this script and CI build them.
#   scripts/native-fixture.sh [DIR]     builds the objects into DIR (default target/native-fixture)
#
# Eighteen objects, in twelve groups, because the loader is asked twelve different things: one object that
# defines everything it calls and reaches its thread-local through %fs, one that calls the host and
# reaches its thread-local through __tls_get_addr (docs/DECISIONS.md entry 85), one that names a
# dependency in DT_NEEDED, imports versioned symbols and carries only the GNU hash table (entry 87), and
# one that runs code of its own before anything calls into it and asks for a read-only GOT (entry 88),
# with a second copy of it that sets a flag the loader refuses, and one that imports its memory and
# string routines from outside, which is the shim's first slice (entry 89), and one that imports `__sF`
# and indexes it, which is the shim's own Bionic FILE (entry 92), and one that registers atexit handlers on
# its own dso handle and on a second one, which is the C++ ABI's atexit list (entry 95), and one that
# declares Bionic's pthread layouts by hand and puts a canary after its mutex (entry 96), and one that calls
# snprintf with more arguments than registers and with nine doubles (entry 97), and one that declares Bionic's
# struct tm by hand and reads the fields the shim filled at the offsets that header gives them (entry 101), and
# two objects from one source that ask for names nothing provides, one global and one weak (entry 126).
#
# The compiler and each object's size and sha256 are printed, so an object quoted in a report can be
# attributed to the compiler that produced it (docs/DECISIONS.md entry 84): the local gate and the CI
# job do not build the same bytes, and a reader comparing the two needs to see why.
set -euo pipefail
cd "$(dirname "$0")/.."
DIR=${1:-target/native-fixture}
CC=${CC:-cc}
command -v "$CC" >/dev/null || {
  echo "native-fixture: no C compiler at $CC" >&2
  exit 1
}
mkdir -p "$DIR"
# One string, printed here and written beside the objects, so a probe row that quotes an object can name the
# compiler that built it from the same directory the object arrived in - on Windows the artifact carries the
# file, and the object there was built by the Linux job's compiler (docs/DECISIONS.md entry 91).
COMPILER="$(command -v "$CC") $("$CC" --version | head -1)"
echo "native-fixture: compiler $COMPILER"
printf '%s\n' "$COMPILER" > "$DIR/compiler.txt"

# The link flags the fixtures are built with, each probed against this host's linker before it is used.
#
# Why: the row that reads the guard fixture now builds it on the Windows runner, where the compiler is MinGW and its ld.exe
# answers "unrecognized option" to --hash-style, so the whole build failed and the row reddened for a script that had never
# been ported (docs/DECISIONS.md entry 682). None of these flags is something a row reads: what the rows read is symbols,
# sections, bytes and relocations, and DT_HASH versus DT_GNU_HASH is none of them. So the probe decides, and the decision is
# printed, because a build that silently links differently on one host is the class this tree keeps paying for.
probe=$(mktemp -d)
printf 'int hashprobe(void) { return 0; }\n' > "$probe/probe.c"
accepts() {
  "$CC" -shared -fPIC -nostdlib "$@" "$probe/probe.c" -o "$probe/probe.so" >/dev/null 2>&1
}
link_flags=()
for flag in "-Wl,-z,notext" "-Wl,--build-id=none"; do
  if accepts "$flag"; then link_flags+=("$flag"); else echo "native-fixture: this linker does not take $flag, so the fixtures are linked without it"; fi
done
hash_style=0
if accepts "-Wl,--hash-style=sysv"; then
  hash_style=1
else
  echo "native-fixture: this linker does not take -Wl,--hash-style (MinGW ld does not), so the fixtures are linked without it"
fi
rm -rf "$probe"

build() {
  local src=$1 out=$2 hash=$3
  shift 3
  local hs=()
  if [ "$hash_style" = 1 ]; then hs=(-Wl,--hash-style="$hash"); fi
  "$CC" -shared -fPIC -nostdlib -O2 \
    ${hs[@]+"${hs[@]}"} ${link_flags[@]+"${link_flags[@]}"} \
    "$src" "$@" -o "$out"
  echo "native-fixture: $out $(wc -c <"$out") bytes sha256 $(sha256sum "$out" | cut -d' ' -f1)"
}

build crates/native/tests/fixture/tls_fixture.c "$DIR/libtlsfixture.so" sysv -ftls-model=initial-exec
build crates/native/tests/fixture/undef_fixture.c "$DIR/libundef.so" sysv -ftls-model=global-dynamic

# The third group (docs/DECISIONS.md entry 87). Built --hash-style=gnu, which is what a real NDK-built
# object carries: DT_GNU_HASH and no DT_HASH at all. The stub is the link-time stand-in for the host's
# versioned symbols and is never loaded; it sits in its own directory so -ldep picks it and not the
# dependency the fixture really runs against, and it carries that dependency's soname so DT_NEEDED names
# the object that will answer at run time.
mkdir -p "$DIR/stub"
build crates/native/tests/fixture/dep_fixture.c "$DIR/libdep.so" gnu \
  -Wl,-soname,libdep.so
build crates/native/tests/fixture/host_stub.c "$DIR/stub/libdep.so" gnu \
  -Wl,--version-script=crates/native/tests/fixture/host_stub.map -Wl,-soname,libdep.so
build crates/native/tests/fixture/real_fixture.c "$DIR/libreal.so" gnu \
  -Wl,--version-script=crates/native/tests/fixture/real_fixture.map -Wl,-soname,libreal.so \
  -L"$DIR/stub" -ldep

# The start-up fixture (docs/DECISIONS.md entry 88): constructors, destructors, and the read-only GOT.
# -z relro is what puts PT_GNU_RELRO in the file and -z now is what makes the file ask for eager
# binding; -init and -fini give it a DT_INIT and a DT_FINI, which the constructor and destructor
# attributes do not. The second object is the same source with one more flag, -z nodelete, which this
# loader refuses: it exists so the refusal is a row and not a claim.
build crates/native/tests/fixture/init_fixture.c "$DIR/libinit.so" gnu \
  -Wl,-soname,libinit.so -Wl,-z,relro -Wl,-z,now -Wl,-init,init_call -Wl,-fini,fini_call
build crates/native/tests/fixture/init_fixture.c "$DIR/libinitnodelete.so" gnu \
  -Wl,-soname,libinitnodelete.so -Wl,-z,relro -Wl,-z,now -Wl,-z,nodelete \
  -Wl,-init,init_call -Wl,-fini,fini_call

# The shim fixture (docs/DECISIONS.md entry 89): an object that imports its memory and string routines
# the way an Android object imports them from Bionic. -fno-builtin is what keeps the calls: at -O2 the
# compiler folds a constant memcpy or a constant strlen into inline code and the import disappears, and
# a fixture whose imports vanished measures nothing. -fno-stack-protector is what keeps the object from
# importing __stack_chk_fail, which is not in the slice and would be the name in every refusal. strcpy
# is imported on purpose and is not in the slice: it is the name that has to be refused by name.
build crates/native/tests/fixture/shim_fixture.c "$DIR/libshimfixture.so" gnu \
  -Wl,-soname,libshimfixture.so -fno-builtin -fno-stack-protector

# The widened fixture (docs/DECISIONS.md entry 90): one call into each family the table gained - memory and
# string, the strtol and strtod family, qsort and bsearch through the object's own comparator, getenv,
# __errno, a fortify check, both clocks, two math names - plus snprintf, which the shim refuses because it
# is variadic and the probe supplies for one call site so the object's formatting can be compared byte for
# byte. Same two flags for the same reasons as the object above.
build crates/native/tests/fixture/shim_wide_fixture.c "$DIR/libshimwide.so" gnu \
  -Wl,-soname,libshimwide.so -fno-builtin -fno-stack-protector

# The stdio fixture (docs/DECISIONS.md entry 92): the object imports `__sF`, which is Bionic's array of
# three FILE objects, and indexes it with its own copy of the header's layout. Same two flags for the same
# reasons as the objects above, and one more thing they buy: -fno-builtin is what keeps `fwrite` and
# `fread` from being folded into inline code, so the calls really are imports from the shim.
build crates/native/tests/fixture/stdio_fixture.c "$DIR/libstdiofixture.so" gnu \
  -Wl,-soname,libstdiofixture.so -fno-builtin -fno-stack-protector

# The platform stand-in fixture (docs/DECISIONS.md entry 93): two objects from one source. The first imports
# one EGL name and one OpenSLES name and never calls them, which is the load-tolerance half; the second
# calls eglGetDisplay, which is a stand-in, and is run as a child process because it aborts.
build crates/native/tests/fixture/platform_fixture.c "$DIR/libplatform.so" gnu \
  -Wl,-soname,libplatform.so -fno-builtin -fno-stack-protector
build crates/native/tests/fixture/platform_fixture.c "$DIR/libplatformcall.so" gnu \
  -Wl,-soname,libplatformcall.so -fno-builtin -fno-stack-protector -DPLATFORM_CALL

# The atexit fixture (docs/DECISIONS.md entry 95): the C++ ABI's atexit list. It registers three handlers on
# its own dso handle, one on a second handle and one for the calling thread, so the order and the dso scoping
# are both visible in what it writes. Same two flags for the same reasons as the objects above.
build crates/native/tests/fixture/atexit_fixture.c "$DIR/libatexitfixture.so" gnu \
  -Wl,-soname,libatexitfixture.so -fno-builtin -fno-stack-protector

# The pthread fixture (docs/DECISIONS.md entry 96): Bionic's pthread layouts declared by hand, with a canary
# after the mutex, so a shim that writes past the object's bytes fails the row. Same two flags as above.
build crates/native/tests/fixture/pthread_fixture.c "$DIR/libpthreadfixture.so" gnu \
  -Wl,-soname,libpthreadfixture.so -fno-builtin -fno-stack-protector

# The variadic fixture (docs/DECISIONS.md entry 97): calls with more integer arguments than registers, nine
# doubles, a width taken from an argument, and one literal expectation. Same two flags as above.
build crates/native/tests/fixture/variadic_fixture.c "$DIR/libvariadicfixture.so" gnu \
  -Wl,-soname,libvariadicfixture.so -fno-builtin -fno-stack-protector

# The time fixture (docs/DECISIONS.md entry 101): Bionic's struct tm declared by hand, filled by the shim for the
# epoch and read back field by field, plus the host's own sizeof(struct tm) from the header this file was
# compiled with. Same two flags as above.
build crates/native/tests/fixture/time_fixture.c "$DIR/libtimefixture.so" gnu \
  -Wl,-soname,libtimefixture.so -fno-builtin -fno-stack-protector

# The weak-import pair (docs/DECISIONS.md entry 126): one source, two objects, so the only difference
# between the load that has to be refused and the load that has to succeed is the binding of the names
# they ask for. The first imports five global names nothing defines; the second imports two functions and
# one pointer weak, and loads with all three at zero.
build crates/native/tests/fixture/weak_fixture.c "$DIR/libweakstrong.so" gnu \
  -Wl,-soname,libweakstrong.so -fno-builtin -fno-stack-protector -DWEAK_STRONG
build crates/native/tests/fixture/weak_fixture.c "$DIR/libweak.so" gnu \
  -Wl,-soname,libweak.so -fno-builtin -fno-stack-protector

# The guard fixture (docs/DECISIONS.md entry 155): five functions, each with the stack guard, for the row that
# asks whether the %fs base survives a yield on Windows. -fstack-protector-all so every function below carries
# the guard read at its entry and its exit, and initial-exec so the object carries a real PT_TLS block and a
# %fs-relative access as well as the guard reads.
build crates/native/tests/fixture/guard_fixture.c "$DIR/libguardfixture.so" gnu \
  -Wl,-soname,libguardfixture.so -fno-builtin -fstack-protector-all -ftls-model=initial-exec
