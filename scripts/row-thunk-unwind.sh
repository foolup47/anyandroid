#!/bin/bash
# What a guest that unwinds sees at a boundary we inserted.
#
# A4 inserts thunks between System V and Windows calling conventions, and the hazard in the plan is a guest that unwinds
# across one. This row builds a guest whose exported function raises a C++ exception (fixtures/thunk/unwind-guest.cpp) and
# asks this tree's loader to load it, two ways, then measures what it can see (docs/DECISIONS.md entries 399, 404, 406,
# 407, 408, 412 and 418).
#
# One exit. Every check records a failure in a list and carries on, every diagnostic is printed from the captured output
# before any verdict, and the single exit at the bottom prints the verdict. Three times in four bundles a print sat behind
# an early exit and the runner's log lost the reading it was added for, so the row no longer has early exits: a check that
# cannot run because an earlier one failed says so, and the exit status is the verdict's, not the first check's
# (entry 418).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.." || exit 1
out=target/thunk
mkdir -p "$out"
glibc=$(ldd --version 2>/dev/null | head -1 | grep -oE '[0-9]+\.[0-9]+' | tail -1)
[ -n "$glibc" ] || glibc="unknown"
# The symbols this tree has already answered for a guest: a load that stops at one of these has gone backwards, and that
# is the only case in which a load failure is a regression rather than a frontier.
fixed=(
  "stdout@GLIBC_2.2.5"
  "stderr@GLIBC_2.2.5"
  "stdin@GLIBC_2.2.5"
  "dl_iterate_phdr@GLIBC_2.2.5"
  "__tls_get_addr@GLIBC_2.3"
  "__sprintf_chk@GLIBC_2.3.4"
  "__isoc23_strtoul@GLIBC_2.38"
)
# The frontier line is built as the run advances, not assigned at the end of a block the run can leave early. Each step
# that completes appends what it established to a file, and the trap prints whatever is in that file when it fires: a step
# that did not happen leaves no claim, and a step that happened keeps its claim even if the run dies three steps later.
# Assigning the halves at the end was wrong in both directions within one afternoon - 408 claimed a load that had not
# happened, 409 disclaimed one that had (docs/DECISIONS.md entry 410).
claims="$out/frontier-claims.txt"
: > "$claims"
claim() {
  printf '%s\n' "$1" >> "$claims"
}
frontier_printed=0
print_frontier() {
  [ "$frontier_printed" = 1 ] && return
  frontier_printed=1
  local text
  text=$(awk 'NR > 1 { printf "; " } { printf "%s", $0 }' "$claims" 2>/dev/null)
  [ -n "$text" ] || text="nothing was measured"
  echo "thunk unwind: frontier on glibc $glibc, measured here - $text"
}
# What a probe run ended with, printed on every path: a process killed by a signal says which one, because a run that dies
# inside a call cannot print anything else (entry 410).
report_status() {
  local label=$1 rc=$2
  if [ "$rc" -eq 0 ]; then
    echo "thunk unwind: the $label probe exited with status 0"
  elif [ "$rc" -gt 128 ]; then
    echo "thunk unwind: the $label probe died on signal $((rc - 128)) (status $rc)"
  else
    echo "thunk unwind: the $label probe exited with status $rc"
  fi
}
# The failures and the checks that could not run, declared before anything reads them: reading an undeclared array under
# `set -u` is what turned the previous version of this block into an error line and a false verdict
# (docs/DECISIONS.md entry 419).
failures=()
notrun=()
ran=0
fail() {
  failures+=("$1")
  echo "thunk unwind: FAILED: $1"
}
# A check that cannot run because an earlier one failed says so, and is counted apart from a pass and a failure.
skip() {
  notrun+=("$1")
  echo "thunk unwind: not run: $1"
}
# A named check can be forced to fail, so the failing path is reproducible from the tree rather than from what someone did
# by hand: `THUNK_FORCE_FAIL=catch bash scripts/row-thunk-unwind.sh`.
forced() {
  [ "${THUNK_FORCE_FAIL:-}" = "$1" ]
}
# A forced death, so the EXIT trap's guarantee is exercised rather than assumed: the row ends here with a status of its
# own and no verdict, and the frontier line has to come from the trap or not at all (entry 420).
die_after_first_check() {
  if [ "${THUNK_DIE_AFTER:-}" = "1" ]; then
    echo "thunk unwind: ending the run early because THUNK_DIE_AFTER is set"
    exit 3
  fi
}
# The frontier line is printed on every path, including a run killed by a signal, which is the guarantee entry 410 made
# and the previous version of this block dropped when it wrote `trap print_frontier` with no signal.
trap print_frontier EXIT

# Whether the host's libgcc asks _dl_find_object at all: the not-found answer this shim gives (entry 409) only matters if
# something asks, and this prints the answer for the libgcc on this host rather than leaving it a belief (entry 412).
libgcc=$(cc -print-file-name=libgcc_s.so.1 2>/dev/null)
if [ -n "$libgcc" ] && [ -f "$libgcc" ] && command -v llvm-nm >/dev/null 2>&1; then
  find_object=$(llvm-nm -D --undefined-only "$libgcc" 2>/dev/null | awk '{print $2}' | grep '_dl_find_object' | head -1)
  if [ -n "$find_object" ]; then
    echo "thunk unwind: the host's libgcc ($libgcc) imports $find_object, so it asks before it walks"
    claim "the host's libgcc asks $find_object"
  else
    echo "thunk unwind: the host's libgcc ($libgcc) does not import _dl_find_object, so the not-found answer is not on its path"
    claim "the host's libgcc does not ask _dl_find_object"
  fi
else
  echo "thunk unwind: no libgcc_s and llvm-nm here, so whether the host's unwinder asks _dl_find_object is unmeasured"
fi

die_after_first_check
if ! command -v g++ >/dev/null 2>&1; then
  fail "no g++ on PATH, so the fixture cannot be built and nothing is measured"
fi
stop_line() { sed -n 's/.*the guest did not load: //p' <<<"$1" | head -1; }
named_symbol() { sed -n 's/.*symbol: \([^ ]*\) is undefined.*/\1/p' <<<"$1" | head -1; }
refused_target() { sed -n 's/.*relocation at \(0x[0-9a-f]*\) against \([^ ,]*\).*/\2/p' <<<"$1" | head -1; }
is_fixed() {
  local sym=$1 f
  for f in "${fixed[@]}"; do
    [ "$sym" = "$f" ] && return 0
  done
  return 1
}
# What this tree does not answer for an object, all of it in one run: one bundle answers a family, not a name (entry 408).
unanswered_for() {
  local object=$1 label=$2 report
  report=$(cargo run -q -p anyandroid-native --example unanswered -- "$object" 2>&1)
  printf '%s\n' "$report" | sed 's/^/  /'
  if ! grep -q 'and 0 are unanswered by this tree' <<<"$report"; then
    echo "thunk unwind: the $label guest imports names this tree does not answer, listed above with the count in the first line"
    return 1
  fi
  return 0
}
# A load that failed: the frontier is the stop, unless the stop is a symbol this tree has already answered.
frontier_of() {
  local text=$1 label=$2 stop sym
  stop=$(stop_line "$text")
  if [ -z "$stop" ]; then
    echo "thunk unwind: the $label guest did not load and the loader printed no reason, so nothing was measured" >&2
    return 1
  fi
  echo "thunk unwind: the $label guest stopped at: $stop" >&2
  sym=$(named_symbol "$text")
  [ -n "$sym" ] || sym=$(refused_target "$text")
  if [ -n "$sym" ] && is_fixed "$sym"; then
    echo "thunk unwind: the $label guest stopped at $sym, which this tree has already answered: that is a regression, not a frontier" >&2
    return 1
  fi
  printf '%s\n' "${sym:-$stop}"
}
if ! g++ -shared -fPIC -o "$out/unwind-guest.so" fixtures/thunk/unwind-guest.cpp; then
  fail "the fixture did not compile"
fi
echo "thunk unwind: built $out/unwind-guest.so ($(stat -c %s "$out/unwind-guest.so") bytes) from fixtures/thunk/unwind-guest.cpp"
if ! g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$out/unwind-guest-static.so" fixtures/thunk/unwind-guest.cpp; then
  fail "the statically linked fixture did not compile"
fi
echo "thunk unwind: built $out/unwind-guest-static.so ($(stat -c %s "$out/unwind-guest-static.so") bytes), statically linked against libstdc++ and libgcc"
# The guest's own unwinder is reachable only through the named wrapper, because a statically linked guest keeps its
# _Unwind* definitions local. The wrapper must be exported, and the three symbols the throw needs must be defined inside
# the guest rather than imported from the host (docs/DECISIONS.md entry 456).
if nm -D --defined-only "$out/unwind-guest-static.so" > "$out/static-defined.txt" 2>&1; then
  if grep -q ' guest_register_frame$' "$out/static-defined.txt"; then
    claim "the statically linked guest exports guest_register_frame, so its own __register_frame_info is reachable"
  else
    fail "the statically linked guest does not export guest_register_frame"
  fi
else
  fail "nm could not read the statically linked guest's dynamic symbols"
fi
# --defined-only, because plain nm prints an import as "                 U symbol" and the pattern matched that too: on a
# guest importing these unversioned, the row would have claimed the guest defines them. A check that cannot fail is the
# defect this row has caught three times now (docs/DECISIONS.md entry 457).
# One function, used by the real checks and by the proof below, so the proof exercises the code path it is about: a flag
# dropped here turns the proof red rather than leaving it green for a reason of its own
# (docs/DECISIONS.md entry 458).
defines_symbol() {
  # To a file rather than into `grep -q`: a reader that exits early leaves the writer to die of SIGPIPE, which the
  # pipe-closure row refuses (docs/DECISIONS.md entry 458).
  nm --defined-only "$1" > "$out/defines.txt" 2>/dev/null
  grep -q " $2$" "$out/defines.txt"
}
if nm --defined-only "$out/unwind-guest-static.so" > "$out/static-all.txt" 2>&1; then
  for symbol in _Unwind_RaiseException __register_frame_info _Unwind_Find_FDE; do
    if defines_symbol "$out/unwind-guest-static.so" "$symbol"; then
      claim "the statically linked guest defines $symbol itself"
    else
      fail "the statically linked guest does not define $symbol"
    fi
  done
else
  fail "nm could not read the statically linked guest's symbols"
fi
# The proof that the check above can fail, and the premise that keeps the proof honest. An object built with -c is not
# linked, so its reference stays unversioned - "                 U __register_frame_info" - which plain nm's anchored
# pattern matches and --defined-only does not. A shared library would carry a versioned import (@GCC_3.0) that the
# anchored pattern does not match either way, so the proof would pass for the wrong reason
# (docs/DECISIONS.md entry 458).
printf 'extern void __register_frame_info(const void *, void *);\nvoid imports_it(void *a, void *b) { __register_frame_info(a, b); }\n' > "$out/imports-unwind.c"
if build_message=$(cc -c -fPIC -o "$out/imports-unwind.o" "$out/imports-unwind.c" 2>&1); then
  nm "$out/imports-unwind.o" > "$out/imports-plain.txt" 2>&1
  nm --defined-only "$out/imports-unwind.o" > "$out/imports-defined.txt" 2>&1
  # The premise: the import is there and unversioned, so the plain-nm pattern matches it exactly once. If a future change
  # versions that import, this line fails instead of the proof quietly passing.
  plain_hits=$(grep -c ' __register_frame_info$' "$out/imports-plain.txt" || true)
  defined_hits=$(grep -c ' __register_frame_info$' "$out/imports-defined.txt" || true)
  if defines_symbol "$out/imports-unwind.o" __register_frame_info; then
    proof_reads_it_as_defined=1
  else
    proof_reads_it_as_defined=0
  fi
  if [ "$plain_hits" -eq 1 ] && [ "$defined_hits" -eq 0 ]; then
    claim "plain nm matches the unversioned import once and --defined-only matches it zero times, so the check's premise holds"
  else
    fail "the proof's premise does not hold: plain nm matched $plain_hits time(s) and --defined-only $defined_hits"
  fi
  if [ "$proof_reads_it_as_defined" -eq 0 ]; then
    claim "an object that only imports __register_frame_info is not read as defining it"
  else
    fail "an object that only imports __register_frame_info was read as defining it"
  fi
else
  fail "the importing object did not build: $build_message"
fi

# The dynamically linked guest: its whole unanswered set, which is a frontier and not a gate. This row's measurement is
# the statically linked guest, so a list here is printed and carried into the frontier line rather than stopping the row
# (entry 408). It is not skipped either: the count is in the line.
dynamic_unanswered=$(cargo run -q -p anyandroid-native --example unanswered -- "$out/unwind-guest.so" 2>&1)
printf '%s\n' "$dynamic_unanswered" | sed 's/^/  /'
dynamic_count=$(sed -n 's/.*and \([0-9]*\) are unanswered by this tree.*/\1/p' <<<"$dynamic_unanswered" | head -1)
ran=$((ran + 1))
if [ -z "$dynamic_count" ]; then
  fail "the census of the dynamically linked guest printed no count, so nothing was measured about it"
fi
claim "the dynamically linked guest census: $dynamic_count name(s) unanswered"
dynamic=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/unwind-guest.so" 2>&1)
dynamic_rc=$?
printf '%s\n' "$dynamic" | sed 's/^/  /'
report_status "dynamically linked" "$dynamic_rc"
if grep -qF 'the guest did not load' <<<"$dynamic"; then
  skip "the dynamically linked guest's walk, because that guest does not load on this host"
  if ! dynamic_short=$(frontier_of "$dynamic" "dynamically linked"); then
    fail "the dynamically linked guest stopped at a symbol this tree has already answered"
    dynamic_short="a symbol this tree answered"
  fi
  claim "the dynamically linked guest does not load and stops at $dynamic_short"
else
  dynamic_frames=$(sed -n 's/.*the guest.s walk reported \([0-9]*\) frame(s).*/\1/p' <<<"$dynamic" | head -1)
  claim "the dynamically linked guest loads and its walk reports ${dynamic_frames:-no} frame(s)"
fi

# The statically linked guest: the same, and this is the one that measures the boundary.
static_unanswered=$(cargo run -q -p anyandroid-native --example unanswered -- "$out/unwind-guest-static.so" 2>&1)
printf '%s\n' "$static_unanswered" | sed 's/^/  /'
static_count=$(sed -n 's/.*and \([0-9]*\) are unanswered by this tree.*/\1/p' <<<"$static_unanswered" | head -1)
ran=$((ran + 1))
if [ -z "$static_count" ]; then
  fail "the census of the statically linked guest printed no count, so nothing was measured about it"
fi
claim "the statically linked guest census: $static_count name(s) unanswered"
static_out=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/unwind-guest-static.so" 2>&1)
static_rc=$?
printf '%s\n' "$static_out" | sed 's/^/  /'
report_status "statically linked" "$static_rc"
# The stack words the abort left, symbolized in the row rather than in the handler: a word with a mapping becomes a
# function name through addr2line or llvm-symbolizer against that mapping's file at that offset, and a word in the
# guest's own anonymous mapping is symbolized against the guest .so with the bias subtracted
# (docs/DECISIONS.md entry 415).
symbolize() {
  local path=$1 offset=$2
  if command -v addr2line >/dev/null 2>&1; then
    addr2line -f -C -e "$path" "$offset" 2>/dev/null | head -1
  elif command -v llvm-symbolizer >/dev/null 2>&1; then
    llvm-symbolizer --obj="$path" --functions --demangle "$offset" 2>/dev/null | head -1
  fi
}
guest_base=$(sed -n 's/.*the guest is mapped at 0x\([0-9a-f]*\) for \([0-9]*\) bytes.*/\1/p' <<<"$static_out" | head -1)
named=0
while read -r addr offset path; do
  case "$addr" in 0x*) ;; *) continue;; esac
  file=${offset#file+}
  if [ "$path" = "[anonymous]" ] && [ -n "$guest_base" ]; then
    # The guest is mapped anonymously by this loader, so the mapping has no name to symbolize against: subtract the
    # bias this loader recorded and use the guest's own file.
    inner=$(awk -v a="$addr" -v b="0x$guest_base" 'BEGIN { printf "0x%x", strtonum(a) - strtonum(b) }')
    name=$(symbolize "$out/unwind-guest-static.so" "$inner")
    echo "thunk unwind: stack word $addr in the guest at +$inner: ${name:-no name}"
  elif [ "$path" != "[anonymous]" ]; then
    name=$(symbolize "$path" "$file")
    echo "thunk unwind: stack word $addr in $path at $file: ${name:-no name}"
  fi
  [ -n "${name:-}" ] && named=$((named + 1))
done < <(sed -n 's/.*unwind-probe: stack code word [0-9]* at \(0x[0-9a-f]*\) \(file+0x[0-9a-f]*\) \(.*\)$/\1 \2 \3/p' <<<"$static_out")
grep 'stack words outside any mapping' <<<"$static_out" | sed 's/^/  /'
claim "the abort left $named named stack word(s)"

if grep -qF 'the guest did not load' <<<"$static_out"; then
  if ! static_short=$(frontier_of "$static_out" "statically linked"); then
    fail "the statically linked guest stopped at a symbol this tree has already answered"
    static_short="a symbol this tree answered"
  fi
  claim "the statically linked guest does not load and stops at $static_short"
else
  loaded=$(sed -n 's/.*loaded, \([0-9]*\) bytes, \([0-9]*\) symbols resolved.*/\1 bytes, \2 symbols resolved/p' <<<"$static_out" | head -1)
  [ -n "$loaded" ] && claim "the statically linked guest loaded: $loaded"
  mapping=$(sed -n 's/.*the guest is mapped at \(0x[0-9a-f]*\) for \([0-9]*\) bytes.*/\1 for \2 bytes/p' <<<"$static_out" | head -1)
  [ -n "$mapping" ] && claim "mapped at $mapping"
  static_frames=$(sed -n 's/.*the guest.s walk reported \([0-9]*\) frame(s).*/\1/p' <<<"$static_out" | head -1)
  [ -n "$static_frames" ] && claim "its walk reported $static_frames frame(s)"
  # The unwinder has to be shown healthy on its own side: a throw and a catch entirely inside the guest.
  ran=$((ran + 1))
  if forced catch; then
    fail "the guest's own catch, forced to fail by THUNK_FORCE_FAIL"
  elif ! grep -qE 'unwind-guest: caught 42 inside the guest after walking [0-9]+ frame\(s\) of its own' <<<"$static_out"; then
    fail "the run reached the probe and died or stopped before the guest's own catch printed: status $static_rc, and its last lines are above"
  fi
  claim "a throw caught inside the guest returned 42"
  # The walk: at least two frames, and the first inside the guest's own mapping. A property, not a number (entry 408).
  walk_frames=$static_frames
  ran=$((ran + 1))
  if [ -z "$walk_frames" ]; then
    fail "the probe ran with status $static_rc and never printed a frame count, so the walk did not finish"
  fi
  if [ "$walk_frames" -lt 2 ]; then
    fail "the guest's walk reported $walk_frames frame(s), fewer than the guest's own frame and its caller"
  fi
  range=$(sed -n 's/.*the guest is mapped at 0x\([0-9a-f]*\) for \([0-9]*\) bytes.*/\1 \2/p' <<<"$static_out" | head -1)
  ran=$((ran + 1))
  if [ -z "$range" ]; then
    fail "the probe printed $walk_frames frame(s) and no mapping line, so the first frame cannot be checked against it"
  fi
  first=$(sed -n 's/.*unwind-guest: frame 0 ip 0x\([0-9a-f]*\).*/\1/p' <<<"$static_out" | head -1)
  ran=$((ran + 1))
  if [ -z "$first" ]; then
    fail "the walk's first frame is not frame 0 with an address, so nothing was compared"
  fi
  ran=$((ran + 1))
  if ! awk -v ip="0x$first" -v b="0x${range%% *}" -v n="${range##* }" 'BEGIN { exit !(strtonum(ip) >= strtonum(b) && strtonum(ip) < strtonum(b) + n) }'; then
    fail "the walk's first frame is outside the guest's own mapping, so the bias it walked with is not this object's"
  fi
  ran=$((ran + 1))
  if ! grep -qF "terminate called after throwing an instance of 'int'" <<<"$static_out"; then
    fail "the run reached the catch and then ended with status $static_rc without the terminate line, so what the throw did is not recorded"
  fi
  claim "a throw across the boundary terminated with status $static_rc"
  if [ "$static_rc" -ne 134 ]; then
    fail "the throw ended the process with status $static_rc, not the abort (134) the terminate path gives"
  fi
fi

# A versioned import of a name this tree's table carries: the loader binds it and records that the version was not
# honoured, and the row reads that line (docs/DECISIONS.md entry 402).
if ! cc -shared -fPIC -o "$out/versioned-guest.so" fixtures/thunk/versioned-guest.c; then
  fail "the versioned fixture did not compile"
fi
versioned=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/versioned-guest.so" 2>&1)
printf '%s\n' "$versioned" | grep -E 'resolution .*memcpy' | sed 's/^/  /'
ran=$((ran + 1))
if ! grep -qF 'memcpy@GLIBC_2.2.5 <- the host table, version not honoured' <<<"$versioned"; then
  fail "the versioned import was not bound with the version recorded as not honoured"
fi
# The verdict, printed once and only here. The frontier line above it comes from the EXIT trap and from nowhere else, so a
# run whose trap is wrong loses the line and the selftest sees it (docs/DECISIONS.md entry 420).
# The verdict, printed once and only here: how many checks ran, how many failed, how many could not run.
echo "thunk unwind: verdict - $ran check(s) ran, ${#failures[@]} failed, ${#notrun[@]} not run"
for one in "${failures[@]}"; do
  echo "thunk unwind:   failed: $one"
done
for one in "${notrun[@]}"; do
  echo "thunk unwind:   not run: $one"
done
if [ "${#failures[@]}" -gt 0 ]; then
  exit 1
fi
echo "thunk unwind: every check passed"
