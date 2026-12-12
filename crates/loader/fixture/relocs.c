/* Two relocation kinds the loader applies, in one object (docs/DECISIONS.md entry 322).
 *
 * Why: the census says what kinds an object carries, and a census is not a measurement of what the loader writes. This
 * fixture makes both kinds measurable: two R_X86_64_64 slots whose addends differ by four ints, and one JUMP_SLOT for a
 * function nothing in the object defines. The resolver names a real array, so the row can read the slots back out of the
 * mapped image and check the pointer arithmetic rather than a printed number.
 *
 * Built with -nostdlib and no headers, so the object is freestanding and the only things it imports are a2_external and
 * a2_absent. */
extern int a2_external[8];
extern int a2_absent(int value);

int *a2_plain = a2_external;
int *a2_offset = a2_external + 4;

int a2_call_absent(int value) {
    return a2_absent(value) + 1;
}
