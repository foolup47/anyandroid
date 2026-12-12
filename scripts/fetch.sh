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

fetch_pinned() {
  local label=$1 url=$2 out=$3 want=$4
  local attempt rc err bytes got
  for attempt in 1 2; do
    rm -f "$out.part"
    err=$out.curl-$attempt.log
    curl -fsSL --max-time 300 -o "$out.part" "$url" 2>"$err"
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
    echo "$label: fetched $out from $url, $(wc -c <"$out") bytes sha256 $got" >&2
    rm -f "$err"
    return 0
  done
  rm -f "$out.part"
  echo "$label: could not fetch the pinned bytes from $url in 2 attempts; each attempt's own words are above" >&2
  return 1
}
