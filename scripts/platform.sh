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
