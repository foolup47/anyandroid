#!/bin/bash
# The two halves of the `record <sha>` form, asserted rather than described (docs/DECISIONS.md entry 598).
#
# The file's own docstring calls `record <sha>` the stronger form, and no fence in the tree uses it yet. Before any fence
# is converted, the form has to be shown to fail when it should: a well-formed sha that this repository does not carry
# must red the row rather than skip the quote, because a sha that resolves to nothing and passes is the same shape of
# defect as the shallow clone that passed a fence quoting itself (entry 595).
#
#   scripts/entry-record-sha-proof.sh    -> exits 0 only if an absent sha reds and a real sha with its line greens
set -u
cd "$(dirname "$0")/.." || exit 1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The scratch document lives inside this repository, because the row resolves the repository from the document's path:
# outside a repository it reports "not checked: no repository in this tree" and would prove nothing about the sha form.
scratch=target/sha-proof
scratch_entry=999
mkdir -p "$scratch"

# A well-formed sha that is not in this repository: forty hex characters, none of them the commit we pick below.
absent=0123456789abcdef0123456789abcdef01234567
if git cat-file -e "$absent^{commit}" 2>/dev/null; then
  echo "FAILED: the 'absent' sha $absent exists in this repository, so this proof would measure nothing"
  exit 1
fi

# A real commit that carries a line this file still holds, found the same way the row finds it.
sample=$(grep -m1 "^## 595\." docs/DECISIONS.md)
sha=$(git log -S"$sample" --format=%H -- docs/DECISIONS.md | head -1)
if [ -z "$sha" ] || [ -z "$sample" ]; then
  echo "FAILED: no commit carries the sample line, so the green half of this proof cannot run"
  exit 1
fi

cp docs/DECISIONS.md "$scratch/DECISIONS.md"
cat >> "$scratch/DECISIONS.md" <<TEXT

## 999. A scratch entry, for the sha-form proof

\`\`\`record $absent
a line no commit ever held, 5981
\`\`\`

\`\`\`record $sha
$sample
\`\`\`

What this entry does not establish. Nothing: it exists only in this proof's work directory.
TEXT

status=0
if python3 scripts/entry-blocks.py "$scratch/DECISIONS.md" /dev/null --kind record --entry "$scratch_entry" >"$work/absent.log" 2>&1; then
  echo "FAILED: a well-formed sha that this repository does not carry did not red the row"
  status=1
else
  echo "sha proof: a well-formed sha this repository does not carry reds: $(grep -m1 'does not resolve' "$work/absent.log")"
fi

# The green half: the same scratch document with the absent fence removed must pass, so the red above is about the sha.
python3 - "$scratch/DECISIONS.md" "$absent" <<'PY'
import sys
path, absent = sys.argv[1], sys.argv[2]
text = open(path).read()
start = text.index("```record " + absent)
end = text.index("```", start + 3) + 3
open(path, "w").write(text[:start] + text[end:].lstrip("\n"))
PY
if python3 scripts/entry-blocks.py "$scratch/DECISIONS.md" /dev/null --kind record --entry "$scratch_entry" >"$work/present.log" 2>&1; then
  echo "sha proof: the same fence with a commit that carries its line is green: $(grep -m1 'record quotes:' "$work/present.log")"
else
  echo "FAILED: a fence tagged with a commit that carries its line did not pass: $(tail -2 "$work/present.log")"
  status=1
fi

if [ "$status" -eq 0 ]; then
  echo "sha proof: an absent sha reds and a real one greens, so the stronger form can be trusted where a fence is converted"
fi
exit "$status"
