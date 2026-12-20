#!/usr/bin/env bash
# No POSIX-only C symbol is declared without a cfg, so no example links one into a Windows build (entry 339).
#
# An example is compiled and linked on every host the gate builds on, whether or not its row runs there. A file whose
# row skips on Windows still breaks the Windows build if it declares `dlsym` unguarded, which is what happened when
# 338 went red on both workflows. `scripts/extern-declarations.py` reads every `extern "C"` block and reports the
# names that exist only on unix unless a cfg keeps them off Windows; the exception file names the blocks that are
# unguarded today for a reason, with the reason.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."

# The key the audit builds and the key the exception file stores must be one spelling on both hosts, which cannot be
# reproduced here for Windows paths, so the normalisation is tested directly before the tree is read.
python3 scripts/extern-declarations.py --self-test
python3 scripts/extern-declarations.py --strict
echo "extern declarations: no POSIX-only C symbol is declared without a cfg or an exception that says why"
