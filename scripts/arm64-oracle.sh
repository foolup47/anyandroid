#!/usr/bin/env bash
# The arm64 rows' oracle, installed once and reported loudly when it cannot be (docs/DECISIONS.md entry 487).
#
# Sourced by every `row-arm64-*.sh`. The oracle is Unicorn from PyPI, installed at run time into the row's own work
# directory, so its identity is not a function of this tree and the log has to say which bytes judged the tests.
#
# Why this exists as a helper: on e23af32 the install failed in every arm64 row and the rows died in 30 ms with exit 2 and
# no output at all - `pip` printed nothing anywhere in the log, and the failure surfaced later as
# `ImportError: cannot import name 'Uc' from 'unicorn' (unknown location)`, which is what a half-written `--target`
# install leaves behind. A fixture row that installs a dependency at run time has to print what the install said
# (docs/DECISIONS.md entry 487).
#
#   . scripts/arm64-oracle.sh
#   install_arm64_oracle "<work dir>" "<row's name>"
set -euo pipefail

install_arm64_oracle() {
  local work=$1 who=$2 out rc
  mkdir -p "$work/wheel"
  if [ -d "$work/py/unicorn" ] && python3 -c 'import unicorn' 2>/dev/null; then
    echo "$who: the oracle is already installed at $work/py"
  else
    rm -rf "$work/py"
    set +e
    out=$(python3 -m pip download --disable-pip-version-check --no-input --no-deps --dest "$work/wheel" \
      unicorn==2.0.1.post1 2>&1)
    rc=$?
    if [ "$rc" -eq 0 ]; then
      out=$(python3 -m pip install --disable-pip-version-check --no-input --no-index \
        --find-links "$work/wheel" --target "$work/py" unicorn==2.0.1.post1 2>&1)
      rc=$?
    fi
    set -e
    if [ "$rc" -ne 0 ]; then
      echo "$who: the oracle install failed with status $rc, and this is everything pip said:"
      printf '%s\n' "$out" | sed 's/^/  pip: /' | tail -25
      echo "$who: without the oracle there is nothing to compare against, so this row measured nothing"
      exit 1
    fi
    echo "$who: the oracle installed into $work/py"
  fi
  export PYTHONPATH="$work/py:${PYTHONPATH:-}"
  if ! python3 -c 'import unicorn' 2>"$work/import.err"; then
    echo "$who: the oracle is installed but does not import, and this is what python said:"
    sed 's/^/  python: /' "$work/import.err" | tail -10
    exit 1
  fi
  local wheel
  wheel=$(ls "$work"/wheel/unicorn-*.whl 2>/dev/null | head -1)
  if [ -n "$wheel" ]; then
    echo "$who: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
  else
    echo "$who: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
  fi
}
