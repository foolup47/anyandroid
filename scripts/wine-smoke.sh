#!/bin/sh
# Smoke test: Windows exe under Wine + Xvfb. Evidence for linking/crashes/lifecycle order ONLY;
# says nothing about DPI, timers or rendering on real Windows. Usage: wine-smoke.sh anyandroid.exe app.dex Lpkg/Main;
set -e
EXE=${1:?exe}; DEX=${2:?dex}; CLS=${3:?class, e.g. LMainActivity;}
: "${WINEPREFIX:=$HOME/.wine}"; export WINEPREFIX WINEDEBUG=-all
OUT=$(xvfb-run -a wine "$EXE" run-activity "$DEX" "$CLS" --window --auto-close-ms 30)
echo "$OUT"
ORDER=$(echo "$OUT" | grep -oE 'on(Create|Start|Resume|Pause|Stop|Destroy)' | tr '\n' ' ')
[ "$ORDER" = "onCreate onStart onResume onPause onStop onDestroy " ] || { echo "bad lifecycle order: $ORDER"; exit 1; }
echo "$OUT" | grep -q "B (delay 50)" && { echo "close did not interrupt the activity"; exit 1; }
# Mouse path: synthetic WM_LBUTTONDOWN/UP messages (not real input) must reach the host with signed coordinates.
CL=$(xvfb-run -a wine "$EXE" run-activity "$DEX" "$CLS" --window --auto-close-ms 2000 --click 0,50,60 --click 20,-5,300 2>&1)
for want in "mouse Down at 50,60" "mouse Up at 50,60" "mouse Down at -5,300" "mouse Up at -5,300"; do
  echo "$CL" | grep -q "$want" || { echo "missing host line: $want"; exit 1; }
done
# Blit path without Skia: a gradient frame is drawn with StretchDIBits, then read back from the window DC
# (Wine only: proves the blit and the readback code, says nothing about Skia or real Windows).
PT=$(xvfb-run -a wine "$EXE" run-activity "$DEX" "$CLS" --window --test-pattern --verify-paint --auto-close-ms 1500 2>&1) || { echo "$PT"; echo "paint check failed"; exit 1; }
echo "$PT" | grep "paint summary"
echo "wine-smoke OK"
