#!/usr/bin/env bash
# Which of the probe job's objects call a name that can end the process, and how each row observes it
# (docs/DECISIONS.md entry 102).
#
# A shim refusal prints one line and ends the process, so a probe row that calls such a name inline dies before
# it reports anything. That is what took the Windows probe job down at its widened-shim step: the row said it
# supplied a formatter for the object's snprintf call, the table appended that formatter behind the shim's own
# entry, the first match won, and on that host the entry it reached refuses.
#
# This row reads the probe job's steps out of the workflow, so a step added there is covered without anyone
# remembering to add it here, and asks the shim which of each object's imports can end the process. Every such
# name has to be declared by the row that loads the object: called in a child, imported and never called, or
# replaced in the row's own table. An undeclared one fails this row.
set -euo pipefail
cd "$(dirname "$0")/.."
DIR=${1:-target/native-fixture}
workflow=.github/workflows/native-loader.yml

# The probe job's rows: `<example> <objects...>` per step, read from the workflow rather than listed here.
rows=()
steps=0
while read -r line; do
  example=$(printf '%s' "$line" | sed -n 's/.*--example \([a-z_0-9]*\).*/\1/p')
  [ -n "$example" ] || continue
  steps=$((steps + 1))
  found=0
  for arg in $line; do
    case "$arg" in
      *.so)
        name=$example
        # A step that loads two objects gets one row per object: the second is suffixed with its own basename,
        # so a declaration can name the one that calls a stand-in and the one that only imports it.
        case "$example" in
          platform) if [ "$found" -eq 0 ]; then name=platform-imports; else name=platform-call; fi ;;
        esac
        # The fixture directory is the default and not the rule: a row that reads an object unpacked somewhere
        # else names it where it is, and then the step's own path is what this guard reads (entry 133). A path
        # that exists in neither place still fails, on the row's own line.
        object=$DIR/$(basename "$arg")
        [ -f "$object" ] || object=$arg
        rows+=("$name=$object")
        found=$((found + 1))
        ;;
    esac
  done
  if [ "$found" -eq 0 ]; then
    echo "probe-refusals: the $example step names no object, so this row cannot check it"
    exit 1
  fi
done < <(awk '/^  probe:/{p=1} p && /--example/{print}' "$workflow")

echo "probe-refusals: $steps steps read from $workflow, ${#rows[@]} objects"

# The declarations. Each one is a row, the name, and how that row deals with a call that can end the process.
declared=(
  # The stand-in row calls one of them in a child since entry 93; the imports-only object never calls it.
  "platform-imports:eglGetDisplay=not-called"
  "platform-call:eglGetDisplay=child"
  "platform-imports:slCreateEngine=not-called"
  # The refusal-status row calls the same name in a child as well, for a different purpose: it compares that
  # child's status with a plain std::process::abort() in another child of the same binary (entry 105).
  "refusal_status:eglGetDisplay=child"
  # The widened shim row supplies its own formatter for the object's snprintf call, in a table built without
  # the variadic entries, so the shim's refusing entry is not in the table the object is loaded against.
  "shimwide:snprintf=replaced"
  # The variadic row stops before it loads an object it cannot call into on this host, so it calls none of the
  # three names its object imports.
  "variadic:snprintf=not-called"
  "variadic:printf=not-called"
  "variadic:__android_log_print=not-called"
  # The chain probe loads the measured APK's object in a child of its own for every run it makes, and binds the
  # names nothing provides to a trap there, so every call the object can reach ends a child and not the row
  # (docs/DECISIONS.md entry 136). One declaration for the row, because the object's import table is 348 names
  # and the names that can end the process in it are whatever the shim stands in for today.
  "chain:*=child"
  # The value row loads the same object in a child of its own, with every name nothing provides bound to a trap, and
  # calls one exported entry point there, so a name it reaches ends the child and not the row (docs/DECISIONS.md
  # entry 147). The same declaration as the chain row, for the same reason.
  "jni:*=child"
)

args=()
for row in "${rows[@]}"; do
  args+=("$row")
done
args+=(--declared)
for d in "${declared[@]}"; do
  args+=("$d")
done

cargo run -q -p anyandroid-native --example probe_refusals -- "${args[@]}"
