#!/usr/bin/env bash
# Every script under scripts/ parses (docs/DECISIONS.md entry 99).
#
# Why this row exists: entry 98 put scripts/ci-log.sh into CI with an apostrophe inside a ${...:?} message,
# which ended bash's parse of the parameter expansion, so the fixture job died at that step in 8 seconds
# before a single row ran. Nothing anywhere asked whether a row script parses, so CI was again the first
# thing to notice. Every script under scripts/, recursively, so the class has no exceptions: a helper in
# scripts/dev/ is as capable of stopping a job as a row. One line per file; a failure prints the file and the
# parser's own message, and the row fails.
set -euo pipefail
cd "$(dirname "$0")/.."
shopt -s globstar nullglob
status=0
shell_files=(scripts/**/*.sh)
python_files=(scripts/**/*.py)
for file in "${shell_files[@]}"; do
  if output=$(bash -n "$file" 2>&1); then
    echo "syntax: $file: parses"
  else
    echo "syntax: $file: does not parse:"
    echo "$output"
    status=1
  fi
done
# Python is parsed without being imported, and without writing a __pycache__ into the tree: the tree is
# compared by tracked-file count, and a stray cache directory would read as a dirty tree.
for file in "${python_files[@]}"; do
  if output=$(PYTHONDONTWRITEBYTECODE=1 python3 -c 'import ast, sys; ast.parse(open(sys.argv[1], encoding="utf-8").read(), sys.argv[1])' "$file" 2>&1); then
    echo "syntax: $file: parses"
  else
    echo "syntax: $file: does not parse:"
    echo "$output"
    status=1
  fi
done
# The gate names a fixed list of scripts; this fails when one of those names is not in the tree, so the gate and
# the scripts it claims to run cannot drift apart (docs/DECISIONS.md entry 258).
python3 scripts/script-set-check.py || status=1

if [ "$status" -eq 0 ]; then
  echo "syntax: ${#shell_files[@]} shell scripts and ${#python_files[@]} python scripts under scripts/, all parse"
else
  echo "syntax: ${#shell_files[@]} shell scripts and ${#python_files[@]} python scripts under scripts/, at least one does not parse"
fi
exit "$status"
