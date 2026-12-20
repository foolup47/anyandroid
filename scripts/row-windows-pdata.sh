#!/bin/bash
# What are a Windows host's own frames described by?
#
# Item 10 of A4: on Windows our frames are .pdata and UNWIND_INFO, and a System V unwinder cannot read them. This row
# measures what there is to teach: on Windows it reads the probe's own image - the binary the product is built as - counts
# the RUNTIME_FUNCTION entries and decodes the first UNWIND_INFO headers. On a host with no .pdata it runs the negative
# path instead: an image without an exception directory has to be reported as having none
# (docs/DECISIONS.md entry 437).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/windows-pdata
mkdir -p "$out"
host=$(uname -s 2>/dev/null || echo "unknown")
claims="$out/claims.txt"
failures=0
: > "$claims"
claim() { printf '%s\n' "$1" >> "$claims"; }
fail() { echo "windows pdata: FAILED: $1"; failures=$((failures + 1)); }
frontier_text() {
  local text
  text=$(awk 'NR > 1 { printf "; " } { printf "%s", $0 }' "$1" 2>/dev/null)
  [ -n "$text" ] || text="nothing was measured"
  printf '%s' "$text"
}
print_frontier() { echo "windows pdata: frontier on $platform - $(frontier_text "$claims")"; }
trap print_frontier EXIT

case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*)
    echo "windows pdata: this row is running on $host"
    output=$(cargo run -q -p anyandroid-native --example windows_pdata 2>&1) && rc=0 || rc=$?
    printf '%s\n' "$output" | sed 's/^/  /'
    if [ "$rc" -ne 0 ]; then
      claim "the probe read its own image's exception directory on $host and rejected entries in it"
      fail "the probe exited $rc on $host"
      exit 1
    fi
    # The numbers, not a claim's wording: a row that requires prose breaks when the prose improves, which is what cost
    # the Windows run at 907caea (docs/DECISIONS.md entry 452).
    printf '%s' "$output" > "$out/own.txt"
    entry_count=$(sed -n 's/^windows-pdata: the exception directory is at rva 0x[0-9a-f]*, [0-9]* byte(s), \([0-9][0-9]*\) RUNTIME_FUNCTION entr(ies)$/\1/p' "$out/own.txt" | head -1)
    if [ -n "$entry_count" ] && [ "$entry_count" -gt 0 ]; then
      claim "the probe's own image carries a .pdata table of $entry_count RUNTIME_FUNCTION entr(ies), on $host"
    else
      fail "the probe reported no .pdata entry count on $host"
    fi
    frames=$(sed -n 's/^windows-pdata: this host.s own backtrace captured \([0-9][0-9]*\) frame(s).*/\1/p' "$out/own.txt" | head -1)
    if [ -n "$frames" ] && [ "$frames" -gt 0 ]; then
      claim "the host's own backtrace captured $frames frame(s), on $host"
    else
      fail "the host reported no frame count on $host"
    fi
    # A data line, not a claim: the probe states what a System V unwinder cannot read, and this checks that the line is
    # there without depending on its wording beyond the fixed string it prints.
    if grep -qF 'a System V unwinder does not read' "$out/own.txt"; then
      claim "the probe named what a System V unwinder cannot read, on $host"
    else
      fail "the probe did not name the frame description on $host"
    fi
    # The semantic rule over the real table: every allocation has to fit inside the prologue it belongs to, and the
    # codes have to descend. If this fires on the real image the decode is wrong somewhere the other rules cannot reach,
    # so it is a failure of this row and not a line in a report (docs/DECISIONS.md entry 440).
    case "$output" in
      *"FAILED:"*) fail "the semantic rule rejected real unwind entries on $host" ;;
      *"decoded and validated"*)
        # The claim embeds two lines captured from the output, so an empty capture must fail rather than claim an empty
        # slot (docs/DECISIONS.md entry 448).
        decoded_line=$(printf '%s' "$output" | sed -n 's/^windows-pdata: \(decoded and validated .*\)$/\1/p' | head -1)
        table_line=$(printf '%s' "$output" | sed -n 's/^windows-pdata: \(table of .*\)$/\1/p' | head -1)
        if [ -z "$decoded_line" ] || [ -z "$table_line" ]; then
          fail "the frontier would carry an empty count line on $host (decoded '$decoded_line', table '$table_line')"
        else
          claim "every real unwind entry passed the semantic rule on $host: $decoded_line, and $table_line"
        fi ;;
      *) fail "the probe reported no validation result for its own table on $host" ;;
    esac
    case "$output" in
      *"distinct unwind operation(s) across the table"*)
        claim "the probe counted the unwind operations its own table uses on $host" ;;
      *) fail "the probe printed no unwind operation histogram on $host" ;;
    esac
    # The numbers, not the prose: a row that requires a sentence breaks whenever the sentence improves, and it cost a red
    # Windows run when "and were not followed" stopped being true (docs/DECISIONS.md entry 451).
    printf '%s' "$output" > "$out/probe.txt"
    chained_numbers=$(sed -n 's/^\(windows-pdata: \)\{0,1\}\([0-9][0-9]*\) entr(ies) chain to another RUNTIME_FUNCTION (UNW_FLAG_CHAININFO); the deepest chain took \([0-9][0-9]*\) link(s)$/\2 \3/p' "$out/probe.txt" | head -1)
    chained_count=${chained_numbers%% *}
    deepest_links=${chained_numbers##* }
    if [ -n "$chained_count" ] && [ -n "$deepest_links" ]; then
      if [ "$deepest_links" -le 8 ]; then
        claim "the probe reported $chained_count chained entr(ies) and a deepest chain of $deepest_links link(s) within its limit, on $host"
      else
        fail "the probe reported a chain of $deepest_links links, past its own limit of 8, on $host"
      fi
      case "$output" in
        *"table of "*": "*" chained, "*)
          table_chained=$(printf '%s' "$output" | sed -n 's/^windows-pdata: table of .*: .* decoded, \([0-9][0-9]*\) chained,.*/\1/p' | head -1)
          if [ -n "$table_chained" ] && [ "$table_chained" != "$chained_count" ]; then
            fail "the chain line says $chained_count chained and the reconciliation says $table_chained on $host"
          fi ;;
      esac
    else
      fail "the probe did not report the chained count and the deepest chain on $host"
    fi
    # The counts have to add up to the table. Without this an entry can vanish between them and the row still goes
    # green, which is what 17 entries did (docs/DECISIONS.md entry 444).
    case "$output" in
      *"table of "*": "*" decoded, "*" chained, "*" dropped, "*)
        claim "the probe reconciled its decoded, chained, dropped and rejected counts against the table, on $host" ;;
      *) fail "the probe did not reconcile its counts against the table on $host" ;;
    esac
    ;;
  *)
    echo "windows pdata: this row is running on $host, which has no .pdata, so it exercises both synthetic paths"
    # A synthetic PE with an exception directory, so the decoder's positive path and its validator both run on a host
    # with no MSVC (docs/DECISIONS.md entry 438).
    if ! generator=$(python3 scripts/make-pdata-image.py "$out" 2>&1); then
      printf '%s\n' "$generator" | sed 's/^/  /'
      fail "the synthetic image could not be built on $host"
      claim "no synthetic image on $host, so nothing was decoded"
      exit 1
    fi
    if good=$(cargo run -q -p anyandroid-native --example windows_pdata -- "$out/synthetic-pdata.exe" 2>&1); then
      printf '%s\n' "$good" | sed 's/^/  /'
      case "$good" in
        *"decoded and validated 2 of 2"*) claim "two synthetic .pdata entries decoded and validated, on $host" ;;
        *) fail "the synthetic image did not decode both entries on $host" ;;
      esac
      case "$good" in
        *"2 distinct prologue size(s)"*) claim "the decoder reported distinct prologue sizes rather than one, on $host" ;;
        *) fail "the decoder reported no prologue distribution on $host" ;;
      esac
    else
      printf '%s\n' "$good" | sed 's/^/  /'
      fail "the decoder rejected a valid synthetic image on $host"
      claim "the decoder rejected a valid synthetic image on $host"
      exit 1
    fi
    if bad=$(cargo run -q -p anyandroid-native --example windows_pdata -- "$out/synthetic-pdata-bad.exe" 2>&1); then
      printf '%s\n' "$bad" | sed 's/^/  /'
      fail "a prologue longer than its function was accepted on $host"
      claim "the validator did not reject an impossible prologue on $host"
      exit 1
    fi
    printf '%s\n' "$bad" | sed 's/^/  /'
    case "$bad" in
      *"is longer than the function's"*) claim "a prologue longer than its function was rejected, on $host" ;;
      *) fail "the validator rejected the bad image for another reason on $host" ;;
    esac
    case "$good" in
      *"distinct unwind operation(s) across the table"*)
        claim "the decoder printed the unwind operation histogram, on $host" ;;
      *) fail "the decoder printed no unwind operation histogram on $host" ;;
    esac
    # Every rule the validator states gets an image that fails it, and the failure sentence is required verbatim, so a
    # rule that stopped rejecting shows up as this row going red rather than as a claim nobody re-checked
    # (docs/DECISIONS.md entry 440).
    require_reject() {
      local image="$1" sentence="$2" claim_text="$3" got rc
      if got=$(cargo run -q -p anyandroid-native --example windows_pdata -- "$out/$image" 2>&1); then
        rc=0
      else
        rc=$?
      fi
      printf '%s\n' "$got" | sed 's/^/  /'
      if [ "$rc" -eq 0 ]; then
        fail "$image was accepted on $host"
        return
      fi
      case "$got" in
        *"$sentence"*) claim "$claim_text, on $host" ;;
        *) fail "$image was rejected without its own sentence on $host" ;;
      esac
    }
    require_reject synthetic-pdata-bad-version.exe "unwind version 3 is not 1 or 2" \
      "an unwind version the reader has never seen was rejected"
    require_reject synthetic-pdata-bad-codes.exe "unwind code(s) run past the end of the image" \
      "a code array that runs past the image was rejected"
    require_reject synthetic-pdata-bad-offset.exe "lies past the prologue's" \
      "a code whose offset lies past its prologue was rejected"
    # A chained entry is followed to the header that describes its frame, and a chain that names itself is refused by
    # name rather than followed forever (docs/DECISIONS.md entry 450).
    if chained_out=$(cargo run -q -p anyandroid-native --example windows_pdata -- "$out/synthetic-pdata-chain.exe" 2>&1); then
      printf '%s\n' "$chained_out" | sed 's/^/  /'
      printf '%s' "$chained_out" > "$out/chained.txt"
      if grep -qF 'the deepest chain took 1 link(s)' "$out/chained.txt"; then
        claim "a chained entry was followed to the header that describes its frame, on $host"
      else
        fail "a chained entry was not followed on $host"
      fi
    else
      printf '%s\n' "$chained_out" | sed 's/^/  /'
      fail "the chained image did not read on $host"
    fi
    # The depth limit from both sides: a chain of exactly eight links must be followed to its end, and nine must be
    # refused by the limit's own sentence. Without these, MAX_CHAIN could be 1 and every row would stay green
    # (docs/DECISIONS.md entry 451).
    for depth in 8 9; do
      if depth_out=$(cargo run -q -p anyandroid-native --example windows_pdata -- "$out/synthetic-pdata-chain$depth.exe" 2>&1); then
        printf '%s\n' "$depth_out" | sed 's/^/  /'
        printf '%s' "$depth_out" > "$out/depth$depth.txt"
        if [ "$depth" -eq 8 ]; then
          if grep -qF 'the deepest chain took 8 link(s)' "$out/depth8.txt"; then
            claim "a chain of eight links was followed to its end, on $host"
          else
            fail "a chain of eight links was not followed to its end on $host"
          fi
        else
          if grep -qF 'is deeper than 8 link(s), so it was not followed further' "$out/depth9.txt"; then
            claim "a chain of nine links was refused by the depth limit, on $host"
          else
            fail "a chain of nine links was not refused by the depth limit on $host"
          fi
        fi
      else
        printf '%s\n' "$depth_out" | sed 's/^/  /'
        fail "the $depth-link image did not read on $host"
      fi
    done
    if cycle_out=$(cargo run -q -p anyandroid-native --example windows_pdata -- "$out/synthetic-pdata-cycle.exe" 2>&1); then
      printf '%s\n' "$cycle_out" | sed 's/^/  /'
      printf '%s' "$cycle_out" > "$out/cycle.txt"
      if grep -qF 'cycles back to rva' "$out/cycle.txt"; then
        claim "a chain that names itself was refused by name, on $host"
      else
        fail "a chain that names itself was not refused on $host"
      fi
    else
      printf '%s\n' "$cycle_out" | sed 's/^/  /'
      fail "the cycle image did not read on $host"
    fi
    require_reject synthetic-pdata-bad-order.exe "unwind code offsets increase" \
      "an increasing code array was rejected"
    # Equality is legal in this format: the Windows table carries two distinct codes at the same prologue offset, so an
    # entry with two SAVE_NONVOL codes at offset 10 must decode. This is the image that fails if the rule is tightened
    # back to `offset >= previous` (docs/DECISIONS.md entry 449).
    if equal=$(cargo run -q -p anyandroid-native --example windows_pdata -- "$out/synthetic-pdata-equal.exe" 2>&1); then
      printf '%s\n' "$equal" | sed 's/^/  /'
      case "$equal" in
        *"decoded and validated 1 of 1"*) claim "two distinct codes at the same prologue offset decoded, on $host" ;;
        *) fail "an entry with equal code offsets did not decode on $host" ;;
      esac
    else
      printf '%s\n' "$equal" | sed 's/^/  /'
      fail "an entry with equal code offsets was rejected on $host"
    fi
    # A data slot read as a code ascends and fails the descending rule; consumed as data the entry decodes. This is the
    # parse defect that made 17 real entries fail (docs/DECISIONS.md entry 446).
    if saved=$(cargo run -q -p anyandroid-native --example windows_pdata -- "$out/synthetic-pdata-save.exe" 2>&1); then
      printf '%s\n' "$saved" | sed 's/^/  /'
      case "$saved" in
        *"decoded and validated 1 of 1"*) claim "a data slot was consumed rather than read as a code, on $host" ;;
        *) fail "the entry with a data slot did not decode on $host" ;;
      esac
    else
      printf '%s\n' "$saved" | sed 's/^/  /'
      fail "a data slot was read as a code on $host"
    fi
    ;;
esac
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "windows pdata: measured on $host"
