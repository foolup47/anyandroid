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
# The workflow is the argument when one is given, so this row can be run against a modified copy: that is how both
# directions of the no-object declaration are tested rather than assumed (docs/DECISIONS.md entry 567).
workflow=${1:-.github/workflows/native-loader.yml}

# The probe job's rows: `<example> <objects...>` per step, read from the workflow rather than listed here.
rows=()
steps=0
declared_steps=0
# A probe step that loads an object must name it, and that rule has caught real things. A step that measures the
# platform - the fs base across scheduling events (entry 566) - legitimately has no object, so it declares that in the
# step itself, with this marker beside it. The declaration is required and it is checked in both directions: a step with
# neither an object nor the marker fails, and a step with the marker and an object fails too, so the exception cannot
# become a place to hide an object this row cannot check (docs/DECISIONS.md entry 567).
MARKER='# probe-refusals: no object'
while read -r number line; do
  example=$(printf '%s' "$line" | sed -n 's/.*--example \([a-z_0-9]*\).*/\1/p')
  [ -n "$example" ] || continue
  steps=$((steps + 1))
  found=0
  # The step's own block: from the nearest preceding `- name:` line to the line naming the example.
  block=$(awk -v upto="$number" '{ lines[NR] = $0 } NR <= upto && /^      - name:/ { start = NR } NR == upto { for (i = start; i <= upto; i++) print lines[i] }' "$workflow")
  declared=0
  # `case`, not a pipeline into `grep -q`: the reader can exit before the writer finishes, and the writer then dies of
  # SIGPIPE with the shell's status going with it. A here-string or a process substitution would only move the SIGPIPE
  # somewhere this row cannot see it, and this row exists to stop exactly that (docs/DECISIONS.md entry 568).
  case "$block" in
    *"$MARKER"*) declared=1 ;;
  esac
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
  if [ "$found" -eq 0 ] && [ "$declared" -eq 0 ]; then
    echo "probe-refusals: the $example step names no object and does not declare that it has none, so this row cannot check it: give it an object, or mark the step with '$MARKER' and say in the entry why it measures no object"
    exit 1
  fi
  if [ "$found" -gt 0 ] && [ "$declared" -eq 1 ]; then
    echo "probe-refusals: the $example step declares no object with '$MARKER' and then names $found, so the declaration is false and this row will not take it as an exception"
    exit 1
  fi
  [ "$declared" -eq 1 ] && declared_steps=$((declared_steps + 1))
done < <(awk '/^  probe:/{p=1} p && /--example/{print NR, $0}' "$workflow")

echo "probe-refusals: $steps steps read from $workflow, ${#rows[@]} objects, ${declared_steps:-0} step(s) declared as measuring no object"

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
