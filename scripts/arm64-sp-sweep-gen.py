"""Generate the register-31 sweep fixture from the builder's own form table.

usage: arm64-sp-sweep-gen.py <block.rs> <out.s>

Every form in `COVERED` is taken with each register field it could have - Rd, Rn, Rm - and the form's own sample word is
rebuilt with that field set to 31. Two things are asserted here rather than assumed, because a generator that emits the
wrong encoding for a row is the same defect one level up: the rebuilt word must still match the form's own mask and value,
so it is still that form, and the field's five bits must read 31, so it is that field. Each case runs with the stack pointer
set to a known address inside the fixture's own scratch area and restores it afterwards, so a case that moves SP cannot
change what the next case sees.

The cases are emitted as `.inst` words: the bytes are the table's, not an assembler's reading of a mnemonic.
"""
import re
import sys

RD, RN, RM = 1, 2, 4
SHIFT = {RD: 0, RN: 5, RM: 16}
LABEL = {RD: "Rd", RN: "Rn", RM: "Rm"}
# The two branch forms carry a condition in bits 4:0, not a register, so a sweep that set those bits would be building a
# different instruction rather than moving a field.
# `bl` is skipped for a reason of its own: it writes x30, so a generated case that ends in `ret` returns into the case
# itself instead of leaving the run, now that a `ret` is a jump to x30 rather than a stop. The call shape is covered by the
# committed branch cases, which save and restore x30 and say so; the sweep is about register 31 fields, and `bl` has none.
# The branch forms are skipped together, and for one reason: a sweep case is a straight line of instructions, so a form
# that branches leaves the line. `b` and `b_cond` were always here; `bl` joins them because it also writes x30, and the
# four conditional branches because their sample word jumps: the twelve cases they generated ran away or faulted in the
# interpreter at pc 0x1008, 0x3f1d4, 0x1230 and 0x3f3fc, which is the sweep saying they are not sweep material. Their
# paths are covered by the two committed branch cases, which save and restore x30 and check both outcomes.
# A form that declares no register position is not sweep material either: setting bits 4:0 of `nop` builds 0xd50323ff, which
# is no longer `nop`, and the generator now refuses the table rather than emitting it. The HINT words joined the table in
# entry 665 and are the first fieldless forms the sweep has had to skip for that reason alone.
SKIP = {"b", "b_cond", "ret", "bl", "br_reg", "blr_reg", "cbz_w", "cbnz_w", "cbz_x", "cbnz_x", "nop", "yield", "bti", "paciasp", "autiasp"}
# The floating-point forms are in the corpus, and they were not before entry 904: the sweep compares x0-x7, nzcv, FPSR and
# the 32 vector registers since entry 903, so a case built from one of them now measures the lane it writes. They were
# excluded while the comparison could not see a lane, and re-admitting them is what found the single-precision default NaN
# and the flags that were set at double width only (docs/DECISIONS.md entries 902, 903 and 904). `ldr_literal` is in the
# corpus for the same reason: its case reads an address the fixture does not map, which is a fault, and a fault is a
# recorded outcome since entry 903 rather than the end of the oracle's run.
# `fmov` between a GPR and a vector keeps its opcode in bits 20:16, so poking that field builds a different instruction
# rather than moving a register: the mask match below fails by construction and there is no field there to sweep. The two
# rows also declare no fields, because the interpreter refuses register 31 in both positions for them (docs/DECISIONS.md
# entry 668), so a sweep of them would have nothing to check until that cut lands.
SKIP |= {"fmov_d_from_x", "fmov_x_from_d"}
# PRFM is a no-op in both engines, and the oracle raises an unhandled CPU exception on it, measured on this fixture: a
# case cannot be compared against an oracle that refuses to emulate the instruction, so the form is skipped here and the
# no-op is declared in the entry instead (docs/DECISIONS.md entry 935).
SKIP |= {"prfm_reg"}
# The four vector loads and stores are skipped for the same reason the six rows declare no fields: the interpreter refuses
# register 31 in both the vector and the base position for them, so a sweep case that sets those bits to 31 is a case the
# interpreter cannot run. The sweep turns back on for these rows in the cut that widens the interpreter (docs/DECISIONS.md
# entry 668).
SKIP |= {"ldr_q", "ldr_d", "str_q", "str_d"}
# The 64-bit lane moves are skipped for the PRFM reason, measured the same way: unicorn 2.0.1 raises an unhandled CPU
# exception on every one of them, measured alone on this fixture: umov and smov with a D lane, and every INS - from a
# general register and from an element, at every width, and smov with an S lane. A case for one cannot be compared
# against the oracle at all. The four arms
# translate them and their rows claim the words; what is missing is the measurement, and the entry says so rather than
# letting a claimed word look measured (docs/DECISIONS.md entry 940).
SKIP |= {
    "simd_umov_d",
    "simd_smov_s",
    "simd_smov_d",
    "simd_ins_gen_b",
    "simd_ins_gen_h",
    "simd_ins_gen_s",
    "simd_ins_gen_d",
    "simd_ins_ele_b",
    "simd_ins_ele_h",
    "simd_ins_ele_s",
    "simd_ins_ele_d",
}
# The vector `s` and `d` unscaled widths and the `dup` rows joined the table in 677. Their sweep cases trap the oracle at
# `dup_d with Rd = 31` (unicorn raises UC_ERR_EXCEPTION) and the cause is not yet known, so they are skipped here rather
# than left to red the row: a sweep that cannot run is a gap to name, not a failure to hide (docs/DECISIONS.md entry 677).
SKIP |= {"ldur_s", "stur_s", "ldur_d", "stur_d", "dup_b", "dup_h", "dup_s", "dup_d"}
# The test-bit family (docs/DECISIONS.md entry 928) is the second one whose two outcomes are the evidence rather than the
# register position. A sweep case is a straight line of instructions, and `tbz` on register 31 tests bit 0 of XZR, which is
# always zero, so the branch is always taken: the case skips one instruction and, in the first attempt at this family, ran
# away on case_365 because the carrier's ret was not where the branch landed. So the two outcomes are carried by a pair of
# committed cases instead - `the_test_bit_family_takes_its_branch_on_the_isolated_bit` in the crate's own tests, which
# initialises a real register, runs the tested bit set and clear, and requires the path that ran to be the case's evidence.
# A duplicate ret that made both paths land in the same place would be a safety net against a runaway and never the
# evidence: if both outcomes land on the same instruction the case cannot tell taken from not-taken.
SKIP |= {"tbz", "tbnz"}
# Where the field is not a register at all. `adrp` has no register in bits 20:16 or 4:0 (its immediate is split across
# both), and the load and store immediates carry their offset at 20:16.
NOT_A_REGISTER = {
    # The immediate addressing modes of the load/store register group (docs/DECISIONS.md entry 934): bits 20:12 are the
    # imm9, so a case that set them to 31 would move the offset rather than a register, and the two engines then disagreed
    # about the address and about the writeback. Every post-indexed, pre-indexed and unscaled form is here by name because
    # the row declares only RD and RN and the generator cannot tell an immediate from a register by the declaration alone.
    "ldr_b_post": {RM},
    "ldr_b_pre": {RM},
    "str_b_post": {RM},
    "str_b_pre": {RM},
    "ldr_h_post": {RM},
    "ldr_h_pre": {RM},
    "str_h_post": {RM},
    "str_h_pre": {RM},
    "ldr_w_post": {RM},
    "ldr_w_pre": {RM},
    "str_w_post": {RM},
    "str_w_pre": {RM},
    "ldr_x_post": {RM},
    "ldr_x_pre": {RM},
    "str_x_post": {RM},
    "str_x_pre": {RM},
    "ldr_v_s_post": {RM},
    "ldr_v_s_pre": {RM},
    "str_v_s_post": {RM},
    "str_v_s_pre": {RM},
    "ldr_v_d_post": {RM},
    "ldr_v_d_pre": {RM},
    "str_v_d_post": {RM},
    "str_v_d_pre": {RM},
    "ldr_v_q_post": {RM},
    "ldr_v_q_pre": {RM},
    "str_v_q_post": {RM},
    "str_v_q_pre": {RM},
    "ldur_b": {RM},
    "stur_b": {RM},
    "ldur_h": {RM},
    "stur_h": {RM},
    "ldur_w": {RM},
    "stur_w": {RM},
    "ldur_x": {RM},
    "stur_x": {RM},
    "ldur_s": {RM},
    "stur_s": {RM},
    "ldur_d": {RM},
    "stur_d": {RM},
    "ldur_q": {RM},
    "stur_q": {RM},
    # The system-register transfers (docs/DECISIONS.md entry 673) name their register in bits 4:0 only: bits 9:5 are the
    # system register's own encoding (op0/op1/CRn/CRm/op2), so a case that set them to 31 would build a different system
    # register rather than move a register. Rt is the field these forms have, and the sweep still pokes that.
    "mrs_nzcv": {RN, RM},
    "mrs_fpcr": {RN, RM},
    "mrs_fpsr": {RN, RM},
    "mrs_tpidr_el0": {RN, RM},
    "mrs_tpidrro_el0": {RN, RM},
    "msr_nzcv": {RN, RM},
    "msr_fpcr": {RN, RM},
    "msr_fpsr": {RN, RM},
    "msr_tpidr_el0": {RN, RM},
    # The vector immediates (docs/DECISIONS.md entry 675) carry imm5 at 20:16, which is the element width and the shift,
    # not a register: poking it builds a different immediate rather than moving one.
    # The widening shifts have no register at 20:16 at all: those bits are immb, the low half of the shift, so a case that
    # set them to 31 would build a different element size and a different shift rather than moving a register. The
    # generator says so itself when the mask is asked to tolerate it - `sshll_s with Rm = 31 is no longer that form
    # (0x0f1fa400)` - and the rows declare RD | RN for that reason (docs/DECISIONS.md entry 888).
    "sshll_s": {RM},
    # The left shift immediates (docs/DECISIONS.md entry 909) carry immr at 21:16, so bits 20:16 are the low half of the
    # shift and a case that set them to 31 would build a different shift rather than move a register. The generator says so
    # itself - `lsl_imm with Rm = 31 is no longer that form (0xd37fbc00)` - and the rows declare RN for that reason.
    "lsl_imm": {RM},
    "lsl_imm_w": {RM},
    # The single-register floating-point forms carry an opcode or a type in bits 20:16, not a register: `fmov s(t), w(s)`
    # has 7 there, the converts have 0, the round-to-integral forms have their opcode and `fsqrt` has 3, so a case that set
    # them to 31 would build a different instruction rather than move a register. The generator says so itself -
    # `fmov_s_from_w with Rm = 31 is no longer that form (0x1e3f0000)` - and the rows declare RD | RN for that reason
    # (docs/DECISIONS.md entry 902).
    # `fcmp` has no destination: bits 4:0 are the second operand and the zero-form selector, so the sweep pokes Rm only.
    "fcmp": {RD},
    "fmov_s_from_w": {RM},
    "fmov_w_from_s": {RM},
    "fcvt_s_from_d": {RM},
    "fcvt_d_from_s": {RM},
    "fcvtzs_w_from_d": {RM},
    "fcvtzu_w_from_d": {RM},
    "fcvtzs_x_from_d": {RM},
    "fcvtzu_x_from_d": {RM},
    "frintn": {RM},
    "frintp": {RM},
    "frintm": {RM},
    "frintz": {RM},
    "frintx": {RM},
    "frinti": {RM},
    "fsqrt_d": {RM},
    "fsqrt_s": {RM},
    "scvtf_s_from_int": {RM},
    "ucvtf_s_from_int": {RM},
    "scvtf_d_from_int": {RM},
    "ucvtf_d_from_int": {RM},
    # addv writes a scalar and its bits 20:16 are part of the opcode, so sweeping Rm there would emit a word that is not
    # this form at all (docs/DECISIONS.md entry 890).
    "addv_s": {RM},
    # The rounding shifts carry the shift in immh:immb, so Rm is not a register there either (docs/DECISIONS.md entry 891).
    "srshr_h": {RM},
    "urshr_h": {RM},
    "ushll_s": {RM},
    "movi": {RM},
    # The unscaled loads and stores (docs/DECISIONS.md entry 676) carry imm9 at 20:16: a case that set those bits to 31
    # would build an access at sp - 8 rather than move a register, which is how the sweep trapped on case_65.
    "ldur_x": {RM},
    "ldur_w": {RM},
    "ldur_q": {RM},
    "ldur_b": {RM},
    "ldur_h": {RM},
    "ldur_s": {RM},
    "ldur_d": {RM},
    "stur_x": {RM},
    "stur_w": {RM},
    "stur_d": {RM},
    "stur_q": {RM},
    "stur_b": {RM},
    "stur_h": {RM},
    "stur_s": {RM},
    # `rev` carries opcode2 at 20:16, which is fixed: a case that set those bits to 31 would build a different opcode
    # rather than move a register, which is what the sweep said the first time a rev row existed (entry 716).
    "rev_w": {RM},
    # The byte reversals carry the arrangement in bits 20:16, the same field that is Rm elsewhere, so poking it builds a
    # different form rather than moving a register. The sweep said so itself the first time these rows existed:
    # "rev64_b with Rm = 31 is no longer that form (0x4e3f0800)" (docs/DECISIONS.md entry 893). `ext` is not here: its
    # 20:16 really is Rm, a third source register, and the arm accepts 31 there.
    "rev64_b": {RM},
    "rev64_8b": {RM},
    "rev32_b": {RM},
    "rev32_8b": {RM},
    "rev16_b": {RM},
    "rev16_8b": {RM},
    # `dup` carries imm5 at 20:16 too, and its rows now pin that field, so poking it builds a different lane width rather
    # than moving a register - the sweep said so itself: "dup_b with Rm = 31 is no longer that form" (entry 677).
    "dup_b": {RM},
    "dup_h": {RM},
    "dup_s": {RM},
    "dup_d": {RM},
    # The pair loads and stores carry their offset at 20:16, exactly like the single load and store immediates above: a
    # case that set those bits to 31 reads 248 bytes past its own table, and the two engines then disagree because the
    # bytes past the table are not the same image on both sides. The sweep caught that as `case_43` reading instruction
    # words where the oracle read data (docs/DECISIONS.md entry 672).
    "ldp_x": {RM},
    "stp_x": {RM},
    "ldp_q": {RM},
    "stp_q": {RM},
    "adrp": {RD, RN, RM},
    "add_imm": {RM},
    "sub_imm": {RM},
    "subs_imm": {RM},
    "lsr_imm": {RM},
    "ldr_x": {RM},
    "str_x": {RM},
    "ldr_w": {RM},
    "str_w": {RM},
}


def mov_x13(value):
    """`mov x13, #value` as the assembler will take it: a plain mov encodes a 16-bit immediate or a bitmask, and the corpus
    outgrew both - 305 cases put a case's scratch offset at 65,792, which `mov` cannot carry and the assembler rejects as
    "expected compatible register or logical immediate". A value that does not fit goes in as movz plus movk, which is exact
    for every 32-bit constant and keeps the corpus able to grow (docs/DECISIONS.md entry 902)."""
    if value < 0x10000:
        return ["    mov x13, #%d" % value]
    return ["    movz x13, #%d" % (value & 0xFFFF), "    movk x13, #%d, lsl #16" % ((value >> 16) & 0xFFFF)]


def main(argv):
    # `--pairs` prints the (form, field) pairs this table implies, so the row can require its case set to contain every
    # one of them by name rather than trusting a count (docs/DECISIONS.md entry 636).
    pairs = False
    if len(argv) > 1 and argv[1] == "--pairs":
        pairs = True
        argv = [argv[0]] + argv[2:]
        # The pair list is compared with the pairs read out of the committed source, so it has to be bytes on every host:
        # Python's stdout is in text mode and translates newlines to CRLF on Windows, where every line would then differ
        # from the file it is compared with (docs/DECISIONS.md entry 641).
        sys.stdout.reconfigure(newline="\n")
    if len(argv) < (2 if pairs else 3):
        print(__doc__.strip().splitlines()[1], file=sys.stderr)
        return 2
    source = open(argv[1], encoding="utf-8").read()
    start = source.index("pub const COVERED")
    end = source.index("];", start)
    # The pattern tolerates an entry written across lines: `(\s*"name"` rather than `("name"`, because two covered forms -
    # `ldr_reg_x_uxtw_s` and `str_reg_x_uxtw_s` - are written with the name on one line and the mask on the next, and the
    # single-line pattern silently dropped them from the sweep. A corpus that covers 111 of the table's 113 forms while the
    # row reports it covers every pair the table implies is the same defect as a check that cannot fail
    # (docs/DECISIONS.md entry 890).
    forms = re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([A-Z_0-9 |]+?)\s*,?\s*\)', source[start:end])
    if not forms:
        print("sp-sweep: the form table parsed to nothing", file=sys.stderr)
        return 1
    # A pair row pins its index field in its mask, which leaves the register fields outside it; the word its cases are
    # built from is the row's sample, kept apart from the value the mask compares (docs/DECISIONS.md entry 933).
    samples = {}
    if "pub const PAIR_SAMPLES" in source:
        a = source.index("pub const PAIR_SAMPLES")
        b = source.index("];", a)
        samples = {n: int(w.replace("_", ""), 16) for n, w in
                   re.findall(r'\("([a-z_0-9]+)",\s*(0x[0-9a-f_]+)\)', source[a:b])}
    cases = []
    for name, mask, value, fields in forms:
        mask, value = int(mask.replace("_", ""), 16), int(value.replace("_", ""), 16)
        value = samples.get(name, value)
        declared = 0
        for bit, token in ((RD, "RD"), (RN, "RN"), (RM, "RM")):
            if token in [t.strip() for t in re.split(r"[|]", fields)]:
                declared |= bit
        if name in SKIP:
            continue
        for bit, shift in SHIFT.items():
            # A field that is not a register is skipped before the mask is tested: poking it builds a different
            # instruction (a different system register, a different offset), and requiring the mask to still match was
            # asking the encoding to tolerate a change that is by definition not the same form (docs/DECISIONS.md entry 673).
            if bit in NOT_A_REGISTER.get(name, ()):
                continue
            # The row's own declaration decides what is swept: a form that declares RD | RN has two register fields and the
            # bits at 20:16 are an immediate, a system register or an opcode, so no case moves them. Hardcoding the list of
            # such forms was the earlier shape and it went stale the moment a row was added - nine of them in entry 924 -
            # which is the same failure as the unsupported list that named words the decoder executed
            # (docs/DECISIONS.md entry 924).
            word = (value & ~(0x1F << shift)) | (31 << shift)
            if word & mask != value & mask:
                # A field the row declares and the mask does not tolerate is a row whose declaration is wrong, and that is a
                # hard error. A field the row does not declare is an immediate or an opcode in a register's place: the case is
                # skipped, because poking it builds a different instruction rather than moving a register, and the skip is
                # decided by the row's own declaration rather than by a list of form names that goes stale
                # (docs/DECISIONS.md entry 924).
                if declared & bit:
                    print("sp-sweep: %s declares %s and with %s = 31 it is no longer that form (0x%08x)"
                          % (name, LABEL[bit], LABEL[bit], word), file=sys.stderr)
                    return 1
                continue
            # Bits that are not a register field in this form. The table's field mask says where the stack pointer is
            # allowed, which is a different question from where a register sits: in a load or store immediate the bits at
            # 20:16 are the offset, and setting them to 31 makes the case read or write memory it never intended, which
            # the permutation phase caught as an order-dependent result (docs/DECISIONS.md entry 636).
            if bit in NOT_A_REGISTER.get(name, ()):
                continue
            if (word >> shift) & 0x1F != 31:
                print("sp-sweep: %s with %s = 31 does not read 31 in those bits (0x%08x)" % (name, LABEL[bit], word), file=sys.stderr)
                return 1
            cases.append((name, LABEL[bit], word, bool(declared & bit)))
        # One alias case per form: Rd = Rn. It is the condition under which a writeback computed after the access reads the
        # value the access wrote, so it is the case that catches a re-load instead of a saved copy - the same hazard as the
        # pair arm's Rt == Rn at 933 (docs/DECISIONS.md entry 934). Only for the immediate addressing modes, where a
        # writeback exists at all; the rest of the table has no base to write back.
        if name in NOT_A_REGISTER and (name.endswith("_post") or name.endswith("_pre")):
            alias = (value & ~0x1F) | ((value >> 5) & 0x1F)
            cases.append((name, "Rd=Rn", alias, True))
    if pairs:
        for name, field, _word, _declared in cases:
            print("%s %s" % (name, field))
        return 0
    out = [
        "// Generated by scripts/arm64-sp-sweep-gen.py from the builder's own COVERED table. Do not edit.",
        "// Every case runs one form with one register field set to 31, with the stack pointer at a known address.",
        "    .include \"fixtures/arm64/data-ranges.inc\"",
        "    .text",
        "    .global _start",
        "_start:",
        "    adr x12, out",
        "    adr x11, scratch",
        "    mov x13, #4096",
        "    add sp, x11, x13",
    ]
    for k in range(len(cases)):
        out.append("    bl case_%d" % k)
    out += [
        "    mov x0, #1",
        "    adr x1, out",
        *mov_x13(592 * len(cases)),
        "    mov x2, x13",
        "    mov x8, #64",
        "    svc #0",
        "    mov x0, #0",
        "    mov x8, #93",
        "    svc #0",
        "",
    ]
    out += [
        "// case_proof: what this fixture intends, printed by both engines before any other case is compared.",
        "case_proof:",
        "    adr x11, scratch",
        "    adr x12, out",
        "    add sp, x11, #256",
        "    mov x0, sp",
        "    sub x0, x0, x11",
        "    mov x7, sp",
        "    and x7, x7, #15",
        "    ret",
        "",
    ]
    out += [
        "// case_fault: a case that reads an address neither runner maps, so both have to record a fault rather than one",
        "// of them ending the run. The oracle had no fault path before entry 903 and died part way through the file, and",
        "// a row that never exercises the path is a description of it.",
        "case_fault:",
        "    mov x0, sp",
        "    ldr w1, [x0]",
        "    ret",
        "",
    ]
    for k, (name, field, word, declared) in enumerate(cases):
        out += [
            "// %s with %s = 31%s" % (name, field, "" if declared else " (the table declares no field here)"),
            "case_%d:" % k,
            "    adr x9, in",
            "    adr x11, scratch",
            "    adr x12, out",
            # A case's slot in `out` is 72 bytes, and past 56 cases 72 * k no longer fits an ADD immediate: the offset goes
        # through a register so the generator does not have to cap the corpus at a size that happens to assemble
        # (docs/DECISIONS.md entry 673).
        *mov_x13(592 * k),
        "    add x12, x12, x13",
            # Every register the word could name as a base has to hold a mapped address, or a case faults instead of
            # comparing: the input table carries offsets and each one is turned into an address inside the arena.
            "    ldp x0, x1, [x9, #0]",
            "    ldp x2, x3, [x9, #16]",
            "    ldp x4, x5, [x9, #32]",
            "    ldp x6, x7, [x9, #48]",
            *mov_x13(256 * (k + 1)),
            "    add x13, x11, x13",
            "    mov sp, x13",
            "    .inst 0x%08x" % word,
            *mov_x13(256 * (k + 1)),
            "    add x13, x11, x13",
            "    mov sp, x13",
            "    mrs x10, nzcv",
            "    mrs x14, fpsr",
            "    stp x0, x1, [x12, #0]",
            "    stp x2, x3, [x12, #16]",
            "    stp x4, x5, [x12, #32]",
            "    stp x6, x7, [x12, #48]",
            "    str x10, [x12, #64]",
            "    str x14, [x12, #72]",
            # The 32 vector registers, so the comparison has a lane to read: a slot that carried only x0-x7 and nzcv
            # measured nothing an FP form could change, which is why the FP forms were excluded rather than swept
            # (docs/DECISIONS.md entry 903). 512 bytes of lanes take the slot from 72 to 592.
            *["    stp q%d, q%d, [x12, #%d]" % (2 * i, 2 * i + 1, 80 + 32 * i) for i in range(16)],
            "    add x12, x12, #592",
            "    ret",
            "",
        ]
    out += [
        "    AA_DATA sp_in",
        "in:",
        "    .quad 0x0000000000000008",
        "    .quad 0x0000000000000010",
        "    .quad 0x0000000000000018",
        "    .quad 0x0000000000000020",
        "    .quad 0x0000000000000028",
        "    .quad 0x0000000000000030",
        "    .quad 0x0000000000000038",
        "    .quad 0x0000000000000040",
        "    AA_DATA_END sp_in",
        "    .balign 16",
        "    AA_DATA sp_out",
        "out:",
        "    .space %d" % (592 * len(cases)),
        "    AA_DATA_END sp_out",
        "    .balign 16",
        "    AA_DATA sp_scratch",
        "scratch:",
        "    .space 131072",
        "    AA_DATA_END sp_scratch",
        "",
    ]
    # newline="\n" because this file is compared byte for byte with the committed one: in text mode Windows turns every
    # newline into CRLF, the comparison fails, and the coverage parse downstream then reports nearly every pair missing
    # when the real fault is one byte per line (docs/DECISIONS.md entry 638).
    with open(argv[2], "w", encoding="utf-8", newline="\n") as out_file:
        out_file.write("\n".join(out))
    print("sp-sweep: generated %d case(s) from %d form(s)" % (len(cases), len(forms)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
