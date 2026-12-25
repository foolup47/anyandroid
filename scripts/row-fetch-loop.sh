#!/usr/bin/env bash
# The pinned fetch's retry loop, proved against a server this row controls (docs/DECISIONS.md entry 675).
#
# Why a row and not a sentence: 673's Windows gate failed on `a5 apk` after four attempts of at most 300 seconds, and the
# budget was a count rather than a rate, so a runner moving at 10 KB/s was cut off 1.9 MB short. The loop now continues
# while an attempt gains bytes. That claim is worth exactly what a test makes it worth, so this row runs a throttled
# Range server and a one-second ceiling and asserts, one case per assertion:
#   1. a resumed partial finishes across several attempts, and the finished file hashes to the pin
#   2. the partial is resumed, not restarted: attempt 2 adds bytes and the file only grows
#   3. a 404 with no bytes gained stops after one attempt
#   4. a complete download that hashes wrong stops rather than spending the job's time on a second identical fetch
#   5. a cached file with the pin's name is reused without a request
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
work=$(mktemp -d)
# Teardown reaps the server before it removes anything. The first version removed first and killed afterwards, and on
# Windows the server still had `$work/big.bin` open, so the row passed every assertion it makes and then died on
# `rm: cannot remove .../big.bin: Device or resource busy` - a failure attributed to the teardown and read as a row that
# does not work. A cleanup that assumes its child has finished is the third of the day (docs/DECISIONS.md entry 688).
teardown() {
  local rc=$? i alive=0
  if [ -n "${srv:-}" ]; then
    kill "$srv" 2>/dev/null || true
    for i in $(seq 1 50); do
      kill -0 "$srv" 2>/dev/null || break
      sleep 0.1
    done
    if kill -0 "$srv" 2>/dev/null; then
      alive=1
      kill -9 "$srv" 2>/dev/null || true
    fi
    wait "$srv" 2>/dev/null || true
  fi
  if [ "$alive" -eq 1 ]; then
    echo "fetch loop: FAILED: the server was still running after five seconds and had to be killed, so it was reaped by force rather than exiting" >&2
    rc=1
  fi
  # The removal is its own failure with its own line: a scratch directory that cannot be removed is how the next run
  # inherits a stale file, and it must not be reported as the last assertion the row made.
  if ! rm -rf "$work" 2>/dev/null || [ -e "$work" ]; then
    echo "fetch loop: FAILED: the scratch directory $work could not be removed after the server was reaped" >&2
    rc=1
  fi
  exit "$rc"
}
trap teardown EXIT
failures=0
fail() { echo "fetch loop: FAILED: $1"; failures=$((failures + 1)); }
ok() { echo "fetch loop: ok: $1"; }

python3 - "$work/big.bin" <<'PY'
import os, sys
with open(sys.argv[1], "wb") as f:
    f.write(os.urandom(512 * 1024))
PY
python3 - "$work/small.bin" <<'PY'
import os, sys
with open(sys.argv[1], "wb") as f:
    f.write(os.urandom(2 * 1024))
PY
cat > "$work/serv.py" <<'PY'
import http.server, os, sys, time
# The client gives up on a hanging path while the handler is still writing, and the handler's own traceback is noise in a
# row's output rather than a finding. The server's stderr goes nowhere; every assertion this row makes is about the fetch's
# own log.
sys.stderr = open(os.devnull, "w")
PATH, PORT, SLEEP = sys.argv[1], int(sys.argv[2]), float(sys.argv[3])
LOG, COUNT, SMALL = sys.argv[4], sys.argv[5], sys.argv[6]
class H(http.server.BaseHTTPRequestHandler):
    # Every request is written down, because the second-URL cases are about which host was asked rather than only about what
    # came back: a fetch that asked the second host after bytes had arrived and hashed wrong would look identical in its own
    # output (docs/DECISIONS.md entry 759).
    def log_message(self, *a): pass
    def note(self):
        with open(LOG, "a") as f:
            f.write(self.path + "\n")
    def do_GET(self):
        self.note()
        if self.path == "/flaky.bin":
            # 502 for the first two requests, then the bytes: the shape a host answers with during an outage.
            n = 0
            if os.path.exists(COUNT):
                n = int(open(COUNT).read().strip() or "0")
            n += 1
            open(COUNT, "w").write(str(n))
            if n <= 2:
                self.send_error(502); return
            self.path = "/small.bin"
        if self.path == "/always502.bin":
            self.send_error(502); return
        if self.path == "/hang.bin":
            # A host that hangs rather than refuses: no status line, no bytes, nothing until the client gives up.
            time.sleep(30)
            return
        if self.path == "/drip.bin":
            # Some bytes and then nothing: the shape that made the second URL get asked onto the first server's partial.
            self.send_response(200)
            self.send_header("Content-Length", str(os.path.getsize(SMALL)))
            self.end_headers()
            with open(SMALL, "rb") as f:
                self.wfile.write(f.read(5))
            try:
                self.wfile.flush()
            except Exception:
                return
            time.sleep(3)
            return
        if self.path in ("/small.bin", "/archive/small.bin"):
            # A payload that finishes inside one attempt, for the cases about which host was asked rather than about resuming.
            size = os.path.getsize(SMALL)
            self.send_response(200)
            self.send_header("Content-Length", str(size))
            self.end_headers()
            with open(SMALL, "rb") as f:
                self.wfile.write(f.read())
            return
        if self.path not in ("/big.bin", "/archive/big.bin"):
            self.send_error(404); return
        size = os.path.getsize(PATH)
        rng = self.headers.get("Range"); start = 0
        if rng and rng.startswith("bytes="):
            start = int(rng.split("=")[1].split("-")[0])
        self.send_response(206 if start else 200)
        self.send_header("Content-Length", str(size - start))
        if start:
            self.send_header("Content-Range", "bytes %d-%d/%d" % (start, size - 1, size))
        self.end_headers()
        with open(PATH, "rb") as f:
            f.seek(start)
            while True:
                chunk = f.read(65536)
                if not chunk: break
                try:
                    self.wfile.write(chunk)
                except (BrokenPipeError, ConnectionResetError):
                    return
                time.sleep(SLEEP)
http.server.HTTPServer(("127.0.0.1", PORT), H).serve_forever()
PY
# A port this row picks for itself, not one it assumes is free: 8937 was hard-coded, and a server left behind by a chunk
# that was killed, or another row on the same host, holds it. The row then talks to a stranger and its 502 case reads
# waits '' over 1 attempt(s) - the fetch loop measuring someone else's server (docs/DECISIONS.md entry 785).
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')
case "$port" in ''|*[!0-9]*) fail "the row could not pick a free port, so every case below would be talking to whatever holds 8937";; esac
python3 "$work/serv.py" "$work/big.bin" "$port" 0.35 "$work/requests.txt" "$work/flaky.count" "$work/small.bin" & srv=$!
# Wait for the server to answer, not merely to accept. A TCP connect to a listening socket succeeds before the handler has
# read a byte, and a probe that only connects proves nothing about whether a request comes back: on a loaded host this row
# went on to three cases at once with every attempt adding 0 bytes and a 404 read as twelve attempts, which is the server
# not answering rather than the loop retrying a permanent failure (docs/DECISIONS.md entry 779).
# Bounded by a deadline rather than by a count of attempts: a hundred attempts at two seconds each is 210 seconds against a
# row whose limit is 115, so the watchdog would kill the row before the refusal below could ever print - a refusal that
# cannot fire, which is the defect this row exists to avoid (docs/DECISIONS.md entry 780). Ten seconds is far inside the
# budget and still a hundred times longer than a local server needs.
served=0
deadline=$(( $(date +%s) + 10 ))
while [ "$(date +%s)" -lt "$deadline" ]; do
  if curl -fsS --max-time 2 "http://127.0.0.1:$port/small.bin" -o /dev/null 2>/dev/null; then served=1; break; fi
  sleep 0.1
done
if [ "$served" -ne 1 ]; then
  fail "the row's own server never answered a request for small.bin, so no case below would have been measuring the fetch loop"
fi
pin=$(sha256sum "$work/big.bin" | cut -d' ' -f1)
url="http://127.0.0.1:$port/big.bin"
# The small payload and its pin: cases 7 to 9 are about which host was asked and in what order, so they need a download that
# finishes inside one attempt rather than one that has to resume.
smallurl="http://127.0.0.1:$port/small.bin"
smallpin=$(sha256sum "$work/small.bin" | cut -d' ' -f1)
export ANYANDROID_FETCH_CACHE="$work/cache"
export ANYANDROID_FETCH_MAX_TIME=1
. scripts/fetch.sh

# 1 and 2: several attempts, each gaining bytes, ending in the pinned digest.
: > "$work/log1.txt"
if ! fetch_pinned "row" "$url" "$work/out.bin" "$pin" > "$work/log1.txt" 2>&1; then
  fail "the loop did not finish a throttled 512 KB fetch under a one-second ceiling"
  sed 's/^/  /' "$work/log1.txt"
else
  attempts=$(grep -c 'attempt [0-9]* from' "$work/log1.txt" || true)
  got=$(sha256sum "$work/out.bin" | cut -d' ' -f1)
  if [ "$got" = "$pin" ]; then ok "the fetched file hashes to the pin after $attempts attempt(s)"; else fail "the fetched file hashes to $got, not the pin"; fi
  if [ "$attempts" -ge 2 ]; then ok "the fetch needed $attempts attempts, so the ceiling forced a resume"; else fail "the fetch finished in one attempt, so no resume was exercised"; fi
  added=$(grep -o '[0-9]* byte(s) added' "$work/log1.txt" | grep -o '^[0-9]*' | tail -n +2 | head -1 || true)
  if [ -n "$added" ] && [ "$added" -gt 0 ]; then ok "the second attempt added $added byte(s), so the partial was resumed rather than restarted"; else fail "the second attempt added no bytes, so the partial was not resumed"; fi
  if [ -f "$work/cache/$pin" ]; then ok "the finished file was promoted into the cache under the pin"; else fail "the finished file was not promoted into the cache"; fi
fi

# 3: a 404 stops after one attempt. Its own cache directory, because a populated cache would answer before any request is
# made and the case would pass without touching the 404 path at all.
export ANYANDROID_FETCH_CACHE="$work/cache404"
: > "$work/log3.txt"
if fetch_pinned "row404" "http://127.0.0.1:$port/nope.bin" "$work/o404.bin" "$pin" > "$work/log3.txt" 2>&1; then
  fail "a 404 was reported as a successful fetch"
else
  n=$(grep -c 'attempt [0-9]* from' "$work/log3.txt" || true)
  if [ "$n" = 1 ] && grep -q 'added no bytes' "$work/log3.txt"; then ok "a 404 stopped after one attempt, naming that it added no bytes"; else fail "a 404 ran $n attempt(s) instead of stopping after the first"; fi
fi

# 4: complete bytes that hash wrong stop instead of being fetched again. Its own cache too, and its own partial.
export ANYANDROID_FETCH_CACHE="$work/cachewrong"
: > "$work/log4.txt"
if fetch_pinned "rowwrong" "$url" "$work/ow.bin" 1111111111111111111111111111111111111111111111111111111111111111 > "$work/log4.txt" 2>&1; then
  fail "a download that hashed wrong was reported as a successful fetch"
else
  # The download may need several attempts to complete under the one-second ceiling; what matters is that once it does
  # complete and hashes wrong, the loop stops there rather than fetching the same wrong bytes again.
  n=$(grep -c 'attempt [0-9]* from' "$work/log4.txt" || true)
  last=$(tail -1 "$work/log4.txt")
  case "$last" in
    *"is not a slow runner"*)
    ok "a complete download with the wrong digest stopped the loop after $n attempt(s), and no attempt followed it"
    ;;
  *)
    fail "a wrong digest did not stop the loop: $last"
    ;;
  esac
fi

# 5: the cached copy is reused with no request at all.
export ANYANDROID_FETCH_CACHE="$work/cache"
: > "$work/log5.txt"
if fetch_pinned "rowcache" "$url" "$work/oc.bin" "$pin" > "$work/log5.txt" 2>&1 && grep -q 'reused the cached' "$work/log5.txt"; then
  ok "a second fetch of the same pin reused the cache without asking the server"
else
  fail "a second fetch of the same pin did not reuse the cache"
fi

# 6: a partial left by an older pin cannot be resumed into the new pin's file. The partial is keyed by the digest, so the
# two names cannot collide; this asserts the consequence rather than the naming: the fetch starts from zero and the old
# partial is still there afterwards, and the finished file hashes to the pin it was asked for.
export ANYANDROID_FETCH_CACHE="$work/cacheold"
mkdir -p "$work/cacheold"
oldpin=2222222222222222222222222222222222222222222222222222222222222222
head -c 100000 "$work/big.bin" > "$work/cacheold/$oldpin.part"
: > "$work/log6.txt"
if fetch_pinned "rowold" "$url" "$work/oo.bin" "$pin" > "$work/log6.txt" 2>&1; then
  # The first attempt must have started from an empty file: bytes added equal bytes on disk after it. Under the one-second
  # ceiling it cannot finish the file, so the whole-file comparison would be a claim about the throttling rather than about
  # the partial, which is the shape of check this tree keeps meeting.
  # The first line that is an attempt, not the first line of the log: when the partial IS resumed the log opens with the
  # "resuming the partial" preamble, and `head -1` then yields no numbers at all (docs/DECISIONS.md entry 675).
  first=$(grep -m1 'attempt [0-9]* from' "$work/log6.txt")
  added=$(printf '%s' "$first" | sed -n 's/.*: curl exit [0-9]*, \([0-9]*\) byte(s) added, \([0-9]*\) on disk.*/\1/p')
  ondisk=$(printf '%s' "$first" | sed -n 's/.*: curl exit [0-9]*, \([0-9]*\) byte(s) added, \([0-9]*\) on disk.*/\2/p')
  if [ -n "$added" ] && [ "$added" = "$ondisk" ]; then
    ok "a partial from an older pin was not resumed: the first attempt added $added bytes onto an empty file"
  else
    fail "a partial from an older pin was resumed into the new file: the first attempt added $added bytes onto $ondisk on disk"
  fi
  if [ -f "$work/cacheold/$oldpin.part" ]; then ok "the older pin's partial is untouched"; else fail "the older pin's partial was consumed"; fi
else
  fail "a fetch with an older pin's partial in the cache did not finish: $(tail -1 "$work/log6.txt")"
fi

# 7: a host that answers 502 waits before the next attempt, and the waits come in order. The attempt ceiling and the wait cap
# are lowered here so the row spends three seconds rather than eighty: the shipped values are what a real fetch needs, and the
# sequence is the claim, not the size of the numbers.
export ANYANDROID_FETCH_CACHE="$work/cacheflaky"
export ANYANDROID_FETCH_ATTEMPTS=4
export ANYANDROID_FETCH_BACKOFF_MAX=2
export ANYANDROID_FETCH_MAX_TIME=10
: > "$work/log7.txt"
if fetch_pinned "rowflaky" "http://127.0.0.1:$port/flaky.bin" "$work/of.bin" "$smallpin" > "$work/log7.txt" 2>&1; then
  waits=$(sed -n 's/.*so it waits \([0-9]*\)s and tries.*/\1/p' "$work/log7.txt" | tr '\n' ' ' | sed 's/ $//')
  n=$(grep -c 'attempt [0-9]* from' "$work/log7.txt" || true)
  if [ "$waits" = "1 2" ] && [ "$n" = 3 ] && [ "$(sha256sum "$work/of.bin" | cut -d' ' -f1)" = "$smallpin" ]; then
    ok "a 502 waited ${waits} seconds in that order across $n attempts and the third attempt fetched the bytes"
  else
    fail "a 502 did not wait in order: waits '$waits' over $n attempt(s)"
  fi
else
  fail "a 502 that clears on the third attempt was reported as a failure: $(tail -1 "$work/log7.txt")"
fi

# 8: the second URL is asked only after the first gave no bytes at all, and its answer is the one used.
export ANYANDROID_FETCH_CACHE="$work/cachemirror"
export ANYANDROID_FETCH_ATTEMPTS=2
export ANYANDROID_FETCH_BACKOFF_MAX=0
before=$(grep -c '' "$work/requests.txt" 2>/dev/null || echo 0)
: > "$work/log8.txt"
if fetch_pinned "rowmirror" "http://127.0.0.1:$port/always502.bin" "$work/om.bin" "$smallpin" "http://127.0.0.1:$port/archive/small.bin" > "$work/log8.txt" 2>&1; then
  asked=$(tail -n +$((before + 1)) "$work/requests.txt" 2>/dev/null | sort -u | tr '\n' ' ' | sed 's/ $//')
  case "$asked" in
    *"/always502.bin"*"/archive/small.bin"*)
      if [ "$(sha256sum "$work/om.bin" | cut -d' ' -f1)" = "$smallpin" ] && grep -q 'gave no bytes at all, so the second URL is asked' "$work/log8.txt"; then
        ok "the second URL was asked after the first gave no bytes, and its bytes hashed to the pin: $asked"
      else
        fail "the second URL was asked but the file does not hash to the pin, or the reason was not named"
      fi
      ;;
    *)
      fail "the second URL was not asked after the first gave no bytes; the requests were: $asked"
      ;;
  esac
else
  fail "a fetch whose first URL never yields and whose second does was reported as a failure: $(tail -1 "$work/log8.txt")"
fi

# 9: bytes that arrive and hash wrong must NOT fall through to the second URL. This is the case that would turn a corrupted
# download into a successful-looking one: the first host served a complete file, the pin disagrees, and a second host that
# happens to serve the right bytes would make the fetch look like a network problem that a mirror fixed.
export ANYANDROID_FETCH_CACHE="$work/cachecorrupt"
before=$(grep -c '' "$work/requests.txt" 2>/dev/null || echo 0)
: > "$work/log9.txt"
if fetch_pinned "rowcorrupt" "$smallurl" "$work/oc2.bin" 3333333333333333333333333333333333333333333333333333333333333333 "http://127.0.0.1:$port/archive/small.bin" > "$work/log9.txt" 2>&1; then
  fail "a download that hashed wrong was reported as a success"
else
  asked=$(tail -n +$((before + 1)) "$work/requests.txt" 2>/dev/null | sort -u | tr '\n' ' ' | sed 's/ $//')
  last=$(tail -1 "$work/log9.txt")
  case "$asked:$last" in
    *"/archive/small.bin"*)
      fail "bytes that hashed wrong fell through to the second URL, which makes a corrupted download look like a network failure: $asked"
      ;;
    *"is not a slow runner"*)
      ok "bytes that hashed wrong stopped at the first URL and the second was never asked: $asked"
      ;;
    *)
      fail "a wrong digest did not stop with its own sentence: $last"
      ;;
  esac
fi
# 10: bytes that arrive and then stall must NOT be handed to the second URL. The mirror would resume onto the first server's
# partial, and a prefix of a different object that then hashes wrong comes back as "the pinned input changed under us" -
# blaming the pin for a network fault. The failure has to stand, and its own line has to name the bytes it has.
export ANYANDROID_FETCH_CACHE="$work/cachedrip"
export ANYANDROID_FETCH_ATTEMPTS=2
export ANYANDROID_FETCH_BACKOFF_MAX=0
# A one-second ceiling with three seconds of silence: the transfer times out with bytes on disk, which is the state this case
# is about, and it costs the row four seconds rather than twelve.
export ANYANDROID_FETCH_MAX_TIME=1
before=$(grep -c '' "$work/requests.txt" 2>/dev/null || echo 0)
: > "$work/log10.txt"
if fetch_pinned "rowdrip" "http://127.0.0.1:$port/drip.bin" "$work/od.bin" "$smallpin" "http://127.0.0.1:$port/archive/small.bin" > "$work/log10.txt" 2>&1; then
  fail "a transfer that stalled after five bytes was reported as a success"
else
  asked=$(tail -n +$((before + 1)) "$work/requests.txt" 2>/dev/null | sort -u | tr '\n' ' ' | sed 's/ $//')
  case "$asked" in
    *"/archive/small.bin"*)
      fail "bytes on disk were handed to the second URL, which would resume another server's bytes onto them: $asked"
      ;;
    *)
      if grep -q 'then stalled, so the second URL is not asked' "$work/log10.txt" && grep -q 'holds 5 byte(s)' "$work/log10.txt"; then
        ok "a stalled transfer was not handed to the second URL, and its own line names the 5 byte(s) on disk"
      else
        fail "a stalled transfer stopped without saying how many bytes it has: $(tail -2 "$work/log10.txt" | tr '\n' ' ')"
      fi
      ;;
  esac
fi
# 11 and 12: the two ways a hanging host could cost the job. The budget line must say it stops WAITING rather than
# attempting, and print once; and the URL's whole wall clock must be bounded by the budget, not by attempts times the
# per-attempt ceiling - twelve attempts of ten minutes is two hours of a job budget for one row.
# 11: a 502 host whose wait budget is one second, with four attempts allowed. The budget line must print once and the loop
# must keep attempting after it: the sentence says it stops waiting, and the attempts are what make a blip survivable.
export ANYANDROID_FETCH_CACHE="$work/cachebudget"
export ANYANDROID_FETCH_ATTEMPTS=4
export ANYANDROID_FETCH_BACKOFF_MAX=1
export ANYANDROID_FETCH_MAX_TIME=10
export ANYANDROID_FETCH_WAIT_TOTAL=1
export ANYANDROID_FETCH_TOTAL=30
: > "$work/log11.txt"
if fetch_pinned "rowbudget" "http://127.0.0.1:$port/always502.bin" "$work/ob.bin" "$smallpin" > "$work/log11.txt" 2>&1; then
  fail "a host answering 502 was reported as a successful fetch"
else
  budget_lines=$(grep -c 'whole budget of' "$work/log11.txt" || true)
  attempts=$(grep -c 'attempt [0-9]* from' "$work/log11.txt" || true)
  if [ "$budget_lines" = 1 ] && [ "$attempts" = 4 ] && grep -q 'no further attempt on it waits - the loop keeps trying until its attempt ceiling' "$work/log11.txt"; then
    ok "the budget line printed once, said it stops waiting rather than attempting, and $attempts attempts followed it"
  else
    fail "the budget line printed $budget_lines time(s) over $attempts attempt(s), or does not say what it stops"
  fi
fi

# 12: a host that hangs rather than refuses, with a three-second budget and a ten-second per-attempt ceiling.
export ANYANDROID_FETCH_CACHE="$work/cachehang"
export ANYANDROID_FETCH_ATTEMPTS=12
export ANYANDROID_FETCH_MAX_TIME=10
export ANYANDROID_FETCH_WAIT_TOTAL=1
export ANYANDROID_FETCH_TOTAL=3
: > "$work/log12.txt"
hang_started=$(date +%s)
if fetch_pinned "rowhang" "http://127.0.0.1:$port/hang.bin" "$work/oh.bin" "$smallpin" > "$work/log12.txt" 2>&1; then
  fail "a host that hangs was reported as a successful fetch"
else
  hang_elapsed=$(( $(date +%s) - hang_started ))
  if [ "$hang_elapsed" -le 8 ]; then
    ok "a hanging host cost ${hang_elapsed}s against a 3s budget, so the budget bounds the wall clock and not the attempt ceiling"
  else
    fail "a hanging host cost ${hang_elapsed}s against a 3s budget, so the attempt ceiling is still what bounds it"
  fi
fi
unset ANYANDROID_FETCH_ATTEMPTS ANYANDROID_FETCH_BACKOFF_MAX
unset ANYANDROID_FETCH_MAX_TIME ANYANDROID_FETCH_WAIT_TOTAL ANYANDROID_FETCH_TOTAL

if [ "$failures" -ne 0 ]; then echo "fetch loop: $failures failure(s)"; exit 1; fi
echo "fetch loop: the retry loop resumes, stops on no progress, refuses wrong bytes, reuses the cache, waits in order on a 502, asks a second URL only when the first gave no bytes, and never lets a wrong digest reach it"
