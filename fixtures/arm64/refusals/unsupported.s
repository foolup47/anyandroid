// The forms this layer does not implement, one of each family, written as source so the classification is
// the assembler's and not the interpreter's. Every word in this file must be refused.
//
// This list is deliberately a sample of families rather than every encoding: what it protects is that the
// decoder does not silently execute a family nobody has written a fixture for, and that a mask widened past
// what the interpreter implements shows up here as a word that stops being refused.

    .text
// The saturating shifts and the bit-insert shifts, and the vector conversion that the addv guard once
// claimed: neighbouring families, kept here so a mask widened over them shows up as a word that executes.
// The compare and min/max forms the three-same dispatch still declines.
    orn  v0.16b, v1.16b, v2.16b
// Widening arithmetic, the form that takes a wide first operand: SADDL and its neighbours are implemented
// and covered by a case in the b1a fixture, this one is not (docs/DECISIONS.md entry 220).
    uaddw v0.4s, v1.4s, v2.4h
// The scalar data-processing 1-source words (rbit, rev, rev16, rev32, clz, cls) were on this list until the interpreter
// gained that group (docs/DECISIONS.md entry 626); they are exercised by case_dp1src_rev in fixtures/arm64/b1a/cases.s
// now, which is where a supported form belongs.
//
// Permute and table. The three reversals are implemented now, so the words kept from that family are the
// arrangements the architecture leaves undefined: REV64 at 2D, and REV16 outside the byte arrangements
// (docs/DECISIONS.md entry 267).
    .inst 0x4ee00822   // rev64 at size=11, which has no 2D form
    .inst 0x4e601822   // rev16 at size=01, which REV16 does not have
// EXT's two arrangements are implemented and tested by entry 230's case, so the word kept here is the one the
// architecture marks RESERVED: Q=0 with imm4[3] set, which has no source form and is written as a word.
    .inst 0x2e024020
// TBL and TBX now cover tables of one to four registers, so no word of that family is left to keep here; what
// guards it is the positive check, which fails if any of the fixture's table words stops executing
// (docs/DECISIONS.md entry 231).
// The reserved arrangement of the permute group this layer implements: the arrangement table marks size=11
// with Q=0 RESERVED, and the decode for that combination ends in UNDEFINED. It has no source form, so it is
// written as a word; the requirement on it is the row's like every other line here, that it is refused
// (docs/DECISIONS.md entry 229).
    .inst 0x0ec23823
// Floating point vector arithmetic.
    fadd v0.4s, v1.4s, v2.4s
    fmul v0.2d, v1.2d, v2.2d
    fcvtzs v0.4s, v1.4s
    shrn v0.8b, v1.8h, #1
// The thread pointer's higher-privilege neighbours, which a guest at EL0 may not read or write: the first
// slice of rung B6 implements TPIDR_EL0 and TPIDRRO_EL0, and these two must stay refused.
    mrs  x0, tpidr_el1
    msr  tpidr_el1, x0

// Words the B3 census found refused and that no list here named, one line each, so every refusal this layer makes
// on that census is explicit and a mask widened over one of them shows up as a word that stops being refused
// (docs/DECISIONS.md entry 239). They are written as words because several have no source form in this
// assembler, and the mnemonic beside each is what the census printed, kept for a reader and not read by the row.
// Each of these is a family this layer does not implement: the SIMD ORR/MOV aliases, the SIMD bitwise forms,
// the bitfield aliases, HINT, the SIMD stores, MSR/MRS forms and LD2.
    .inst 0x1e649000   // fmov
    .inst 0x3c820ec0   // str
    .inst 0x3c858ea0   // str
    .inst 0x138b056b   // ror
    .inst 0x5e030401   // mov
    .inst 0x5e010402   // mov
    .inst 0x6e052c01   // mov
    .inst 0x6e052402   // mov
    .inst 0x6e091c01   // mov
    .inst 0x6e091402   // mov
    .inst 0x6e0d3c01   // mov
    .inst 0x6e0d3402   // mov
    .inst 0x2f07b7e3   // bic
    .inst 0x2f07b7e5   // bic
    .inst 0x2ee41c20   // bif
    .inst 0x2e651c41   // bsl
    .inst 0x5e090401   // mov
    .inst 0x5e0b0402   // mov
    .inst 0x5e0604b0   // mov
    .inst 0x6e051401   // mov
    .inst 0x6e051c02   // mov
    .inst 0x6e0a34b0   // mov
    .inst 0x6e090401   // mov
    .inst 0x6e090c02   // mov
    .inst 0x6e0d3401   // mov
    .inst 0x6e0d3c02   // mov
    .inst 0x2f07b7e4   // bic
    .inst 0x5e0204a7   // mov
    .inst 0x2f07b7f1   // bic
    .inst 0x6e0a24a7   // mov
    .inst 0x2ea41c20   // bit
    .inst 0x2ea61c62   // bit
    .inst 0x6e0a3405   // mov
    .inst 0x2ea41e22   // bit
    .inst 0x2e661ce1   // bsl
    .inst 0x4c408100   // ld2
    .inst 0x6ea31c40   // bit
    .inst 0x6e641ce1   // bsl
    .inst 0x6e621c61   // bsl
    .inst 0x6ea31c20   // bit
    .inst 0x9bc97d0b   // umulh
    .inst 0x04e0e3e0   // <unknown>
    .inst 0xd9200908   // <unknown>
// The HINT words that used to sit here - 0xd50321df, 0xd50324ff and 0xd503219f - are executed now (docs/DECISIONS.md
// entry 661), so they belong in a case rather than on this list. What stays is the part of the space the interpreter still
// refuses: the unallocated HINT encodings, which is the family's own boundary rather than a missing form.
    .inst 0xd50320ff   // hint, unallocated
    .inst 0xd503211f   // hint, unallocated
    .inst 0xd50322ff   // hint, unallocated
    .inst 0xfc626900   // ldr
    .inst 0xd53bd0b0   // mrs
    .inst 0xe1206200   // <unknown>
    .inst 0x04305830   // <unknown>
    .inst 0xd51bd0bf   // msr
    .inst 0xd503447f   // msr
