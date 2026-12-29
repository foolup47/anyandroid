#!/bin/bash
# Does the shim's Windows path conversion convert, pass through, or refuse - and does it refuse for the right reason?
# (docs/DECISIONS.md entry 726)
#
# The defect: `scripts/build-shim-dll.sh` called `win_path` at line 81 and defined it at line 126, so on a host where cl exists
# bash printed "win_path: command not found" twice, the linker was handed POSIX paths, and it answered LNK1104 three steps
# later. Where cl was absent the call never happened and the script passed - the same script, the same DLL, two runners, two
# answers. And the definition it did have returned its input unchanged when cygpath was absent, which is the same failure with
# a quieter voice.
#
# What this row does: runs `scripts/shim-path.sh` in a bash whose PATH holds only the tools the function needs, so cygpath's
# presence is this row's decision and not the host's, and drives four inputs - a Windows path, an MSYS drive path with no
# cygpath, a POSIX path with no drive and no cygpath, and an MSYS drive path with a cygpath stub on PATH. Each case asserts the
# exact bytes or the exact refusal.
#
# It can fail for the reason it names: the third case reds if the function stops refusing, and the second reds if the inline
# rewrite returns its input unchanged - which is what the old function did.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

root=$(pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -p "$scratch/bin"
# The interpreter this row starts, by its own path: see the pre-flight below for why it is not looked up through the PATH under test.
interp=$(command -v bash) || { echo "shim path: bash is not on PATH, so nothing here can run" >&2; exit 1; }
for tool in bash tr; do
  path=$(command -v "$tool") || { echo "shim path: $tool is not on PATH, so the case that needs it cannot run" >&2; exit 1; }
  ln -s "$path" "$scratch/bin/$tool"
done
# The interpreter's own libraries travel with it. On MINGW bash is a dynamically linked executable that needs msys-2.0.dll, and
# a PATH holding only the scratch bin left it unable to load: "bash: error while loading shared libraries: ?: cannot open shared
# object file", exit 127. That is the same failure 726's env -i and 728's launcher change were chasing, and it is why the row
# could not run on the host it guards (docs/DECISIONS.md entry 734). The libraries are copied in, and cygpath is not: the
# isolation this row exists for is that cygpath is absent, not that the interpreter is crippled.
bash_dir=$(dirname "$(command -v bash)")
for lib in "$bash_dir"/*.dll; do
  [ -e "$lib" ] || continue
  ln -s "$lib" "$scratch/bin/$(basename "$lib")" 2>/dev/null || cp "$lib" "$scratch/bin/" 2>/dev/null || true
done
# The pre-flight's own words: it must print the exec attempt's status and whatever the attempt said, including when it said
# nothing. On the runner the row red for the right reason and printed an empty field after the colon, so the loader's own
# words were lost and the next run had nothing to read (docs/DECISIONS.md entry 736).
# What the directory holds, entry by entry, printed before the attempt: on the runner the pre-flight printed status 127 with
# an empty message, so the loader said nothing and the next run needs the state instead of a guess - whether the DLLs were
# copied in, and whether the interpreter there is a link or a copy (docs/DECISIONS.md entry 759).
listing() { # directory
  local dir=$1 entry target kind count=0
  if [ ! -d "$dir" ]; then
    echo "shim path:   $dir is not a directory on this host, so there is nothing in it to hand over"
    return 0
  fi
  for entry in "$dir"/*; do
    [ -e "$entry" ] || [ -L "$entry" ] || continue
    count=$((count + 1))
    if [ -L "$entry" ]; then
      target=$(readlink "$entry" 2>/dev/null || echo 'a link whose target cannot be read')
      kind="a link to $target"
      [ -e "$entry" ] || kind="$kind, which does not resolve here"
    elif [ -f "$entry" ]; then
      # The size is asked for in a way that cannot end this row: a listing that runs `wc -c` under `set -Eeuo pipefail` exits
      # on the first entry it cannot read, which is the exec attempt this listing exists to explain, so an unreadable file
      # prints as unreadable and the row carries on (docs/DECISIONS.md entry 760).
      # The mode is printed as well as the size, and whether the file is executable: a copy that lost its execute bit
      # refuses silently, and a listing without the mode cannot tell that from a missing DLL (docs/DECISIONS.md entry 761).
      mode=$(ls -ld "$entry" 2>/dev/null | cut -c1-10) || mode="a mode this host will not report"
      if [ -x "$entry" ]; then executable=", executable"; else executable=", not executable"; fi
      if size=$(wc -c <"$entry" 2>/dev/null); then
        kind="a file of $(printf '%s' "$size" | tr -d ' ') byte(s), mode ${mode:-unknown}$executable"
      else
        kind="a file whose size cannot be read here, mode ${mode:-unknown}$executable"
      fi
    else
      kind="neither a file nor a link"
    fi
    echo "shim path:   in $dir: $(basename "$entry") is $kind"
  done
  echo "shim path:   $dir holds $count entr(y/ies) in total"
}
preflight() { # directory to put on PATH for the attempt, and optionally the interpreter to start by its own path
  local rc=0
  listing "$1"
  # The interpreter by the path `command -v bash` returned, not by a lookup through the directory under test: on MINGW a bash
  # started with a PATH that holds only the scratch directory does not resolve itself and exits 127 with nothing on stderr,
  # while the directory visibly holds `bash` at 2449886 bytes and `msys-2.0.dll` at 3396703 (docs/DECISIONS.md entry 801).
  # The isolation this row is about is that `cygpath` is absent from PATH, not that the interpreter cannot be found, so the
  # path is given and the PATH is still the restricted one. The dead-bash case below passes no interpreter on purpose: there
  # the point is that the stub is found through PATH and run, so the lookup is the thing being measured.
  if [ -n "${2:-}" ]; then
    PATH="$1" "$2" -c 'exit 0' 2>"$scratch/load.err" || rc=$?
  else
    PATH="$1" bash -c 'exit 0' 2>"$scratch/load.err" || rc=$?
  fi
  load_why=$(cat "$scratch/load.err" 2>/dev/null || true)
  echo "shim path:   the exec attempt with PATH=$1: status $rc"
  echo "shim path:   what it said: ${load_why:-<empty>}"
  return "$rc"
}
# The pre-flight can fail for the reason it names: a bash that dies at load with MINGW's message must have that message
# printed beside its status. The stub is a script, so the kernel runs it through the host's real /bin/bash and the message
# is the stub's own - the shape the runner produced, without needing the runner.
mkdir -p "$scratch/deadbash"
cat > "$scratch/deadbash/bash" <<'STUB'
#!/bin/bash
echo "bash: error while loading shared libraries: ?: cannot open shared object file: No such file or directory" >&2
exit 127
STUB
chmod +x "$scratch/deadbash/bash"
dead="$(preflight "$scratch/deadbash" 2>&1)" || true
case "$dead" in
  *"status 127"*"cannot open shared object file"*) echo "shim path: the pre-flight prints the loader's own words beside its status" ;;
  *) echo "shim path: FAILED: the pre-flight lost the loader's words, so a red here cannot say why: $dead" >&2; exit 1 ;;
esac

# Both properties, asserted rather than assumed: the interpreter runs inside the restricted PATH, and cygpath is not there.
if ! preflight "$scratch/bin" "$interp"; then
  echo "shim path: FAILED: the interpreter cannot start inside the row's own PATH, so every case below would measure nothing" >&2
  echo "shim path:   bash it resolved: $(command -v bash || echo none)" >&2
  exit 1
fi
if PATH="$scratch/bin" "$interp" -c 'command -v cygpath' >/dev/null 2>&1; then
  echo "shim path: FAILED: cygpath is visible inside the restricted PATH, so the row cannot decide whether a conversion used it" >&2
  exit 1
fi
echo "shim path: the interpreter starts inside the row's PATH and cygpath is absent from it"
failures=0

# Runs the function with the scratch PATH, printing the conversion or the refusal's first line.
convert() {
  # PATH is overridden rather than cleared with `env -i`, because `env -i ... bash -c` did not start bash on MINGW. It still
  # does not, so the row no longer reasons about why: when the launcher fails it prints which bash it resolved, whether that
  # file exists, the status and the PATH it was given, and lets the next run say which of those is wrong (docs/DECISIONS.md
  # entry 731).
  local rc=0
  PATH="$scratch/bin" SHIM_PATH="$root/scripts/shim-path.sh" "$interp" -c '. "$SHIM_PATH"; shim_win_path "$1"' _ "$1" 2>"$scratch/err" || rc=$?
  if [ "$rc" -eq 126 ] || [ "$rc" -eq 127 ]; then
    echo "shim path: the launcher could not run shim_win_path for '$1': status $rc" >&2
    echo "shim path:   bash it resolved: $(command -v bash || echo none)" >&2
    echo "shim path:   that file exists: $([ -x "$(command -v bash 2>/dev/null || echo /nonexistent)" ] && echo yes || echo no)" >&2
    echo "shim path:   PATH it was given: $scratch/bin" >&2
    echo "shim path:   what it said: $(cat "$scratch/err")" >&2
  fi
  return "$rc"
}

check() { # name expected actual
  if [ "$2" = "$3" ]; then
    echo "shim path: $1: $3"
  else
    echo "shim path: FAILED: $1: expected '$2' and got '$3'" >&2
    failures=$((failures + 1))
  fi
}

# 0. The isolation is the row's, not the host's: a cygpath stub on the OUTER PATH must be invisible inside the run, because
# dropping `env -i` to make MINGW start bash could otherwise hand the decision back to the host (docs/DECISIONS.md entry 729).
mkdir -p "$scratch/outer"
cat > "$scratch/outer/cygpath" <<'STUB'
#!/bin/bash
echo "OUTER-CYGPATH-SHOULD-NOT-BE-SEEN"
STUB
chmod +x "$scratch/outer/cygpath"
# `convert` is the row's own launcher, so the stub goes on this script's PATH for one call: if the launcher stopped overriding
# PATH, the stub would answer and the case below would read its word instead of the inline rewrite.
outer=$(PATH="$scratch/outer:$PATH" convert '/c/Users/me/a.obj')
check "a cygpath on the outer PATH is invisible inside the launcher" 'C:/Users/me/a.obj' "$outer"

# 1. A path already in Windows form is passed through byte for byte.
check "a Windows path passes through" 'C:/Users/me/a.obj' "$(convert 'C:/Users/me/a.obj')"

# 2. An MSYS drive path with no cygpath on PATH is rewritten inline, and the result is not its input.
out=$(convert '/c/Users/me/a.obj')
check "an MSYS drive path is rewritten without cygpath" 'C:/Users/me/a.obj' "$out"
if [ "$out" = '/c/Users/me/a.obj' ]; then
  echo "shim path: FAILED: the rewrite returned its input unchanged, which is the old function's behaviour" >&2
  failures=$((failures + 1))
fi

# 3. A POSIX path with no drive and no cygpath is refused, and the refusal names the path and what is missing.
if convert '/tmp/anyandroid/a.obj' >/dev/null; then
  echo "shim path: FAILED: a path that names no drive was converted instead of refused" >&2
  failures=$((failures + 1))
else
  grep -q "cannot convert '/tmp/anyandroid/a.obj' to a Windows path" "$scratch/err" || {
    echo "shim path: FAILED: the refusal does not name the path it could not convert" >&2; failures=$((failures + 1)); }
  grep -q 'cygpath is not on PATH' "$scratch/err" || {
    echo "shim path: FAILED: the refusal does not say what is missing" >&2; failures=$((failures + 1)); }
  echo "shim path: a POSIX path with no drive is refused, naming the path and what is missing"
fi

# 4. The list form, which is what cl's INCLUDE is: every entry converted, joined with `;`, and a list with one entry that
# cannot be converted refused rather than handed over half-converted. Nothing in the tree drove this function, so the fix
# that converts the include path could have been deleted without a row noticing (docs/DECISIONS.md entry 732).
list_out=$(PATH="$scratch/bin" SHIM_PATH="$root/scripts/shim-path.sh" "$interp" -c '. "$SHIM_PATH"; shim_win_path_list "$1"' _ "/c/sdk/ucrt;/c/sdk/um" 2>/dev/null)
check "a list of MSYS directories is converted entry by entry" "C:/sdk/ucrt;C:/sdk/um" "$list_out"

# 4b. The rewrite must need no external command, because the PATH it runs under on the Windows runner holds the interpreter
# and its DLLs and nothing else - no `tr`, no `printf`. The first version of the inline branch piped the drive letter through
# `tr`, so on that host the drive came back empty and the conversion printed `:/Users/me/a.obj` where `C:/Users/me/a.obj` was
# due. A PATH with nothing on it is the same condition on every host, which is what makes this case able to fail here rather
# than only on the runner (docs/DECISIONS.md entry 813).
bare=$(PATH=/nonexistent SHIM_PATH="$root/scripts/shim-path.sh" "$interp" -c '. "$SHIM_PATH"; shim_win_path "$1"' _ "/c/Users/me/a.obj" 2>"$scratch/bareerr")
check "the inline rewrite needs no external command" 'C:/Users/me/a.obj' "$bare"
if [ "$bare" != 'C:/Users/me/a.obj' ]; then
  echo "shim path:   with nothing on PATH it printed '$bare'; the drive letter must come from the shell, not from a command" >&2
  echo "shim path:   what the launcher said: $(cat "$scratch/bareerr")" >&2
fi
rc=0
PATH="$scratch/bin" SHIM_PATH="$root/scripts/shim-path.sh" "$interp" -c '. "$SHIM_PATH"; shim_win_path_list "$1"' _ "/c/sdk/ucrt;/no-drive/here" >/dev/null 2>"$scratch/listerr" || rc=$?
if [ "$rc" -ne 0 ]; then
  echo "shim path: a list with one unconvertible entry is refused, so a half-converted INCLUDE never reaches cl"
else
  echo "shim path: FAILED: a list with an unconvertible entry was converted instead of refused" >&2
  failures=$((failures + 1))
fi

# 5. The build passes the converted list, not the raw one: this is the wiring, and a row that only drove the function would
# miss a call site that kept handing cl the MSYS list (docs/DECISIONS.md entry 732).
# The value cl receives, driven rather than grepped: the script's standard output is what the build assigns to INCLUDE, so the
# row compares bytes. A check on the variable's spelling passed while the value was unconverted (docs/DECISIONS.md entry 734).
value_rc=0
value=$(PATH="$scratch/bin" "$interp" scripts/shim-cl-include.sh "/c/sdk/ucrt;/c/sdk/um" 2>"$scratch/value.err") || value_rc=$?
if [ "$value_rc" -eq 0 ]; then
  check "the value cl receives is the converted list" "C:/sdk/ucrt;C:/sdk/um" "$value"
else
  echo "shim path: FAILED: the include value could not be produced: $(cat "$scratch/value.err")" >&2
  failures=$((failures + 1))
fi
refuse_rc=0
PATH="$scratch/bin" "$interp" scripts/shim-cl-include.sh "/c/sdk/ucrt;/no-drive/here" >/dev/null 2>"$scratch/value2.err" || refuse_rc=$?
if [ "$refuse_rc" -ne 0 ]; then
  echo "shim path: an include value that cannot be converted is refused, so cl never sees a half-converted list"
else
  echo "shim path: FAILED: an unconvertible include value was produced instead of refused" >&2
  failures=$((failures + 1))
fi
# And the build must hand cl the bytes that composition produced. Three greps for a variable's spelling is the defect
# `scripts/shim-cl-include.sh` records at its own head: a row stayed green while the value handed over was wrong, because a
# substring matched somewhere. So this is pinned at the point cl reads it - the bytes are compared - and the one place the
# value can come from is counted rather than grepped for a word (docs/DECISIONS.md entries 735 and 864).
handoff_ok() {
  local file=$1 assigned exported probe refusal
  # Counts, not substrings: one assignment, one export, one probe argument, one refusal.
  assigned=$(grep -cE '(^ *|! )crt_include_win=' "$file" || true)
  exported=$(grep -c 'INCLUDE="$crt_include_win"' "$file" || true)
  probe=$(grep -c 'shim-cl-probe.sh "$cl_path".*"$crt_include_win"' "$file" || true)
  refusal=$(grep -c 'if ! crt_include_win=$(win_cc_include "$cl_path"); then' "$file" || true)
  [ "$assigned" = 1 ] && [ "$exported" = 1 ] && [ "$probe" = 1 ] && [ "$refusal" = 1 ]
}
# The cut's own file first: the positive case. Without this the row proves four mutations are refused and never asks whether
# the file it ships is accepted, which is how a second assignment appended after the composition passed it (docs/DECISIONS.md
# entry 864).
if handoff_ok scripts/build-shim-dll.sh; then
  echo "shim path: build-shim-dll.sh takes cl's INCLUDE from one composition, for the probe and for the export, and refuses when it is refused"
else
  echo "shim path: FAILED: build-shim-dll.sh's include handoff is not one composition feeding both cl invocations" >&2
  failures=$((failures + 1))
fi
for mutation in 's/shim-cl-probe.sh "$cl_path"/shim-cl-probe.sh "$empty"/' 's/export INCLUDE="$crt_include_win"/export INCLUDE=""/' 's/if ! crt_include_win=$(win_cc_include "$cl_path"); then/if false; then/' 's/^  if \[ -n "$crt_include_win" \]; then/  crt_include_win=""\n  if [ -n "$crt_include_win" ]; then/'; do
  sed "$mutation" scripts/build-shim-dll.sh > "$scratch/mutated-dll.sh"
  if cmp -s scripts/build-shim-dll.sh "$scratch/mutated-dll.sh"; then
    echo "shim path: FAILED: a mutation of the handoff did not apply, so the check was not tested: $mutation" >&2
    failures=$((failures + 1))
  elif handoff_ok "$scratch/mutated-dll.sh"; then
    echo "shim path: FAILED: the handoff check accepted a build with $mutation" >&2
    failures=$((failures + 1))
  else
    echo "shim path: the handoff check refuses a build with: $mutation"
  fi
done

# 6. cygpath is preferred when it exists: a stub that answers with its own word proves the function asked it.
cat > "$scratch/bin/cygpath" <<'STUB'
#!/bin/bash
echo "CYGPATH-ANSWER"
STUB
chmod +x "$scratch/bin/cygpath"
check "cygpath is preferred when it is on PATH" 'CYGPATH-ANSWER' "$(convert '/tmp/anyandroid/a.obj')"

if [ "$failures" -ne 0 ]; then
  echo "shim path: $failures case(s) failed" >&2
  exit 1
fi
echo "shim path: the conversion passes through, rewrites, prefers cygpath, and refuses what it cannot convert"
