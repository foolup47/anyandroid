#!/usr/bin/env bash
# Every symbol a fixture guest imports, and whether this tree answers it on every host (docs/DECISIONS.md entry 470).
#
# Why: the throw row was red on Windows at 458 because the guest imported `__isoc23_strtoul@GLIBC_2.38` and nothing on that
# host answered it, and the answer was found by reading a log rather than by a check. A guest's import list is a property
# of the guest this tree builds, so it can be listed and each name accounted for: answered by the table this build
# produces, or declared here with the reason it does not need to be.
#
# Where the answer set comes from, and why it is not a scan (docs/DECISIONS.md entry 475). It used to be a hand-kept list
# of shim modules whose source was searched for entries, and the list did not name `c23.rs` or `env.rs`. So when 471 and
# 472 implemented `__isoc23_strtoul` and `secure_getenv` on every host, this row went on reporting both unanswered: it was
# wrong about the tree, which is worse than a guest being wrong about this row. The answer set is now the table the build
# actually produces, read through `crates/native/examples/unanswered.rs`, which asks `shim::table()` for its names - the
# same table the loader resolves against. Two names are checked by name at the end so a regression to the old shape cannot
# come back quietly.
#
# Which guest: the one the throw row measures, by the throw row's own rule - `THUNK_RAISE_GUEST` when a job handed one
# over, else the throw row's own build path with the throw row's own flags. One guest, measured by both rows, so a name
# this row calls answered is a name that row's guest will ask for.
#
# What it does not do: it does not decide whether an answered name behaves correctly - other rows do that - and it does not
# cover a name a guest only reaches at run time, because a name reached at run time is still an import.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
fail() {
  echo "guest imports: FAILED: $*"
  failures=$((failures + 1))
}
ok() {
  echo "guest imports: ok: $*"
}
declared=crates/native/tests/fixture/guest-imports-declared.txt
[ -f "$declared" ] || fail "$declared is missing, so every name would have to be answered and the weak artefacts cannot be"

# The guest, by the throw row's own rule: the one a job handed over through THUNK_RAISE_GUEST, else the throw row's own
# build path, built here with the throw row's own flags and rebuilt on every run for the same reason the throw row
# rebuilds it - a file left from an earlier tree is a different guest with the same name.
if [ -n "${THUNK_RAISE_GUEST:-}" ]; then
  guest=$THUNK_RAISE_GUEST
  if [ ! -f "$guest" ]; then
    fail "THUNK_RAISE_GUEST names $guest and there is no file there, so nothing is measured"
    echo "guest imports: verdict - $failures check(s) failed"
    exit 1
  fi
  ok "measuring the handed-over guest the throw row measures, at $guest, $(stat -c %s "$guest" 2>/dev/null || stat -f %z "$guest") byte(s), sha256 $(sha256sum "$guest" | cut -d' ' -f1)"
else
  guest=target/thunk/unwind-guest-static.so
  if ! command -v g++ >/dev/null 2>&1; then
    echo "guest imports: skipped, there is no handed-over guest and this host has no g++ to build one, so there is nothing to measure"
    exit 0
  fi
  mkdir -p target/thunk
  if ! g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$guest" fixtures/thunk/unwind-guest.cpp 2>"$work/gcc.err"; then
    cat "$work/gcc.err"
    fail "the fixture guest did not build, so nothing is measured"
    echo "guest imports: verdict - $failures check(s) failed"
    exit 1
  fi
  ok "built the guest at the throw row's own path, $guest, with the throw row's flags, $(stat -c %s "$guest") byte(s), sha256 $(sha256sum "$guest" | cut -d' ' -f1)"
fi

# What the example printed, kept so the checks below read one run rather than three.
example() {
  cargo run -q -p anyandroid-native --example unanswered -- "$1" 2>&1
}
names_in() {
  # The per-name lines, with the ELF version suffix dropped: a declaration is about the name, not the version.
  sed -n 's/^unanswered: \(.*\)$/\1/p' <<<"$1" | grep -v ' imports ' | sed 's/@.*$//' | sort -u
}
reason_for() {
  awk -v n="$1" '$1 == n { $1 = ""; sub(/^ /, ""); print; exit }' "$declared"
}

# check_guest <guest> <what>: every name the table this build produces does not answer is declared, and each is printed
# with its reason. Returns non-zero when one is neither.
check_guest() {
  local guest=$1 what=$2 out line name reason rc=0
  if ! out=$(example "$guest"); then
    printf '%s\n' "$out" | sed 's/^/  /'
    fail "the unanswered example did not run for $what, so nothing was measured"
    return 1
  fi
  line=$(grep -m1 ' imports ' <<<"$out" || true)
  if [ -z "$line" ]; then
    printf '%s\n' "$out" | sed 's/^/  /'
    fail "the unanswered example printed no summary line for $what, so the run says nothing about the table"
    return 1
  fi
  echo "guest imports: $what: ${line#unanswered: }"
  for name in $(names_in "$out"); do
    reason=$(reason_for "$name")
    if [ -n "$reason" ]; then
      echo "guest imports: ok: $name is not answered by a table and is declared: $reason"
    else
      echo "guest imports: FAILED: $name is imported and neither answered by the table this build produces nor declared"
      rc=1
    fi
  done
  return $rc
}

main_out=$(example "$guest") || {
  printf '%s\n' "$main_out" | sed 's/^/  /'
  fail "the unanswered example did not run against the guest, so nothing was measured"
}
if [ -n "${main_out:-}" ]; then
  if check_guest "$guest" "the throw row's guest"; then
    ok "every name the guest imports is answered by the table this build produces or declared with a reason, and there are $(names_in "$main_out" | wc -w) of them not answered"
  else
    fail "a name the guest imports is neither answered by the table this build produces nor declared"
  fi
  # The two names the module list missed, by name: 471 and 472 answered both on every host, and this row went on saying
  # they were unanswered because the list it read did not name their modules (docs/DECISIONS.md entry 475).
  for name in __isoc23_strtoul secure_getenv; do
    if grep -qx "$name" <<<"$(names_in "$main_out")"; then
      fail "$name is still unanswered by the table this build produces, which is the regression 471 and 472 fixed"
    else
      ok "$name is answered by the table this build produces, which is the answer the hand-kept module list got wrong"
    fi
  done
fi

# The mutation: a guest that imports a name nothing answers has to be reported, and the declaration check has to refuse
# it. Without this the row would be a sentence about a table nobody showed it disagreeing with.
if ! command -v g++ >/dev/null 2>&1; then
  echo "guest imports: the mutation is not run, because this host has no g++ to build the guest that imports a name nothing answers"
elif ! compiler_writes_elf "$work"; then
  echo "guest imports: the mutation check: skipped, this host's compiler does not produce an ELF object, so a guest it builds is not the shape this row measures"
else
  # No header: the name is declared here, so the guest builds on every host that has a C++ compiler, and the row prints the
  # name it chose and checks the table really does not answer it before it leans on it (docs/DECISIONS.md entry 476).
  absent_name=strlcpy
  cat > "$work/absent.cpp" <<'CPP'
extern "C" unsigned long strlcpy(char *dst, const char *src, unsigned long size);
extern "C" int guest_wants_an_absent_name(void) { return (int)strlcpy(0, 0, 0); }
CPP
  # Undefined symbols allowed on purpose: a shared object that imports a name nothing defines is exactly what this mutation
  # is about, and a linker that refuses to leave it undefined would fail the mutation for its own reason instead of
  # measuring the census (docs/DECISIONS.md entry 477).
  if ! g++ -shared -fPIC -Wl,--allow-shlib-undefined -o "$work/absent.so" "$work/absent.cpp" 2>"$work/absent.err"; then
    cat "$work/absent.err"
    fail "the guest that imports a name nothing answers did not build with undefined symbols allowed, so the mutation measured nothing"
  elif ! python3 -c 'import sys; sys.exit(0 if open(sys.argv[1], "rb").read(4) == b"\x7fELF" else 1)' "$work/absent.so"; then
    echo "guest imports: the mutation check: skipped, this host's compiler does not write an ELF object, so a guest it builds cannot be read by this tree's ELF reader and the census cannot be measured on it"
  else
    absent_out=$(example "$work/absent.so") || true
    echo "guest imports: the mutation guest imports $absent_name, a name declared by hand so no header is needed, and this row checked that the table does not answer it"
    if grep -qx "$absent_name" <<<"$(names_in "$absent_out")"; then
      ok "with a guest that imports $absent_name the same check reports it, so the check can fail"
      if check_guest "$work/absent.so" "a guest that imports a name nothing answers" >/dev/null 2>&1; then
        fail "the declaration check accepted a guest whose import nothing answers, so the check above proves nothing"
      else
        ok "and the declaration check refuses it by name, which is what makes the check above a check"
      fi
    else
      fail "a guest importing $absent_name was not reported, so either the table now answers it - pick another name for this mutation - or the check cannot fail, and either way this mutation proves nothing"
    fi
  fi
fi
# The ELF guard above is what turns a host that cannot build an ELF object into a skip rather than a red row, so it is
# checked against a file that is not ELF (docs/DECISIONS.md entry 477).
if ! python3 -c 'import sys; sys.exit(0 if open(sys.argv[1], "rb").read(4) == b"\x7fELF" else 1)' "$declared"; then
  ok "a file that is not ELF is read as not ELF, so the mutation's skip branch can tell the two apart"
else
  fail "a file that is not ELF was read as ELF, so the mutation's skip branch cannot tell them apart"
fi
if [ "$failures" -ne 0 ]; then
  echo "guest imports: verdict - $failures check(s) failed"
  exit 1
fi
echo "guest imports: verdict - every symbol the fixture guest imports is answered by the table this build produces or declared with a reason, the two names the hand-kept module list missed are answered, and a guest importing a name nothing answers is reported and refused"
