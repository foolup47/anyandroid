// A fixture declares the data it keeps inside .text, so the refusals row can tell an encoding from a constant without
// asking a disassembler what the words are (docs/DECISIONS.md entry 300).
//
//   AA_DATA b1a_lit
//       .word 0xdeadbeef
//   AA_DATA_END b1a_lit
//
// The pair emits two labels around the block and nothing else: the data stays where it is, at the address the code
// already refers to. The row reads the object's own symbol table, pairs a begin with its end by name, and treats the
// bytes between them as data. Every four bytes of .text outside those ranges is an encoding.
.macro AA_DATA name
__aa_data_begin_\name:
.endm

.macro AA_DATA_END name
__aa_data_end_\name:
.endm
