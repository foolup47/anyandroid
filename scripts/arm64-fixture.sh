# The committed-fixture path for an ARM64 rung, in one place so the rows cannot drift apart (docs/DECISIONS.md entries 589,
# 590 and 591).
#
# A rung's fixture is committed as bytes under fixtures/arm64/<rung>/prebuilt with a pins.txt beside them. Every row that uses
# this file makes two kinds of assertion, and both are printed only after they have run:
#
#   * portable - the interpreter executes the committed bytes and agrees with the committed golden case by case. Runs on every
#     platform, and it is the assertion 6b needs on the platform the acceptance is measured on.
#   * provenance - the assembled .text is byte for byte the committed bytes, and the live oracle's output is byte for byte the
#     golden. Runs wherever an AArch64 assembler and the oracle exist, and says NOT RUN with the reason elsewhere.
#
# Nothing here prints a state before the thing it describes has happened: a line that says RAN before the call that dies is a
# line a reader trusts for the wrong reason (entry 591).

# fixture_pins <dir>: verify the pins and print which bytes they describe. Exits 1 on a mismatch.
fixture_pins() {
  local dir=$1
  if [ ! -f "$dir/pins.txt" ]; then
    echo "FAILED: $dir holds committed fixture bytes and no pins.txt, so nothing says which bytes these are"
    return 1
  fi
  if ! (cd "$dir" && sha256sum -c pins.txt >/dev/null 2>&1); then
    echo "FAILED: the committed fixture does not match its pins: $( (cd "$dir" && sha256sum -c pins.txt 2>&1 | grep -v ': OK$' | tr '\n' ' ') )"
    return 1
  fi
  echo "$(wc -l < "$dir/pins.txt") file(s) match their pins, $(sed -n '1s/ .*//p' "$dir/pins.txt") for the text"
}

# fixture_stage <dir> <work>: copy the committed bytes into the work directory, so the interpreter reads exactly the pinned
# bytes and the golden beside them.
fixture_stage() {
  local dir=$1 work=$2
  cp "$dir/cases.text" "$work/cases.text"
  cp "$dir/cases.syms" "$work/syms.txt"
  # A fixture with no oracle has no golden: the stage copies one where there is one and removes a leftover where there is
  # not, so a rung without an oracle never reads an earlier run's (docs/DECISIONS.md entry 612).
  if [ -f "$dir/oracle.txt" ]; then cp "$dir/oracle.txt" "$work/oracle.txt"; else rm -f "$work/oracle.txt"; fi
  # A rung whose fixture is two modules stages both; one that is a single module removes what an earlier run of a two-module
  # rung left, so a leftover pair is never read as this fixture's second half (docs/DECISIONS.md entry 610).
  if [ -f "$dir/cases2.text" ]; then
    cp "$dir/cases2.text" "$work/cases2.text"
    cp "$dir/cases2.syms" "$work/syms2.txt"
    if [ -f "$dir/oracle2.txt" ]; then cp "$dir/oracle2.txt" "$work/oracle2.txt"; else rm -f "$work/oracle2.txt"; fi
  else
    rm -f "$work/cases2.text" "$work/syms2.txt" "$work/oracle2.txt"
  fi
}

# fixture_provenance <dir> <work> <cc> <source>: assemble the source, require the assembled .text to be the committed bytes,
# run the live oracle and require its output to be the golden. The assembler's extra arguments come from the caller's
# FIXTURE_CC_ARGS array and the oracle's from FIXTURE_ORACLE_ARGS, because the two take different flags for the same rung.
# Each result is printed after it is known.
#
# Three things a rung can name, because a golden re-derived by a different program is not the same assertion (docs/DECISIONS.md
# entries 606 and 607):
#   FIXTURE_OBJ_SCRIPT  the program that turns the object into the bytes and the symbols, default scripts/arm64-obj.py. A rung
#                       whose object still carries relocations - a TLS offset, a `bl` - names the script that applies them, the
#                       same one the committed bytes came from, or the comparison would be against an unrelocated section.
#   FIXTURE_OBJ_ARGS    that program's own arguments, inserted between the object and the two output paths, because
#                       arm64-tlsdesc.py takes a module id and three addresses there and arm64-tlsgd.py a resolver address.
#   FIXTURE_ORACLE_RUNS the trailing arguments, one oracle invocation each, concatenated in order. A rung whose golden is
#                       several seeds' output says so here instead of the count living only on a command line.
fixture_provenance() {
  local dir=$1 work=$2 cc=$3 src=$4 extractor i runs host_id recorded
  local -a invocations call
  local compile=1
  # The row reads the committed fixture and compares its source's digest; it does not rebuild what it checks. A row that
  # rebuilds cannot report that the committed fixture is older than its source, because it never reads the committed one, and
  # the rebuild was what pushed a gate chunk past its call limit on 2026-12-23 (docs/DECISIONS.md entry 716). The assembly,
  # the extraction and the golden comparison are the regenerator's, which is scripts/arm64-fixture-regen.sh and is the only
  # thing that writes; it asks for them with FIXTURE_REPRODUCE=1.
  if [ "${FIXTURE_REPRODUCE:-0}" != 1 ] && grep -q "  \.\./cases\.s\$" "$dir/pins.txt" 2>/dev/null; then
    if ! ( cd "$dir" && sha256sum -c --quiet pins.txt >/dev/null 2>&1 ); then
      echo "FAILED: the committed fixture's bytes, its golden or its source's bytes do not match pins.txt - a changed byte in any of the three reds here and a touched file does not, because this compares bytes and not timestamps; regenerate it with scripts/arm64-fixture-regen.sh"
      return 1
    fi
    echo "the committed fixture is current: pins.txt holds its bytes, its golden and its source's digest, and all of them match"
    return 0
  fi
  extractor=${FIXTURE_OBJ_SCRIPT:-scripts/arm64-obj.py}
  # A file left over from an earlier run is not this run's evidence: the extractor's own words are removed before the compile
  # decision, so a row that prints them prints what this run produced (docs/DECISIONS.md entry 609).
  rm -f "$work/extract.txt" "$work/extract2.txt" "$work/asm.text" "$work/asm.syms" "$work/asm2.text" "$work/asm2.syms"
  # A fixture whose bytes are compiled rather than assembled carries the identity of the compiler that produced them, because
  # two clang versions do not emit the same code for the same source and a byte comparison across them compares two different
  # programs (docs/DECISIONS.md entry 609). Where the host's compiler is not the recorded one, the byte assertion is named NOT
  # RUN with both identities - not skipped in silence and not failed, since a different compiler is not a defect - and the
  # oracle half below still runs, over the committed bytes, saying nothing about this host's compiler.
  if [ -f "$dir/compiler.txt" ]; then
    recorded=$(head -1 "$dir/compiler.txt")
    host_id=$("$cc" --version 2>/dev/null | sed -n 's/.*\(clang version [^ ]*\).*/\1/p' | head -1)
    host_id=${host_id:-a compiler whose version could not be read}
    if [ "$host_id" != "$recorded" ]; then
      compile=0
      echo "assembled .text against the committed bytes: NOT RUN, the committed bytes came from \"$recorded\" and this host's compiler is \"$host_id\""
    fi
  fi
  if [ "$compile" -eq 1 ]; then
    "$cc" --target=aarch64-linux-gnu -I fixtures/arm64 ${FIXTURE_CC_ARGS[@]+"${FIXTURE_CC_ARGS[@]}"} -c "$src" -o "$work/cases.o"
    python3 "$extractor" "$work/cases.o" ${FIXTURE_OBJ_ARGS[@]+"${FIXTURE_OBJ_ARGS[@]}"} "$work/asm.text" "$work/asm.syms" > "$work/extract.txt"
    # An extractor that resolves relocations says which ones it patched, and those lines are the row's to assert on; the plain
    # extractor copies a section and says nothing, so this line appears only where there is something to say.
    if [ -s "$work/extract.txt" ]; then
      echo "the bytes came from $(basename "$extractor"), which reported $(wc -l < "$work/extract.txt") line(s) of its own"
    fi
    # The exclusion of compiler temporaries is checked where the names exist: an extractor that dropped nothing on a
    # fixture whose object has locals is an extractor that stopped excluding, and one that dropped a real symbol would
    # show up as a missing name in the comparison below rather than as a silent pass (docs/DECISIONS.md entry 642).
    excluded=$(sed -n 's/.* \([0-9][0-9]*\) compiler temporar.*/\1/p' "$work/extract.txt" | head -1)
    if [ -n "$excluded" ] && [ "$excluded" -eq 0 ]; then
      echo "FAILED: $extractor excluded no compiler temporaries on a fixture whose object has them, so the exclusion stopped applying"
      return 1
    fi
    # The count is not the check. An extractor reports whether its exclusion partitioned the names it read, and a NO fails
    # here; an extractor that reports no partition at all is named, and is a failure unless it is on the written-down list
    # of extractors not yet converted, which the row reads from a file rather than from a sentence
    # (docs/DECISIONS.md entry 646). A count greater than zero passed while 39 real `case_*` names left the file, which is
    # why the names are the evidence and the count is a summary.
    partition=$(sed -n 's/.*and they partition: \(.*\)$/\1/p' "$work/extract.txt" | head -1)
    if [ -z "$partition" ]; then
      if grep -qx "$(basename "$extractor")" scripts/arm64-exclusion-unconverted.txt 2>/dev/null; then
        echo "the exclusion in $(basename "$extractor") is not yet checked as a partition, and it is on the unconverted list"
      else
        echo "FAILED: $(basename "$extractor") reports no exclusion partition and is not on scripts/arm64-exclusion-unconverted.txt, so nothing about its exclusion was checked"
        return 1
      fi
    elif [ "$partition" != "yes" ]; then
      # The detail lines are echoed, not only the verdict: a row that fails without naming the object and the names is the
      # silent-failure defect this tree keeps removing (docs/DECISIONS.md entry 647).
      echo "FAILED: $(basename "$extractor") reports that its exclusion does not partition the names it read: $partition"
      echo "the object was $work/cases.o from $src, and the extractor's own lines were:"
      sed 's/^/  /' "$work/extract.txt" | head -40
      return 1
    else
      echo "the exclusion in $(basename "$extractor") partitions the names it read: $(grep -m1 'and they partition: yes' "$work/extract.txt" | sed 's/^arm64-obj: //')"
    fi
    # A fixture is regenerated by the row that checks it, so the bytes and the golden cannot come from anywhere else:
    # FIXTURE_WRITE=1 writes what this run assembled and what this host's oracle produced into the fixture directory, and
    # the comparison below then runs against the new files. Without the flag nothing is written and the row is a check
    # (docs/DECISIONS.md entry 687).
    if [ "${FIXTURE_WRITE:-0}" = 1 ]; then
      cp "$work/asm.text" "$dir/cases.text"
      cp "$work/asm.syms" "$dir/cases.syms"
      # The staged copy too, because the oracle below reads $work/cases.text: a golden taken over the old bytes would
      # describe a different fixture from the one this run wrote (docs/DECISIONS.md entry 687).
      cp "$work/asm.text" "$work/cases.text"
      cp "$work/asm.syms" "$work/syms.txt"
      echo "the fixture's bytes were written from this run: $dir/cases.text and $dir/cases.syms"
    fi
    if cmp -s "$work/asm.text" "$dir/cases.text"; then
      echo "assembled .text against the committed bytes: RAN and equal, $(wc -c < "$work/asm.text") bytes"
    else
      echo "FAILED: the assembled fixture differs from the committed bytes, so $src and $dir/cases.text describe different code"
      return 1
    fi
    # The symbol file was regenerated on every run and compared with nothing: the text comparison above was the only one,
    # and the runners read the committed symbol file, so "the object's symbols reproduce the committed symbol file" was a
    # claim no row asserted on any host (docs/DECISIONS.md entry 639).
    if cmp -s "$work/asm.syms" "$dir/cases.syms"; then
      echo "the regenerated symbols against the committed symbol file: RAN and equal, $(wc -l < "$work/asm.syms") symbol line(s)"
    else
      echo "FAILED: the regenerated symbol file differs from the committed one, so $src and $dir/cases.syms describe different symbols"
      diff "$work/asm.syms" "$dir/cases.syms" | head -6
      return 1
    fi
  fi
  # The second fixture, where there is one. Two shapes share this: b6c's second module is the same fixture compiled again by
  # the same compiler with a different module id, so it inherits the first one's gate; b6f's second fixture is independent -
  # its own source, its own oracle runs, its own golden - so it is gated on its own compiler2.txt and compared even where the
  # first fixture's compiler does not match (docs/DECISIONS.md entries 610 and 611).
  if [ -n "${FIXTURE_SECOND_SOURCE:-}" ]; then
    local noun=${FIXTURE_SECOND_NOUN:-module} second_gate=1 recorded2="" host2=""
    local -a second_flags
    if [ -f "$dir/compiler2.txt" ]; then
      recorded2=$(head -1 "$dir/compiler2.txt")
      host2=$("$cc" --version 2>/dev/null | sed -n 's/.*\(clang version [^ ]*\).*/\1/p' | head -1)
      host2=${host2:-a compiler whose version could not be read}
      if [ "$host2" != "$recorded2" ]; then second_gate=0; fi
    fi
    if [ "${FIXTURE_SECOND_INDEPENDENT:-0}" != "1" ]; then
      second_gate=$compile
    fi
    if [ "$second_gate" -eq 1 ]; then
      # The second fixture's flags are its own where it names them and the first fixture's where it does not: b6c's second
      # module is the same source shape compiled the same way, and b6f's second fixture is an assembly file that takes none.
      if [ -n "${FIXTURE_SECOND_HAS_OWN_FLAGS:-}" ]; then
        second_flags=(${FIXTURE_SECOND_CC_ARGS[@]+"${FIXTURE_SECOND_CC_ARGS[@]}"})
      else
        second_flags=(${FIXTURE_CC_ARGS[@]+"${FIXTURE_CC_ARGS[@]}"})
      fi
      "$cc" --target=aarch64-linux-gnu -I fixtures/arm64 ${second_flags[@]+"${second_flags[@]}"} -c "$FIXTURE_SECOND_SOURCE" -o "$work/cases2.o"
      python3 "$extractor" "$work/cases2.o" ${FIXTURE_SECOND_OBJ_ARGS[@]+"${FIXTURE_SECOND_OBJ_ARGS[@]}"} "$work/asm2.text" "$work/asm2.syms" > "$work/extract2.txt"
      if cmp -s "$work/asm2.text" "$dir/cases2.text"; then
        echo "the second $noun's .text against the committed bytes: RAN and equal, $(wc -c < "$work/asm2.text") bytes"
      else
        echo "FAILED: the second $noun's bytes differ from the committed bytes, so $FIXTURE_SECOND_SOURCE and $dir/cases2.text describe different code"
        return 1
      fi
    elif [ -n "$recorded2" ]; then
      echo "the second $noun's .text against the committed bytes: NOT RUN, the committed bytes came from \"$recorded2\" and this host's compiler is \"$host2\""
    else
      echo "the second $noun's .text against the committed bytes: NOT RUN, for the same reason"
    fi
  fi
  if [ ! -f "$dir/oracle.txt" ]; then
    echo "live oracle against the committed golden: NOT RUN, this fixture has no golden because no oracle runs it"
    return 0
  fi
  if [ "$(python3 -c 'import platform; print(platform.system())' 2>/dev/null)" != "Linux" ]; then
    echo "live oracle against the committed golden: NOT RUN, this row runs its live oracle on Linux only - the wheel it installs is published for other hosts too, and this row has not tried one here (docs/DECISIONS.md entry 639)"
    if [ -n "${FIXTURE_SECOND_ORACLE_RUNS+x}" ]; then
      echo "the second ${FIXTURE_SECOND_NOUN:-module}'s live oracle against the committed golden: NOT RUN, for the same reason"
    fi
    return 0
  fi
  . scripts/arm64-oracle.sh
  install_arm64_oracle "$work" "this row"
  # Which oracle script: most rungs run one machine over the fixture and use scripts/arm64-oracle.py, and the rungs whose
  # fixture is more than one machine carry their own (b6a runs two threads, docs/DECISIONS.md entry 606). The caller names
  # it in FIXTURE_ORACLE_SCRIPT so the provenance assertion runs the same oracle the golden came from.
  invocations=(${FIXTURE_ORACLE_RUNS[@]+"${FIXTURE_ORACLE_RUNS[@]}"})
  if [ "${#invocations[@]}" -eq 0 ]; then invocations=(""); fi
  runs=${#invocations[@]}
  # The oracle's positional arguments are the caller's where it names them, because the rungs do not agree on them: most take
  # a blob, a load address and the symbols, and the two-module fixture takes both blobs and no address at all.
  call=(${FIXTURE_ORACLE_CALL[@]+"${FIXTURE_ORACLE_CALL[@]}"})
  if [ "${#call[@]}" -eq 0 ]; then call=("$work/cases.text" 0x0 "$work/syms.txt"); fi
  : > "$work/oracle-live.txt"
  i=0
  while [ "$i" -lt "$runs" ]; do
    python3 "${FIXTURE_ORACLE_SCRIPT:-scripts/arm64-oracle.py}" ${FIXTURE_ORACLE_ARGS[@]+"${FIXTURE_ORACLE_ARGS[@]}"} "${call[@]}" ${invocations[$i]} >> "$work/oracle-live.txt"
    i=$((i + 1))
  done
  if [ "${FIXTURE_WRITE:-0}" = 1 ]; then
    cp "$work/oracle-live.txt" "$dir/oracle.txt"
    # The staged copy too, for the reason the bytes get the same treatment above: the case accounting and the group lines
    # below read $work/oracle.txt, and a golden left over from the previous fixture describes a different set of cases than
    # the bytes this run wrote (docs/DECISIONS.md entry 716).
    cp "$work/oracle-live.txt" "$work/oracle.txt"
    echo "the golden was written from this run's oracle: $dir/oracle.txt"
  fi
  if cmp -s "$work/oracle-live.txt" "$dir/oracle.txt"; then
    if [ "$runs" -eq 1 ]; then
      echo "live oracle against the committed golden: RAN and equal"
    else
      echo "live oracle against the committed golden: RAN and equal over $runs invocations"
    fi
  else
    echo "FAILED: the live oracle's output differs from the committed golden, so the golden describes a different run"
    return 1
  fi
  if [ -n "${FIXTURE_SECOND_ORACLE_RUNS+x}" ]; then
    local noun=${FIXTURE_SECOND_NOUN:-module} runs2 i2
    local -a call2 runs2_list
    runs2_list=(${FIXTURE_SECOND_ORACLE_RUNS[@]+"${FIXTURE_SECOND_ORACLE_RUNS[@]}"})
    if [ "${#runs2_list[@]}" -eq 0 ]; then runs2_list=(""); fi
    runs2=${#runs2_list[@]}
    call2=(${FIXTURE_SECOND_ORACLE_CALL[@]+"${FIXTURE_SECOND_ORACLE_CALL[@]}"})
    if [ "${#call2[@]}" -eq 0 ]; then call2=("$work/cases2.text" 0x0 "$work/syms2.txt"); fi
    : > "$work/oracle-live2.txt"
    i2=0
    while [ "$i2" -lt "$runs2" ]; do
      python3 "${FIXTURE_ORACLE_SCRIPT:-scripts/arm64-oracle.py}" ${FIXTURE_ORACLE_ARGS[@]+"${FIXTURE_ORACLE_ARGS[@]}"} "${call2[@]}" ${runs2_list[$i2]} >> "$work/oracle-live2.txt"
      i2=$((i2 + 1))
    done
    if cmp -s "$work/oracle-live2.txt" "$dir/oracle2.txt"; then
      if [ "$runs2" -eq 1 ]; then
        echo "the second $noun's live oracle against the committed golden: RAN and equal"
      else
        echo "the second $noun's live oracle against the committed golden: RAN and equal over $runs2 invocations"
      fi
    else
      echo "FAILED: the second $noun's live oracle output differs from its committed golden, so that golden describes a different run"
      return 1
    fi
  fi
}

# fixture_case_accounting <source> <oracle> <ours>: every case the fixture defines was compared, on both sides, with the same
# number of columns, and - where the fixture declares its columns - every case declared one and nothing was written that the
# declaration does not cover. Printed and asserted, not printed only: a rung that silently skipped a declared case, or compared
# a truncated row, would otherwise pass (docs/DECISIONS.md entry 593).
fixture_case_accounting() {
  local src=$1 oracle=$2 ours=$3
  local defined oracle_cases ours_cases bad_columns
  # The names, not the counts: two sets of three cases where one case ran twice and another never ran would satisfy a
  # count on both sides, and a count is not what "every case ran" means (docs/DECISIONS.md entry 642).
  grep -oE '^[[:space:]]*(case_[a-z0-9_]+):' "$src" | sed 's/[[:space:]]*//; s/:$//' | sort -u > "$work/defined.names"
  awk '$1 ~ /^case_/ { print $1 }' "$oracle" | sort -u > "$work/oracle.names"
  awk '$1 ~ /^case_/ { print $1 }' "$ours" | sort -u > "$work/ours.names"
  defined=$(grep -c '' "$work/defined.names")
  oracle_cases=$(grep -c '' "$work/oracle.names")
  ours_cases=$(grep -c '' "$work/ours.names")
  if [ "$defined" -eq 0 ]; then
    echo "FAILED: the fixture $src defines no case labels, so nothing says which cases were meant to run"
    return 1
  fi
  if ! diff -q "$work/defined.names" "$work/oracle.names" > /dev/null || ! diff -q "$work/defined.names" "$work/ours.names" > /dev/null; then
    echo "FAILED: the fixture defines $defined case(s), the oracle's output has $oracle_cases and the interpreter's has $ours_cases, and the names differ:"
    diff "$work/defined.names" "$work/oracle.names" | head -4
    diff "$work/defined.names" "$work/ours.names" | head -4
    return 1
  fi
  # Column counts per case, so a truncated or padded row is a failure rather than a comparison that happens to agree on the
  # columns both sides wrote.
  bad_columns=$(awk 'FNR==NR { if ($1 ~ /^case_/) want[$1]=NF; next }
                     $1 ~ /^case_/ && ($1 in want) && NF != want[$1] { print $1 }' "$oracle" "$ours" | head -5 | tr '\n' ' ')
  if [ -n "$bad_columns" ]; then
    echo "FAILED: these cases have a different number of columns in the interpreter's output than in the oracle's: $bad_columns"
    return 1
  fi
  if grep -q '// compare:' "$src"; then
    local columns
    if ! columns=$(CASE_COLUMNS_LABEL="case columns" python3 scripts/case-columns.py "$src" "$oracle" "$ours" 2>&1); then
      echo "FAILED: the column report refused this run: $columns"
      return 1
    fi
    local declared compared undeclared
    declared=$(sed -n 's/.*, \([0-9]*\) declared,.*/\1/p' <<<"$columns")
    compared=$(sed -n 's/.*, \([0-9]*\) compared,.*/\1/p' <<<"$columns")
    undeclared=$(sed -n 's/.*, \([0-9]*\) written but undeclared$/\1/p' <<<"$columns")
    if [ -z "$declared" ] || [ -z "$compared" ] || [ -z "$undeclared" ]; then
      echo "FAILED: the column report could not be read, so its counters were not asserted: $columns"
      return 1
    fi
    if [ "$declared" -ne "$compared" ] || [ "$undeclared" -ne 0 ]; then
      echo "FAILED: $declared declared, $compared compared and $undeclared written but undeclared, so a declared case was not compared or something was written that nothing declares"
      return 1
    fi
    echo "$columns" | sed 's/^case-columns: //' | sed '$ s/$/ (asserted: declared equals compared, and nothing written but undeclared)/'
  else
    echo "$defined case(s) in the fixture, $defined compared on both sides with the same column count; this fixture declares no compare directives, so every column the oracle writes is compared"
  fi
}
