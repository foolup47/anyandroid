#!/usr/bin/env bash
# The bootstrap path, run rather than remembered.
#
#   scripts/row-arm64-fixture-bootstrap.sh
#
# The wrapper could not make its own first write: step 1 ran the reproduce row whenever the working source still equalled
# HEAD's, and that row has to red once the table the generator reads has grown, so every family needed an operator to prove
# an old fixture by hand before the wrapper would write. That hand sequence is not checkable in January, so this row runs the
# bootstrap from a state with no reproduction on record and requires the four things the entry claims: the reproduce rung is
# skipped and says why, the generator's own source mode is what wrote the source, the write marker appeared, and a second
# generation produced the same bytes, golden and pins. It then requires the half that would regress silently: a run that
# cannot write still writes nothing, and leaves no stamp behind claiming a reproduction it did not make
# (docs/DECISIONS.md entries 885 and 890).
#
# It runs on Linux only, because the rung it drives installs its oracle there, and it says so rather than passing in silence.
set -Eeuo pipefail
cd "$(dirname "$0")/.."
case "$(uname -s 2>/dev/null || echo unknown)" in
  Linux) ;;
  *)
    echo "fixture bootstrap: skipped, the oracle this rung installs is the Linux rows' and this host is $(uname -s 2>/dev/null || echo unknown)"
    exit 0
    ;;
esac

work=$(mktemp -d)
stamps=target/fixture-regen-stamps
dir=fixtures/arm64/sp-sweep
restore() {
  if [ -d "$work/stamps" ]; then
    rm -rf "$stamps"
    mv "$work/stamps" "$stamps"
  fi
  rm -rf "$work"
}
trap restore EXIT

# The state a clean checkout has: no reproduction on record for anything. The row puts it back before it returns, so the
# gate after this row sees the same tree the rows before it did.
if [ -d "$stamps" ]; then
  mv "$stamps" "$work/stamps"
fi
before=$(git status --porcelain "$dir")

problems=0
want() {  # want <text> <what it is>
  if grep -qF -- "$1" <<<"$out"; then
    echo "fixture bootstrap: ok: $2"
  else
    echo "fixture bootstrap: FAILED: $2: the output does not carry: $1"
    problems=$((problems + 1))
  fi
}

set +e
out=$(bash scripts/arm64-fixture-regen.sh sp-sweep --write --bootstrap 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/fixture bootstrap: /'
if [ "$rc" -ne 0 ]; then
  echo "fixture bootstrap: FAILED: the wrapper exited $rc with no reproduction on record, so the bootstrap does not reach a written fixture"
  problems=$((problems + 1))
fi
want "skipping the reproduce rung" "the reproduce rung was skipped"
want "because the table no longer produces the source it produced before this cut" "the skip says why it was skipped"
want "the source was generated from the builder's table by this run" "the generator's source mode wrote the source"
want "the fixture's bytes were written from this run" "the write marker appeared"
want "a second generation produced the same bytes, the same golden and the same pins" "a second generation reproduced the fixture"

after=$(git status --porcelain "$dir")
if [ "$before" = "$after" ]; then
  echo "fixture bootstrap: ok: the run left the fixture directory as it found it, so the write rebuilt the same bytes"
else
  echo "fixture bootstrap: FAILED: the run changed $dir, so the fixture it wrote is not the fixture that was committed"
  printf '%s\n' "$after" | sed 's/^/  /'
  problems=$((problems + 1))
fi

# The refusal half. With no stamp on record and no --write, the wrapper must stop before writing anything and must not
# leave a stamp behind, which is the guarantee 885 added and the one a bootstrap flag is most likely to break.
rm -rf "$stamps"
set +e
out=$(bash scripts/arm64-fixture-regen.sh sp-sweep --bootstrap 2>&1)
rc2=$?
set -e
printf '%s\n' "$out" | sed 's/^/fixture bootstrap: /'
if [ "$rc2" -eq 0 ] && grep -qF -- "nothing written; pass --write to regenerate" <<<"$out"; then
  echo "fixture bootstrap: ok: a bootstrap run with no --write refuses to write and says so"
else
  echo "fixture bootstrap: FAILED: a bootstrap run with no --write exited $rc2 without refusing to write, so a run that writes nothing is not refusing"
  problems=$((problems + 1))
fi
if [ -f "$stamps/reproduced-sp-sweep-$(git show HEAD:fixtures/arm64/sp-sweep/cases.s | sha256sum | cut -d' ' -f1)" ]; then
  echo "fixture bootstrap: FAILED: the run that wrote nothing left a reproduction stamp behind, so a later run would trust a write that did not happen"
  problems=$((problems + 1))
else
  echo "fixture bootstrap: ok: the run that wrote nothing left no reproduction stamp behind"
fi
after2=$(git status --porcelain "$dir")
if [ "$before" = "$after2" ]; then
  echo "fixture bootstrap: ok: the run that wrote nothing left the fixture directory untouched"
else
  echo "fixture bootstrap: FAILED: the run that wrote nothing changed $dir"
  problems=$((problems + 1))
fi

if [ "$problems" -eq 0 ]; then
  echo "fixture bootstrap: verdict - the bootstrap took a tree with no reproduction on record to a written, checked and idempotent fixture, and the run that cannot write still refuses"
  exit 0
fi
echo "fixture bootstrap: verdict - $problems check(s) failed"
exit 1
