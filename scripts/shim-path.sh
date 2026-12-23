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
      local drive
      drive=$(printf '%s' "${path:1:1}" | tr '[:lower:]' '[:upper:]')
      printf '%s:/%s' "$drive" "${path:3}"
      return 0
      ;;
  esac
  echo "shim_win_path: cannot convert '$path' to a Windows path: cygpath is not on PATH and the path names no drive, so a Windows tool would be handed a POSIX path it cannot open" >&2
  return 1
}
