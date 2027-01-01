#!/usr/bin/env bash
# Prove scripts/land-cut.sh refuses the landings it must refuse and performs the one it must perform (docs/DECISIONS.md
# entry 922).
#
# Why this row exists. The landing sequence is a handful of commands against a remote, and a remote is the one thing a gate
# cannot rehearse: a script that deletes a branch it should not delete is discovered at the landing, on the branch that
# matters. So the script is run here against a scratch bare repository standing in for origin, which is a real remote for
# every purpose git has: the delete happens, the push happens, and the readback compares what arrived against what was
# sent. The refusals are run too, one per case, because a script whose refusals are never exercised is a script whose
# refusals are assumed.
#
# Each refusal is required to say why it refused, and each case is set up so that only its own check can produce that
# sentence: a case whose setup also trips an earlier check would prove nothing about the check it names.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
script=$PWD/scripts/land-cut.sh
failures=0
fail() { echo "land-cut row: FAILED: $1"; failures=$((failures + 1)); }
pass() { echo "land-cut row: $1"; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git init -q --bare "$work/origin.git"
git clone -q "$work/origin.git" "$work/repo" 2>/dev/null
cd "$work/repo"
git config user.email "row@example.invalid"
git config user.name "land-cut row"
mkdir -p scripts
cp "$script" scripts/land-cut.sh
echo one > one
git add one scripts/land-cut.sh
git commit -qm "base"
git branch -M main
git push -q -u origin main
base=$(git rev-parse HEAD)
commit_on() { # branch, parent, filename
  git checkout -q -B "$1" "$2"
  echo "$3" > "$3"
  git add "$3"
  git commit -qm "$3"
  git checkout -q main
  git rev-parse "$1"
}
cut=$(commit_on cut1 "$base" two)
wrong=$(commit_on cut2 "$base" three)
two_commits=$(commit_on cut3 "$base" four)
git checkout -q cut3
echo five > five
git add five
git commit -qm "a second commit over the base"
git checkout -q main
two_commits=$(git rev-parse cut3)

expect_refusal() {
  local name=$1 expected=$2; shift 2
  local out rc=0
  out=$(bash scripts/land-cut.sh "$@" 2>&1) || rc=$?
  if [ "$rc" -eq 0 ]; then
    fail "$name was accepted and it must be refused"
  elif ! grep -qF -- "$expected" <<< "$out"; then
    fail "$name was refused without saying why: expected \"$expected\", got: $(printf '%s' "$out" | tail -1)"
  else
    pass "$name refused: $expected"
  fi
}

expect_refusal "a branch named main" "main is the branch a cut lands on" main "$base"
echo scratch > dirty.txt
expect_refusal "a dirty worktree" "the worktree is dirty" cut1 "$base"
rm dirty.txt
expect_refusal "a parent that is not the branch's parent" "sits on $base and the parent named is $wrong" cut1 "$wrong"
# A stacked branch is the case the parent check exists for: its tip's parent is its own first commit, not main, so the one
# comparison refuses it and says which sha it sits on.
expect_refusal "a stacked branch (two commits over main)" "sits on $(git rev-parse cut3^) and the parent named is $base" cut3 "$base"
# A cut built on a main that has since moved: the parent is a real ancestor of main's tip and is not the tip, which is the
# state a cut is in when main takes another commit while the cut is being built.
git checkout -q main
echo six > six
git add six
git commit -qm "main moves"
git push -q origin main
moved=$(git rev-parse HEAD)
expect_refusal "a cut whose parent is not origin/main's tip" "needs a rebase before it lands" cut1 "$base"

# The dry run prints the sequence and touches nothing: the stale remote branch stays where it is, which is the property
# that makes it safe to run before the landing to read what will happen. The branch here is a fresh cut on the moved main.
cut=$(commit_on cut4 "$moved" seven)
git push -q origin "$base:refs/heads/cut4"
stale=$(git ls-remote --heads origin cut4 | awk '{print $1}')
[ "$stale" = "$base" ] || fail "the stale remote branch was not set up: origin/cut4 is at $stale"
out=$(bash scripts/land-cut.sh cut4 "$moved" --dry-run 2>&1) || fail "the dry run exited non-zero"
for want in "would run: git push origin --delete cut4" "would sleep" "would run: git push -u origin cut4" "would read back"; do
  grep -qF -- "$want" <<< "$out" || fail "the dry run did not print \"$want\""
done
now=$(git ls-remote --heads origin cut4 | awk '{print $1}')
[ "$stale" = "$now" ] && pass "the dry run printed the sequence and left origin/cut4 at $stale" \
  || fail "the dry run moved origin/cut4 from $stale to $now"

# The real landing, against the scratch origin, with a stand-in for gh that lists two runs: one of the pushed sha and one
# of a sha that is not, so the marking is shown to work rather than described.
cat > "$work/gh" <<'FAKE'
#!/bin/sh
cat <<JSON
[{"databaseId": 11, "headSha": "$LAND_FAKE_HEAD", "status": "in_progress", "name": "ci", "url": "https://example.invalid/run/11"},
 {"databaseId": 12, "headSha": "0000000000000000000000000000000000000000", "status": "completed", "name": "ci", "url": "https://example.invalid/run/12"}]
JSON
FAKE
chmod +x "$work/gh"
out=$(LAND_CUT_GH="$work/gh" LAND_FAKE_HEAD="$cut" bash scripts/land-cut.sh cut4 "$moved" --sleep 0 2>&1) || fail "the landing exited non-zero"
grep -qF -- "origin/cut4 is at $cut, which is the sha that was pushed" <<< "$out" \
  && pass "the push was read back: origin/cut4 is at the pushed sha" \
  || fail "the readback line is missing: $(printf '%s' "$out" | tail -3)"
grep -qF -- "origin/cut4 deleted" <<< "$out" && pass "the stale remote branch was deleted before the push" \
  || fail "the delete was not reported"
grep -qF -- "run 11 ci in_progress head" <<< "$out" && pass "the run of the pushed sha is marked head" \
  || fail "the run of the pushed sha was not marked head"
grep -qF -- "run 12 ci completed other sha" <<< "$out" && pass "the run of another sha is marked other sha" \
  || fail "a run of another sha was not marked other sha"

# A listing that fails is reported and is not an invented id: the push has already happened, so the script says so and
# exits non-zero rather than printing a run that does not exist.
git push -q --force origin "cut4:cut4"
out=$(LAND_CUT_GH=/bin/false bash scripts/land-cut.sh cut4 "$moved" --sleep 0 2>&1) && fail "a failing run listing exited zero"
grep -qF -- "the push is done and /bin/false could not list runs" <<< "$out" \
  && pass "a listing that fails is reported after the push rather than invented" \
  || fail "the failing listing was not reported: $(printf '%s' "$out" | tail -2)"

if [ "$failures" -ne 0 ]; then
  echo "land-cut row: $failures failure(s)"
  exit 1
fi
echo "land-cut row: 6 refusal(s) and 1 landing proved against a scratch origin, 0 failure(s)"
