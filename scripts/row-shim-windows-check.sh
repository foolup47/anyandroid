#!/usr/bin/env bash
# The shim compiled for the target that faults, on a host that does not run it.
#
# Why this exists (docs/DECISIONS.md entry 858): two defects in one night were invisible to every row on this host because
# they lived behind `cfg(target_os = "windows")`. `module_base_for`'s Windows branch did not compile, and `VirtualQuery` was
# declared twice with different signatures - once taking a pointer, once a `usize`. `cargo clippy --all-targets` on the
# Windows job failed on the second; nothing here could see either, because every local row builds the Linux cfg. Compiling
# the other cfg costs seconds and catches the class.
#
# What it does: checks the shim crate for `x86_64-pc-windows-msvc`, and separately requires that `VirtualQuery` is declared
# exactly once in the crate's sources - a second declaration is what the compiler refused, and counting them names the
# defect even on a host whose toolchain cannot build the target at all.
#
# Proved able to fail: with the target installed the check is the compiler's; the declaration count is mutated in memory
# (a second declaration is injected into a copy of the source) and the count must catch it.
set -uo pipefail
# The toolchain is not on a bare PATH on every host that runs this: the gate's other rows find cargo the same way.
PATH="$HOME/.cargo/bin:$PATH"
export PATH
failures=0
compiled=0
fail() { echo "shim windows check: FAILED: $1"; failures=$((failures + 1)); }
ok() { echo "shim windows check: $1"; }

# The target is installed the way every other row that compiles for it does: the shared helper is sourced rather than a
# second convention invented here, it installs idempotently, and it names the path it took. A host that genuinely cannot
# have the target prints NOT RUN with that reason instead of a red saying the shim does not compile, which is what this row
# said on a host that had rustup and no target (docs/DECISIONS.md entry 858).
target=x86_64-pc-windows-msvc
. scripts/windows-target.sh
if ensure_windows_target "shim windows check"; then
  # Clippy rather than check, with warnings as errors, because `cargo check` does not fail on lints: the redeclaration this
  # row exists for is a clippy lint, and a check-only compile would have passed it (docs/DECISIONS.md entry 858).
  if cargo clippy -q -p anyandroid-shim --target "$target" -- -D warnings 2> /tmp/shim-windows-check.$$.err; then
    ok "the shim type-checks for $target with warnings as errors, so the Windows cfg is checked without a Windows run"
    compiled=1
    rm -f /tmp/shim-windows-check.$$.err
  else
    sed 's/^/shim windows check:   /' /tmp/shim-windows-check.$$.err
    fail "the shim does not type-check for $target, and the compiler's own words are above"
    rm -f /tmp/shim-windows-check.$$.err
  fi
else
  ok "NOT RUN: this host cannot install $target, so the Windows cfg is not compiled here (the reason is above)"
fi

# The count, which does not need the target: one declaration of `VirtualQuery` in the crate.
python3 - <<'PY' || failures=$((failures + 1))
import pathlib
import sys

sources = {p.name: p.read_text(encoding="utf-8") for p in sorted(pathlib.Path("crates/shim/src").glob("*.rs"))}
declarations = [(name, text.count("fn VirtualQuery(")) for name, text in sources.items()]
total = sum(count for _, count in declarations)
if total != 1:
    for name, count in declarations:
        if count:
            print("shim windows check: FAILED: %s declares VirtualQuery %d time(s), and one symbol has one signature" % (name, count))
    print("shim windows check: FAILED: %d declaration(s) of VirtualQuery in the crate, and the Windows build refuses two" % total)
    sys.exit(1)
# Proved able to fail on the live source: a second declaration is injected into a copy and the count must catch it.
name = next(name for name, count in declarations if count == 1)
mutated = sources[name] + '\nextern "system" { fn VirtualQuery(a: usize) -> usize; }\n'
if mutated.count("fn VirtualQuery(") == 1:
    print("shim windows check: FAILED: the injection did not produce a second declaration, so this check proves nothing")
    sys.exit(1)
print("shim windows check: VirtualQuery is declared once, and a second declaration is caught by the same count")
PY

if [ "$failures" -ne 0 ]; then
  echo "shim windows check: verdict - $failures check(s) failed"
  exit 1
fi
if [ "$compiled" -eq 1 ]; then
  echo "shim windows check: verdict - the Windows cfg compiles here and the symbol is declared once"
else
  echo "shim windows check: verdict - the symbol is declared once, and the compile half did not run on this host (its reason is above)"
fi
