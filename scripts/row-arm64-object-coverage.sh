#!/usr/bin/env bash
# How much of a real object's code the translator covers, counted the way the arms decide rather than the way the masks
# admit (docs/DECISIONS.md entry 676).
#
# Why this exists: the first census of /tmp/libluanti-arm64.so counted a word as covered when any `COVERED` row's mask and
# value matched, and printed 2,085,058 of 3,130,128 words (66.613%). That is a mask union, not a coverage count: `lsr_imm`'s
# mask constrains only bits 31:23, so it admits every bitfield immediate, and `ldr_reg_x`'s leaves the option and S fields
# free, so it admits plain register-offset loads. Words a mask admits and its own arm refuses numbered 44,995, and the
# verifier's independent count on the pushed tree was 2,031,516 (64.902%). The figure an entry quotes has to be one the tree
# reproduces and one that cannot drift optimistic when a mask is loosened, so this row applies the same inner checks the
# arms make and prints the count, the percentage, and the rows that admit nothing in this object.
#
# usage: scripts/row-arm64-object-coverage.sh [object] [text-vaddr-hex] [text-size-hex]
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
# The object is fetched rather than defaulted to a /tmp path (docs/DECISIONS.md entries 684 and 686), and the sections are
# read from the file itself, so the two ranges this row used to take on the command line are gone with the default.
if [ -n "${1:-}" ]; then
  obj=$1
elif [ -n "${LUANTI_OBJECT:-}" ]; then
  obj=$LUANTI_OBJECT
  if [ ! -f "$obj" ]; then
    if [ -f target/fetch-failed ]; then
      echo "object coverage: skipped unexpectedly: a fetch of the pinned object was attempted on this host and failed, so its absence is a failure rather than a host fact. The fetch said: $(head -1 target/fetch-failed)"
      exit 0
    fi
    echo "object coverage: skipped: LUANTI_OBJECT names $obj and it is not there, so nothing was measured"
    exit 0
  fi
else
  # The fetch's exit status decides between an environment and a defect: 3 is "the bytes never came" and skips, 1 is "the
  # bytes came and are not the pinned object" and reds. The first version turned both into a skip, so a changed pin read as
  # a runner without a network and only the gate's skipped count told them apart (docs/DECISIONS.md entry 688).
  fetch_rc=0
  obj=$(bash scripts/arm64-object.sh) || fetch_rc=$?
  case "$fetch_rc" in
    0) ;;
    3) echo "object coverage: skipped unexpectedly: the object could not be fetched, so a fetch was attempted here and failed; the fetch's own reason is above"
       exit 0 ;;
    *) echo "object coverage: FAILED: the object fetch exited $fetch_rc, which is not an environment (3) - bytes came back that are not the pinned object, so the pinned input changed under us; the fetch's own reason is above"
       exit 1 ;;
  esac
fi
if [ ! -f "$obj" ]; then
  if [ -f target/fetch-failed ]; then
    echo "object coverage: skipped unexpectedly: a fetch of the pinned object was attempted on this host and failed, so its absence is a failure rather than a host fact. The fetch said: $(head -1 target/fetch-failed)"
    exit 0
  fi
  echo "object coverage: skipped: $obj is not on this host, so nothing was measured"
  exit 0
fi
python3 - "$obj" <<'PY'
import os, re, struct, sys
obj = sys.argv[1]
# Every executable section, not a range somebody passed in: the figure used to cover `.text` and nothing else, and this
# object's `.plt` is 34,400 executable words the loader maps - which is where every sub-immediate in the object lives, so
# the instruction the table had no row for was outside the instrument that reports coverage (docs/DECISIONS.md entry 684).
def executable_sections(path):
    data = open(path, 'rb').read()
    shoff = struct.unpack_from('<Q', data, 0x28)[0]
    shentsize = struct.unpack_from('<H', data, 0x3a)[0]
    shnum = struct.unpack_from('<H', data, 0x3c)[0]
    shstrndx = struct.unpack_from('<H', data, 0x3e)[0]
    def header(index):
        return struct.unpack_from('<IIQQQQIIQQ', data, shoff + index * shentsize)
    names_at = header(shstrndx)[4]
    found = []
    for index in range(shnum):
        fields = header(index)
        flags, offset, size = fields[2], fields[4], fields[5]
        if not (flags & 0x4) or size == 0:
            continue
        start = names_at + fields[0]
        found.append((data[start:data.index(b'\0', start)].decode(), data[offset:offset + size]))
    return found
src = open('crates/arm64/src/block.rs', encoding='utf-8').read()
i = src.index('pub const COVERED'); j = src.index('];', i)
rows = [(n, int(m.replace('_', ''), 16), int(v.replace('_', ''), 16))
        for n, m, v, f in re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([^)]*)\)', src[i:j])]

# What each row's arm accepts, from the table the probe wrote (docs/DECISIONS.md entry 930). This used to be a Python copy
# of the arms' inner checks, and a copy is the thing that goes stale: it counted 2,773 words as covered that the arms refused
# (entry 929). The table is measured from the arms themselves, one free field of each row at a time, and this row applies it
# rather than restating it.
TABLE = 'scripts/arm64-accepts-table.txt'
def load_table():
    """{row: [(shift, width, free bits, accepted set or None)]}, and the row count the table describes."""
    accepted = {}
    lines = 0
    try:
        text = open(TABLE, encoding='utf-8').read()
    except OSError as error:
        print('object coverage: FAILED: %s cannot be read (%s), so every row would be counted by a rule nothing measured'
              % (TABLE, error))
        raise SystemExit(1)
    for line in text.splitlines():
        if not line.strip() or line.startswith('#'):
            continue
        fields = line.split('\t')
        if len(fields) != 6:
            print('object coverage: FAILED: %s carries a line this reader cannot parse: %r' % (TABLE, line[:120]))
            raise SystemExit(1)
        name, _field, shift, width, free, kept = fields
        lines += 1
        accepted.setdefault(name, []).append(
            (int(shift), int(width), int(free, 16), None if kept == 'all' else {int(v) for v in kept.split()}))
    if not lines:
        print('object coverage: FAILED: %s carries no line, so no row would be narrowed by anything' % TABLE)
        raise SystemExit(1)
    return accepted

ACCEPTED = load_table()

def accepts(name, w):
    """Whether the arm for `name` accepts this word: every free field of the row must take a pattern it accepts."""
    for shift, width, free, kept in ACCEPTED.get(name, ()):
        if kept is None:
            continue
        if ((w >> shift) & ((1 << width) - 1) & free) not in kept:
            return False
    return True

# A row the table does not describe would be counted by its mask alone, which is the defect the table exists to remove. The
# only row allowed to be absent is one whose mask pins every bit, because such a row has no free field to probe - so the
# absence is checked rather than trusted, and a table naming a row this tree does not have is refused too.
names = {n for (n, _, _) in rows}
stray = sorted(set(ACCEPTED) - names)
unpinned = sorted(n for (n, mask, _) in rows if n not in ACCEPTED and mask != 0xffff_ffff)
if stray or unpinned:
    if stray:
        print('object coverage: FAILED: %s describes %d row(s) this table does not have: %s'
              % (TABLE, len(stray), ', '.join(stray)))
    if unpinned:
        print('object coverage: FAILED: %d row(s) leave a field free and %s has no line for them, so they would be counted '
              'by their mask alone: %s' % (len(unpinned), TABLE, ', '.join(unpinned)))
    raise SystemExit(1)

words = []
sections = executable_sections(obj)
for name, blob in sections:
    words.extend(struct.unpack_from('<%dI' % (len(blob) // 4), blob))
covered = 0
per_row = [0] * len(rows)
# The refused words, bucketed by the top-level opcode field `arm64-object-ranks.py` already uses, in the same pass that
# decides coverage: a histogram taken from a second measurement is a second figure, and the two would be free to disagree
# (docs/DECISIONS.md entry 718).
family_words = {}
family_forms = {}
family_top = {}
refused_forms = set()
# The words neither reading decides: a mask claims them and the table refuses them. That set is either a valid encoding
# the per-field table could not express or a mask that over-claims, and only the arm knows which, so they are asked in one
# batch at the end of this pass and the counts move by the answer (docs/DECISIONS.md entry 942).
disputed = {}
disputed_family = {}
for w in words:
    hit = False
    for k, (n, mask, val) in enumerate(rows):
        if w & mask == val & mask and accepts(n, w):
            per_row[k] += 1
            hit = True
    if hit:
        covered += 1
    else:
        key = "op1=%d op0=%s" % ((w >> 31) & 1, format((w >> 25) & 0xF, "04b"))
        # The mutation the families row drives: one word forced into a neighbouring family, so the row can show that the
        # derivation is checked against the object's bits rather than only added up (docs/DECISIONS.md entry 718).
        forced = os.environ.get("FAMILY_MUTATION", "")
        if forced and w == int(forced, 16):
            key = "op1=%d op0=%s" % ((w >> 31) & 1, format(((w >> 25) + 1) & 0xF, "04b"))
        family_words[key] = family_words.get(key, 0) + 1
        family_forms.setdefault(key, set()).add(w)
        family_top.setdefault(key, {})
        family_top[key][w] = family_top[key].get(w, 0) + 1
        refused_forms.add(w)
        if any(w & mask == val & mask for (_n, mask, val) in rows):
            disputed[w] = disputed.get(w, 0) + 1
            disputed_family[w] = key
# The disputed words go to the arms themselves. A word the arm accepts is covered and belongs to the rows whose masks
# claim it; a word it refuses is a mask over-claim and stays refused. The two classes are counted separately below rather
# than netted off, because one is a table that is too narrow and the other a mask that is too wide.
import importlib.util as _importlib
_spec = _importlib.spec_from_file_location('arm_verdicts', os.path.join('scripts', 'arm64-arm-verdicts.py'))
_arm = _importlib.module_from_spec(_spec)
_spec.loader.exec_module(_arm)
ARM = _arm.verdicts(disputed)
moved = 0
for w, c in disputed.items():
    if ARM[w]:
        moved += c
        covered += c
        for k, (_n, mask, val) in enumerate(rows):
            if w & mask == val & mask:
                per_row[k] += c
        key = disputed_family[w]
        family_words[key] -= c
        family_forms[key].discard(w)
        family_top[key].pop(w, None)
        refused_forms.discard(w)
print("object coverage: %d distinct word(s) disputed between a mask and the table, %d accepted by the arm (%d word(s), "
      "counted as covered) and %d refused by it (%d word(s), counted as a mask over-claim)"
      % (len(ARM), sum(1 for v in ARM.values() if v), moved,
         sum(1 for v in ARM.values() if not v), sum(disputed[w] for w in disputed if not ARM[w])))
total = len(words)
print("object coverage: %d word(s) of %d covered, %.3f%%, counted with each row's own arm predicates (%d row(s)) over the executable sections %s"
      % (covered, total, 100.0 * covered / total, len(rows),
         ", ".join("%s %d" % (name, len(blob) // 4) for name, blob in sections)))
zero = [n for (n, _, _), c in zip(rows, per_row) if c == 0]
print("object coverage: %d row(s) admit no word in this object: %s" % (len(zero), ", ".join(zero)))

# The families behind the refused words, and the two sums that make them add up. Every refused word is in exactly one
# family, so the family counts must sum to `total - covered` and the per-family distinct forms to the distinct refused
# words; a histogram whose own parts do not reconcile with the coverage figure is the kind of printout this tree keeps
# refusing (docs/DECISIONS.md entry 718).
refused = total - covered
family_sum = sum(family_words.values())
form_sum = sum(len(v) for v in family_forms.values())
print("object families: %d refused word(s) in %d famil(ies), %d distinct form(s)"
      % (refused, len(family_words), len(refused_forms)))
for key in sorted(family_words, key=lambda k: (-family_words[k], k)):
    top = max(sorted(family_top[key]), key=lambda w: family_top[key][w])
    print("object families: %s %d word(s), %d distinct form(s), %.3f%% of the refused words, most frequent 0x%08x (%d)"
          % (key, family_words[key], len(family_forms[key]), 100.0 * family_words[key] / refused,
             top, family_top[key][top]))
    # The family's whole word set, so the row that checks the derivation is not reduced to sampling the most frequent word:
    # a bucket that put one word in the wrong family is invisible to a top-word check and visible here
    # (docs/DECISIONS.md entry 925).
    print("object families: %s words %s" % (key, " ".join("%08x" % w for w in sorted(family_forms[key]))))
# The curve, so the entry does not have to choose a set for the reader: words per form is the ordering, but a threshold on
# the ratio alone puts `op1=0 op0=0000` (17 words in one form) third, so the floor is a named one and the cumulative coverage
# is printed for each (docs/DECISIONS.md entry 718).
per_form = sorted(family_words, key=lambda k: (-(family_words[k] / len(family_forms[k])), k))
floor5 = [k for k in per_form if family_words[k] / len(family_forms[k]) >= 5]
big = [k for k in per_form if 100.0 * family_words[k] / refused >= 1.0]
def coverage_after(keys):
    return 100.0 * (covered + sum(family_words[k] for k in keys)) / total
print("object families: %d famil(ies) at or above 5 words per form hold %d word(s) in %d form(s) and take coverage from "
      "%.3f%% to %.3f%%; the %d at or above 1%% of the refusals take it to %.3f%%; all %d take it to %.3f%%"
      % (len(floor5), sum(family_words[k] for k in floor5), sum(len(family_forms[k]) for k in floor5),
         100.0 * covered / total, coverage_after(floor5), len(big), coverage_after(big), len(family_words),
         coverage_after(family_words)))
bad_sum = 0
if family_sum != refused:
    print("object coverage: FAILED: the families hold %d word(s) and the coverage figure leaves %d refused, so the "
          "histogram is not a partition of the same population" % (family_sum, refused))
    bad_sum += 1
if form_sum != len(refused_forms):
    print("object coverage: FAILED: the families hold %d distinct form(s) and the refused words are %d distinct, so a "
          "form was counted in two families or one was lost" % (form_sum, len(refused_forms)))
    bad_sum += 1

# The count has to be able to be wrong in both directions, so both are shown on words this script builds itself: a word
# that matches `movi`'s mask and is the FP immediate the arm refuses must be refused, and a real `movi` must be accepted.
# The `lsr_imm` pair this used to use no longer discriminates, because its row now pins N and imms and the mask alone
# refuses the lsl word - a control that cannot fail for the reason it names (docs/DECISIONS.md entry 677).
loose = 0x0f00_c400          # cmode 12: matches movi's mask after 940 narrowed it, refused by its cmode table
real = 0x4f00_0400           # movi v0.4s, #0
row = [r for r in rows if r[0] == 'movi'][0]
def matched(w, r): return w & r[1] == r[2] & r[1]
bad = 0
if not (matched(loose, row) and not accepts('movi', loose)):
    print("object coverage: FAILED: the movi predicate does not discriminate: it %s the cmode-12 word"
          % ("accepted" if accepts('movi', loose) else "did not match"))
    bad += 1
if not (matched(real, row) and accepts('movi', real)):
    print("object coverage: FAILED: the lsr_imm predicate refuses a real lsr word")
    bad += 1
if bad or bad_sum:
    sys.exit(1)
print("object coverage: the predicate discriminates: it refuses 0x%08x (cmode 12) and accepts 0x%08x (a movi)" % (loose, real))
PY
