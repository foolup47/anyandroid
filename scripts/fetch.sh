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

fetch_cache_dir() {
  echo "${ANYANDROID_FETCH_CACHE:-${TMPDIR:-/tmp}/anyandroid-fetch-cache}"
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
  cached=$(fetch_cache_dir)/$want
  # The partial is keyed by the pin, not by the caller's output path, so a later run on a later runner resumes the same
  # bytes rather than starting the 14 MB over (docs/DECISIONS.md entry 675). Its name cannot be mistaken for the finished
  # artifact: the finished one is the pin's own name and the partial carries `.part`.
  part=$cached.part
  mkdir -p "$(dirname "$cached")"
  if [ -f "$cached" ]; then
    got=$(sha256sum "$cached" | cut -d' ' -f1)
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
    got=$(sha256sum "$part" | cut -d' ' -f1)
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
  # loop stops when an attempt adds nothing, when the server refuses without progress, or at a hard ceiling that exists
  # only so a pathological loop cannot outlive the job's own timeout.
  while [ "$attempt" -lt 12 ]; do
    attempt=$((attempt + 1))
    before=$(fetch_bytes "$part")
    err=$out.curl-$attempt.log
    started=$(date +%s)
    if [ "$before" -gt 0 ]; then
      curl -fsSL --max-time "$max_time" -C - -o "$part" "$url" 2>"$err"
    else
      curl -fsSL --max-time "$max_time" -o "$part" "$url" 2>"$err"
    fi
    rc=$?
    elapsed=$(( $(date +%s) - started ))
    after=$(fetch_bytes "$part")
    added=$(( after - before ))
    if [ "$elapsed" -gt 0 ]; then rate=$(( added / elapsed )); else rate=0; fi
    # Every attempt prints its own numbers, so the next failure is diagnosed from the log rather than from arithmetic
    # done afterwards on somebody else's summary.
    echo "$label: attempt $attempt from $url: curl exit $rc, $added byte(s) added, $after on disk, ${elapsed}s, ${rate} B/s, curl said: $(tr '\n' ' ' <"$err" | sed 's/  */ /g' | sed 's/ $//')" >&2
    rm -f "$err"
    if [ "$rc" = 0 ]; then
      got=$(sha256sum "$part" | cut -d' ' -f1)
      if [ "$got" = "$want" ]; then
        mv "$part" "$cached"
        cp "$cached" "$out"
        echo "$label: fetched $out from $url, $(wc -c <"$out") bytes sha256 $got" >&2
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
      echo "$label: attempt $attempt added no bytes, so the loop stops here rather than spending the job's remaining time" >&2
      echo "$label: could not fetch the pinned bytes from $url after $attempt attempt(s); the partial $part holds $after byte(s) and the next run resumes it" >&2
      return 3
    fi
  done
  echo "$label: could not fetch the pinned bytes from $url in $attempt attempts; the partial $part holds $(fetch_bytes "$part") byte(s) and the next run resumes it" >&2
  return 3
}
