#!/usr/bin/env bash
# The stopping-form row (docs/DECISIONS.md entry 666): every case the pair runs, the pc and word it stops at, against a
# committed baseline. It fails when a case stops EARLIER than the baseline, which is a regression even when the number of
# stops is unchanged, and it names the stopping words the disassembler cannot decode.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/llvm/usr/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
cargo build -q -p anyandroid-arm64 --example pair
python3 scripts/arm64-stops.py --self-check && python3 scripts/arm64-stops.py
