# Fetch a pinned file, and say exactly what happened when it cannot be fetched (docs/DECISIONS.md entry 335).
#
#   . scripts/fetch.sh
#   fetch_pinned "<label>" "<url>" "<output path>" "<pinned sha256>"
#
# Why this exists: a cold run failed with `gave bytes with sha256 , not the pinned bytes` about a file that was never
# created, and nothing in the log said why the download failed. Three failures look identical from the outside - the
# downloader errored, the downloader produced nothing, the downloader produced the wrong bytes - and a reader has to be
# able to tell them apart from the log alone. Each attempt prints the URL, the downloader's own exit status and its own
# stderr, and there are two attempts rather than one so a transient failure is retried with its words recorded.
#
# Entry 669 added three things, all of them about a 39 MB download sitting in front of the gate:
#   - a cache keyed on the pinned digest, so a copy that hashed right once is not fetched again every run. The cache holds
#     bytes, not trust: a cached file that does not hash to the pin is a refusal, never a fallback.
#   - `-C -` on the retry, so a second attempt resumes a partial download instead of starting the 39 MB over.
#   - a budget sized from the measured rate rather than a round figure, and then entry 675 replaced the count with
#     progress: 673's Windows gate failed on `a5 apk` after four attempts of at most 300 seconds with the partial at
#     12664437 of 14549803 bytes, which is a runner moving at about 10 KB/s and a loop that stopped for the wrong reason.
#     The loop now keeps going while an attempt adds bytes, stops when one adds none or when a complete download hashes
#     wrong, keys the partial by the pin so a later run resumes it, and prints every attempt's bytes, rate and elapsed.
# A caller that cannot fetch must fail rather than skip: a timeout is not a statement that the row does not apply.

# The digest of a file, whatever its name does to sha256sum's line (docs/DECISIONS.md entry 934).
#
# GNU sha256sum escapes a name that carries a backslash and marks the escaping with a leading backslash on its output line,
# so `cut -d' ' -f1` over a path like D:\a\anyandroid\anyandroid\.apk-cache\<digest> returns "\6244e68e..." - the pin it just
# matched, with one invisible character in front of it. 24 rows fell to that on the Windows gate, every one of them printing
# two digests that look identical. The digest is the line's first field with any leading escape marker removed, so no name
# can turn a good file into a bad one.
sha256_of() { sha256sum "$1" | cut -d' ' -f1 | sed 's/^\\//'; }

fetch_cache_dir() {
  echo "${ANYANDROID_FETCH_CACHE:-${TMPDIR:-/tmp}/anyandroid-fetch-cache}"
}

# The budget a fetch of this many bytes needs, from the bytes and a stated floor rate rather than a round figure
# (docs/DECISIONS.md entry 814). A round 120 seconds cut the a5 row's 39,458,110-byte fetch at 35,077,789 bytes on a host
# moving at 292,315 B/s, which needed 135.0 seconds: the artifact could not fit the budget, so that row failed on every host
# slower than 329 KB/s by arithmetic and not by anything about the tree. The floor is the slowest rate the caller is willing
# to wait for; below it the fetch is a host problem the caller should name rather than sit through.
fetch_budget_for() { # size_bytes floor_bytes_per_second -> seconds, never below 120
  local size=${1:-0} floor=${2:-1} need
  [ "$floor" -gt 0 ] || floor=1
  need=$(( (size + floor - 1) / floor ))
  [ "$need" -lt 120 ] && need=120
  printf '%s' "$need"
}

# One attempt's byte count, or 0 when the file does not exist yet.
fetch_bytes() {
  if [ -f "$1" ]; then wc -c <"$1" | tr -d ' '; else echo 0; fi
}

fetch_pinned() {
  local label=$1 url=$2 out=$3 want=$4
  local rc err cached part attempt before after added started elapsed rate got
  # The per-attempt ceiling is overridable so the loop's own behaviour can be tested without a ten-minute test: the row
  # that proves it runs a throttled server and a one-second ceiling (docs/DECISIONS.md entry 675).
  local max_time=${ANYANDROID_FETCH_MAX_TIME:-600}
  # The attempt ceiling and the wait cap are overridable for the same reason the per-attempt ceiling is: a row that drives
  # the waits in order must not spend eighty seconds doing it, and the shipped values stay what a real fetch needs
  # (docs/DECISIONS.md entry 759).
  local attempts_max=${ANYANDROID_FETCH_ATTEMPTS:-12} backoff_max=${ANYANDROID_FETCH_BACKOFF_MAX:-8}
  local wait_total=${ANYANDROID_FETCH_WAIT_TOTAL:-15} stalled=0
  # The worst case for one URL is its whole budget, not its attempts times the per-attempt ceiling: a host that hangs
  # rather than refuses would otherwise cost twelve attempts of ten minutes each, and the Windows gate has a job budget, so
  # a row that hangs for two hours is a red that looks like a defect in the tree (docs/DECISIONS.md entry 761).
  local total_budget=${ANYANDROID_FETCH_TOTAL:-120}
  cached=$(fetch_cache_dir)/$want
  # The partial is keyed by the pin, not by the caller's output path, so a later run on a later runner resumes the same
  # bytes rather than starting the 14 MB over (docs/DECISIONS.md entry 675). Its name cannot be mistaken for the finished
  # artifact: the finished one is the pin's own name and the partial carries `.part`.
  part=$cached.part
  mkdir -p "$(dirname "$cached")"
  if [ -f "$cached" ]; then
    got=$(sha256_of "$cached")
    if [ "$got" != "$want" ]; then
      echo "$label: the cache holds $cached with sha256 $got, not the pinned $want; refusing to use it (remove it to fetch again)" >&2
      return 1
    fi
    cp "$cached" "$out"
    echo "$label: reused the cached $cached for $url, $(wc -c <"$out") bytes sha256 $got" >&2
    return 0
  fi
  # A partial that already hashes to the pin is the finished file under the wrong name; anything else is resumed, and the
  # digest decides which, never the size and never the exit status.
  if [ -f "$part" ]; then
    got=$(sha256_of "$part")
    if [ "$got" = "$want" ]; then
      mv "$part" "$cached"
      cp "$cached" "$out"
      echo "$label: the partial $part already hashed to the pin, so it is promoted and used, $(wc -c <"$out") bytes sha256 $got" >&2
      return 0
    fi
    echo "$label: resuming the partial $part from an earlier attempt or run, $(fetch_bytes "$part") bytes on disk" >&2
  fi
  attempt=0
  # Progress-based, not attempt-count-based: a runner that adds bytes is not a runner that has failed, and a fixed count of
  # four ended a download that was moving at 10 KB/s with 12.6 MB of 14.5 MB on disk (docs/DECISIONS.md entry 675). The
  # loop stops when an attempt adds nothing and the server named a 4xx, when the attempt ceiling is reached, or when the
  # bytes are complete and hash wrong.
  #
  # One URL at a time, because a second one is a different question: a 502 from one host says nothing about another, and a
  # no-progress attempt against a host that answered 502 is worth waiting out rather than abandoning after one try. The run
  # that redded three rows on f-droid 502s did exactly one try per URL, back to back, because the first attempt that added
  # no bytes ended the loop (docs/DECISIONS.md entry 759).
  fetch_loop() { # url
    local loop_url=$1 sleep_for=0 waited=0 budget_said=0 started_at per_attempt remaining
    started_at=$(date +%s)
  while [ "$attempt" -lt "$attempts_max" ]; do
    attempt=$((attempt + 1))
    before=$(fetch_bytes "$part")
    err=$out.curl-$attempt.log
    # Each attempt is capped by what is left of the URL's budget, so the loop cannot outlive it by one long attempt.
    remaining=$(( total_budget - ( $(date +%s) - started_at ) ))
    if [ "$remaining" -le 0 ]; then
      echo "$label: this URL has used its whole ${total_budget}s budget across $(( attempt - 1 )) attempt(s), so it stops" >&2
      attempt=$(( attempt - 1 ))
      break
    fi
    per_attempt=$max_time
    [ "$per_attempt" -gt "$remaining" ] && per_attempt=$remaining
    started=$(date +%s)
    if [ "$before" -gt 0 ]; then
      curl -fsSL --max-time "$per_attempt" -C - -o "$part" "$loop_url" 2>"$err"
    else
      curl -fsSL --max-time "$per_attempt" -o "$part" "$loop_url" 2>"$err"
    fi
    rc=$?
    elapsed=$(( $(date +%s) - started ))
    after=$(fetch_bytes "$part")
    added=$(( after - before ))
    if [ "$elapsed" -gt 0 ]; then rate=$(( added / elapsed )); else rate=0; fi
    # Every attempt prints its own numbers, so the next failure is diagnosed from the log rather than from arithmetic
    # done afterwards on somebody else's summary.
    curl_why=$(tr '\n' ' ' <"$err" 2>/dev/null || true)
    echo "$label: attempt $attempt from $loop_url: curl exit $rc, $added byte(s) added, $after on disk, ${elapsed}s, ${rate} B/s, curl said: $(printf '%s' "$curl_why" | sed 's/  */ /g' | sed 's/ $//')" >&2
    rm -f "$err"
    if [ "$rc" = 0 ]; then
      got=$(sha256_of "$part")
      if [ "$got" = "$want" ]; then
        mv "$part" "$cached"
        cp "$cached" "$out"
        echo "$label: fetched $out from $loop_url, $(wc -c <"$out") bytes sha256 $got" >&2
        return 0
      fi
      # Complete bytes that hash wrong are a pin or mirror problem, not a network one: retrying the same URL would fetch
      # the same wrong file again, so this stops here instead of spending the job's time on it.
      echo "$label: attempt $attempt completed with $(fetch_bytes "$part") bytes and sha256 $got, not the pinned $want; discarding it and stopping, because a complete download that hashes wrong is not a slow runner" >&2
      rm -f "$part"
      # 1 is "the bytes came back and are not the pinned object", which is a defect in the pinned input or the mirror; 3 is
      # "the bytes never came", which is an environment. A caller that cannot tell them apart reports a changed pin as a
      # runner without a network, and the gate's skipped count is then the only thing that distinguishes the two
      # (docs/DECISIONS.md entry 688).
      return 1
    fi
    # 22 is curl's HTTP error; 404 and 416 are the two that mean the bytes are not there to be had, and 416 with no
    # progress means the partial is past the end of what the server will serve.
    if [ "$added" -le 0 ]; then
      # A 4xx is the server saying the bytes are not here, so this URL is done and the caller may try another. Anything else -
      # a 502, a 503, a reset, a timeout - is the host failing to answer, and two of those a second apart are one attempt:
      # the wait doubles up to eight seconds and the attempt ceiling still ends it (docs/DECISIONS.md entry 759).
      case "$curl_why" in
        *"error: 4"*)
          echo "$label: attempt $attempt added no bytes and the server named a 4xx, so the loop stops here rather than spending the job's remaining time" >&2
          echo "$label: could not fetch the pinned bytes from $loop_url after $attempt attempt(s); the partial $part holds $after byte(s) and the next run resumes it" >&2
          if [ "$after" -gt 0 ]; then return 4; fi
          return 3
          ;;
      esac
      # The wait is capped in total as well as per attempt: twelve attempts of eight seconds is seventy-one seconds per URL,
      # and nine rows reach this, so a total outage would add twenty minutes to a gate. The retry is here to ride out a blip,
      # not to wait out an outage, so the budget is the cap and the attempt ceiling is only a backstop
      # (docs/DECISIONS.md entry 760).
      if [ "$attempt" -lt "$attempts_max" ] && [ "$waited" -lt "$wait_total" ]; then
        sleep_for=$(( 1 << (attempt - 1) ))
        [ "$sleep_for" -gt "$backoff_max" ] && sleep_for=$backoff_max
        [ "$sleep_for" -gt $(( wait_total - waited )) ] && sleep_for=$(( wait_total - waited ))
        if [ "$sleep_for" -gt 0 ]; then
          echo "$label: attempt $attempt added no bytes and named no 4xx, so it waits ${sleep_for}s and tries $loop_url again" >&2
          sleep "$sleep_for"
          waited=$((waited + sleep_for))
        fi
      elif [ "$waited" -ge "$wait_total" ] && [ "$budget_said" = 0 ]; then
        # It stops WAITING, not attempting: the loop keeps trying until its attempt ceiling, which is what makes a blip
        # survivable after the budget is gone. The first version said it stopped here and then printed again on every
        # remaining attempt, which is a sentence that cannot be true on the branch it prints on (docs/DECISIONS.md entry
        # 761).
        budget_said=1
        echo "$label: the waits have used this URL's whole budget of ${wait_total}s, so no further attempt on it waits - the loop keeps trying until its attempt ceiling and this is said once" >&2
      fi
    fi
  done
  stalled=$(fetch_bytes "$part")
  echo "$label: could not fetch the pinned bytes from $loop_url in $attempt attempt(s); the partial $part holds $stalled byte(s) and the next run resumes it" >&2
  if [ "$stalled" -gt 0 ]; then return 4; fi
  return 3
  }
  local loop_rc=0
  fetch_loop "$url" || loop_rc=$?
  if [ "$loop_rc" -eq 0 ]; then
    return 0
  fi
  if [ "$loop_rc" -eq 1 ]; then
    return 1
  fi
  if [ "$loop_rc" -eq 4 ]; then
    # Bytes arrived from this URL and the transfer stalled. The second URL is NOT asked: its bytes would be resumed onto this
    # one's partial, and a prefix of a different object that then hashes wrong comes back as "the pinned input changed under
    # us" - blaming the pin for a network fault (docs/DECISIONS.md entry 760). The failure stands, and it says how many bytes
    # are on disk rather than claiming there are none.
    echo "$label: $url gave $(fetch_bytes "$part") byte(s) and then stalled, so the second URL is not asked and this fails with those bytes on disk" >&2
    return 4
  fi
  if [ -n "${5:-}" ]; then
    # The second URL is asked only when the first produced nothing at all: zero bytes on disk is the one state in which
    # another host is asked the same question with no chance of mixing two servers' bytes (docs/DECISIONS.md entry 760).
    echo "$label: $url gave no bytes at all, so the second URL is asked before this fails: ${5}" >&2
    attempt=0
    waited=0
    fetch_loop "${5}" || return $?
    return 0
  fi
  return 3
}
