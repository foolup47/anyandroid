#!/usr/bin/env bash
# A narrowed chain run reaches its trap, and the bound check reads the child rather than the parent's own lists
# (docs/DECISIONS.md entry 721).
#
# Why this row exists: on this host the measured object completes its load in the first run, so the narrowed runs - the
# ones the Windows probe needs - never execute here, and two defects lived in them unseen. The first was a branch that
# matched the phrase the child prints when it BINDS `trap_c` rather than the line it prints when it dies in it, so a
# child that died in group b was read as "the search is wrong" and the loop stopped two runs early while the row printed
# 8 of 8. The second was a bound check that summed vectors the parent had just built, which is a tautology and stayed
# true when the child was handed an empty set. This row builds an object whose constructor calls one of eight undefined
# names, so the search narrows here, and it drives the empty-set mutation through `CHAIN_DROP_OUTSIDE`.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "chain narrowing" "builds ELF fixtures with the host's compiler and loads them in a Linux process"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "chain narrowing: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/fixture.c" <<'C'
extern void t1(void), t2(void), t3(void), t4(void), t5(void), t6(void), t7(void), t8(void);
/* Every name is referenced, so every one is an import the loader has to bind; the constructor calls one of them, so the
   search has a single answer and it is not the first name in the list. */
void *all_of_them[] = { (void *)t1, (void *)t2, (void *)t3, (void *)t4,
                        (void *)t5, (void *)t6, (void *)t7, (void *)t8 };
__attribute__((constructor)) static void start(void) { t5(); }
int fixture_entry(void) { return 7; }
C
cc -O2 -fPIC -shared -Wl,-soname,libnarrowfixture.so -o "$work/libnarrowfixture.so" "$work/fixture.c"

clean=$(cargo run -q -p anyandroid-native --example chain -- "$work/libnarrowfixture.so" 2>&1) || true
printf '%s\n' "$clean" | grep -E '^(run [0-9]+: |the object.s start-up|checks: |check: )' | sed 's/^/chain narrowing: /' | tail -14

if ! grep -q 'the object.s start-up code reaches t5 first' <<<"$clean"; then
  fail "the search did not name t5, so the narrowed runs this row exists for did not reach their trap"
fi
if grep -q 'the search had already excluded it' <<<"$clean"; then
  fail "a run died in trap_c, so a name the search had excluded was reached and the narrowing is wrong"
fi
narrowed=$(printf '%s\n' "$clean" | grep -c 'outside the candidate set' || true)
if [ "$narrowed" -lt 1 ]; then
  fail "no run was narrowed, so this row did not exercise the path it is about"
fi
if ! grep -q '^checks: 8 of 8 passed$' <<<"$clean"; then
  fail "the probe's own checks did not all pass on the fixture: $(printf '%s\n' "$clean" | grep '^checks: ' | tail -1)"
fi

# The mutation: the child handed an empty third set, which is the 719 defect. The bound check must red, and it must red on
# the child's own counts - the two checks that redded by accident at 719 are not this one.
mutated=$(CHAIN_DROP_OUTSIDE=1 cargo run -q -p anyandroid-native --example chain -- "$work/libnarrowfixture.so" 2>&1) || true
if ! grep -q 'every name nothing provides was bound - and every run bound the whole set, so a narrowed run still covered every name: FAILED' <<<"$mutated"; then
  fail "the empty-set mutation did not red the bound check itself, so that check cannot fail for the reason it names"
else
  echo "chain narrowing: the empty-set mutation reds the bound check, from the child's own bind lines"
fi
if ! grep -q '^checks: 5 of 8 passed$' <<<"$mutated"; then
  fail "the mutation must leave 5 of 8: the bound check reds and so do the two ending checks, because a child handed a subset has its load refused and a refused load reaches no ending; the run printed $(grep '^checks: ' <<<"$mutated" | tail -1)"
fi

if [ "$failures" -ne 0 ]; then
  echo "chain narrowing: verdict - $failures check(s) failed"
  exit 1
fi
echo "chain narrowing: verdict - a narrowed run reaches its trap, the search names t5, and the bound check reds when the child is handed an empty set"
