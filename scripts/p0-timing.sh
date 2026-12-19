#!/usr/bin/env bash
# One P0 timing run, with everything a reader needs to recompute it rather than trust it (docs/DECISIONS.md entry 615).
#
#   bash scripts/p0-timing.sh <log> <workload> <image> <entry-hex> <stop-hex> <iterations> [args...]
#
# What it guarantees, and why each one is here:
#   * the figures are in a log, not on a terminal, and the exact command line that produced them is the log's first lines;
#   * the host facts that move a number are in the same log - kernel, CPU model, core count, and any container CPU limit;
#   * every iteration's own steps and nanoseconds are in the log, so the median and the minimum can be recomputed from the
#     raw lines rather than believed;
#   * a run that trapped or did not finish all its iterations prints no summary at all: a script that summarises a failed
#     run hands a reader a number the run never produced.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ $# -lt 6 ]; then
  echo "usage: p0-timing.sh <log> <workload> <image> <entry-hex> <stop-hex> <iterations> [args...]" >&2
  exit 2
fi
log=$1 workload=$2 image=$3 entry=$4 stop=$5 iterations=$6
shift 6
mkdir -p "$(dirname "$log")"
# The host facts that move a number, asked of the host that is running it. Linux answers out of /proc; Windows has no
# /proc, and a Windows figure whose CPU model is a blank line is a figure nobody can attribute to a machine - which
# matters here because the decision host is the one being measured (docs/DECISIONS.md entry 615).
# Every read is wrapped so that a fact which cannot be read leaves the fact unknown instead of failing the row: a blank
# host fact is visible to a reader, and a red gate on a shared runner for a host fact is how a row stops being read. The
# wrap is not decoration - under this script's `pipefail`, an unwrapped `sed /proc/cpuinfo | head -1` on a host without
# /proc exits the script, which is the failure this shape exists to prevent.
cpu_model=$( { sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo 2>/dev/null | head -1; } || true )
cpu_source=/proc/cpuinfo
if [ -z "$cpu_model" ] && command -v powershell.exe >/dev/null 2>&1; then
  cpu_model=$( { timeout 10 powershell.exe -NoProfile -Command '(Get-CimInstance Win32_Processor).Name' 2>/dev/null | tr -d '\r' | sed -n '1p'; } || true )
  if [ -n "$cpu_model" ]; then cpu_source=powershell; fi
fi
if [ -z "$cpu_model" ]; then cpu_model=unknown; cpu_source=none; fi
cores=$( { nproc 2>/dev/null; } || true )
if [ -z "$cores" ] && command -v powershell.exe >/dev/null 2>&1; then
  cores=$( { timeout 10 powershell.exe -NoProfile -Command '(Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors' 2>/dev/null | tr -d '\r' | sed -n '1p'; } || true )
fi
[ -n "$cores" ] || cores=unknown
{
  echo "p0-timing workload $workload"
  echo "p0-timing image $image"
  echo "p0-timing entry $entry stop $stop iterations $iterations args $*"
  echo "p0-timing kernel $(uname -srm)"
  echo "p0-timing cpu_model $cpu_model"
  echo "p0-timing cpu_model_source $cpu_source"
  echo "p0-timing cores $cores"
  if [ -r /sys/fs/cgroup/cpu.max ]; then
    echo "p0-timing cgroup_cpu_max $(cat /sys/fs/cgroup/cpu.max)"
  else
    echo "p0-timing cgroup_cpu_max not readable, so any container CPU limit is unknown to this log"
  fi
  echo "p0-timing started $(date -u +%Y-%m-%dT%H:%M:%SZ)"
} > "$log"
echo "p0-timing running: cargo run -q --release -p anyandroid-arm64 --example p0 -- $image $entry $stop $iterations $* --raw"
if ! cargo run -q --release -p anyandroid-arm64 --example p0 -- "$image" "$entry" "$stop" "$iterations" "$@" --raw >> "$log" 2>&1; then
  echo "p0-timing: the run failed, and this is the last of what it said:"
  tail -3 "$log"
  echo "p0-timing: no summary is printed for a run that did not finish"
  exit 1
fi
raw=$(grep -c '^p0 raw iteration ' "$log" || true)
if [ "$raw" -ne "$iterations" ]; then
  echo "p0-timing: $raw raw iteration lines for $iterations iterations, so the log does not cover the run"
  exit 1
fi
if ! grep -q '^p0 instructions ' "$log"; then
  echo "p0-timing: the run printed no instruction count, so there is nothing to summarise"
  exit 1
fi
# Recomputed here from the raw lines, then compared with what the example printed: two computations of the same summary,
# and a disagreement is a failure rather than a preference.
steps=$(sed -n 's/^p0 raw iteration [0-9]* steps \([0-9]*\) nanos .*/\1/p' "$log" | head -1)
# The same rule the example uses: sorted, element at index n/2 counted from zero. A different rounding here is a
# disagreement the script would report against itself, which is what the first run of this script did.
median=$(sed -n 's/^p0 raw iteration [0-9]* steps [0-9]* nanos \([0-9]*\)/\1/p' "$log" | sort -n | awk '{a[NR]=$1} END {print a[int(NR/2)+1]}')
minimum=$(sed -n 's/^p0 raw iteration [0-9]* steps [0-9]* nanos \([0-9]*\)/\1/p' "$log" | sort -n | head -1)
reported_median=$(sed -n 's/^p0 median_nanos //p' "$log")
reported_min=$(sed -n 's/^p0 min_nanos //p' "$log")
if [ "$median" != "$reported_median" ] || [ "$minimum" != "$reported_min" ]; then
  echo "p0-timing: the raw lines give median $median and min $minimum, the example reported $reported_median and $reported_min"
  exit 1
fi
{
  echo "p0-timing raw_iterations $raw"
  echo "p0-timing steps_per_iteration $steps"
  echo "p0-timing median_nanos $median"
  echo "p0-timing min_nanos $minimum"
  echo "p0-timing guest_instructions_per_second_median $(awk -v s="$steps" -v n="$median" 'BEGIN { if (n > 0) printf "%.0f", s * 1e9 / n; else print "undefined" }')"
  echo "p0-timing guest_instructions_per_second_min $(awk -v s="$steps" -v n="$minimum" 'BEGIN { if (n > 0) printf "%.0f", s * 1e9 / n; else print "undefined" }')"
} | tee -a "$log"
echo "p0-timing: $log holds the raw lines these figures came from"
