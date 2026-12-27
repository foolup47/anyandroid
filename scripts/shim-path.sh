# Convert a path for a Windows tool, or say why it cannot be converted (docs/DECISIONS.md entry 726).
#
# Why this is its own file: `scripts/build-shim-dll.sh` called `win_path` at line 81 and defined it at line 126, so on a host
# where cl exists - the branch that converts the probe's paths - the call ran before the definition and bash printed
# "win_path: command not found" twice. The linker was then handed POSIX paths and answered LNK1104 three steps later, which
# reads as a linker fault. On a host where cl was absent the call never happened and the script passed, which is why the same
# script built the same DLL on one runner and not another (docs/DECISIONS.md entry 726).
#
# What it does, in order: a path already in Windows form is passed through untouched; `cygpath -w` is used when it exists; a
# path under an MSYS drive mount (`/c/...`) is rewritten inline when cygpath is absent; anything else fails, naming the path and
# what is missing, rather than handing a POSIX path to a Windows tool.
#
# It can fail for the reason it names: `scripts/row-shim-path-conversion.sh` drives all four cases, including the one that must
# refuse, and reds if the refusal stops happening or the inline rewrite returns its input unchanged.

# Convert a `;`-separated list of directories, refusing if any of them cannot be converted. cl is handed `INCLUDE` in Windows
# form; a list of MSYS paths in that variable is C1083 "cannot open windows.h", which is what the 9V74 and 7763 runners said
# after the include path was derived correctly and handed over unconverted (docs/DECISIONS.md entry 731).
shim_win_path_list() {
  local list="${1-}" out="" part converted
  local IFS=';'
  for part in $list; do
    if [ -z "$part" ]; then continue; fi
    converted=$(shim_win_path "$part") || return 1
    if [ -n "$out" ]; then out="$out;$converted"; else out="$converted"; fi
  done
  printf '%s' "$out"
}

shim_win_path() {
  local path="${1-}"
  if [ -z "$path" ]; then
    echo "shim_win_path: no path was given, so there is nothing to convert" >&2
    return 2
  fi
  case "$path" in
    [A-Za-z]:[\\/]*) printf '%s' "$path"; return 0 ;;
  esac
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -w "$path"
    return 0
  fi
  case "$path" in
    /[A-Za-z]/*)
      # The drive letter is upper-cased by the shell, not by `tr`: this branch runs exactly when cygpath is absent, and the
      # caller that reaches it hands the script a PATH that holds only a scratch directory - so an external `tr` is a command
      # that is not there, and its empty output printed `:/Users/me/a.obj` on the Windows runner instead of
      # `C:/Users/me/a.obj` (docs/DECISIONS.md entry 813).
      local drive="${path:1:1}"
      drive="${drive^^}"
      printf '%s:/%s' "$drive" "${path:3}"
      return 0
      ;;
  esac
  echo "shim_win_path: cannot convert '$path' to a Windows path: cygpath is not on PATH and the path names no drive, so a Windows tool would be handed a POSIX path it cannot open" >&2
  return 1
}
