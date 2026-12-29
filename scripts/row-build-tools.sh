#!/usr/bin/env bash
# Every external program build.rs runs is found rather than assumed.
#
# Why a row: the Windows build failed four times, one program at a time - cl was not on PATH, then the shell was the WSL
# launcher, then the script path was one MSYS could not open, then the archiver was a bare `lib` the job did not have. Each
# layer was invisible until the one before it worked, and each fix bought one run. The class is a bare name: a program
# invoked by name is looked up by the host, and a host without it fails as something else. This row enumerates every
# Command::new in build.rs and refuses a bare name for anything but the shell, which is resolved by msys::resolve
# (docs/DECISIONS.md entry 871).
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
build=crates/shim/build.rs
programs=$(grep -o 'Command::new([^)]*)' "$build" | sort | uniq -c | sed 's/^ *//')
echo "build tools: build.rs runs:"
printf '%s\n' "$programs" | sed 's/^/build tools:   /'
# No bare program name except through a resolver. A literal that is not a path variable is a name the host resolves.
for bare in '"lib"' '"ar"' '"llvm-ar"' '"nm"' '"llvm-nm"' '"bash"' '"cc"' '"cl"'; do
  if grep -q "Command::new($bare)" "$build"; then
    echo "build tools: FAILED: build.rs runs $bare by bare name, and that is the shape that has cost four Windows runs"; exit 1
  fi
done
# And the resolvers have to be the ones that are there: the shell, a tool found on PATH, and the Windows discovery for the
# archiver that ships beside cl.
shell_calls=$(grep -c 'msys::resolve(' "$build" || true)
[ "$shell_calls" = 1 ] || { echo "build tools: build.rs calls msys::resolve $shell_calls time(s) and it must call it once"; exit 1; }
tool_calls=$(grep -c 'resolve_tool(' "$build" || true)
[ "$tool_calls" -ge 3 ] || { echo "build tools: build.rs resolves $tool_calls tool(s) through resolve_tool and the symbol reader and the archiver both need it"; exit 1; }
grep -q 'msys::find_tool(' "$build" || { echo "build tools: build.rs does not use msys::find_tool, so its refusal cannot name the paths it tried"; exit 1; }
# The Windows archiver comes from the compiler's own directory, so the script has to print it.
grep -q "printf 'lib=%s" scripts/windows-cc.sh || { echo "build tools: scripts/windows-cc.sh does not print the archiver beside cl"; exit 1; }
grep -q 'let lib = value("lib")' "$build" || { echo "build tools: build.rs does not read the archiver from the discovery output"; exit 1; }
# The scripts the build invokes for a shell get the same rule: a bare `bash` inside one is the name this build refuses,
# resolved again one layer down. The list is read from the constant build.rs uses, so a second script added there is scanned
# without anyone remembering to add it here.
for script in $(grep -o 'SCRIPT_ARG: &str = "[^"]*"' crates/shim/src/msys.rs | sed 's/.*"\(.*\)"/\1/'); do
  [ -f "$script" ] || { echo "build tools: $script is the script build.rs runs and it is not in the tree"; exit 1; }
  if grep -nE '(^|[;&|(]|\$\()[[:space:]]*bash[[:space:]]' "$script"; then
    echo "build tools: FAILED: $script runs a bare bash, and build.rs hands that script the shell it resolved for exactly this"
    exit 1
  fi
  grep -q 'ANYANDROID_CC_SHELL' "$script" || { echo "build tools: $script does not take the shell from ANYANDROID_CC_SHELL, so it resolves one itself"; exit 1; }
  grep -q 'ANYANDROID_CC_SHELL' "$build" || { echo "build tools: build.rs does not pass the resolved shell to $script"; exit 1; }
done
# And the passed shell is the one used, rather than one looked up again: the script is asked which shell it would run the
# nested include script with, and the answer has to be the value build.rs hands it.
got=$(ANYANDROID_CC_SHELL=/a/resolved/shell bash -c '. scripts/windows-cc.sh; win_cc_shell') || { echo "build tools: windows-cc.sh could not answer which shell it runs the nested scripts with"; exit 1; }
[ "$got" = /a/resolved/shell ] || { echo "build tools: windows-cc.sh answered $got and the shell build.rs passed is what it must use"; exit 1; }
# And the discovery's own tests, including the refusal that names every place it looked.
out=$(cargo test -p anyandroid-shim --lib msys 2>&1) || { printf '%s\n' "$out"; echo "build tools: the resolver's tests did not all pass"; exit 1; }
grep -q 'test result: ok. 6 passed' <<< "$out" || { printf '%s\n' "$out"; echo "build tools: the resolver's six tests did not all pass"; exit 1; }
echo "build tools: the shell, the symbol reader and the archiver are all found rather than assumed, the Windows archiver comes from the compiler's own directory, and a refusal names every path it tried"
