#!/usr/bin/env bash
# B3 groundwork: unwinding a frame the frame-pointer rule cannot recover, using the assembler's own .eh_frame
# (docs/DECISIONS.md entry 190).
#
# `inner` has no frame pointer: it saves the link register at sp+8 and adjusts the stack pointer, which is what a
# leaf function compiled with optimisation does. A walk that reads [x29] and [x29+8] stops there, because `inner`
# writes no frame record. The `.cfi_*` directives in the fixture become a real .eh_frame, and this row reads it:
# scripts/arm64-ehframe.py applies the two R_AARCH64_PREL32 relocations the object leaves in that table (there is
# no AArch64 linker here), scripts/arm64-cfi.py evaluates the rule at a program counter and unwinds one frame,
# and the run's own saved registers and stack are the state it starts from.
#
# The expected values are computed here from the fixture's symbols: the recovered return address from `inner` is
# `outer` plus the twelve bytes before its `ldp`, and the next one is the stop address the harness planted in the
# link register. The recovered canonical frame addresses are the saved stack pointer plus sixteen, and then the
# saved frame pointer plus sixteen, which is the stack pointer the run started with.
#
# This is B3 groundwork, not B7 acceptance and not exception handling: no personality routine, no landing pad, no
# throw, and every CFI form this fixture does not use is refused by name rather than guessed at.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b3cfi" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b3cfi
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b3cfi: no clang to assemble the fixture with"
  exit 1
fi

"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/b3cfi/cfi.s -o "$work/cfi.o"
echo "arm64 b3cfi: fixture assembled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
python3 scripts/arm64-ehframe.py "$work/cfi.o" "$work/eh_frame.bin" "$work/syms.txt" | tee "$work/ehframe.txt"
python3 scripts/arm64-reloc.py "$work/cfi.o" "$work/cfi.text" "$work/code.syms" | tail -1
cargo build -q -p anyandroid-arm64 --example savedstate
./target/debug/examples/savedstate "$work/cfi.text" 0x0 "$work/code.syms" | tee "$work/run.txt"

state=$(grep '^saved ' "$work/run.txt" | sed 's/^saved //')
sp=$(echo "$state" | sed -n 's/.*sp \(0x[0-9a-f]*\).*/\1/p')
lr=$(echo "$state" | sed -n 's/.*lr \(0x[0-9a-f]*\).*/\1/p')
fp=$(echo "$state" | sed -n 's/.*fp \(0x[0-9a-f]*\).*/\1/p')
echo "arm64 b3cfi: the guest recorded sp $sp lr $lr fp $fp inside a frame with no frame pointer"

sym() { awk -v n="$1" '$1==n{print $2}' "$work/code.syms"; }
outer=$(sym outer); stop=$(sym stop_point)
want_first_pc=$(printf '0x%x' $((0x$outer + 0xc)))
want_first_cfa=$(printf '0x%x' $((sp + 16)))
want_second_cfa=$(printf '0x%x' $((fp + 16)))

python3 scripts/arm64-cfi.py "$work/eh_frame.bin" "$sp,$lr,$fp" 0x8 0x0 "$work/run.txt" | tee "$work/first.txt"
python3 scripts/arm64-cfi.py "$work/eh_frame.bin" "$want_first_cfa,$want_first_pc,$fp" "$want_first_pc" 0x0 "$work/run.txt" | tee "$work/second.txt"

status=0
want() {
  if grep -qx "$1" "$2"; then
    echo "arm64 b3cfi: $3"
  else
    echo "arm64 b3cfi: expected [$1] in $2"
    status=1
  fi
}
want "rule at 0x8: cfa = sp + 16, return address at cfa -8" "$work/first.txt" "the rule at the point inside the frame with no frame pointer is sp plus sixteen"
want "recovered cfa $want_first_cfa return address at $(printf '0x%x' $((want_first_cfa - 8))) = $want_first_pc" "$work/first.txt" "unwinding it recovers the return address into outer at $want_first_pc, which is outer plus twelve"
want "recovered cfa $want_second_cfa return address at $(printf '0x%x' $((want_second_cfa - 8))) = 0x$(printf '%x' $((0x$stop)))" "$work/second.txt" "unwinding outer recovers the stop address, and its canonical frame address is the stack pointer the run started with"
if [ "$status" -ne 0 ]; then
  exit 1
fi

# A form the reader does not implement must be refused by name rather than guessed at.
if python3 scripts/arm64-cfi.py "$work/eh_frame.bin" "$sp,$lr,$fp" 0x1000 0x0 "$work/run.txt" > "$work/outside.txt" 2>&1; then
  echo "arm64 b3cfi: a program counter outside every FDE was accepted"
  exit 1
fi
cat "$work/outside.txt"
if ! grep -q 'no FDE covers 0x1000' "$work/outside.txt"; then
  echo "arm64 b3cfi: a program counter outside every FDE was refused, but not by name"
  exit 1
fi
echo "arm64 b3cfi: a program counter outside every FDE is refused by name"

# The CIE says how an FDE's address is encoded, and the reader reads that byte rather than assuming the form this
# assembler happened to emit. Two hand-made tables check both sides of that: an absolute udata4 address, which
# must be read, and an indirect encoding, which must be refused by name.
python3 fixtures/arm64/b3cfi/synth.py "$work"
if python3 scripts/arm64-cfi.py "$work/synth_abs.bin" "$sp,$lr,$fp" 0x110 0x0 "$work/run.txt" > "$work/synth_abs.txt" 2>&1; then
  cat "$work/synth_abs.txt"
  if grep -qx 'fde covers 0x100..0x140 (range 64)' "$work/synth_abs.txt" && grep -qx 'rule at 0x110: cfa = sp + 16, return address at cfa -8' "$work/synth_abs.txt"; then
    echo "arm64 b3cfi: an FDE whose address is an absolute udata4 is read, and its rule is applied at the right address"
  else
    echo "arm64 b3cfi: the absolute-udata4 table was read, but not as expected"
    exit 1
  fi
else
  echo "arm64 b3cfi: an FDE whose address is an absolute udata4 was refused"
  cat "$work/synth_abs.txt"
  exit 1
fi
if python3 scripts/arm64-cfi.py "$work/synth_indirect.bin" "$sp,$lr,$fp" 0x110 0x0 "$work/run.txt" > "$work/synth_indirect.txt" 2>&1; then
  echo "arm64 b3cfi: an indirect FDE encoding was accepted"
  exit 1
fi
cat "$work/synth_indirect.txt"
if ! grep -q 'indirect' "$work/synth_indirect.txt"; then
  echo "arm64 b3cfi: an indirect FDE encoding was refused, but not by name"
  exit 1
fi
echo "arm64 b3cfi: an FDE encoding this reader does not implement is refused by name"

# The real thing: the .eh_frame a compiler emitted for the C++ fixture, read whole. An FDE's range is written in
# the value format of the CIE's own address encoding, with the application bits ignored, so a pcrel|sdata4 table
# has a four-byte range field; the object's function symbols are the independent check on that, and the reader
# derives the width from the encoding rather than taking it as an argument. A pc-relative address is relative to
# where the table sits in the image, so the section's address is passed in rather than assumed to be zero.
python3 scripts/arm64-cfi.py --census fixtures/arm64/b3/eh_frame.bin 0xd020 > "$work/census.txt" 2>&1
cat "$work/census.txt"
for line in \
  'cie at 0x0 version 1 augmentation zR code_align 1 data_align -4 return_reg 30 fde_encoding 0x1b' \
  'cie at 0x46e0 version 1 augmentation zPLR code_align 1 data_align -4 return_reg 30 fde_encoding 0x1b' \
  'fdes 466' \
  'fdes this reader can run: 466 of 466' \
  'fdes refused: 0 in 0 form(s)'
do
  if ! grep -qxF "$line" "$work/census.txt"; then
    echo "arm64 b3cfi: the census of the compiled fixture's .eh_frame no longer prints: $line"
    exit 1
  fi
done
echo "arm64 b3cfi: all 466 FDE programs of the compiled fixture's .eh_frame run in this reader"
python3 scripts/arm64-cfi.py --match-symbols fixtures/arm64/b3/eh_frame.bin fixtures/arm64/b3/funcs.txt 0xd020 > "$work/match.txt" 2>&1 || true
cat "$work/match.txt"
grep -qxF "fdes matching a function symbol's start and size: 454 of 466" "$work/match.txt" || {
  echo "arm64 b3cfi: the FDEs no longer agree with the object's function symbols"
  exit 1
}
echo "arm64 b3cfi: 454 of the 466 FDEs agree with a function symbol's start and size; the other 12 have no function symbol"
# A rule the disassembly predicts independently: __clang_call_terminate starts with stp x29, x30, [sp, #-16]! and
# then mov x29, sp, so the return address is at sp+8, and the table's rule at the third instruction has to put the
# canonical frame address at x29+16 with the return address at cfa-8, which is that same slot.
CFI_SECTION_ADDRESS=0xd020 python3 scripts/arm64-cfi.py --rules fixtures/arm64/b3/eh_frame.bin 0x22138 0x2213c 0x22140 > "$work/compiled-rules.txt" 2>&1
cat "$work/compiled-rules.txt"
for line in \
  'rule at 0x22138: cfa = sp + 0, no rule for the return address yet' \
  'rule at 0x2213c: cfa = sp + 16, no rule for the return address yet' \
  'rule at 0x22140: cfa = x29 + 16, return address at cfa -8'
do
  if ! grep -qxF "$line" "$work/compiled-rules.txt"; then
    echo "arm64 b3cfi: the compiled table no longer gives this rule: $line"
    exit 1
  fi
done
echo "arm64 b3cfi: the compiled table puts the return address of __clang_call_terminate at cfa-8, which is the slot its stp wrote"

# A caller recovered from compiled metadata, on a stack whose contents are chosen here and not read from a guest:
# this is synthetic-stack evidence and nothing more. b3_catch is at 0x21f6c with size 0xf4; its disassembly is
# sub sp, sp, #48 / str d8, [sp, #16] / stp x29, x30, [sp, #24] / str x19, [sp, #40] / add x29, sp, #24. The stack
# pointer at 0x21f80 is 0x3000, which is the caller's 0x3030 less the 48 bytes the prologue subtracted; so the frame
# address is 0x3030 and the return address was stored at 0x3020,
# and a sentinel placed there is what the recovery has to find.
python3 - "$work/stack.txt" <<'STACK'
import sys
rows = [(0x3000, 0), (0x3008, 0), (0x3010, 0), (0x3018, 0), (0x3020, 0x1A2B3C), (0x3028, 0), (0x3030, 0)]
open(sys.argv[1], "w").write("".join("stack %#x %016x\n" % (a, v) for a, v in rows))
STACK
python3 scripts/arm64-cfi.py fixtures/arm64/b3/eh_frame.bin 0x3000,0x0,0x3018 0x21f80 0xd020 "$work/stack.txt" > "$work/recover.txt" 2>&1
cat "$work/recover.txt"
for line in \
  'fde covers 0x21f6c..0x22060 (range 244)' \
  'rule at 0x21f80: cfa = x29 + 24, return address at cfa -16' \
  'recovered cfa 0x3030 return address at 0x3020 = 0x1a2b3c'
do
  if ! grep -qxF "$line" "$work/recover.txt"; then
    echo "arm64 b3cfi: the caller recovered from b3_catch's metadata is not the one predicted: $line"
    exit 1
  fi
done
echo "arm64 b3cfi: b3_catch's own metadata recovers the caller frame address 0x3030 and the sentinel at 0x3020, on a stack this row wrote"

# Two compiled frames, unwound from their own metadata, on a stack this row writes. Only the innermost frame's
# state is given, which is what an interrupted thread hands an unwinder; the caller is derived from the frame
# below it, through the return-address slot and the frame-pointer slot the rule names. Frame 0 is inside b3_catch
# at 0x21f80 with sp 0x3000 and x29 0x3018; b3_rethrow at 0x22060 is stp x29, x30, [sp, #-48]! then mov x29, sp,
# so a caller of it that had 0x3030 at the call has its body sp and its x29 both at 0x3030, and its own frame
# address is 0x3060. That nesting is what the walk has to reproduce without being told.
python3 - "$work/unwind-stack.txt" "$work/unwind-frames.txt" <<'UNWIND'
import sys
rows = [(0x3000, 0), (0x3008, 0), (0x3010, 0), (0x3018, 0x3030), (0x3020, 0x22070), (0x3028, 0), (0x3030, 0),
        (0x3038, 0x1A2B3C), (0x3040, 0)]
open(sys.argv[1], "w").write("".join("stack %#x %016x\n" % (a, v) for a, v in rows))
open(sys.argv[2], "w").write("frame 0x21f80 0x3000 0x3018\n")
UNWIND
python3 scripts/arm64-cfi.py --unwind fixtures/arm64/b3/eh_frame.bin 0xd020 "$work/unwind-stack.txt" "$work/unwind-frames.txt" 3 > "$work/unwind.txt" 2>&1
cat "$work/unwind.txt"
for line in \
  'frame 0: pc 0x21f80 sp 0x3000 fp 0x3018 rule cfa = x29 + 24, return address at cfa -16 -> cfa 0x3030, slot 0x3020 = 0x22070' \
  'frame 0: the saved frame pointer is at 0x3018 = 0x3030, and the caller'"'"'s stack pointer is the frame address 0x3030' \
  'frame 1: pc 0x22070 sp 0x3030 fp 0x3030 rule cfa = x29 + 48, return address at cfa -40 -> cfa 0x3060, slot 0x3038 = 0x1a2b3c' \
  'frame 2: no FDE covers 0x1a2b3c, so the walk stops here'
do
  if ! grep -qxF "$line" "$work/unwind.txt"; then
    echo "arm64 b3cfi: the derived frame chain no longer matches the disassembly: $line"
    exit 1
  fi
done
echo "arm64 b3cfi: the walk derives the second frame from the first frame's saved pointer and the frame address it computed, and the nesting is the disassembly's"

# Guest-captured state, not a stack this row writes. The fixture is a self-contained C file whose functions call
# each other and nothing else, so the emulator can run the whole chain; the capture stops inside level3 while its
# frame is live, and the walk then has to produce the return addresses the compiler's own call sites put there:
# nest_entry calls level1 at +0xc, level1 calls level2 at +0x24, level2 calls level3 at +0x40, so the addresses to
# recover are +0x10, +0x28 and +0x44 from the code base. Each frame is 16 bytes, so the frame addresses have to
# climb by 16 and stay inside the stack window the harness mapped.
clang --target=aarch64-linux-gnu -I fixtures/arm64 -O1 -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -c \
  fixtures/arm64/b3nest/nest.c -o "$work/nest.o"
python3 scripts/arm64-elfsection.py "$work/nest.o" .text "$work/nest.text" > "$work/nest-text.txt" 2>&1
python3 scripts/arm64-ehframe.py "$work/nest.o" "$work/nest.eh" "$work/nest.syms" > "$work/nest-eh.txt" 2>&1
cat "$work/nest-text.txt" "$work/nest-eh.txt" | tail -3
# The guest capture below imports Unicorn, so this row fetches and pins the wheel into its own directory the
# way the b1a-to-b6g rows do. Without this the gate stops here on a machine where nobody has pip-installed
# Unicorn (docs/DECISIONS.md entry 269).
. scripts/arm64-oracle.sh
install_arm64_oracle "$work" "arm64 b3cfi"
export PYTHONPATH="$work/py:${PYTHONPATH:-}"

python3 scripts/arm64-framecap.py "$work/nest.text" 0x10000 0x0 0x58 96 > "$work/nest.cap" 2>&1
cat "$work/nest.cap"
grep '^stack 0x' "$work/nest.cap" > "$work/nest.stack"
python3 - "$work/nest.cap" "$work/nest.frames" <<'CAPFRAME'
import sys
line = open(sys.argv[1]).readline().split()
if line[0] == "stack":
    line = open(sys.argv[1]).readlines()[1].split()
pc, sp, fp = [int(v, 16) for v in (line[2], line[4], line[6])]
open(sys.argv[2], "w").write("frame %#x %#x %#x\n" % (pc, sp, fp))
CAPFRAME
python3 scripts/arm64-cfi.py --unwind "$work/nest.eh" 0x10000 "$work/nest.stack" "$work/nest.frames" 5 > "$work/nest.unwind" 2>&1
cat "$work/nest.unwind"
# The capture and the walk, side by side with the delta of every value, before anything is compared to a recorded
# line: a failing row has to say which frame and how many bytes, not only that two numbers differ (entry 308).
python3 scripts/arm64-frame-table.py "$work/nest.cap" "$work/nest.unwind" || {
  echo "arm64 b3cfi: the walk and the guest capture disagree, frame by frame above"; exit 1; }
# The chain the walk recovered, against the call sites in the compiled code itself. The block that used to stand here
# was a recording of one host's stack - sp 0x20fbd0, lr 0x10040 - and a row that compares an artifact to a recording of
# an earlier artifact fails on the next host for a reason that is not about the artifact (docs/DECISIONS.md entry 309).
# What is checked now is derived in this run from the object: every frame's pc above frame 0 is a return address, so
# pc - 4 has to be a `bl` in the object's own .text, and the set of them has to be the object's call sites.
python3 - "$work/nest.unwind" "$work/nest.text" 0x10000 <<'CHAIN'
import sys

unwind, blob, base = sys.argv[1], sys.argv[2], int(sys.argv[3], 16)
returns = []
for line in open(unwind):
    line = line.strip()
    if not line.startswith("frame ") or " pc 0x" not in line:
        continue
    index = int(line.split()[1].rstrip(":"))
    pc = int(line.split("pc ")[1].split()[0], 16)
    if index >= 1:
        returns.append(pc)

data = open(blob, "rb").read()
sites = []
for offset in range(0, len(data) - 3, 4):
    word = int.from_bytes(data[offset : offset + 4], "little")
    if (word >> 26) & 0x3F == 0b100101:
        sites.append(base + offset)

print("arm64 b3cfi: the object has %d call site(s): %s" % (len(sites), " ".join("0x%x" % s for s in sites)))
print("arm64 b3cfi: the walk recovered %d return address(es): %s" % (len(returns), " ".join("0x%x" % r for r in returns)))
missing = [r for r in returns if (r - 4) not in sites]
if missing:
    print("arm64 b3cfi: the walk recovered %s, which is not four bytes past any bl in the object" % " ".join("0x%x" % r for r in missing))
    sys.exit(1)
if len(returns) != len(sites):
    print("arm64 b3cfi: the walk recovered %d return address(es) and the object has %d call site(s)" % (len(returns), len(sites)))
    sys.exit(1)
print("arm64 b3cfi: every return address the walk recovered is four bytes past a call site in the compiled code, and there are as many of them as there are calls")
CHAIN
echo "arm64 b3cfi: a guest-captured frame unwinds to the three return addresses the compiled call sites put on the stack, inside the stack window the harness mapped"

# What a real throw and catch would need locally, from the object's own symbol table. The runtime is inside the
# object: the six entry points are defined there, 91 runtime symbols in all, and the only things it needs from
# outside are 29 glibc names. That list is what a dispatch harness would have to supply, and it is why dispatch is
# not run here: malloc and the pthread locks are the easy two, dl_iterate_phdr has to describe a loaded object with
# its own program headers for libunwind to find the FDEs, and the exception globals are thread-local.
python3 - fixtures/arm64/b3/exception-runtime.txt > "$work/runtime.txt" <<'RUNTIME'
import sys
defined = [l.split() for l in open(sys.argv[1]) if l.startswith("defined ")]
undefined = [l.split()[1] for l in open(sys.argv[1]) if l.startswith("undefined ")]
print("exception runtime symbols defined in the object: %d" % len(defined))
for want in ("__cxa_throw", "__cxa_begin_catch", "__cxa_end_catch", "__cxa_allocate_exception",
             "__gxx_personality_v0", "_Unwind_RaiseException", "_Unwind_Resume", "__cxa_get_globals"):
    hits = [d for d in defined if d[3] == want]
    print("defined %s at %s" % (want, hits[0][1] if hits else "nowhere"))
print("names it needs from outside: %d" % len(undefined))
for want in ("malloc", "free", "dl_iterate_phdr", "pthread_mutex_lock", "abort"):
    print("needs %s: %s" % (want, "yes" if want in undefined else "no"))
RUNTIME
cat "$work/runtime.txt"
for line in \
  'exception runtime symbols defined in the object: 91' \
  'defined __cxa_throw at 0x0003a7fc' \
  'defined __cxa_begin_catch at 0x0003a69c' \
  'defined __gxx_personality_v0 at 0x0003acb0' \
  'defined _Unwind_RaiseException at 0x0003b4e0' \
  'names it needs from outside: 29' \
  'needs dl_iterate_phdr: yes' \
  'needs pthread_mutex_lock: yes'
do
  if ! grep -qxF "$line" "$work/runtime.txt"; then
    echo "arm64 b3cfi: the exception runtime census no longer says this: $line"
    exit 1
  fi
done
echo "arm64 b3cfi: the C++ exception runtime is inside the object and needs 29 glibc names, of which dl_iterate_phdr is the one a dispatch harness cannot fake"

# Language-specific data, which is selection and not dispatch: which call site a program counter falls in and
# where that call site's landing pad is. The two addresses asked about come from the disassembly, not from the
# table: b3_catch has bl __cxa_allocate_exception at 0x21fd0 and bl __cxa_throw at 0x21fec. The first must come
# back with no landing pad, because a failure there propagates out of the function; the second must come back with
# the handler at 0x21ff0, which the disassembly shows starting ldr x9, [sp, #8] and which reaches
# bl __cxa_begin_catch at 0x22010.
python3 scripts/arm64-lsda.py fixtures/arm64/b3/eh_frame.bin 0xd020 fixtures/arm64/b3/gcc_except_table.bin 0x9030 0x21fec 0x21fd0 > "$work/lsda.txt" 2>&1
cat "$work/lsda.txt"
for line in \
  'lsda at 0x9030 for the function at 0x21f6c: lpstart inherited ttype 0x9c at +0x29 call site encoding 0x01, 5 call site(s)' \
  'call site 0x21f6c..0x21fe0 landing pad none action 0' \
  'call site 0x21fe0..0x21ff0 landing pad 0x21ff0 action 3' \
  'call site 0x2201c..0x22020 landing pad 0x22040 action 0' \
  'pc 0x21fec: call site 0x21fe0..0x21ff0 lands at 0x21ff0 with action 3' \
  'pc 0x21fd0: call site 0x21f6c..0x21fe0 has no landing pad, so a throw there has no handler in this frame' \
  'call site 0x21fe0 action 3: filter -3 is an exception specification entry, which this does not implement'
do
  if ! grep -qxF "$line" "$work/lsda.txt"; then
    echo "arm64 b3cfi: the language-specific data no longer says this: $line"
    exit 1
  fi
done
echo "arm64 b3cfi: the throw call site lands at the handler the disassembly shows, and the allocation call site has no handler in this frame"

# The action chain, on a table whose answers are known by construction, because the object's own chain does not
# resolve here: its action 3 names filter -3, an exception specification entry, which is reported as unresolved
# above rather than guessed. This synthetic table has six call sites, five actions and a three-entry type table:
# filter 1 is the type 0x1111, filter 2 is a different type, filter 5 is past the end, filter 0 is a cleanup, and
# filter 3 names a null entry, which is a catch-all and not a cleanup.
python3 fixtures/arm64/b3cfi/synth-lsda.py "$work/synth-lsda.bin"
python3 scripts/arm64-lsda.py --lsda "$work/synth-lsda.bin" 0x0 0x0 0x0 > "$work/lsda-synth.txt" 2>&1
cat "$work/lsda-synth.txt"
for line in \
  'call site 0x10 action 1: filter 2 is the type at 0x2222' \
  'call site 0x20 action 3: filter 1 is the type at 0x1111' \
  'call site 0x30 action 5: filter 5 cannot be resolved: it indexes past the table this file holds' \
  'call site 0x40 action 7: filter 0 is a cleanup, which runs the landing pad without matching a type; a catch-all is a positive filter whose type table entry is null' \
  'call site 0x50 action 9: filter 3 is a catch-all, because its type table entry is null'
do
  if ! grep -qxF "$line" "$work/lsda-synth.txt"; then
    echo "arm64 b3cfi: the synthetic action chain no longer resolves as written: $line"
    exit 1
  fi
done
echo "arm64 b3cfi: a type filter resolves to the type its index names, a cleanup and a catch-all are told apart, and an index past the table is refused"

# A semantic check on the rules themselves, not on a count. The state table's FDE remembers one rule, changes it,
# restores it, and then jumps with set_loc; each rule below is readable off the instructions synth.py writes, so
# the check is against the table and not against the reader's own idea of what it just did.
python3 scripts/arm64-cfi.py --rules "$work/synth_state.bin" 0x208 0x218 0x228 0x238 0x25c > "$work/rules.txt" 2>&1
cat "$work/rules.txt"
for line in \
  'rule at 0x208: cfa = sp + 0, no rule for the return address yet' \
  'rule at 0x218: cfa = sp + 16, return address at cfa -8' \
  'rule at 0x228: cfa = x29 + 32, return address at cfa -8' \
  'rule at 0x238: cfa = sp + 16, return address at cfa -8' \
  'rule at 0x25c: cfa = sp + 48, return address at cfa -8'
do
  if ! grep -qxF "$line" "$work/rules.txt"; then
    echo "arm64 b3cfi: the state table no longer gives this rule: $line"
    exit 1
  fi
done
echo "arm64 b3cfi: remember_state, restore_state, advance_loc1/2/4 and set_loc give the four rules the table writes, and the restore brings the remembered one back"

