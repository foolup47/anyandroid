#!/usr/bin/env bash
# Land one cut: delete the branch, recreate it at the cut, sleep, push, print the run ids (docs/DECISIONS.md entry 922).
#
# Why a script and not three commands typed at a prompt. A landing branch is one commit from main, and the branch that
# carries it may already exist on the remote at a sha main no longer sits on. GitHub refuses a push that is not a
# fast-forward, and the usual answer to that refusal is `--force`, which is a flag that can also overwrite a commit nobody
# looked at. Deleting the ref and pushing it again gets the same result without the flag, and it needs a sleep between the
# delete and the push because the remote's ref cache does not clear instantly. Three commands typed at a prompt are three
# chances to type them at the wrong moment; this script checks the shape of the cut before it touches the remote, and
# prints the run id and the head sha afterwards so the landing can be read back rather than assumed.
#
# What it refuses, each because the landing would then be a claim the tree cannot support:
#   - a branch named main or master, which is the branch a cut lands on and not the branch a cut is pushed as;
#   - a dirty worktree, because the push would carry something other than the commit that was measured;
#   - a branch whose tip's parent is not the parent named on the command line. That check is also what refuses a stacked
#     branch: a branch carrying two commits over main has a tip whose parent is the first of them and not main, so one
#     comparison covers both, and a separate count would be a check that could never fire after this one passed;
#   - a cut whose parent is not the tip of origin/main: the branch would land commits main does not have, which is a
#     rebase that has not happened yet.
#
# usage: land-cut.sh <branch> <parent-sha> [--sleep SECONDS] [--dry-run]
#
# LAND_CUT_GH names the binary that lists runs (default `gh`); the row that proves this script points it at a stand-in.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
fail() { echo "land: FAILED: $1" >&2; exit 1; }
branch=${1:-}
parent=${2:-}
[ -n "$branch" ] && [ -n "$parent" ] || fail "usage: land-cut.sh <branch> <parent-sha> [--sleep SECONDS] [--dry-run]"
shift 2
sleep_for=10
dry_run=0
while [ $# -gt 0 ]; do
  case $1 in
    --sleep) sleep_for=${2:-}; shift 2 ;;
    --dry-run) dry_run=1; shift ;;
    *) fail "$1 is not an argument this script takes" ;;
  esac
done
case $branch in
  main|master) fail "$branch is the branch a cut lands on, not the branch a cut is pushed as" ;;
esac
[[ $branch =~ ^[A-Za-z0-9._/-]+$ ]] || fail "$branch is not a branch name this script will push"
[ -z "$(git status --porcelain)" ] || fail "the worktree is dirty, so a push would carry more than the commit that was measured"
git rev-parse --verify --quiet "refs/heads/$branch" >/dev/null || fail "$branch is not a local branch"
tip=$(git rev-parse "refs/heads/$branch")
actual_parent=$(git rev-parse "$branch^")
[ "$actual_parent" = "$parent" ] || fail "$branch sits on $actual_parent and the parent named is $parent"
git fetch --quiet origin main || fail "origin/main could not be fetched, so the parent cannot be checked against it"
main_tip=$(git rev-parse origin/main)
[ "$main_tip" = "$parent" ] || fail "$parent is not the tip of origin/main ($main_tip): this cut needs a rebase before it lands"
echo "land: $branch at $tip on $parent, which is origin/main's tip"
remote_before=$(git ls-remote --heads origin "$branch" | awk '{print $1}')
if [ -n "$remote_before" ]; then
  echo "land: origin/$branch is at $remote_before and will be deleted before the push"
else
  echo "land: origin/$branch does not exist, so there is nothing to delete"
fi
if [ "$dry_run" = "1" ]; then
  echo "land: dry run - would run: git push origin --delete $branch (only if it exists)"
  echo "land: dry run - would sleep ${sleep_for}s"
  echo "land: dry run - would run: git push -u origin $branch"
  echo "land: dry run - would read back git ls-remote --heads origin $branch and compare it to $tip"
  echo "land: dry run - would print the run ids for $tip"
  exit 0
fi
if [ -n "$remote_before" ]; then
  git push --quiet origin --delete "$branch" || fail "origin/$branch could not be deleted"
  echo "land: origin/$branch deleted"
fi
# The ref cache on the remote side does not clear on the delete, and a push that arrives inside that window is the push
# GitHub answers with a non-fast-forward. The sleep is the wait, and it is a named number rather than a guess at a prompt.
sleep "$sleep_for"
git push --quiet -u origin "$branch" || fail "the push of $branch was refused"
remote_after=$(git ls-remote --heads origin "$branch" | awk '{print $1}')
[ "$remote_after" = "$tip" ] || fail "origin/$branch is at $remote_after after the push and $tip was pushed"
echo "land: origin/$branch is at $remote_after, which is the sha that was pushed"
# The run ids, read from the host that ran them rather than described. A run whose head sha is not the pushed sha is a run
# of a different tree, so the sha is printed beside the id and the ones that do not match are marked.
# The binary that lists runs is named rather than assumed, so a row can point it at a stand-in and prove both the path where
# the ids print and the path where they cannot be listed. Nothing else in this script runs it.
gh_bin=${LAND_CUT_GH:-gh}
if ! command -v "$gh_bin" >/dev/null 2>&1; then
  echo "land: the push is done and $gh_bin is not on this host, so the run ids are not in this output" >&2
  exit 1
fi
if ! runs=$("$gh_bin" run list --branch "$branch" --limit 5 --json databaseId,headSha,status,name,url 2>&1); then
  echo "land: the push is done and $gh_bin could not list runs: $runs" >&2
  exit 1
fi
echo "$runs" | python3 -c '
import json, sys
tip = sys.argv[1]
runs = json.load(sys.stdin)
if not runs:
    print("land: gh listed no run for this branch yet")
for run in runs:
    mark = "head" if run.get("headSha") == tip else "other sha"
    print("land: run %s %s %s %s (%s)" % (run.get("databaseId"), run.get("name"), run.get("status"), mark, run.get("url")))
' "$tip"
