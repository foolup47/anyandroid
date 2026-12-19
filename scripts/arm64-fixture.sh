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
  cp "$dir/oracle.txt" "$work/oracle.txt"
}

# fixture_provenance <dir> <work> <cc> <source>: assemble the source, require the assembled .text to be the committed bytes,
# run the live oracle and require its output to be the golden. The assembler's extra arguments come from the caller's
# FIXTURE_CC_ARGS array and the oracle's from FIXTURE_ORACLE_ARGS, because the two take different flags for the same rung.
# Each result is printed after it is known.
fixture_provenance() {
  local dir=$1 work=$2 cc=$3 src=$4
  "$cc" --target=aarch64-linux-gnu -I fixtures/arm64 ${FIXTURE_CC_ARGS[@]+"${FIXTURE_CC_ARGS[@]}"} -c "$src" -o "$work/cases.o"
  python3 scripts/arm64-obj.py "$work/cases.o" "$work/asm.text" "$work/asm.syms"
  if cmp -s "$work/asm.text" "$dir/cases.text"; then
    echo "assembled .text against the committed bytes: RAN and equal, $(wc -c < "$work/asm.text") bytes"
  else
    echo "FAILED: the assembled fixture differs from the committed bytes, so $src and $dir/cases.text describe different code"
    return 1
  fi
  if [ "$(python3 -c 'import platform; print(platform.system())' 2>/dev/null)" != "Linux" ]; then
    echo "live oracle against the committed golden: NOT RUN, the oracle is a manylinux wheel and this host is not Linux"
    return 0
  fi
  . scripts/arm64-oracle.sh
  install_arm64_oracle "$work" "this row"
  python3 scripts/arm64-oracle.py ${FIXTURE_ORACLE_ARGS[@]+"${FIXTURE_ORACLE_ARGS[@]}"} "$work/cases.text" 0x0 "$work/syms.txt" > "$work/oracle-live.txt"
  if cmp -s "$work/oracle-live.txt" "$dir/oracle.txt"; then
    echo "live oracle against the committed golden: RAN and equal"
  else
    echo "FAILED: the live oracle's output differs from the committed golden, so the golden describes a different run"
    return 1
  fi
}
