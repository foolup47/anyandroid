#!/usr/bin/env bash
# Fetch the pinned R8/D8 jar, or verify the copy already there, and print its path (docs/DECISIONS.md entry 307).
#   R8_JAR=$(bash scripts/fetch-r8.sh)
#
# Why a script and not a line in each row: eleven scripts run D8, six of them used to rely on another script having
# fetched it (or on `scripts/build-boot-dex.sh` being run first, which also rewrites the checked-in DEX). A row that
# passes only because of the order the gate happens to run in fails on a runner with a cold cache, which is the only
# runner CI gives us. This is the one place the version, the URL and the sha256 live, and a row that needs the jar
# calls it and cannot silently use a different one.
set -euo pipefail
cd "$(dirname "$0")/.."
R8_VERSION=8.3.37
R8_SHA256=59753e70a74f918389cc87f1b7d66b5c0862932559167425708ded159e3de439
R8_JAR=target/tools/r8-$R8_VERSION.jar
mkdir -p target/tools
if [ ! -f "$R8_JAR" ]; then
  # scripts/fetch.sh prints the downloader's own exit status and stderr per attempt, and tells a downloader error apart
  # from no bytes and from the wrong bytes (docs/DECISIONS.md entry 335).
  . scripts/fetch.sh
  rc=0
  fetch_pinned "fetch-r8" \
      "https://dl.google.com/android/maven2/com/android/tools/r8/$R8_VERSION/r8-$R8_VERSION.jar" \
      "$R8_JAR" "$R8_SHA256" || rc=$?
  if [ "$rc" -eq 3 ]; then
    echo "fetch-r8: could not fetch r8-$R8_VERSION.jar, which is an environment; every row that runs D8 measures nothing without it" >&2
    exit 3
  elif [ "$rc" -ne 0 ]; then
    echo "fetch-r8: FAILED: the bytes came back and are not the pinned r8-$R8_VERSION.jar (exit $rc), so the pinned input changed under us" >&2
    exit 1
  fi
fi
if ! echo "$R8_SHA256  $R8_JAR" | sha256sum -c - >/dev/null 2>&1; then
  echo "fetch-r8: $R8_JAR is not the pinned jar (expected sha256 $R8_SHA256, found $(sha256sum "$R8_JAR" | cut -d' ' -f1))" >&2
  exit 1
fi
echo "$R8_JAR"
