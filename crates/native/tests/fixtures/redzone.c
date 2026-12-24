/* Two callees that differ in one thing: whether they use the 128 bytes below rsp (docs/DECISIONS.md entry 746).
 *
 * A SysV caller may leave that area to the callee, and a SysV callee may write there without moving rsp. Windows has no
 * such area - the bytes below rsp belong to whatever is below, or to a guard page - so a SysV callee that uses them on a
 * Windows stack writes into memory it was never given. That is a segfault with no other symptom, and this fixture is how
 * the difference is asked for rather than argued about.
 *
 * Both take the three arguments the control passes and touch neither: the question is about the stack, not the data.
 */

__attribute__((visibility("default"))) int redzone_leaf(void *ctx, const void *in, void *out) {
    (void)ctx; (void)in; (void)out;
    return 7;
}

__attribute__((visibility("default"))) int redzone_user(void *ctx, const void *in, void *out) {
    (void)ctx; (void)in; (void)out;
#if defined(__x86_64__)
    /* Written 72 bytes below rsp and read back, with rsp untouched. Written in asm because the first version of this
     * fixture used a local array and the compiler put it in a frame - `sub $0x38,%rsp` then stores at (%rsp) - so the
     * function never touched the red zone at all and the test could not have failed for the reason it names
     * (docs/DECISIONS.md entry 746). */
    int value;
    __asm__ volatile("movl $0x2a, -72(%%rsp)\n\tmovl -72(%%rsp), %0" : "=r"(value) : : "memory");
    return value;
#else
    return 42;
#endif
}
