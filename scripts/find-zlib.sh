#!/usr/bin/env bash
# One answer to "which zlib does this host have", sourced by every row that loads the pinned object.
#
# Why one file: the value row discovered zlib with a Windows search and the P0 row guessed a Linux path, so on the Windows
# runner the P0 row exported an empty ANYANDROID_ZLIB and the object's DT_NEEDED for libz.so resolved to nothing - a red
# main for two pushes (docs/DECISIONS.md entry 619). Two answers to one question is how they drifted apart.
#
# Sets ZLIB and ZLIB_KIND, prints every attempt with its outcome, and returns 1 when this host has no zlib its own loader
# can load. The caller names itself in the first argument so the lines say which row is talking.
find_zlib() {
  local label=${1:-zlib}
  ZLIB=""
  ZLIB_KIND=""
  local host_os d n cand err dirs cc_dir
  host_os=$(uname -s 2>/dev/null || echo unknown)
  case "$host_os" in
    MINGW*|MSYS*|CYGWIN*)
      # There is no soname to ask for on Windows: `ctypes.util.find_library` returns a name the loader will not resolve on
      # its own, `ldconfig` does not exist, and the /lib paths cannot exist. So the search is the one a Windows loader
      # does - the directories this shell can see it looking in - and every attempt is printed with its outcome, because
      # "no zlib" and "a zlib this loader cannot use" are different problems with different fixes.
      # Parameter expansion, not `tr`: an instrument that reports what PATH contains must not need a tool that lives on
      # PATH, and with tr absent every PATH directory would be skipped without a word (docs/DECISIONS.md entry 525).
      dirs=${PATH//:/ }
      if command -v cc >/dev/null 2>&1; then
        cc_dir=$(dirname "$(command -v cc)")
        dirs="$dirs $cc_dir $(dirname "$cc_dir")/bin $(dirname "$cc_dir")/lib"
      fi
      dirs="$dirs /c/Windows/System32 /c/Windows/SysWOW64"
      for d in $dirs; do
        [ -d "$d" ] || continue
        for n in zlib1.dll libz.dll z.dll zlib.dll; do
          cand="$d/$n"
          [ -f "$cand" ] || continue
          if err=$(python3 -c 'import ctypes, sys; ctypes.CDLL(sys.argv[1])' "$cand" 2>&1); then
            echo "$label: zlib attempt $cand -> loaded"
            ZLIB=$cand
            ZLIB_KIND="a path this host's loader loaded"
            return 0
          fi
          echo "$label: zlib attempt $cand -> the loader said: ${err##*$'\n'}"
        done
      done
      for n in zlib1.dll libz.dll z.dll zlib.dll; do
        if err=$(python3 -c 'import ctypes, sys; ctypes.CDLL(sys.argv[1])' "$n" 2>&1); then
          echo "$label: zlib attempt $n (bare name, the loader's own search) -> loaded"
          ZLIB=$n
          ZLIB_KIND="a name the host loader resolves"
          return 0
        fi
        echo "$label: zlib attempt $n (bare name, the loader's own search) -> the loader said: ${err##*$'\n'}"
      done
      return 1
      ;;
  esac
  for cand in "$(python3 -c 'import ctypes.util; print(ctypes.util.find_library("z") or "")' 2>/dev/null)" \
              "$(ldconfig -p 2>/dev/null | awk '/libz\.so\.1 /{print $NF; exit}')" \
              /lib/x86_64-linux-gnu/libz.so.1 /usr/lib/x86_64-linux-gnu/libz.so.1; do
    [ -n "$cand" ] || continue
    if [ -f "$cand" ]; then
      echo "$label: zlib attempt $cand -> a file this host has"
      ZLIB=$cand
      ZLIB_KIND="a path"
      return 0
    fi
    if err=$(python3 -c 'import ctypes, sys; ctypes.CDLL(sys.argv[1])' "$cand" 2>&1); then
      echo "$label: zlib attempt $cand -> loaded by name"
      ZLIB=$cand
      ZLIB_KIND="a name the host loader resolves"
      return 0
    fi
    echo "$label: zlib attempt $cand -> the loader said: ${err##*$'\n'}"
  done
  return 1
}
