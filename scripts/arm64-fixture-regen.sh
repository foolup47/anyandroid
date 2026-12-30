#!/usr/bin/env bash
# Regenerate a rung's committed fixture, and refuse unless the generator first reproduces what is committed.
#
#   scripts/arm64-fixture-regen.sh <rung> [--write] [--check]
#
# The order is the point. A regenerator that cannot reproduce the bytes, the symbols and the golden already in the tree
# cannot be trusted to add a case to them, so step 1 is the row with nothing written: it assembles the source, compares the
# bytes and the symbols with the committed ones and runs the live oracle against the committed golden, and any disagreement
# stops this script before a byte is written. Only then does --write write `cases.text`, `cases.syms` and `oracle.txt`, and
# the pins are regenerated over exactly the files in the directory. Step 4 runs the row again with nothing written, over the
# new files, and step 5 repeats the write and requires the directory to come out byte for byte the same: a generator that is
# not idempotent produces a fixture whose pins disagree with its bytes on the next machine that runs it, and that failure
# would look like a translator bug (docs/DECISIONS.md entries 687 and 716).
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
rung=${1:?usage: scripts/arm64-fixture-regen.sh <rung> [--write]}
write=0
accept=0
check=0
accept_removal=0
bootstrap=0
for arg in "$@"; do
  case "$arg" in
    --write) write=1 ;;
    --check) check=1 ;;
    --accept-case-removal) accept_removal=1 ;;
    --accept-source-change) accept=1 ;;
    --bootstrap) bootstrap=1 ;;
  esac
done
row=scripts/row-arm64-$rung.sh
dir=fixtures/arm64/$rung/prebuilt
if [ ! -x "$row" ] && [ ! -f "$row" ]; then
  echo "fixture regen: FAILED: no row at $row, so there is nothing that checks this rung's fixture"
  exit 1
fi
if [ ! -d "$dir" ]; then
  echo "fixture regen: FAILED: no committed fixture at $dir"
  exit 1
fi
work=target/fixture-regen-$rung
rm -rf "$work"
mkdir -p "$work"

run_row() {  # run_row <label> [env...]
  local label=$1; shift
  if ! env "$@" bash "$row" > "$work/$label.log" 2>&1; then
    echo "fixture regen: FAILED: $row exited non-zero under $label; its last lines were:"
    tail -6 "$work/$label.log" | sed 's/^/  /'
    exit 1
  fi
  if grep -q 'FAILED' "$work/$label.log"; then
    echo "fixture regen: FAILED: $row printed a failure under $label:"
    grep 'FAILED' "$work/$label.log" | head -4 | sed 's/^/  /'
    exit 1
  fi
}

write_pins() {
  # The source's digest goes in beside the bytes: the row compares it and reds when the fixture is older than its source,
  # which is the check that replaces rebuilding the fixture on every gate run (docs/DECISIONS.md entry 716).
  ( cd "$dir" && sha256sum cases.text cases.syms oracle.txt > pins.txt && sha256sum ../cases.s | sed "s|  \.\./|  ../|" >> pins.txt )
  echo "fixture regen: pins regenerated over $(wc -l < "$dir/pins.txt") file(s): $(sed -n '1s/ .*//p' "$dir/pins.txt") for the text"
}

# 0. --check: the write path against the fixture it stands on, with the source unchanged. A regenerator that cannot
# reproduce the bytes it is standing on cannot be trusted to produce new ones, and the failure this exists for is the one
# where the write run rebuilt nothing and the pins were then written over the bytes it did not rebuild, so the fixture
# reported a regeneration it had not done (docs/DECISIONS.md entry 885).
if [ "$check" -eq 1 ]; then
  cp -a "$dir" "$work/standing"
  run_row check FIXTURE_WRITE=1 FIXTURE_REPRODUCE=1
  # Three outcomes, three sentences, because the first version had two and they were the same sentence for different facts:
  # a host with no AArch64 assembler printed the row's NOT RUN line and then failed with the words reserved for a write path
  # that is gone, so the check could not tell "this host cannot assemble" from "the path was removed"
  # (docs/DECISIONS.md entry 886). The row's own lines are printed in every branch, so a reader sees what the row said
  # rather than inferring it from a verdict.
  if grep -q 'NOT RUN, no AArch64 assembler' "$work/check.log"; then
    echo "fixture regen: skipped, this host has no AArch64 assembler, so the write path cannot be measured here; the row said:"
    grep 'NOT RUN, no AArch64 assembler' "$work/check.log" | sed 's/^/  /'
    exit 77
  fi
  if ! grep -q 'were written from this run' "$work/check.log"; then
    echo "fixture regen: FAILED: $row wrote nothing under FIXTURE_WRITE=1, so this rung has no write path and every pin this script writes describes bytes it did not rebuild; the row said:"
    grep -E 'assembler |assembled \.text|written from this run' "$work/check.log" | sed 's/^/  /' || true
    exit 1
  fi
  if ! diff -r "$work/standing" "$dir" > "$work/check.txt" 2>&1; then
    echo "fixture regen: FAILED: the write path does not reproduce the fixture it stands on, so it cannot be trusted with a changed source; these files differ:"
    sed -n 's/^Files \(.*\) and \(.*\) differ$/  \1\n  \2/p; s/^Only in \(.*\): \(.*\)$/  \1\/\2/p' "$work/check.txt" | sort -u | head -10
    head -8 "$work/check.txt" | sed 's/^/  /'
    exit 1
  fi
  echo "fixture regen: the write path rebuilt $dir from fixtures/arm64/$rung/cases.s as committed and every artifact came back byte for byte the same"
  exit 0
fi

# 1. Reproduce what is committed, writing nothing. The stamp this leaves names the digest of the committed source it
# verified, and the write path requires it: a source with a new case cannot reproduce the old bytes, so the reproduction is
# proved on the source as committed and the write is allowed only against that proof.
src=fixtures/arm64/$rung/cases.s
committed_digest=$(git show "HEAD:$src" | sha256sum | cut -d' ' -f1)
working_digest=$(sha256sum "$src" | cut -d' ' -f1)
stamps=target/fixture-regen-stamps
mkdir -p "$stamps"
stamp=$stamps/reproduced-$rung-$committed_digest
if [ "$bootstrap" -eq 1 ]; then
  # A table that has grown cannot reproduce the source it produced before the growth, so the reproduction of HEAD's source
  # is impossible by construction and this run does not claim it. What it claims instead is what it can prove: the source
  # it writes is the table's own output, the row passes over the fixture it wrote, and a second generation changes nothing.
  # A run that cannot write still refuses below, because the write marker is required before the pins are touched
  # (docs/DECISIONS.md entry 890).
  echo "fixture regen: --bootstrap: skipping the reproduce rung on HEAD's $src, because the table no longer produces the source it produced before this cut; the write, the after run and the idempotence run below are what this run claims"
  run_row gensource FIXTURE_GEN_SOURCE=1
  grep -F "the source was generated from the builder's table by this run" "$work/gensource.log" | sed "s/^/fixture regen: /"
  working_digest=$(sha256sum "$src" | cut -d' ' -f1)
elif [ "$working_digest" = "$committed_digest" ]; then
  run_row before FIXTURE_REPRODUCE=1
else
  echo "fixture regen: $src differs from HEAD, so this run cannot reproduce the committed bytes; it will use the reproduction recorded for HEAD's version"
fi
if [ "$working_digest" = "$committed_digest" ] && [ "$bootstrap" -eq 0 ] && ! grep -q 'assembled .text against the committed bytes: RAN and equal' "$work/before.log"; then
  echo "fixture regen: FAILED: the row did not compare the assembled bytes with the committed ones on this host, so this generator cannot claim to reproduce them:"
  grep -E 'NOT RUN|assembled .text' "$work/before.log" | head -3 | sed 's/^/  /'
  exit 1
fi
if [ "$working_digest" = "$committed_digest" ] && [ "$bootstrap" -eq 0 ]; then
  echo "fixture regen: the generator reproduces the committed fixture: the row assembled it, compared the bytes and the symbols, and ran the live oracle against the committed golden"
  : > "$stamp"
fi

if [ "$write" -eq 0 ]; then
  echo "fixture regen: nothing written; pass --write to regenerate $dir"
  exit 0
fi

# 1b. The write is allowed only against a reproduction of the source as committed. A source that has not changed is the same
# check as step 1; a source with a new case in it is not, and this refuses rather than assuming the earlier run happened.
if [ "$write" -eq 1 ] && [ ! -f "$stamp" ] && { [ "$accept" -eq 1 ] || [ "$bootstrap" -eq 1 ]; }; then
  # A generated source whose generator legitimately changed cannot reproduce the committed bytes, because the committed
  # bytes came from the older table. The evidence for that case is the diff: the labels the generated source adds and
  # removes, named here, so a reader can see that the change is the new forms and nothing else (docs/DECISIONS.md entry 716).
  added=$(comm -13 <(git show "HEAD:$src" | grep '^case_' | sort) <(grep '^case_' "$src" | sort) | wc -l)
  removed=$(comm -23 <(git show "HEAD:$src" | grep '^case_' | sort) <(grep '^case_' "$src" | sort) | wc -l)
  echo "fixture regen: the source differs from HEAD and --accept-source-change was given: the generated source adds $added case label(s) and removes $removed, which is the change being written"
  if [ "$removed" -ne 0 ] && [ "$accept_removal" -eq 0 ]; then
    echo "fixture regen: FAILED: the change removes $removed case label(s), which is not a regeneration of the same fixture"
    exit 1
  fi
  if [ "$removed" -ne 0 ]; then
    # A removal is allowed only when it is named: the labels that go are printed, so a reader can see that the fixture
    # lost cases it should not have had - a form whose sample was not a legal encoding produced them - rather than that
    # it lost cases the sweep still needs (docs/DECISIONS.md entry 888).
    echo "fixture regen: --accept-case-removal was given: the generated source removes these $removed case label(s), which the fixture must not carry:"
    comm -23 <(git show "HEAD:$src" | grep '^case_' | sort) <(grep '^case_' "$src" | sort) | sed 's/^/  /'
  fi
  : > "$stamp"
fi
if [ ! -f "$stamp" ]; then
  echo "fixture regen: FAILED: $src differs from HEAD and there is no record of this generator reproducing HEAD's version, so the write is refused; run it once without --write on the committed source first"
  exit 1
fi
echo "fixture regen: the reproduction of HEAD's $src is on record ($committed_digest), so a write over the working source is allowed"

# 1c. A fixture left half-written by an interrupted run has pins describing the previous bytes, and the row checks the pins
# before it writes anything, so they are brought up to date first - and regenerated again after the write, which is the line
# that matters.
if ! ( cd "$dir" && sha256sum -c pins.txt >/dev/null 2>&1 ); then
  echo "fixture regen: the pins in $dir do not match the bytes beside them, so they are regenerated before the write run and again after it"
  write_pins
fi

# 2. Write, 3. regenerate the pins. The write is the row's, so the marker that says it happened is the evidence that it
# did: without it the pins below would be written over bytes nobody rebuilt, which is the defect entry 885 removes.
run_row write FIXTURE_WRITE=1 FIXTURE_REPRODUCE=1
grep -F "the fixture's bytes were written from this run" "$work/write.log" | sed "s/^/fixture regen: /"
if ! grep -q 'were written from this run' "$work/write.log"; then
  echo "fixture regen: FAILED: $row wrote nothing under FIXTURE_WRITE=1, so $dir still holds the old bytes and the pins are not written over them"
  exit 1
fi
write_pins

# 4. The row again, over the new files, with nothing written.
run_row after FIXTURE_REPRODUCE=1
echo "fixture regen: the row passes over the regenerated fixture with nothing written"

# 5. Idempotence: write a second time and require the directory to be unchanged.
cp -a "$dir" "$work/snapshot"
run_row write2 FIXTURE_WRITE=1 FIXTURE_REPRODUCE=1
write_pins
if ! diff -r "$work/snapshot" "$dir" > "$work/idempotence.txt" 2>&1; then
  echo "fixture regen: FAILED: a second generation changed the fixture, so this generator is not idempotent:"
  head -6 "$work/idempotence.txt" | sed 's/^/  /'
  exit 1
fi
echo "fixture regen: a second generation produced the same bytes, the same golden and the same pins"
echo "fixture regen: $dir regenerated, and every step above ran before this line was printed"
