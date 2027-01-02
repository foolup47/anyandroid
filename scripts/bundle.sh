#!/bin/bash
# Cut a bundle: the full tree as a tarball, and the per-file manifest that says what is in it - or, with --git, the git
# bundle the record requires, cut from the remote's head (docs/DECISIONS.md entry 727). The tarball is a snapshot for reading;
# the git bundle is the transport, and it is the one that carries a commit whose id resolves outside this box.
#
# The exclusion list is one list, used by both halves, because a bundle and its manifest that disagree about what is in
# the tree are two records of different things. `target/` at any depth is build output, `.git` is the repository, and
# `__pycache__` and `*.pyc` are byte-compiled copies of scripts already in the tree: none of them is an input, and a
# tarball that carries them is larger than the tree it claims to be. The fonts under `assets/fonts` are excluded for the
# same reason they are excluded from the manifest, and it is a decision rather than an accident: they are 3.5 MB of
# third-party binaries that the tree fetches by their recorded hashes (docs/DECISIONS.md entry 136), so a transfer that
# carries them carries a copy nothing verifies.
#
#   scripts/bundle.sh 405          -> /downloads/anyandroid-405.tar.gz and /downloads/tree-manifest-405.txt
#
# The manifest line is `<sha256>  <size>  <path>`, one per file, sorted by path, which is the form the bundle reports
# diff against the previous bundle's manifest.
set -u
cd "$(dirname "$0")/.." || exit 1
n=${1:-}
# A bundle carries the worktree, so an untracked file rides into it: pair.rs did twice and the restamp tool once, and each
# time a human grep caught it after the cut rather than the cut refusing it. A dirty worktree has no commit to belong to, and
# a tarball that carries files no commit holds is a tree nobody can reproduce (docs/DECISIONS.md entry 648).
dirty=$(git status --porcelain 2>/dev/null)
if [ -n "$dirty" ]; then
  echo "bundle: refusing: the worktree is not clean, so the tarball would carry files no commit holds:"
  printf '%s\n' "$dirty" | head -10 | sed 's/^/  /'
  exit 2
fi
if [ "$n" = "--git" ] || [ "${2-}" = "--git" ]; then
  # The transport the record requires, in one command, because typing it by hand is how a tarball went out as a bundle for
  # 725 (docs/DECISIONS.md entry 727). The base is read from the remote rather than from a local ref, so the required ref is
  # one the verifier can resolve: a bundle that requires a commit only this box has is not a bundle anyone can apply.
  if [ "${1-}" = "--git" ]; then n=${2-}; else n=${1-}; fi
  base=$(git ls-remote origin refs/heads/main | cut -f1)
  if [ -z "$base" ]; then
    echo "bundle: refusing: the remote has no refs/heads/main, so there is no base to cut from"
    exit 1
  fi
  if ! git cat-file -e "$base^{commit}" 2>/dev/null; then
    git fetch -q origin "$base" || { echo "bundle: refusing: $base is the remote's head and is not in this repository, and the fetch failed"; exit 1; }
  fi
  git bundle create "/downloads/$n.bundle" "$base..HEAD" || exit 1
  git bundle verify "/downloads/$n.bundle" | tail -3
  # The manifest rides with the bundle, from the commit rather than from the worktree: the bundle carries blobs, so a manifest
  # of the checkout could describe bytes the bundle does not hold (docs/DECISIONS.md entry 729). One row per blob,
  # `<sha256>  <size>  <path>`, sorted by path.
  manifest="/downloads/tree-manifest-$n.txt"
  git ls-tree -r HEAD | while read -r mode type sha path; do
    size=$(git cat-file -s "$sha")
    hash=$(git cat-file blob "$sha" | sha256sum | cut -d' ' -f1)
    printf '%s  %s  %s\n' "$hash" "$size" "$path"
  done | sort -k3 > "$manifest"
  echo "bundle: $manifest, $(awk 'END { print NR }' "$manifest") row(s) from the commit's own tree"
  # The other files, written here rather than by hand: three shipments in a row were missing one of the five, and the one that
  # went missing was always the one somebody had to remember (docs/DECISIONS.md entry 731).
  # The pre-flight, at the tree this bundle carries. The refusals row was added to scripts/presend.sh so a word that starts
  # executing is caught before a push; the first cut after that went out carrying one, because the script was never run for
  # it. A check nobody is required to run does not fire, so the cut refuses here instead (docs/DECISIONS.md entry 942).
  tree_now=$(python3 scripts/entry-tree-recipe.py HEAD | cut -d' ' -f1)
  if [ ! -f target/presend.log ]; then
    echo "bundle: refusing: target/presend.log is missing, so scripts/presend.sh was not run for this cut; run it and cut again"
    exit 1
  fi
  if ! grep -q "^presend: tree $tree_now " target/presend.log; then
    echo "bundle: refusing: target/presend.log names another tree ($(grep -m1 '^presend: tree ' target/presend.log || echo 'no tree line')), and this bundle carries $tree_now; run scripts/presend.sh and cut again"
    exit 1
  fi
  entry="/downloads/entry-$n.txt"
  python3 scripts/entry-extract.py "$n" "$entry" || exit 1
  git cat-file -p HEAD > "/downloads/commit-$n.txt"
  if [ -f target/gate.log ]; then cp target/gate.log "/downloads/$n-gate.log"; fi
  # The entry's counted numbers, checked against the diff this bundle carries: a restamp that went stale is the same class as a
  # missing file, and the row that catches it already exists - so the shipment refuses rather than shipping a wrong count
  # (docs/DECISIONS.md entry 734).
  if ! python3 scripts/row-entry-numstat.py > /tmp/bundle-numstat-$n.txt 2>&1; then
    echo "bundle: refusing: the newest entry's counted numbers do not match the diff this bundle carries:"
    tail -3 /tmp/bundle-numstat-$n.txt | sed 's/^/  /'
    exit 1
  fi
  # The merge line the runner writes. The first form looked for /tmp/$n-merge.log, which nothing writes - the runner writes
  # /tmp/gate-merge.log - so the test failed and the copy was skipped in silence every time, and the only thing that spoke was
  # this script's own "the shipment is missing", which named the file and not the reason (docs/DECISIONS.md entry 776).
  if [ -f /tmp/gate-merge.log ]; then
    # The file is checked against the log it ships beside, here, at the copy: twice tonight a bundle carried the previous
    # cut's merge line, once saying twelve chunks where the run had thirty, and both times a person caught it rather than a
    # row. This is the one place that sees both files, so the comparison belongs here - a gate row cannot make it, because
    # the shipped file for the cut being gated does not exist until this line writes it (docs/DECISIONS.md entry 785).
    if [ -f target/gate.log ]; then
      merge_rows=$(grep -c '^==== \[' target/gate.log || true)
      merge_expected=$(bash scripts/gate-merge.sh --expect "$merge_rows" target/gate.log)
      merge_actual=$(head -1 /tmp/gate-merge.log)
      if [ "$merge_actual" != "$merge_expected" ]; then
        echo "bundle: refusing: /tmp/gate-merge.log is not the line target/gate.log produces, so the entry's chunk list would name a run that did not happen"
        echo "bundle: the file says: $merge_actual"
        echo "bundle: this log says: $merge_expected"
        exit 1
      fi
    fi
    cp /tmp/gate-merge.log "/downloads/$n-merge.log"
  else
    echo "bundle: no /tmp/gate-merge.log, so /downloads/$n-merge.log cannot be written: run the gate that writes it before bundling"
    exit 1
  fi
  # Every row block carries its ordinal, so the shipment is refused unless the ordinals in the log are exactly 1, 2, ... N in
  # that order. Compared as printed, with no dedupe and no sort: an earlier version kept only the first occurrence of each
  # ordinal and sorted before testing order, which proved only that the distinct ordinals covered the range - a duplicated
  # chunk, a duplicated cargo block and two swapped rows all passed it (docs/DECISIONS.md entry 745). A nested run prints no
  # ordinal, so nothing has to be excluded by name.
  if [ -f target/gate.log ]; then
    total=$(grep -cE '^(step|step_linux) ' scripts/gate.sh)
    printed=$(grep -o '^==== \[[0-9]*/[^]]*\]' target/gate.log | sed 's/^==== \[\([0-9]*\)\/.*/\1/')
    if [ -z "$printed" ]; then
      echo "bundle: refusing: the gate log carries no row ordinals, so it was produced by a gate that does not print them"
      exit 1
    fi
    # The count is reported only when the sequence was in order as far as it went, and then it says what the log lacks
    # rather than comparing two numbers a reader has to sort out: when an earlier ordinal is already out of place, a second
    # line about how many ordinals the log holds describes the truncated read, not a defect, and a reader has to learn to
    # ignore it (docs/DECISIONS.md entry 746).
    if ! printf '%s\n' "$printed" | awk -v n="$total" 'NR != $1 { printf "bundle: refusing: the gate log has row %s where row %d was due (line %d of the ordinals)\n", $1, NR, NR; bad = 1; exit 1 } END { if (!bad && NR != n) { printf "bundle: refusing: the gate log stops after row %d of the gate\047s %d rows, so it carries no ordinal for row %d\n", NR, n, NR + 1; exit 1 } }'; then
      exit 1
    fi
  fi
  # Every one of them, checked rather than assumed: a shipment missing one costs the verifier a cross-check nothing else can do.
  missing=""
  for f in "/downloads/$n.bundle" "$manifest" "$entry" "/downloads/commit-$n.txt" "/downloads/$n-gate.log" "/downloads/$n-merge.log"; do
    if [ ! -s "$f" ]; then missing="$missing $f"; fi
  done
  if [ -n "$missing" ]; then
    echo "bundle: FAILED: the shipment is missing:$missing - the gate log and the merge log come from a gate run, so run the gate first"
    exit 1
  fi
  echo "bundle: /downloads/$n.bundle and the files beside it: manifest, entry, commit, gate log, merge log"
  exit 0
fi
if [ -z "$n" ]; then
  echo "bundle: usage: scripts/bundle.sh <number> [--git]  (--git writes a git bundle from the remote's head instead of a tarball)"
  exit 1
fi
out=${2:-/downloads}
excluded() {
  case "$1" in
    */target/*|target/*|*/.git/*|.git/*|*/__pycache__/*|__pycache__/*|*.pyc) return 0;;
    assets/fonts/*.ttf) return 0;;
  esac
  return 1
}
manifest="$out/tree-manifest-$n.txt"
: > "$manifest"
count=0
while IFS= read -r p; do
  if excluded "$p"; then continue; fi
  printf '%s  %s  %s\n' "$(sha256sum "$p" | cut -d' ' -f1)" "$(stat -c %s "$p")" "$p" >> "$manifest"
  count=$((count + 1))
done < <(find . \( -name target -o -name .git -o -name __pycache__ \) -prune -o -type f ! -name '*.pyc' -print | sed 's|^\./||' | sort)
# A snapshot carries a marker naming the commit it was cut from, and it is written into the tarball rather than into the
# tree: the bundle drops .git, so a tree extracted from it has no history and the record row cannot check a quote against
# anything. Without the marker that row's only honest answer is a failure; with it the row says which commit this tree is
# and skips with that reason, which the gate counts as skipped rather than passing (docs/DECISIONS.md entry 600).
markerdir=$(mktemp -d)
printf 'commit %s\nbundle %s\ncut %s\n' "$(git rev-parse HEAD)" "$n" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" > "$markerdir/SNAPSHOT"
# The marker is a file in the bundle, so it is a row in the manifest too: the two are compared below, and a marker the
# manifest did not describe would be the drift this script exists to refuse.
printf '%s  %s  %s\n' "$(sha256sum "$markerdir/SNAPSHOT" | cut -d' ' -f1)" "$(stat -c %s "$markerdir/SNAPSHOT")" "SNAPSHOT" >> "$manifest"
# The manifest holds one row per tree file plus one row for the marker, and this sentence said "files" with the tree-file
# count in it, so every bundle read 1032 against a 1033-row manifest. The relationship is asserted here, before the tarball
# is written, because a manifest about to fail its own check should not be tarred first - and because a second marker, or
# none, would otherwise put the sentence back where it was and nothing would red.
rows=$(awk 'END { print NR }' "$manifest")
if [ "$rows" -ne $((count + 1)) ]; then
  echo "bundle: FAILED: the manifest holds $rows row(s) and this bundle wrote $count tree file(s), so the marker is not exactly one row on top of the tree - the count and the file disagree"
  rm -rf "$markerdir"
  exit 1
fi
tar --exclude=./target --exclude=target --exclude=./.git --exclude=__pycache__ --exclude='*.pyc' --exclude='./assets/fonts/*.ttf' -czf "$out/anyandroid-$n.tar.gz" -C "$markerdir" SNAPSHOT -C "$(pwd)" . || { rm -rf "$markerdir"; exit 1; }
rm -rf "$markerdir"
# The tarball and the manifest have to hold the same files, and that is checked rather than assumed: two exclusion
# lists that drift apart would give a bundle that is not the tree its manifest describes, which is the defect this
# script was written for. A mismatch names the files on each side.
tar_list=$(tar -tzf "$out/anyandroid-$n.tar.gz" | sed 's|^\./||' | while IFS= read -r p; do case "$p" in ""|*/) continue;; esac; printf '%s\n' "$p"; done | sort)
manifest_list=$(awk '{ $1=""; $2=""; sub(/^  /, ""); print }' "$manifest" | sort)
if [ "$tar_list" != "$manifest_list" ]; then
  echo "bundle: the tarball and the manifest do not hold the same files"
  diff <(printf '%s\n' "$tar_list") <(printf '%s\n' "$manifest_list") | head -20
  exit 1
fi
echo "bundle: $out/anyandroid-$n.tar.gz $(stat -c %s "$out/anyandroid-$n.tar.gz") bytes sha256 $(sha256sum "$out/anyandroid-$n.tar.gz" | cut -d' ' -f1)"
echo "bundle: $manifest $count tree file(s), $rows row(s) in all including the SNAPSHOT marker, and the tarball holds exactly those $rows"
