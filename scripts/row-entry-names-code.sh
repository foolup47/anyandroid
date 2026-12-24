#!/usr/bin/env bash
# Does the newest entry name code that the commit actually contains (docs/DECISIONS.md entry 755).
#
# Why this row: a cut's entry was amended after a `git checkout -- <paths>` that restored the modified files instead of the
# base ones, so the commit still held the changes while the entry described a tree without them. Every existing row stayed
# green - the tree hash certifies HEAD against itself, the numstat row diffs HEAD against its own base, the bundle refuses a
# dirty worktree and says nothing about a commit holding the wrong content, and the quote rows check prose against the
# document. An entry describing absent code was invisible to all of them.
#
# The narrow version, deliberately: every backticked path under `crates/` or `scripts/` that the newest entry names must
# exist at HEAD, and every `scripts/row-*.sh` it names must be a file. This is not a prose-to-code oracle and does not try to
# be one - a sentence that describes behaviour is not checkable this way and is not checked. The newest entry only, because an
# older entry that names a file since renamed is a record of what was true then, not a claim about this tree.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
exec python3 scripts/entry-names-code.py
