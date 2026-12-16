#!/usr/bin/env bash
# The prebuilt Skia binaries, fetched with retries, and a refusal where the source build used to be tried (entry 493).
#
#   scripts/skia-binaries.sh <build log> <mirror dir>
#
# Why: a GitHub release answered 504 for the prebuilt Skia archive, skia-bindings fell back to building Skia from source,
# and for a Windows target on a Linux host that needs MSVC - so the job spent minutes failing into an assertion in a GN
# file that reads like a build problem. A 504 from a release asset is transient by nature and one retry would have saved
# the run, so the fetch is retried here with the attempt count printed. And a path that cannot work says so and stops.
#
# The URL comes out of the build's own log (`  FROM: <url>`), which is where skia-bindings prints it, so this does not
# duplicate the crate's tag-and-key logic. The archive lands in `<mirror>/<tag>/<file>`, and the template this prints is
# what `SKIA_BINARIES_URL` takes.
set -euo pipefail
log=${1:?usage: skia-binaries.sh <build log> <mirror dir>}
mirror=${2:?usage: skia-binaries.sh <build log> <mirror dir>}
attempts=${SKIA_FETCH_ATTEMPTS:-3}
curl_cmd=${SKIA_FETCH_CURL:-curl}
delay=${SKIA_FETCH_DELAY:-2}

no_fallback() {
  echo "skia binaries: a source build is not a fallback on this host - Skia from source for a Windows target on a Linux host needs MSVC, which this host does not have - so this stops here rather than spending minutes failing into a build error that reads like a problem in our code"
}

url=$(sed -n 's/^ *FROM: //p' "$log" 2>/dev/null | tail -1)
if [ -z "$url" ]; then
  echo "skia binaries: the build log at $log names no download URL, so there is nothing to retry"
  no_fallback
  exit 1
fi

# https://host/.../download/<tag>/<file> -> <mirror>/<tag>/<file>, which is the shape SKIA_BINARIES_URL templates take.
file=$(basename "${url%%\?*}")
tag=$(basename "$(dirname "${url%%\?*}")")
mkdir -p "$mirror/$tag"
dest=$mirror/$tag/$file
echo "skia binaries: the build asked for $url, and this row keeps it at $dest"

fetched=0
for attempt in $(seq 1 "$attempts"); do
  echo "skia binaries: attempt $attempt of $attempts: fetching $url"
  if "$curl_cmd" -fsSL --max-time 300 -o "$dest.part" "$url"; then
    mv "$dest.part" "$dest"
    fetched=1
    echo "skia binaries: attempt $attempt of $attempts got the archive"
    break
  fi
  rm -f "$dest.part"
  echo "skia binaries: attempt $attempt of $attempts did not get the archive"
  [ "$attempt" -lt "$attempts" ] && sleep "$delay"
done
if [ "$fetched" -ne 1 ]; then
  echo "skia binaries: the archive could not be fetched in $attempts attempt(s)"
  no_fallback
  exit 1
fi

echo "skia binaries: set SKIA_BINARIES_URL=file://$mirror/{tag}/{key} and the build reads $dest instead of the network"
