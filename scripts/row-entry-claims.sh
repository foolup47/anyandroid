#!/bin/bash
# Do the newest entry's statements about the pass resolve against the repository and the log?
#
# The defect: four sentences in entry 793's draft survived a green entry row set - a commit that no longer existed, a cold-gate
# line saying no pass existed eleven lines below the sentence claiming one, a claim about what two other entries say, and a row
# described as unregistered that the gate runs. Every entry row checked structure; none compared a statement with the thing it
# was about (docs/DECISIONS.md entry 793). This row does the comparison, and only for the kinds of statement that can be checked
# mechanically: a commit id must be an ancestor of HEAD, an Executable tree line must equal the recipe at that entry's commit, and
# a quoted merge line must equal the merge log or a chunk line in the gate log.
#
# It can fail for the reason it names: run against entry 793 as it stood at 0f0dd12 it flags `0fe93ab`, which is not an ancestor
# of anything, and the sentence claiming 784's and 785's entries state they were not separately gated, which they do not.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
exec python3 scripts/entry-claims.py "${1:-HEAD}"
