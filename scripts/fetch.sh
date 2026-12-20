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
#   - a stated budget sized from the measured rate rather than a round figure: the failing runs on 63aa37b moved 4898461
#     bytes and 9027229 bytes in 90 seconds, so the slow end is about 55 KB/s, and the 39458110-byte openvpn APK needs
#     about twelve minutes of transfer. Four attempts of at most 300 seconds each with resume is a worst case of twenty
#     minutes and about 66 MB of capacity against 39.4 MB - two attempts would have been ten minutes and 32 MB, which
#     cannot succeed on the night it is needed.
# A caller that cannot fetch must fail rather than skip: a timeout is not a statement that the row does not apply.

fetch_cache_dir() {
  echo "${ANYANDROID_FETCH_CACHE:-${TMPDIR:-/tmp}/anyandroid-fetch-cache}"
}

fetch_pinned() {
  local label=$1 url=$2 out=$3 want=$4
  local attempt rc err bytes got cached
  cached=$(fetch_cache_dir)/$want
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
  for attempt in 1 2 3 4; do
    err=$out.curl-$attempt.log
    if [ "$attempt" = 1 ] || [ ! -s "$out.part" ]; then
      rm -f "$out.part"
      curl -fsSL --max-time 300 -o "$out.part" "$url" 2>"$err"
    else
      curl -fsSL --max-time 300 -C - -o "$out.part" "$url" 2>"$err"
    fi
    rc=$?
    if [ "$rc" != 0 ]; then
      echo "$label: attempt $attempt from $url failed: curl exit $rc, and curl said: $(tr '\n' ' ' <"$err" | sed 's/  */ /g' | sed 's/ $//')" >&2
      rm -f "$err"
      continue
    fi
    if [ ! -s "$out.part" ]; then
      echo "$label: attempt $attempt from $url produced no bytes: curl exited 0 and $out.part is missing or empty" >&2
      rm -f "$err"
      continue
    fi
    got=$(sha256sum "$out.part" | cut -d' ' -f1)
    if [ "$got" != "$want" ]; then
      bytes=$(wc -c <"$out.part")
      echo "$label: attempt $attempt from $url gave $bytes bytes with sha256 $got, not the pinned $want" >&2
      rm -f "$err"
      continue
    fi
    mv "$out.part" "$out"
    cp "$out" "$cached"
    echo "$label: fetched $out from $url, $(wc -c <"$out") bytes sha256 $got" >&2
    rm -f "$err"
    return 0
  done
  rm -f "$out.part"
  echo "$label: could not fetch the pinned bytes from $url in 4 attempts of at most 300 seconds with resume; each attempt's own words are above" >&2
  return 1
}
