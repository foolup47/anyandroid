# A row that cannot run on the platform it is on says so and exits zero, with a reason a reader can act on. The gate's
# summary already counts those lines (scripts/gate-step.sh), so a Windows run reads as a measurement - this many rows
# ran, these skipped because they are Linux-only, these stopped - rather than as a wall of red
# (docs/DECISIONS.md entry 292).
#
# A row calls it right after `set -euo pipefail`, before it touches anything:
#   . "$(dirname "$0")/platform.sh"
#   require_linux "shim stdio" "compiles a C fixture against the shim and dlopens the Linux .so"
#
# ANYANDROID_PLATFORM overrides the detection, so the skip path can be exercised on a Linux host.
platform=${ANYANDROID_PLATFORM:-$(uname -s)}

require_linux() {
    name=$1
    reason=$2
    [ "$platform" = "Linux" ] && return 0
    echo "$name: skipped, $reason - this row needs Linux"
    exit 0
}

require_windows() {
    name=$1
    reason=$2
    case "$platform" in
        Windows|MINGW*|MSYS*|CYGWIN*) return 0 ;;
    esac
    echo "$name: skipped, $reason - this row needs Windows"
    exit 0
}

# Whether this host's C compiler writes an ELF object, decided by asking it rather than by the host's name.
#
# Why: three rows build an ELF guest or a C fixture and then read it as ELF, and on a Windows host the compiler there targets
# Windows, so the build fails or the object is the wrong shape and the row reddens for the toolchain rather than the code.
# A row that needs an ELF object asks this first and, when the answer is no, says which of its two halves ran and skips the
# other with that reason (docs/DECISIONS.md entry 479).
#
#   compiler_writes_elf "$work"     -> 0 when a trivial object built here is ELF, 1 otherwise
compiler_writes_elf() {
    local dir=${1:?compiler_writes_elf needs a directory to build in}
    local cc=${CC:-gcc}
    command -v "$cc" >/dev/null 2>&1 || return 1
    printf 'int elfprobe(void) { return 0; }\n' > "$dir/elfprobe.c"
    "$cc" -c "$dir/elfprobe.c" -o "$dir/elfprobe.o" 2>/dev/null || return 1
    python3 -c 'import sys; sys.exit(0 if open(sys.argv[1], "rb").read(4) == b"\x7fELF" else 1)' "$dir/elfprobe.o"
}
