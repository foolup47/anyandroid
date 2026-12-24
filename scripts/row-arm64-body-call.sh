#!/usr/bin/env bash
# The first known answer from a body function: mbedtls_des3_crypt_ecb, three distinct keys, compared against a value openssl
# computed (docs/DECISIONS.md entry 632).
#
# What this row is for: every claim this tree makes about the body rests on the interpreter computing the right answer, and
# until this row nothing had ever checked that - the fixtures compare the interpreter to an oracle over synthetic cases, and
# the benchmark measures how fast the interpreter is, not what it computes. The expected value here comes from openssl's
# three-key DES-EDE3 ECB, not from any implementation in this tree.
#
# The caller is `crates/arm64/examples/call.rs`, the first thing here that calls a body function with arguments rather than
# driving a fixture's own input table. The canary word past the output is asserted unchanged, because a function that writes
# past its buffer would otherwise go unnoticed while the eight bytes come out right.
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
set -Euo pipefail
cd "$(dirname "$0")/.."
work=target/arm64-body-call
mkdir -p "$work"
failures=0
# The answer is pinned against the object it was computed from: if the body changes, the constant is void and this row says
# so rather than comparing a new function against an old answer.
object_sha=468a51d769a2943e3b83a28defb3d0f26857a10c91a3f74c3bed65151dd58aa1

fail() { echo "arm64 body call: FAILED: $1"; failures=$((failures + 1)); }

apk_cache=${A5_CACHE:-$HOME/.cache/a5}
apk="$apk_cache/net.minetest.minetest_5180001.apk"
# The row extracts its own object from the pinned APK. It used to read target/arm64-adrp/libluanti.so, which another row
# writes one step later in the gate, so on a clean tree it failed for an accounting reason and passed only where a leftover
# happened to exist - state rather than property (docs/DECISIONS.md entry 632).
obj="$work/libluanti.so"
if [ ! -f "$obj" ]; then
  apk_rc=0
  bash scripts/a5-apk.sh > "$work/apk.txt" 2>&1 || apk_rc=$?
  if [ "$apk_rc" -eq 3 ]; then
    echo "arm64 body call: skipped unexpectedly: the pinned APK could not be fetched, which is an environment:"; tail -3 "$work/apk.txt"; exit 0
  elif [ "$apk_rc" -ne 0 ]; then
    echo "arm64 body call: FAILED: the pinned APK came back as other bytes (exit $apk_rc), so the pinned input changed under us:"; tail -3 "$work/apk.txt"; exit 1
  fi
  python3 - "$apk" "$work" <<'PY'
import sys, zipfile
apk, work = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as z:
    data = z.read('lib/arm64-v8a/libluanti.so')
open(work + '/libluanti.so', 'wb').write(data)
print("arm64 body call: libluanti.so %d bytes out of the pinned APK" % len(data))
PY
fi
stubs=fixtures/arm64/body-call/prebuilt/stubs.bin
if ! (cd fixtures/arm64/body-call/prebuilt && sha256sum -c pins.txt >/dev/null 2>&1); then
  echo "arm64 body call: FAILED: the stub bytes do not match their pins"; exit 1
fi
got_sha=$(sha256sum "$obj" | cut -d' ' -f1)
if [ "$got_sha" != "$object_sha" ]; then
  echo "arm64 body call: FAILED: the object is sha256 $got_sha and the expected answer was pinned against $object_sha, so the pin is void and this case must not be read"
  exit 1
fi
if [ ! -f "$work/image.bin" ]; then
  python3 scripts/p0-image.py "$obj" "$work/image.bin" 16777216 > "$work/image.txt" 2>&1 || {
    echo "arm64 body call: the image could not be built:"; tail -3 "$work/image.txt"; exit 1; }
  # The object calls memset and memcpy through the GOT and does not define them; the guest stubs stand in for both, so the
  # relocations point those slots at the stubs instead of leaving them at zero.
  python3 scripts/arm64-relocate.py "$obj" "$work/image.bin" --stub memset=0x1305000 --stub memcpy=0x1305020 \
    > "$work/relocate.txt" 2>&1 || { echo "arm64 body call: the relocations could not be applied:"; tail -3 "$work/relocate.txt"; exit 1; }
  sed 's/^/arm64 body call: /' "$work/relocate.txt"
fi
stub_hex=$(xxd -p "$stubs" | tr -d '\n')

# mbedtls_des3_crypt_ecb is the function the P0 benchmark runs at 0x10b5890, and mbedtls_des3_set3key_enc is at 0x10b4cf0.
# Both were read out of the object's .dynsym, which is present even though the object has no section-header symbol table.
ctx=0x1300000; key=0x1301000; input=0x1302000; output=0x1303000; canary=0x1303008; sentinel=0x1304000
key_hex=0123456789abcdeffedcba98765432100011223344556677
input_hex=0000000000000000
canary_hex=cafebabedeadbeef
# openssl enc -des-ede3 -K $key_hex -nopad over the same eight input bytes
expected=cbe6a76f9e351c6f
# The answer is pinned against the object it was computed from: if the body changes, the constant is void and the row says so
# rather than comparing a new function against an old answer.
object_sha=468a51d769a2943e3b83a28defb3d0f26857a10c91a3f74c3bed65151dd58aa1

script() {
  local file=$1 in_hex=$2
  {
    echo "sp 0x1303800"
    echo "put $ctx 00000000000000000000000000000000"
    echo "put $key $key_hex"
    echo "put $input $in_hex"
    echo "put $canary $canary_hex"
    echo "put 0x1305000 $stub_hex"
    echo "call 0x10b4cf0 x0=$ctx x1=$key"
    echo "call 0x10b5890 x0=$ctx x1=$input x2=$output"
    echo "dump $output 8"
    echo "dump $canary 8"
  } > "$file"
}
script "$work/case.txt" "$input_hex"

bin=target/debug/examples/call
if [ ! -x "$bin" ]; then
  cargo build -q -p anyandroid-arm64 --example call || { echo "arm64 body call: the caller did not build"; exit 1; }
fi
if ! "$bin" "$work/image.bin" "$sentinel" "$work/case.txt" > "$work/case.out" 2>&1; then
  sed 's/^/arm64 body call: /' "$work/case.out"
  fail "the caller did not run the DES3 case to its return"
fi

if ! grep -q '^call 0x10b4cf0 returned x0=0x0 ' "$work/case.out"; then
  fail "mbedtls_des3_set3key_enc did not return 0, so the key schedule failed and the output below means nothing: $(grep '^call 0x10b4cf0' "$work/case.out" || echo 'no line')"
fi
got=$(sed -n "s/^dump $(printf '0x%x' "$output") 8 //p" "$work/case.out" | head -1)
got_canary=$(sed -n "s/^dump $(printf '0x%x' "$canary") 8 //p" "$work/case.out" | head -1)
if [ "$got" != "$expected" ]; then
  fail "the interpreter produced ${got:-nothing} where openssl's des-ede3 gives $expected"
else
  echo "arm64 body call: mbedtls_des3_crypt_ecb produced $got, the value openssl's des-ede3 gives for the same key and input"
fi
if [ "$got_canary" != "$canary_hex" ]; then
  fail "the canary word past the eight output bytes became ${got_canary:-nothing}, so the function wrote past its buffer"
else
  echo "arm64 body call: the canary word past the output is unchanged ($got_canary)"
fi

# The comparison has to be able to fail: the same call with one input bit changed must not produce the expected value.
script "$work/case-flipped.txt" 0000000000000001
if "$bin" "$work/image.bin" "$sentinel" "$work/case-flipped.txt" > "$work/flipped.out" 2>&1; then
  flipped=$(sed -n "s/^dump $(printf '0x%x' "$output") 8 //p" "$work/flipped.out" | head -1)
  if [ "$flipped" = "$expected" ]; then
    fail "one flipped input bit still produced $expected, so the comparison is not reading the ciphertext"
  else
    echo "arm64 body call: one flipped input bit gives $flipped, so the comparison reads the ciphertext"
  fi
else
  fail "the flipped-input run did not complete, so the comparison was not shown to be able to fail"
fi

# The value is recomputed from openssl when it is here, so the constant above is checked against its source rather than
# trusted. Where openssl is absent the assertion is NOT RUN and says why, and the comparison above still runs.
if command -v openssl >/dev/null 2>&1; then
  live=$(printf '%s' "$input_hex" | xxd -r -p | openssl enc -des-ede3 -K "$key_hex" -nopad 2>/dev/null | xxd -p | tr -d '\n')
  if [ "$live" != "$expected" ]; then
    fail "openssl gives $live for this key and input and the row expects $expected"
  else
    echo "arm64 body call: openssl recomputed $live here, so the expected value is its own source's"
  fi
else
  echo "arm64 body call: openssl is not on this host, so the expected value was NOT re-derived (the comparison ran)"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 body call: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 body call: the interpreter computes the answer openssl gives for mbedtls_des3_crypt_ecb, its return value is checked, and the canary past the output is unchanged"
