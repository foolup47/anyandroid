#!/usr/bin/env bash
# The register-31 sweep: every form the builder covers, taken with each register field it could have set to 31, run
# through the interpreter and through the oracle (docs/DECISIONS.md entry 636).
#
# The fixture proves itself before any comparison is drawn from it: `case_proof` is a case whose results are read out of
# the stack pointer and out of the input table, so a misaligned SP, a setup step that did not run, or a register file that
# did not start from the table each show as a wrong field rather than as an engine disagreement. That check exists because
# this fixture has already produced three of those: a misaligned SP, an alignment that was 16-clean only by the luck of
# the case count, and a shared scratch address that made case_28 read a word an earlier case had stored.
#
# The comparison is followed by a permutation phase, because the interpreter builds a fresh machine per case and cannot
# see cross-case state while the oracle shares one address space and can: a cross-case dependency therefore presents as an
# engine disagreement every time, which is the wrong reading. Running the cases in the reverse order and requiring the same
# per-case results turns that into a plain fixture failure.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
#
# The trap alone was not enough on Windows, where this row died five cuts running with no line and no command: the failure
# sat somewhere `set -e` and the ERR trap cannot see, and a row that dies silently on a host nobody can open costs more
# attention than the thing it tests. So the row now carries its own trace: `set -x` writes to a file through a dedicated
# descriptor, and when the row fails the trap prints the last thirty lines of that file before it exits. The next red run
# on any host ships the trace in its own log, which is the evidence five cuts of static reasoning could not supply
# (docs/DECISIONS.md entry 653).
trace=${TMPDIR:-/tmp}/row-arm64-sp-sweep.$$.trace
# Where the trace would go and whether it can go there, printed before anything else: the create below falls back to
# /dev/null when it fails, and on a host where that happens the workflow's dump correctly finds nothing, which would read as
# "the row died before its header" rather than "the row could not write its own trace". One line, and it is the only thing
# that distinguishes those two answers if anyone comes back to this row (docs/DECISIONS.md entry 655).
if : > "$trace" 2>/dev/null; then
  echo "sp sweep: trace $trace, writable"
else
  echo "sp sweep: trace $trace, NOT writable, so the trace goes to /dev/null"
  trace=/dev/null
fi
# The row declines on Windows with a reason rather than failing there. Its next step after the comparison is the oracle
# install through scripts/arm64-oracle.sh, and row-arm64-oracle-failure.sh already declares that install the Linux rows' on
# a MINGW host, so this row cannot complete on Windows by construction. Seven cuts were spent finding that out, which is the
# cost of a row whose eligibility nobody had checked; the interpreter's Windows coverage is the fixture rows' work, not this
# row's (docs/DECISIONS.md entry 655).
. "$(dirname "$0")/platform.sh"
case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*)
    # The writability check above created the trace file, and the EXIT handler that removes it is installed below, so a
    # decline here would leave the file behind and the workflow's dump would report `trace files found: 1` on a green run.
    # The file is removed here rather than by moving the decline below the traps, because the decline should happen before
    # any of the row's work and a handler is not needed to say so (docs/DECISIONS.md entry 656).
    rm -f "$trace"
    echo "sp sweep: skipped, the oracle install this row drives is the Linux rows' and this host is $platform"
    exit 0
    ;;
esac
exec 9>>"$trace"
export BASH_XTRACEFD=9
traced=0
tail_of_trace() {
  echo "--- the last thirty trace lines from $trace ---" >&2
  tail -n 30 "$trace" >&2 || true
  echo "--- end of trace ---" >&2
}
on_err() {
  local status=$?
  set +x
  traced=1
  echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND} (raised by ERR)" >&2
  tail_of_trace
  return $status
}
# The backstop for the path that never raises ERR: a row that ends by `exit 1`, or by any route `set -e` and the ERR trap
# cannot see, would otherwise delete its trace and leave the log silent again - the sixth silent run with the trace already
# in the tree, looking exactly like a mechanism that failed when it was never asked. The flag says which trap fired, so the
# log distinguishes the two cases, and that difference is the finding (docs/DECISIONS.md entry 653).
on_exit() {
  local status=${1:-0}
  set +x
  if [ "$status" -ne 0 ] && [ "$traced" -eq 0 ]; then
    echo "FAILED with status $status and no ERR trap ran, so this failure did not raise ERR (raised by EXIT)" >&2
    tail_of_trace
  fi
  rm -f "$trace"
}
trap on_err ERR
# The status is captured in the trap string, before any other command runs: inside a function the `$?` a trap sees is the
# status of the last command the trap string ran, not the shell's, so `rm -rf` first would hand on_exit a zero and the
# backstop would stay silent on exactly the path it exists for.
trap 'rc=$?; on_exit "$rc"' EXIT
set -x
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
fixture=fixtures/arm64/sp-sweep

# FIXTURE_GEN_SOURCE=1 writes the source from the builder's table and stops: it is the step the regeneration needs when the
# table has grown and the committed source can no longer be reproduced, and it lives here because this row owns the one
# invocation of the generator, so the wrapper never has to know the generator's name (docs/DECISIONS.md entry 890).
if [ "${FIXTURE_GEN_SOURCE:-0}" = 1 ]; then
  python3 scripts/arm64-sp-sweep-gen.py crates/arm64/src/block.rs "$fixture/cases.s"
  echo "sp sweep: the source was generated from the builder's table by this run: $fixture/cases.s"
  exit 0
fi
work=$(mktemp -d)
# One EXIT handler, not two: bash keeps one, so a later `trap ... EXIT` REPLACES the earlier one. The first version of this
# header installed `trap on_exit EXIT` above and then this line replaced it, which made the EXIT backstop dead in the shipped
# row and left the trace file behind on a green run - the same defect class the tree already records in
# row-luanti-value-host.sh, made again here. The handler below runs both, in the order they are needed: the work directory
# first, then the backstop that prints the trace tail and removes the file (docs/DECISIONS.md entry 653).
trap 'rc=$?; rm -rf "$work"; on_exit "$rc"' EXIT
failures=0
fail() {
  echo "sp sweep: FAILED: $*"
  failures=$((failures + 1))
}
ok() {
  echo "sp sweep: ok: $*"
}
# The interpreter over one ordering of the cases. A trap is a result now: the interpreter prints its own TRAP line and exits
# non-zero because it saw one, and the oracle records the same case and carries on, so the comparison is where the two are
# held to account (docs/DECISIONS.md entry 903). What is not a result is a run that stopped before every case had a line, or
# one that wrote to stderr, which is where a panic goes - and a fault probe is exactly the change that would hide the second
# if the exit status alone were still the check.
run_ours() {  # run_ours <label> <out> <err> <syms>
  local label=$1 out=$2 err=$3 syms=$4 status=0 want got
  cargo run -q -p anyandroid-arm64 --example run -- --lanes "$work/cases.text" 0x0 "$syms" > "$out" 2> "$err" || status=$?
  want=$(grep -c '^case_' "$syms" || true)
  got=$(grep -c '^case_' "$out" || true)
  if [ "$got" -ne "$want" ]; then
    fail "the interpreter run ($label) exited $status after $got of $want case(s): last line \"$(tail -1 "$out" 2>/dev/null || true)\"; stderr tail: $(tail -1 "$err" 2>/dev/null || true)"
    return 1
  fi
  if [ -s "$err" ]; then
    fail "the interpreter wrote to stderr ($label), which is where a panic goes: $(tail -1 "$err")"
    return 1
  fi
  if [ "$status" -ne 0 ]; then
    ok "the interpreter ($label) exited $status with a line for all $want case(s), because $(grep -c TRAP "$out" || true) of them trapped and a trap is a result"
  fi
  return 0
}

# 1. The committed bytes are the bytes the pins describe. The regenerator's write run skips this and step 1b: it is
# replacing those bytes, so the pins describing the old ones are what it is about to rewrite, and reading them would red
# the one run that exists to change them (docs/DECISIONS.md entry 885).
if [ "${FIXTURE_REPRODUCE:-0}" = 1 ]; then
  echo "sp sweep: the pins and the source's digest are not read here, because this run is the regenerator's and rebuilds both"
elif (cd "$fixture/prebuilt" && sha256sum -c pins.txt > /dev/null 2> "$work/pins.err"); then
  ok "the committed fixture matches its pins: $(cut -d' ' -f1 "$fixture/prebuilt/pins.txt" | tr '\n' ' ')"
else
  cat "$work/pins.err"
  fail "the committed fixture does not match its pins, so nothing below describes the bytes in this tree"
fi

# 1b. The source's own digest is pinned beside the bytes, so a source that grew without the bytes being rebuilt reds on
# every host. The byte comparison in step 3 needs an AArch64 assembler and is NOT RUN where there is none, which is how the
# committed bytes drifted from their own source once already (docs/DECISIONS.md entry 687). A digest needs no assembler.
src_pin=$(sed -n 's/^\([0-9a-f]\{64\}\)  \.\.\/cases\.s$/\1/p' "$fixture/prebuilt/pins.txt")
src_now=$(sha256sum "$fixture/cases.s" | cut -d' ' -f1)
if [ "${FIXTURE_REPRODUCE:-0}" = 1 ]; then
  echo "sp sweep: the source's digest against the pinned one is not compared here, for the same reason: this run writes the bytes and the digest together"
elif [ -z "$src_pin" ]; then
  fail "pins.txt carries no digest for cases.s, so a source that changed without its bytes being rebuilt reds nowhere"
elif [ "$src_pin" = "$src_now" ]; then
  ok "the source's digest is pinned beside the bytes and matches: $src_now"
else
  fail "cases.s is $src_now and pins.txt pins $src_pin: the source changed and the committed bytes were not rebuilt from it"
fi

# 2. The generator generates what it claims: the committed source, regenerated from the builder's own form table.
if python3 scripts/arm64-sp-sweep-gen.py crates/arm64/src/block.rs "$work/gen.s" > "$work/gen.log" 2>&1; then
  sed 's/^/sp sweep: /' "$work/gen.log"
  if cmp -s "$work/gen.s" "$fixture/cases.s"; then
    ok "the generator reproduces the committed source byte for byte"
  else
    fail "the generator no longer reproduces $fixture/cases.s, so the committed cases and the builder's table disagree"
  fi
else
  cat "$work/gen.log"
  fail "the generator refused the builder's table"
fi

# 2b. The case set covers every (form, field) pair the builder's table implies, by name. A count is a number; a named
# set is a claim, and this is what stops a future filter from dropping the forms this sweep exists for while leaving a
# plausible count behind. The three pairs named below are the forms entry 634 is about, and they are required explicitly
# because a table change that stopped declaring them would otherwise remove them silently.
# Only after the generated source matched the committed one: a comparison that fails because the file was rewritten with
# different line endings makes every pair look absent, and a list of thirty missing cases for one missing byte points the
# reader at the wrong fault. The first failure names the first cause (docs/DECISIONS.md entry 638).
if [ ! -f "$work/gen.s" ] || ! cmp -s "$work/gen.s" "$fixture/cases.s"; then
  echo "sp sweep: the case set's coverage is not checked here, because the generator's output does not match the committed source above"
elif python3 scripts/arm64-sp-sweep-gen.py --pairs crates/arm64/src/block.rs > "$work/expected.txt" 2> "$work/pairs.err"; then
  # The label may be `Rd=Rn` as well as a field name: entry 934 adds one alias case per immediate form, where the
  # destination and the base are the same register, and its comment says so. The comparison asks only that every pair the
  # table implies is present, so an extra label is not a gap (docs/DECISIONS.md entry 934).
  grep -oE '// [a-z_0-9]* with [A-Za-z=]+ = 31' "$fixture/cases.s" | sed 's|^// ||; s| with | |; s| = 31$||' | sort > "$work/present.txt"
  # CR stripped on both sides as well as the generator writing LF: the comparison is between two text files, and a host
  # that rewrote either one would make every line differ for one byte rather than one pair being absent (entry 641).
  missing=$(comm -23 <(tr -d '\r' < "$work/expected.txt" | sort) <(tr -d '\r' < "$work/present.txt" | sort))
  if [ -n "$missing" ]; then
    fail "the case set is missing (form, field) pair(s) the builder's table implies, so the sweep no longer covers them:"
    printf '%s\n' "$missing" | sed 's/^/sp sweep:   /'
  else
    ok "the case set covers all $(wc -l < "$work/expected.txt" | tr -d ' ') (form, field) pair(s) the builder's table implies, by name"
  fi
  for pair in "add_reg Rn" "sub_reg Rn" "subs_reg Rn"; do
    if grep -qx "$pair" "$work/present.txt"; then
      ok "the case set contains $pair with the field set to 31"
    else
      fail "the case set has no case for $pair with the field set to 31, which is one of the forms entry 634 is about"
    fi
  done
else
  cat "$work/pairs.err"
  fail "the generator could not list the (form, field) pairs its table implies, so coverage cannot be required by name"
fi

# 3. The assembled bytes against the committed ones, where this host has an AArch64 assembler.
# The first version asked `command -v clang` and nothing else, and on this host the assembler sat at
# ~/llvm/usr/bin/clang the whole time: the row printed NOT RUN on a machine that had one, and the committed bytes drifted
# from their own source behind that line (docs/DECISIONS.md entry 687). So the search is a list, a candidate counts only if
# it runs, and a host with none prints the paths it searched rather than the thing it lacked.
cc=
cc_ld=
searched=()
# A candidate counts only if it can list an AArch64 target, which is the property this row needs and the one a `--version`
# does not show. The first version accepted `clang` on PATH whenever it answered `--version`, and a clang whose shared
# libraries were not on the loader path failed later at the assemble step, so the row printed NOT RUN for a host that had a
# working AArch64 assembler one directory away - and the bootstrap wrapper then redded on the write marker the assembler
# never reached (docs/DECISIONS.md entry 932).
for cand in "clang|" "$HOME/llvm/usr/bin/clang|$HOME/llvm/usr/lib/x86_64-linux-gnu" "clang-14|" "clang-15|" "clang-16|" "clang-17|"; do
  bin=${cand%%|*}
  lib=${cand#*|}
  searched+=("$bin")
  [ -n "$cc" ] && continue
  case "$bin" in
    */*) [ -x "$bin" ] || continue ;;
    *) command -v "$bin" > /dev/null 2>&1 || continue ;;
  esac
  for try in "$lib" "$HOME/llvm/usr/lib/x86_64-linux-gnu" ""; do
    # The target list is read into a variable rather than piped into `grep -q`: a reader that exits at the first match can
    # kill the writer with SIGPIPE, which is the shape the pipe-closure row refuses and the shape this row itself died of.
    if targets=$(LD_LIBRARY_PATH="$try${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" "$bin" --print-targets 2>/dev/null) &&
       grep -qi aarch64 <<< "$targets"; then
      cc=$bin
      cc_ld=$try
      break
    fi
  done
done
[ -n "$cc" ] && [ -n "$cc_ld" ] && export LD_LIBRARY_PATH="$cc_ld${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
[ -n "$cc" ] && echo "sp sweep: assembler $cc${cc_ld:+ with libraries in $cc_ld}"
if [ -n "$cc" ] && "$cc" --target=aarch64-linux-gnu -c "$fixture/cases.s" -o "$work/cases.o" 2> "$work/cc.err"; then
  python3 scripts/arm64-obj.py "$work/cases.o" "$work/built.text" "$work/built.syms"
  # A fixture is regenerated by the row that checks it, so its bytes and its golden cannot come from anywhere else:
  # FIXTURE_WRITE=1 writes what this run assembled into the fixture directory, and the oracle below then runs over those
  # bytes. Without the flag nothing is written and this row is a check (docs/DECISIONS.md entries 687 and 885).
  if [ "${FIXTURE_WRITE:-0}" = 1 ]; then
    cp "$work/built.text" "$fixture/prebuilt/cases.text"
    cp "$work/built.syms" "$fixture/prebuilt/cases.syms"
    echo "sp sweep: the fixture's bytes were written from this run: $fixture/prebuilt/cases.text and $fixture/prebuilt/cases.syms"
  fi
  if cmp -s "$work/built.text" "$fixture/prebuilt/cases.text"; then
    ok "assembled .text against the committed bytes: RAN and equal"
  else
    fail "assembled .text differs from the committed bytes, so the committed source and the committed bytes describe different code"
  fi
else
  echo "sp sweep: assembled .text against the committed bytes: NOT RUN, no AArch64 assembler among: $(printf '%s ' "${searched[@]}")"
fi

cp "$fixture/prebuilt/cases.text" "$work/cases.text"
cp "$fixture/prebuilt/cases.syms" "$work/cases.syms"

# 4. The interpreter over the committed bytes. A case that traps is a case that ran and reported, not a case that ran away:
# the fault probe added in entry 903 traps on purpose, and the oracle records it the same way.
run_ours "in the committed order" "$work/ours.txt" "$work/ours.err" "$work/cases.syms" || true

# 5. The oracle, and the two engines against each other.
. scripts/arm64-oracle.sh
if install_arm64_oracle "$work/py" "sp sweep" > "$work/oracle-install.log" 2>&1; then
  PYTHONPATH="$work/py${PYTHONPATH:+:$PYTHONPATH}" python3 scripts/arm64-oracle.py --lanes "$work/cases.text" 0x0 "$work/cases.syms" > "$work/oracle.txt"
else
  tail -5 "$work/oracle-install.log"
  fail "the oracle could not be installed, so nothing was compared"
fi
if [ "${FIXTURE_WRITE:-0}" = 1 ] && [ -s "$work/oracle.txt" ]; then
  cp "$work/oracle.txt" "$fixture/prebuilt/oracle.txt"
  echo "sp sweep: the golden was written from this run: $fixture/prebuilt/oracle.txt"
fi

if [ -s "$work/oracle.txt" ]; then
  # The fixture proving itself, printed by both engines before any comparison is drawn from the other cases.
  for side in oracle ours; do
    line=$(grep '^case_proof ' "$work/$side.txt" || true)
    if [ -z "$line" ]; then
      fail "$side printed no case_proof line, so the fixture did not prove itself there"
      continue
    fi
    echo "sp sweep: the fixture proving itself, $side: $line"
    echo "$line" | awk '
      { sp = $2; x7 = $9; nzcv = $10 }
      sp != "0000000000000100" { printf "sp sweep: FAILED: case_proof left SP - scratch = %s and the case intends 0000000000000100\n", sp; bad = 1 }
      x7 != "0000000000000000" { printf "sp sweep: FAILED: case_proof left SP & 15 = %s and the case intends 0, so the stack pointer is not 16-byte aligned\n", x7; bad = 1 }
      nzcv != "nzcv=0" { printf "sp sweep: FAILED: case_proof left %s and the case intends nzcv=0\n", nzcv; bad = 1 }
      $3 != "0000000000000010" || $4 != "0000000000000018" || $5 != "0000000000000020" || $6 != "0000000000000028" || $7 != "0000000000000030" || $8 != "0000000000000038" {
        printf "sp sweep: FAILED: case_proof did not return the input table in x1..x6, so the setup step did not run\n"; bad = 1 }
      END { exit bad ? 1 : 0 }' || failures=$((failures + 1))
  done

  cases=$(grep -c '^case_' "$work/oracle.txt" || true)
  # A fault line is compared by its kind and not by its detail: the interpreter reports the pc, address and width it
  # refused, and the oracle reports an errno, so the two can agree that a case faulted and never agree on the words after
  # the word `fault` (docs/DECISIONS.md entry 903). Everything else is compared byte for byte, lanes and fpsr included.
  for side in oracle ours; do
    sed -E 's/^(case_[A-Za-z0-9_]+ TRAP [a-z]+).*/\1/' "$work/$side.txt" > "$work/$side.cmp"
  done
  if diff -u "$work/oracle.cmp" "$work/ours.cmp" > "$work/diff.txt"; then
    ok "the interpreter and the oracle agree on all $cases case(s), the proof case and the fault case among them"
  else
    fail "the interpreter and the oracle disagree, so a form is not read the same way by both:"
    # `grep ... | head -10` dies of SIGPIPE under `pipefail` once the diff names more than ten cases, and the ERR trap then
    # reports the row as a crash rather than as the disagreement it printed. `-m10` stops grep itself, so nothing closes a
    # pipe under it (docs/DECISIONS.md entry 932).
    grep -m10 '^[+-]case_' "$work/diff.txt"
  fi
  # The fault path is proved rather than described: `case_fault` reads an address neither runner maps, so both have to
  # record a fault. A run where both engines happened to succeed would otherwise pass the comparison above without the
  # path having run at all (docs/DECISIONS.md entry 903).
  for side in oracle ours; do
    line=$(grep '^case_fault ' "$work/$side.cmp" || true)
    if [ -z "$line" ]; then
      fail "$side printed no case_fault line, so the fault path was not exercised there"
    elif [ "$line" = "case_fault TRAP fault" ]; then
      ok "$side recorded the unmapped read as a fault and carried on to the next case"
    else
      fail "$side recorded \"$line\" for the unmapped read, and a fault was intended"
    fi
  done

  # 6. The permutation phase: the same cases in the reverse order, required to leave the same per-case results.
  awk '{ a[NR] = $0 } END { for (i = NR; i > 0; i--) print a[i] }' "$work/cases.syms" > "$work/reversed.syms"
  run_ours "in the reversed order" "$work/ours-rev.txt" "$work/ours-rev.err" "$work/reversed.syms" || true
  PYTHONPATH="$work/py${PYTHONPATH:+:$PYTHONPATH}" python3 scripts/arm64-oracle.py --lanes "$work/cases.text" 0x0 "$work/reversed.syms" > "$work/oracle-rev.txt"
  for side in oracle ours; do
    sort "$work/$side.txt" > "$work/$side.sorted"
    sort "$work/$side-rev.txt" > "$work/$side-rev.sorted"
    if cmp -s "$work/$side.sorted" "$work/$side-rev.sorted"; then
      ok "$side's per-case results are the same with the cases in the reverse order, so the fixture is not measuring the order"
    else
      fail "$side's results change with the order the cases run in, so a case is reading another case's state:"
      diff "$work/$side.sorted" "$work/$side-rev.sorted" | grep '^[<>]' | head -6
    fi
  done

  # 6b. The same cases in a fixed permutation, so a case that reads another case's state reds even when the reverse
  # order happens to agree: a fixed permutation rather than a seed, because a check that changes between runs cannot be
  # reproduced from a log (docs/DECISIONS.md entry 672).
  python3 - "$work/cases.syms" "$work/shuffled.syms" <<'PYSHUF'
import random, sys
lines = [l for l in open(sys.argv[1], encoding="utf-8").read().splitlines() if l.strip()]
random.Random(672).shuffle(lines)
open(sys.argv[2], "w", encoding="utf-8").write("\n".join(lines) + "\n")
PYSHUF
  run_ours "in the shuffled order" "$work/ours-shuf.txt" "$work/ours-shuf.err" "$work/shuffled.syms" || true
  PYTHONPATH="$work/py${PYTHONPATH:+:$PYTHONPATH}" python3 scripts/arm64-oracle.py --lanes "$work/cases.text" 0x0 "$work/shuffled.syms" > "$work/oracle-shuf.txt"
  for side in oracle ours; do
    sort "$work/$side-shuf.txt" > "$work/$side-shuf.sorted"
    if cmp -s "$work/$side.sorted" "$work/$side-shuf.sorted"; then
      ok "$side's per-case results are the same under the fixed permutation, so no case reads another case's state"
    else
      fail "$side's results change under the fixed permutation, so a case is reading another case's state:"
      diff "$work/$side.sorted" "$work/$side-shuf.sorted" | grep '^[<>]' | head -6
    fi
  done
fi

if [ "$failures" -ne 0 ]; then
  echo "sp sweep: verdict - $failures check(s) failed"
  exit 1
fi
echo "sp sweep: verdict - the sweep ran, the fixture proved itself, and both engines agree in both orders"
