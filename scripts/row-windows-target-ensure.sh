#!/usr/bin/env bash
# The helper that installs the Windows target says only what it measured (docs/DECISIONS.md entry 483).
#
# The defect: `ensure_windows_target` printed "installed ... and the check below runs against it" whenever `rustup target
# add` exited 0. A rustup that exits 0 and installs nothing makes that sentence false, and sentences are what entries
# quote. It is not a false green - the cargo call after it fails - but the row that installs the target has to report the
# install, so it re-reads `rustup target list --installed` and fails when the name is still not there.
#
# Three rustups are stood in front of the helper: one that lies (add exits 0, the list stays empty), one that installs
# (add records the name and the list then holds it), and the host's own. The lying one has to be refused with the message
# that says what was measured, and a copy of the helper with the re-read removed has to accept it, which is what proves the
# re-read is what refuses it.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "windows target ensure: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
target=x86_64-pc-windows-msvc

# A rustup that exits 0 and installs nothing.
mkdir -p "$work/lying/bin"
cat > "$work/lying/bin/rustup" <<INNER
#!/bin/bash
case "\$*" in
  "target list --installed") exit 0;;
  "target add $target") echo "info: downloading component rust-std"; exit 0;;
esac
exit 0
INNER
# A rustup that installs: the name appears in the list once add has run.
mkdir -p "$work/honest/bin"
cat > "$work/honest/bin/rustup" <<INNER
#!/bin/bash
case "\$*" in
  "target list --installed")
    if [ -f "$work/honest/installed" ]; then echo "$target"; fi
    exit 0;;
  "target add $target") touch "$work/honest/installed"; exit 0;;
esac
exit 0
INNER
chmod +x "$work/lying/bin/rustup" "$work/honest/bin/rustup"

harness() {
  local fake=$1 helper=$2
  PATH="$fake/bin:$PATH" bash -c '. "'"$helper"'"; ensure_windows_target "harness"'
}

# 1. The host's own rustup: the helper either finds the target or installs it, and says which.
if ! command -v rustup >/dev/null 2>&1; then
  echo "windows target ensure: skip - no rustup on this host, so the helper was not run against a real one"
else
  out=$(bash -c '. scripts/windows-target.sh; ensure_windows_target "harness"') || true
  if grep -qE 'harness: (x86_64-pc-windows-msvc was already installed on this host, so this row installed nothing|installed x86_64-pc-windows-msvc, and the check below runs against it)' <<<"$out"; then
    echo "windows target ensure: the host's own rustup answered the helper: $(grep '^harness:' <<<"$out" | tail -1)"
  else
    fail "the host's own rustup produced no line the helper is supposed to print, so this row measured nothing: $out"
  fi
fi

# 2. A rustup that exits 0 and installs nothing has to be refused, and the refusal has to say what was measured.
if out=$(harness "$work/lying" "$PWD/scripts/windows-target.sh"); then
  fail "the helper accepted a rustup whose add exits 0 and installs nothing, so its installed line can be false"
else
  if grep -q 'still not in rustup target list --installed' <<<"$out"; then
    echo "windows target ensure: a rustup that exits 0 and installs nothing was refused with the list as the reason"
  else
    fail "the helper refused the lying rustup but not for the reason this row checks: $out"
  fi
fi

# 3. A rustup that installs is accepted, so the helper is not refusing every add.
if out=$(harness "$work/honest" "$PWD/scripts/windows-target.sh"); then
  if grep -q 'installed x86_64-pc-windows-msvc, and the check below runs against it' <<<"$out"; then
    echo "windows target ensure: a rustup that does install the target was accepted, and the helper said it installed it"
  else
    fail "the helper accepted the honest rustup without saying it installed anything: $out"
  fi
else
  fail "the helper refused a rustup that does install the target, so it would refuse a good install"
fi

# 4. The mutation: the same helper with the re-read removed accepts the lying rustup, which is what proves the re-read is
#    the check and not something else in the helper.
python3 - "$PWD/scripts/windows-target.sh" "$work/no-reread.sh" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
start = text.index("  # rustup's exit status is not the fact.")
end = text.index('  echo "$who: installed $target, and the check below runs against it"')
open(dst, "w", encoding="utf-8").write(text[:start] + text[end:])
INNER
if out=$(harness "$work/lying" "$work/no-reread.sh"); then
  echo "windows target ensure: mutation - with the re-read removed the same lying rustup is accepted, so the re-read is what refuses it"
else
  fail "a helper with the re-read removed still refused the lying rustup, so the refusal does not come from the re-read"
fi

if [ "$failures" -ne 0 ]; then
  echo "windows target ensure: verdict - $failures check(s) failed"
  exit 1
fi
echo "windows target ensure: the helper installs the target, reports what it measured, and refuses a rustup that exits 0 without installing"
