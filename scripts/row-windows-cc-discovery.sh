#!/usr/bin/env bash
# The one Windows C compiler discovery both the crate and the DLL use, checked on a host that has no Visual Studio.
#
# Why it exists: `crates/shim/build.rs` looked for `cl` on PATH and the runner does not have it there, while
# `scripts/build-shim-dll.sh` in the same job found it. Both now call `scripts/windows-cc.sh`, and the whole point of one
# discovery is that a wrong one is caught here rather than on a runner at five in the morning: this row fabricates the
# Visual Studio layout and the SDK under a scratch root and asks the functions the same questions the build asks
# (docs/DECISIONS.md entry 864).
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
failures=0

# Two toolsets, and the older one created first so a plain glob would answer it: the newest has to win, because the object
# and the link must come from the same toolset (docs/DECISIONS.md entry 523).
old="$scratch/vs/2022/Community/VC/Tools/MSVC/14.29.30133"
new="$scratch/vs/2022/Community/VC/Tools/MSVC/14.40.33807"
mkdir -p "$old/bin/HostX64/x64" "$new/bin/HostX64/x64" "$new/include"
: > "$old/bin/HostX64/x64/cl.exe"
: > "$new/bin/HostX64/x64/cl.exe"
mkdir -p "$scratch/kits/10.0.22621/ucrt" "$scratch/kits/10.0.22621/um" "$scratch/kits/10.0.22621/shared"

# The fabricated-root cases ask what the search answers when the only Visual Studio is the one this row built. On a host that
# has a real one, PATH and vswhere answer first and the case measures the machine instead of the code - which is what happened
# on the Windows runner, where the search answered C:\Program Files\Microsoft Visual Studio\18\Enterprise\.../cl.exe from
# the runner's own installation. So those cases run with this row's own stub directory and the shell's tools and nothing else,
# and the row asserts that none of those directories holds a cl or a vswhere: a directory added here that does would put the
# host back inside the case (docs/DECISIONS.md entry 867).
isolated_path="$scratch/bin:/usr/bin:/bin:/usr/local/bin"
# The shell's own tools with none of this row's stubs: the case that asks for an empty answer needs a PATH with no cl at all,
# and the stub cl this row puts first is itself an answer the search would find.
shell_path="/usr/bin:/bin:/usr/local/bin"
for dir in $(printf '%s' "$isolated_path" | tr ':' ' '); do
  for tool in cl.exe vswhere.exe; do
    if [ -e "$dir/$tool" ]; then
      echo "windows cc discovery: FAILED: $dir/$tool is on the isolated PATH, so the fabricated-root cases would read the host" >&2
      failures=$((failures + 1))
    fi
  done
done
echo "windows cc discovery: the fabricated-root cases run with a PATH of this row's stubs and the shell's tools, and none of its directories holds cl.exe or vswhere.exe"

found=$(PATH="$isolated_path" SHIM_VS_ROOTS="$scratch/vs" bash -c '. scripts/windows-cc.sh; win_cc_path') || found=""
if [ "$found" = "$new/bin/HostX64/x64/cl.exe" ]; then
  echo "windows cc discovery: the newest toolset wins: $found"
else
  echo "windows cc discovery: FAILED: the search answered '$found' and the newest toolset is $new/bin/HostX64/x64/cl.exe" >&2
  failures=$((failures + 1))
fi

# The include composition refuses here, and that is the answer on this host: the fabricated directories are POSIX paths, no
# cygpath is on PATH and they name no drive, so a Windows tool would be handed something it cannot open. The refusal is the
# point - the alternative is a POSIX list in cl's INCLUDE, which is C1083 on the runner (docs/DECISIONS.md entry 731).
# The refusal case runs with no cygpath on PATH at all: on a host where the fabricated path already converts, the refusal it
# asserts cannot happen, and a case that only holds on one host is measuring that host (docs/DECISIONS.md entry 870). Removing
# cygpath was not enough. `scripts/shim-path.sh` converts `/[A-Za-z]/*` inline with no external program at all, so on the
# runner - where `mktemp -d` lands under `/c/Users/...` - the fabricated path still converted and this case reported a POSIX
# include path being accepted, while on a host whose temp directory is `/tmp` it refused. The fabricated tree is built under
# `/tmp` now, whose first component is longer than one character, so the inline rewrite does not match it and the refusal is
# the answer on both hosts; the case asserts that premise first, so a host that could convert it says so by name instead of
# reporting the composition's success (docs/DECISIONS.md entry 874).
# The refusal case asserts agreement rather than a premise about the host, because two premises in a row turned out to be
# wrong about the runner: /tmp is mapped by MSYS, and /zz-no-drive came back as `C:\Program Files\Git\zz-no-drive`, since the
# MSYS root sits under Program Files there and every POSIX path converts through it (docs/DECISIONS.md entry 876). What is
# true on every host is that the composition and the primitive must give the same answer for the same list: refuse when
# `shim_win_path_list` refuses, and print exactly the bytes it prints when it converts. A host that converts the list is
# then measured rather than excused, and a host that refuses it is measured the same way.
posix_list="/zz-no-drive/kits/10.0.22621/um;/zz-no-drive/kits/10.0.22621/shared"
trap - ERR
set +e
primitive=$(PATH="$shell_path" bash -c '. scripts/shim-path.sh; shim_win_path_list "$1"' _ "$posix_list" 2>/dev/null)
primitive_rc=$?
PATH="$shell_path" bash scripts/shim-cl-include.sh "$posix_list" > "$scratch/inc.out" 2> "$scratch/inc.err"
composition_rc=$?
set -e
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
if [ "$primitive_rc" -eq 0 ]; then
  if [ "$composition_rc" -ne 0 ]; then
    echo "windows cc discovery: FAILED: the conversion prints '$primitive' and the composition refused it: $(cat "$scratch/inc.err")" >&2
    failures=$((failures + 1))
  elif [ "$(cat "$scratch/inc.out")" = "$primitive" ]; then
    echo "windows cc discovery: this host converts the fabricated list, and the composition prints exactly the conversion's bytes: $primitive"
  else
    echo "windows cc discovery: FAILED: the composition printed '$(cat "$scratch/inc.out")' and the conversion prints '$primitive'" >&2
    failures=$((failures + 1))
  fi
else
  if [ "$composition_rc" -eq 0 ]; then
    echo "windows cc discovery: FAILED: the conversion refuses the list and the composition accepted it: $(cat "$scratch/inc.out")" >&2
    failures=$((failures + 1))
  elif grep -q 'cannot be converted' "$scratch/inc.err"; then
    echo "windows cc discovery: this host cannot convert the fabricated list, and the composition refuses it with that reason"
  else
    echo "windows cc discovery: FAILED: the refusal does not say why: $(cat "$scratch/inc.err")" >&2
    failures=$((failures + 1))
  fi
fi

# The form build.rs uses: run it, read two lines. The include is empty here for the reason above, and the compiler is named.
out=$(PATH="$isolated_path" SHIM_VS_ROOTS="$scratch/vs" SHIM_SDK_INCLUDE_ROOT="$scratch/kits" bash scripts/windows-cc.sh)
case "$out" in
  *"cc=$new/bin/HostX64/x64/cl.exe"*) echo "windows cc discovery: the script form prints the compiler it found" ;;
  *) echo "windows cc discovery: FAILED: the script form printed: $out" >&2; failures=$((failures + 1)) ;;
esac
case "$out" in
  *"include="*) echo "windows cc discovery: the script form prints an include line even when the path cannot be converted" ;;
  *) echo "windows cc discovery: FAILED: the script form printed no include line: $out" >&2; failures=$((failures + 1)) ;;
esac

# The bytes: what the composition hands over has to be what shim-cl-include.sh printed for the same input, compared with
# cmp rather than described. A cygpath stub is on PATH so the conversion succeeds here, which is the case the runner is in.
mkdir -p "$scratch/bin"
cat > "$scratch/bin/cygpath" <<'STUB'
#!/usr/bin/env bash
# The stub the row uses to make a POSIX path convertible, so the composition can be compared byte for byte on this host.
printf 'C:%s' "$2"
STUB
chmod +x "$scratch/bin/cygpath"
want=$(PATH="$scratch/bin:$PATH" bash -c '. scripts/shim-crt.sh; inc=$(shim_crt_include "$1" "$2"); bash scripts/shim-cl-include.sh "$inc"' _ "$new/bin/HostX64/x64/cl.exe" "$scratch/kits")
got=$(PATH="$scratch/bin:$PATH" SHIM_SDK_INCLUDE_ROOT="$scratch/kits" bash -c '. scripts/windows-cc.sh; win_cc_include "$1"' _ "$new/bin/HostX64/x64/cl.exe")
printf '%s' "$want" > "$scratch/want.txt"
printf '%s' "$got" > "$scratch/got.txt"
if [ -n "$want" ] && cmp -s "$scratch/want.txt" "$scratch/got.txt"; then
  echo "windows cc discovery: the composition hands over exactly what shim-cl-include.sh printed: $got"
else
  echo "windows cc discovery: FAILED: the composition gave '$got' and shim-cl-include.sh printed '$want'" >&2
  failures=$((failures + 1))
fi

# The point cl reads. A stub cl first on PATH records the INCLUDE it was handed, scripts/shim-cl-probe.sh is the one place
# that invokes it, and the bytes recorded are compared with what the composition printed. This is the check the row that
# guards this property should have had from the start: it fails an overwritten value, an emptied export and an emptied probe
# in one look at what cl received (docs/DECISIONS.md entry 864).
cat > "$scratch/bin/cl" <<'STUB'
#!/usr/bin/env bash
# Records the INCLUDE cl was handed and produces the object the caller expects, so the probe script's own check passes.
for a in "$@"; do
  case "$a" in
    -Fo*) : > "${a#-Fo}" ;;
  esac
done
printf '%s' "$INCLUDE" > "$CL_INCLUDE_RECORD"
exit 0
STUB
chmod +x "$scratch/bin/cl"
printf 'int main(void) { return 0; }\n' > "$scratch/probe.c"
CL_INCLUDE_RECORD="$scratch/recorded.txt" PATH="$scratch/bin:$PATH" \
  bash scripts/shim-cl-probe.sh "$scratch/bin/cl" "$scratch/probe.c" "$scratch/probe.obj" "$got" > "$scratch/probe.log" 2>&1 || {
  cat "$scratch/probe.log"; echo "windows cc discovery: FAILED: the probe script did not run against the stub cl" >&2; failures=$((failures + 1)); }
if [ -f "$scratch/recorded.txt" ] && cmp -s "$scratch/recorded.txt" "$scratch/got.txt"; then
  echo "windows cc discovery: the INCLUDE cl received is the composition's bytes, recorded by a stub cl and compared with cmp"
else
  echo "windows cc discovery: FAILED: cl recorded '$(cat "$scratch/recorded.txt" 2>/dev/null)' and the composition gave '$got'" >&2
  failures=$((failures + 1))
fi

# And it has to be able to find nothing: a root with no Visual Studio is an empty answer, not a guess.
empty=$(PATH="$shell_path" SHIM_VS_ROOTS="$scratch/absent" bash -c '. scripts/windows-cc.sh; win_cc_path') || empty=""
if [ -z "$empty" ]; then
  echo "windows cc discovery: a root with no Visual Studio answers nothing rather than a path"
else
  echo "windows cc discovery: FAILED: a root with no Visual Studio answered '$empty'" >&2
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  echo "windows cc discovery: $failures case(s) failed"
  exit 1
fi
echo "windows cc discovery: the newest toolset wins, the include composition gives the same answer as the conversion primitive for the same list - the same refusal or the same bytes - so the case measures the code rather than this host, the script form prints the compiler and an include line, and a host with no Visual Studio answers nothing"
