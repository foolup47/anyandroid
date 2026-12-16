#!/usr/bin/env bash
# The arm64 rows' oracle, installed once and reported loudly when it cannot be (docs/DECISIONS.md entries 487, 488).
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
# Why the check is not `import unicorn` (entry 488): that import succeeds against an empty `unicorn` directory, because a
# directory with no `__init__.py` is a namespace package - the `unknown location` in the failure above - so the helper
# passed on the exact state that killed every row, and the same check guarded the already-installed shortcut, so a cached
# broken install was never repaired. It also succeeds on a host that has unicorn installed for the interpreter, by
# finding *that* copy instead of the one this row installed. So the test is what the rows need - `from unicorn import Uc`
# and a version - found in the directory this helper installed into, and nothing else counts as present.
#
#   . scripts/arm64-oracle.sh
#   install_arm64_oracle "<work dir>" "<row's name>"
set -euo pipefail

# Whether the install at $1 is one the rows can use; $2 is where python's own words go.
oracle_usable() {
  local target=$1 err=$2
  PYTHONPATH="$target${PYTHONPATH:+:$PYTHONPATH}" python3 - "$target" 2>"$err" <<'PY'
import os
import sys

target = os.path.realpath(sys.argv[1])
try:
    from unicorn import Uc  # noqa: F401 - the import the rows make, and the one an empty directory fails
except Exception as error:  # noqa: BLE001 - any failure here is a failure of the install
    sys.stderr.write("%s: %s\n" % (type(error).__name__, error))
    sys.exit(1)
import unicorn

where = getattr(unicorn, "__file__", None)
if not where:
    sys.stderr.write("unicorn at %s is a namespace package with no __init__.py\n" % target)
    sys.exit(1)
if not os.path.realpath(where).startswith(target + os.sep):
    sys.stderr.write("the unicorn this interpreter found is %s, not the one installed at %s\n" % (where, target))
    sys.exit(1)
if not getattr(unicorn, "__version__", ""):
    sys.stderr.write("unicorn at %s reports no version\n" % where)
    sys.exit(1)
sys.exit(0)
PY
}

install_arm64_oracle() {
  local work=$1 who=$2 out rc already=0
  mkdir -p "$work/wheel"
  if [ -d "$work/py/unicorn" ]; then
    if oracle_usable "$work/py" "$work/import.err"; then
      echo "$who: the oracle is already installed at $work/py"
      already=1
    else
      echo "$who: the oracle at $work/py is present but not usable, and this is what python said:"
      sed 's/^/  python: /' "$work/import.err" | tail -10
      echo "$who: so it is being replaced rather than used"
    fi
  fi
  if [ "$already" -eq 0 ]; then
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
  if ! oracle_usable "$work/py" "$work/import.err"; then
    echo "$who: the oracle is present at $work/py but not usable, so this row measured nothing:"
    sed 's/^/  python: /' "$work/import.err" | tail -10
    exit 1
  fi
  local wheel
  # No wheel is a state the helper can be in - a cached install fetches none - so a missing one is not a failure here.
  wheel=$(ls "$work"/wheel/unicorn-*.whl 2>/dev/null | head -1) || true
  if [ -n "$wheel" ]; then
    echo "$who: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
  else
    echo "$who: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
  fi
}
