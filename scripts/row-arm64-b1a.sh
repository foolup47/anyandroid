#!/usr/bin/env bash
# Rung B1, bundle B1a: the integer data-processing and branch groups, compared case by case against the
# oracle (docs/PLAN-M6.md section 4, docs/DECISIONS.md entries 164 and 165).
#
# The fixture is one blob of AArch64 code, assembled once. The oracle is Unicorn, which is QEMU's CPU core as a
# library, and the interpreter in crates/arm64 runs the same blob at the same addresses, so the two sides differ
# only in who executes the instructions. A case that traps in the interpreter fails the row even when the oracle
# would have produced the same registers, because a trap means the group is not covered.
#
# Coverage is a list of groups and not a case count: a case is named `case_<group>_<what>`, the row collects the
# group of every case it ran, prints them with an `(n of m)`, and fails when a group in the list has no case.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entry 589): a row that
# can only run where a host assembler exists never runs on the platform 6b's acceptance is measured on, and a committed blob
# that nothing pins is a file that can drift while every row downstream keeps passing against it. On a host with the
# assembler the row still assembles, and then requires the assembled bytes to match the pin - so the source and the committed
# bytes cannot disagree without this row saying so. Without the assembler it uses the committed bytes and says which half ran.
fixture=fixtures/arm64/b1a/prebuilt
if ! (cd "$fixture" && sha256sum -c pins.txt >/dev/null 2>&1); then
  echo "arm64 b1a: FAILED: the committed fixture does not match its pins in $fixture/pins.txt:"
  (cd "$fixture" && sha256sum -c pins.txt 2>&1 | grep -v ': OK$') || true
  exit 1
fi
echo "arm64 b1a: the committed fixture matches its pins: $(wc -l < "$fixture/pins.txt") file(s), $(sed -n '1s/ .*//p' "$fixture/pins.txt") for cases.text"
cd "$(dirname "$0")/.."
# This host keeps its LLVM in $HOME/llvm; CI installs clang and LLVM on the path instead.
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b1a
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi
if [ "$assembled" -eq 0 ]; then
  echo "arm64 b1a: no clang on this host, so the committed fixture is used as it is - the assembled half of this row did not run here"
fi

# The oracle, installed into the cold-run directory so a cold gate removes it with the other fetched inputs.
# The wheel is downloaded first and its digest printed, because the oracle comes from PyPI at run time and its
# identity is not a function of this tree: the log has to say which bytes judged the tests, not which version
# string was asked for. This is a print, not a check: a hash mismatch does not fail the row yet
# (docs/DECISIONS.md entry 165).
if [ "$assembled" -eq 1 ]; then
  . scripts/arm64-oracle.sh
  install_arm64_oracle "$work" "arm64 b1a"

  "$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/b1a/cases.s -o "$work/cases.o"
  python3 scripts/arm64-obj.py "$work/cases.o" "$work/cases.text" "$work/syms.txt"

  echo "arm64 b1a: fixture $(wc -c < "$work/cases.text") bytes of .text, assembled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
  # The source and the committed bytes have to agree, or one of them is describing a fixture the other is not.
  if ! cmp -s "$work/cases.text" "$fixture/cases.text"; then
    echo "arm64 b1a: FAILED: the assembled fixture differs from the committed bytes, so fixtures/arm64/b1a/cases.s and $fixture/cases.text describe different code"
    exit 1
  fi
  echo "arm64 b1a: the assembled .text is byte for byte the committed fixture"
  python3 scripts/arm64-oracle.py "$work/cases.text" 0x0 "$work/syms.txt" > "$work/oracle.txt"
  # And the committed oracle output has to be what the live oracle says now, or the golden file is a memory of a different
  # fixture rather than this one's answer.
  if ! cmp -s "$work/oracle.txt" "$fixture/oracle.txt"; then
    echo "arm64 b1a: FAILED: the live oracle's output differs from the committed golden, so the golden describes a different run"
    exit 1
  fi
  echo "arm64 b1a: the live oracle's output is byte for byte the committed golden"
else
  # No assembler and no oracle on this host: the interpreter runs the committed bytes and is compared with the golden the
  # oracle produced where the oracle exists. That comparison is the same one the Linux half makes, against a file instead of
  # a process - which is weaker in one way and stronger in another, and the entry says which.
  cp "$fixture/cases.text" "$work/cases.text"
  cp "$fixture/cases.syms" "$work/syms.txt"
  cp "$fixture/oracle.txt" "$work/oracle.txt"
  echo "arm64 b1a: running the committed fixture and comparing against the committed golden, because this host has no AArch64 assembler and no oracle"
fi
cargo run -q -p anyandroid-arm64 --example run -- "$work/cases.text" 0x0 "$work/syms.txt" > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b1a: a case trapped in the interpreter, so its group is not covered:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

required="bitfield branch dpimm dpreg fp fp32 ldstimm ldstlit ldstpair ldstreg simd smc"
groups=$(grep '^case_' "$work/ours.txt" | awk '{print $1}' | cut -d_ -f2 | sort -u | tr '\n' ' ')
missing=""
for g in $required; do
  case " $groups " in *" $g "*) ;; *) missing="$missing $g" ;; esac
done
echo "arm64 b1a: $(grep -c '^case_' "$work/ours.txt") cases, groups covered: $groups($(echo $groups | wc -w) of $(echo $required | wc -w))"
if [ -n "$missing" ]; then
  echo "arm64 b1a: no case covers:$missing"
  exit 1
fi

# Each case declares the columns it writes, and only those are compared, so a column a case does not write is
# not compared at all rather than compared as whatever the runner left there (docs/DECISIONS.md entry 248).
python3 scripts/case-columns.py fixtures/arm64/b1a/cases.s "$work/oracle.txt" "$work/ours.txt"

# The sentence that used to stand here was a fixed string that claimed more than the run did; the counters line
# printed by case-columns.py above is the row's statement now (docs/DECISIONS.md entry 251).
if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  :
else
  echo "arm64 b1a: the interpreter and the oracle disagree:"
  head -20 "$work/diff.txt"
  exit 1
fi
