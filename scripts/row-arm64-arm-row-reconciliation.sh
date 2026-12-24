#!/usr/bin/env bash
# Every arm that accepts a word has a `COVERED` row, and every arm the table declares was seen accepting one.
#
# Why this exists: 676 found eight widths the translator accepted and no row claimed, and the guard that was supposed to
# catch a form with no row walked the table rather than the dispatch, so it could not see them (docs/DECISIONS.md entry
# 677). The names here come from the arms themselves - each accepting branch sets its own - and not from a pattern in the
# source, because a grep can tell that a pattern appears and cannot tell that an arm exists.
#
# usage: scripts/row-arm64-arm-row-reconciliation.sh [object]
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:${PATH:-}"
# The object is fetched, not defaulted to a /tmp path that exists on one host and nowhere in a workflow
# (docs/DECISIONS.md entry 686). A caller can still pass one, and a host that cannot fetch it runs on the committed corpora
# alone, which the row says in its own line.
if [ -n "${1:-}" ]; then
  obj=$1
else
  # A failed fetch is never a fallback to a different corpus: the first version set obj="" and measured the committed
  # corpora, so a runner without a network passed while measuring something else, which is worse than a red because
  # nothing says so. 3 is an environment and skips; anything else is a changed pinned input and reds
  # (docs/DECISIONS.md entry 690).
  fetch_rc=0
  obj=$(bash scripts/arm64-object.sh 2>/dev/null) || fetch_rc=$?
  case "$fetch_rc" in
    0) ;;
    3) echo "arm row reconciliation: skipped unexpectedly: the object could not be fetched, so a fetch was attempted here and failed, and a failed fetch is not a reason to measure the committed corpora instead"
       exit 0 ;;
    *) echo "arm row reconciliation: FAILED: the object fetch exited $fetch_rc - bytes came back that are not the pinned object, so the pinned input changed under us"
       exit 1 ;;
  esac
fi
work=target/arm64-arm-row
mkdir -p "$work"

# The probe set: every distinct word in every committed case corpus, so the row depends on nothing outside the tree, plus
# the object's words when the object is on this host, because a corpus is what the tree ships and the object is what runs.
python3 - "$work/probe.txt" <<'PY'
import glob, struct, sys
words = {}
for path in sorted(glob.glob('fixtures/arm64/*/prebuilt/cases.text')):
    blob = open(path, 'rb').read()
    for i in range(0, len(blob) - 3, 4):
        w = struct.unpack_from('<I', blob, i)[0]
        words[w] = words.get(w, 0) + 1
with open(sys.argv[1], 'w') as f:
    for w, c in sorted(words.items()):
        f.write('0x%08x %d\n' % (w, c))
print('arm-row: %d distinct word(s) from the committed corpora' % len(words))
PY
probe="$work/probe.txt"
if [ -f "$obj" ]; then
  python3 - "$obj" "$probe" 0x626550 0xbf0c40 <<'PY'
import struct, sys
obj, probe, vaddr, size = sys.argv[1], sys.argv[2], int(sys.argv[3], 16), int(sys.argv[4], 16)
blob = open(obj, 'rb').read()[vaddr:vaddr + size]
words = {}
for line in open(probe):
    w, c = line.split()
    words[int(w, 16)] = int(c)
for i in range(0, len(blob) - 3, 4):
    w = struct.unpack_from('<I', blob, i)[0]
    words[w] = words.get(w, 0) + 1
with open(probe, 'w') as f:
    for w, c in sorted(words.items()):
        f.write('0x%08x %d\n' % (w, c))
print('arm-row: the object adds its own words, %d distinct in all' % len(words))
PY
else
  echo "arm-row: $obj is not on this host, so the probe is the committed corpora alone"
fi

cargo run -q -p anyandroid-arm64 --example arm_census -- "$probe" > "$work/census.txt" 2> "$work/census.err" || {
  echo "arm-row: the census failed:"; cat "$work/census.err"; exit 1; }
observed="$work/observed.txt"
awk '{print $2}' "$work/census.txt" | sort -u > "$observed"
echo "arm-row: $(wc -l < "$observed") arm(s) observed accepting a word"

python3 - "$observed" <<'PY'
import re, sys
src = open('crates/arm64/src/block.rs', encoding='utf-8').read()
i = src.index('pub const COVERED'); j = src.index('];', i)
rows = {n for n, m, v, f in re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([^)]*)\)', src[i:j])}
k = src.index('pub const ARMS'); l = src.index('];', k)
declared = set(re.findall(r'"([a-z_0-9]+)"', src[k:l]))
observed = {line.strip() for line in open(sys.argv[1]) if line.strip()}
bad = 0
extra = sorted(observed - rows)
if extra:
    print('arm-row: FAILED: arm(s) accepted a word and no row claims them: %s' % ', '.join(extra))
    bad += 1
missing = sorted(declared - observed)
if missing:
    print('arm-row: FAILED: %d declared arm(s) never accepted a word from the probe, so nothing exercises them: %s'
          % (len(missing), ', '.join(missing)))
    bad += 1
undeclared = sorted(observed - declared)
if undeclared:
    print('arm-row: FAILED: arm(s) accepted a word and are not in ARMS: %s' % ', '.join(undeclared))
    bad += 1
if not bad:
    print('arm-row: every one of the %d declared arm(s) was observed, every observed arm has a row, and no arm is '
          'missing from the declaration' % len(declared))
sys.exit(1 if bad else 0)
PY
