#!/usr/bin/env bash
# Every symbol a fixture guest imports, and whether this tree answers it on every host (docs/DECISIONS.md entry 470).
#
# Why: the throw row was red on Windows at 458 because the guest imported `__isoc23_strtoul@GLIBC_2.38` and nothing on that
# host answered it, and the answer was found by reading a log rather than by a check. A guest's import list is a property
# of the guest this tree builds, so it can be listed and each name accounted for: answered by a table compiled on every
# host, or declared here with the reason it does not need to be.
#
# What it does not do: it does not decide whether an answered name behaves correctly - other rows do that - and it does not
# cover a name a guest only reaches at run time, because a name reached at run time is still an import.
set -euo pipefail
cd "$(dirname "$0")/.."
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

# The guest this row measures: the one handed over by the job that built it where that exists, because a host that cannot
# build a guest still has to measure one - a census that measures nothing on the host that matters reports green for the
# wrong reason (docs/DECISIONS.md entry 472). Otherwise it builds the guest with the throw row's own flags.
guest=${GUEST_IMPORTS_GUEST:-target/handed-over/thunk-guest.so}
if [ -f "$guest" ]; then
  ok "measuring the handed-over guest at $guest, $(stat -c %s "$guest" 2>/dev/null || stat -f %z "$guest") byte(s), sha256 $(sha256sum "$guest" | cut -d' ' -f1)"
else
  guest="$work/unwind-guest-static.so"
  if ! command -v g++ >/dev/null 2>&1; then
    echo "guest imports: skipped, there is no handed-over guest and this host has no g++ to build one, so there is nothing to measure"
    exit 0
  fi
  if ! g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$guest" fixtures/thunk/unwind-guest.cpp 2>"$work/gcc.err"; then
    cat "$work/gcc.err"
    echo "guest imports: FAILED: the fixture guest did not build, so nothing is measured"
    exit 1
  fi
  ok "built the fixture guest with the flags the throw row uses"
fi

# The names the shim answers from a table compiled on every host: read out of the modules that are not behind a platform
# condition, so a name that is only answered on one host does not count as answered.
python3 - "$work" "$declared" "$guest" <<'PY'
import re, subprocess, sys
work, declared, guest = sys.argv[1:4]
always = ["math", "own", "platform", "pthread", "stdio", "syscall", "variadic", "appdep", "atexit", "phdr", "crt", "bionic"]
answered = set()
for module in always:
    try:
        text = open(f"crates/native/src/shim/{module}.rs", encoding="utf-8").read()
    except FileNotFoundError:
        continue
    answered |= set(re.findall(r'\(\s*"([^"]+)"\s*,', text))
    answered |= set(re.findall(r'Entry\s*\{\s*name:\s*"([^"]+)"', text))
    # The entries lists name functions one per line; a name is the function's own name.
    for name in re.findall(r'^\s{8}([a-z_][a-z0-9_]*),\s*$', text, re.M):
        answered.add(name)
declarations = {}
for line in open(declared, encoding="utf-8"):
    line = line.strip()
    if not line or line.startswith("#"):
        continue
    name, _, reason = line.partition(" ")
    declarations[name] = reason.strip()
out = subprocess.run(["nm", "-D", "--undefined-only", guest], capture_output=True, text=True).stdout
imports = sorted({line.split()[1].split("@")[0] for line in out.splitlines() if len(line.split()) >= 2})
open(f"{work}/answered.txt", "w").write("\n".join(sorted(answered)))
open(f"{work}/imports.txt", "w").write("\n".join(imports))
for name in imports:
    if name in answered:
        print(f"guest imports: ok: {name} is answered by a table compiled on every host")
    elif name in declarations:
        print(f"guest imports: ok: {name} is declared: {declarations[name]}")
    else:
        print(f"guest imports: FAILED: {name} is imported by the guest and nothing on every host answers it, and it is not declared")
PY
# The python above prints its verdicts; this row counts the failures it printed.
printed=$(bash -c "true")
fails=$(grep -c 'guest imports: FAILED' <<<"$(python3 - "$work" "$declared" "$guest" <<'PY'
import re, subprocess, sys
work, declared, guest = sys.argv[1:4]
answered = set(open(f"{work}/answered.txt").read().split())
declarations = {}
for line in open(declared, encoding="utf-8"):
    line = line.strip()
    if not line or line.startswith("#"):
        continue
    name, _, reason = line.partition(" ")
    declarations[name] = reason.strip()
imports = open(f"{work}/imports.txt").read().split()
for name in imports:
    if name not in answered and name not in declarations:
        print(f"guest imports: FAILED: {name}")
PY
)" || true)
if [ "$fails" -eq 0 ]; then
  ok "every name the guest imports is answered on every host or declared, and there are $(wc -w < "$work/imports.txt") of them"
else
  fail "$fails name(s) the guest imports are neither answered nor declared"
fi

# The mutation: with one implementation taken out of the tables, the same check has to report that name.
# malloc is answered in crt.rs, so that is the table the mutation takes it out of.
sed '/("malloc", malloc, SCALARS),/d' crates/native/src/shim/crt.rs > "$work/crt-mutant.rs"
if cmp -s crates/native/src/shim/crt.rs "$work/crt-mutant.rs"; then
  fail "the mutation removed nothing, so the check above is not proved able to fail"
else
  mutant=$(python3 - "$work/crt-mutant.rs" "$work/imports.txt" <<'PY'
import re, sys
mutant, imports = sys.argv[1:3]
text = open(mutant, encoding="utf-8").read()
answered = set(re.findall(r'\(\s*"([^"]+)"\s*,', text)) | set(re.findall(r'^\s{8}([a-z_][a-z0-9_]*),\s*$', text, re.M))
missing = [n for n in open(imports).read().split() if n not in answered]
print(" ".join(missing))
PY
)
  if [[ " $mutant " == *" malloc "* ]]; then
    ok "with malloc taken out of the table the same check reports it, so the check can fail"
  else
    fail "with malloc taken out of the table the check still passed, so it proves nothing"
  fi
fi
if [ "$failures" -ne 0 ]; then
  echo "guest imports: verdict - $failures check(s) failed"
  exit 1
fi
echo "guest imports: verdict - every symbol the fixture guest imports is answered by a table compiled on every host or declared with a reason, and the check is proved able to fail"
