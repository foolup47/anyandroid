/* The guard fixture (docs/DECISIONS.md entry 155).
 *
 * Five functions, each compiled with the stack guard, so every one of them reads the guard from %fs:0x28
 * at its entry and compares it at its exit. They exist to measure what happens to the %fs base when a
 * guest yields: one yields through a host call, one spins long enough to be preempted with no host call
 * at all, one dereferences a real null pointer at the same address the guard is read from, one uses a
 * real thread-local variable rather than the guard, and one smashes its own guard on purpose.
 *
 * Built -nostdlib -fstack-protector-all -ftls-model=initial-exec by scripts/native-fixture.sh, so the
 * object carries a PT_TLS block and a %fs-relative access as well as the guard reads.
 */

typedef unsigned long u64;

/* What this object asks the host for: the shim's own FILE, and the name the guard's failure path calls. */
extern void *fopen(const char *path, const char *mode);
extern u64 fread(void *buffer, u64 size, u64 items, void *file);
extern int fclose(void *file);
extern void __stack_chk_fail(void);

/* How far the function that is running has got, so a fault's handler can say which canary read it was. Each
 * child runs one function, so this starts at 0: 0 means the prologue's read faulted and the body never ran, 1
 * means the fault is inside the body, 2 means the body finished and the epilogue's read faulted (entry 158). */
volatile u64 guard_phase = 0;

/* (a1) Host calls that do real work, then a local written after them. */
u64 guard_host_io(const char *path, u64 rounds) {
    u64 total = 0;
    u64 i;
    guard_phase = 1;
    for (i = 0; i < rounds; i++) {
        void *file = fopen(path, "rb");
        char buffer[64];
        if (file == 0) return 0;
        total += fread(buffer, 1, sizeof buffer, file);
        fclose(file);
    }
    /* A local written after the host calls: this is the memory the epilogue's compare protects. */
    {
        char after[8];
        int k;
        for (k = 0; k < 8; k++) after[k] = (char)(k + total);
        for (k = 0; k < 8; k++) total += (u64)(unsigned char)after[k];
    }
    guard_phase = 2;
    return total;
}

/* (a2) A spin with no host call in it at all, long enough to cross several quanta. */
u64 guard_spin(u64 iterations) {
    volatile u64 acc = 0;
    u64 i;
    guard_phase = 1;
    for (i = 0; i < iterations; i++) acc = acc + i * 2654435761UL;
    {
        char after[8];
        int k;
        for (k = 0; k < 8; k++) after[k] = (char)(k + acc);
        for (k = 0; k < 8; k++) acc += (u64)(unsigned char)after[k];
    }
    guard_phase = 2;
    return acc;
}

/* (b) The control: a real null dereference at the address the guard is read from. */
u64 guard_null(void) {
    volatile u64 *at = (volatile u64 *)0x28;
    guard_phase = 1;
    return *at;
}

/* (c) A real thread-local variable, not the guard. */
__thread u64 guard_slot = 0x1111222233334444UL;

u64 guard_tls(u64 value) {
    u64 before;
    guard_phase = 1;
    before = guard_slot;
    guard_slot = value;
    guard_phase = 2;
    return before ^ guard_slot;
}

/* (d) The control: smash the guard by writing past a local, then return normally. */
u64 guard_smash(u64 count) {
    volatile char buffer[16];
    u64 i;
    guard_phase = 1;
    for (i = 0; i < count; i++) buffer[i] = (char)i;
    guard_phase = 2;
    return (u64)(unsigned char)buffer[0];
}
