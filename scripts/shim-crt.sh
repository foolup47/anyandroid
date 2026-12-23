# Which C compiler builds the shim's C side, and does it match the CRT the link uses? (docs/DECISIONS.md entry 728)
#
# Why this is a decision and not an if: on the 9V45 runner cl is installed but rejects the probe with "fatal error C1034:
# windows.h: no include path set", so `scripts/build-shim-dll.sh` fell back to cc - which on that host is mingw - compiled
# windows.c and strings.c with mingw, and linked those objects against the MSVC CRT. The link was clean, the DLL loaded, the
# object's start-up code returned, and the rows that call further into the guest segfaulted. A build that can be clean and
# corrupt memory is the same family as a check that cannot fail for the reason it names: the link succeeding is not evidence
# that the program works.
#
# The rule this file states: the C side is built by the compiler whose CRT the link uses. cl builds MSVC objects and the link
# uses the MSVC CRT, so cl is always right; a cc that is itself an MSVC-compatible driver (clang-cl, or cc pointing at cl) is
# right for the same reason; a mingw cc against the MSVC CRT is refused, because FILE * values cross that boundary -
# fopen_s returns one and fread and fprintf take it - and two CRT layouts that differ turn the first guest fopen into
# memory corruption.
#
# `shim_crt_choice <cl accepted: yes|no> <cc driver: msvc|mingw|none>` prints the compiler to use and the CRT it produces,
# or refuses on stderr and returns 1. It is a pure decision so `scripts/row-shim-crt-consistency.sh` can drive all four
# cases on a host that has no Windows compiler at all.

shim_crt_choice() {
  local cl_ok="${1-}" cc_kind="${2-}"
  case "$cl_ok:$cc_kind" in
    yes:*)
      printf 'cl msvc\n'
      return 0
      ;;
    no:msvc)
      printf 'cc msvc\n'
      return 0
      ;;
    no:mingw)
      echo "shim_crt_choice: refusing: the only C compiler here is a mingw driver and this link uses the MSVC CRT, so the C objects and the runtime would come from two different CRTs - FILE * values cross that boundary and the link can be clean while the first guest fopen corrupts memory. Give cl an include path (INCLUDE from the MSVC and Windows SDK directories) so it can build the C side, or build the whole shim against mingw's CRT deliberately; this script does neither by accident" >&2
      return 1
      ;;
    no:none)
      echo "shim_crt_choice: refusing: no C compiler here can build the C side, so windows.c and strings.c would be missing from an image that is otherwise complete" >&2
      return 1
      ;;
    *)
      echo "shim_crt_choice: refusing: '$cl_ok' and '$cc_kind' are not a decision this file knows (cl is yes or no; the cc driver is msvc, mingw or none)" >&2
      return 1
      ;;
  esac
}

# The wiring, from what the probes found to the decision above: `win_cc` is `cl` only when cl itself accepted the probe, and
# anything else means the C side would come from `cc`, whose kind is the second argument. It is a function so a row can drive
# all four combinations - the wiring was where the defect lived, and a row that only drove the decision could not see it
# (docs/DECISIONS.md entry 729).
shim_crt_decide() {
  local win_cc="${1-}" cc_kind="${2-}" cc_accepted="${3-}"
  # A cc that rejected the probe is not a compiler this build can use, whatever kind it is: leaving its kind in place routed
  # the build to it and the failure came back as a compile of windows.c rather than as a probe result (docs/DECISIONS.md
  # entry 731).
  if [ "$cc_accepted" != yes ]; then cc_kind=none; fi
  if [ "$win_cc" = cl ]; then
    shim_crt_choice yes "$cc_kind"
  else
    shim_crt_choice no "$cc_kind"
  fi
}

# The include path cl needs when it says windows.h has no include path set: the MSVC include directory beside cl itself, and
# the newest Windows SDK's ucrt, um and shared directories. Prints a `;`-separated list of the directories it found, or
# nothing when it found none. It reads the filesystem rather than assuming a layout, and every directory it returns exists.
# The paths are printed as given; the caller converts them for cl with `shim_win_path`, because this file does not know whether
# the host it runs on is one where a conversion is needed.
shim_crt_include() {
  local cl_path="${1-}" sdk_root="${2-}"
  local root include found=""
  if [ -n "$cl_path" ]; then
    # .../VC/Tools/MSVC/<version>/bin/HostX64/x64/cl.exe -> .../VC/Tools/MSVC/<version>/include. The separators are normalised
    # first: on the runner cl_path is `C:\Program Files\...\bin\HostX64\x64\cl.exe` with backslashes, and the strips are
    # forward-slash patterns, so neither matched, `[ -d "$root/include" ]` tested a path that does not exist, and the MSVC
    # include directory was dropped from the list without a word - which is why cl found windows.h in the SDK's `um` and then
    # failed on `excpt.h`, a header only the MSVC directory has (docs/DECISIONS.md entry 734).
    local normalised=${cl_path//\\//}
    root=${normalised%/cl.exe}
    root=${root%/bin/Host*}
    if [ -d "$root/include" ]; then
      found="$root/include"
    fi
  fi
  if [ -n "$sdk_root" ] && [ -d "$sdk_root" ]; then
    local version
    version=$(ls -1 "$sdk_root" 2>/dev/null | sort -V | tail -1)
    if [ -n "$version" ]; then
      local part
      for part in ucrt um shared; do
        if [ -d "$sdk_root/$version/$part" ]; then
          if [ -n "$found" ]; then found="$found;$sdk_root/$version/$part"; else found="$sdk_root/$version/$part"; fi
        fi
      done
    fi
  fi
  printf '%s' "$found"
}
