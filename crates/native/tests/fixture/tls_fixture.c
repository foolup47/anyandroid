/* The object the loader test loads (docs/DECISIONS.md entry 82).
 *
 * It is built in CI, never committed: a binary in the tree would be a binary nobody can review, and
 * its bytes would differ between compilers. Two things it must show: a function that returns a
 * constant, and a thread-local that the loaded code reads and writes through %fs-relative addressing,
 * so the TLS half is a compiled access inside a loaded image and not a hand-written store.
 *
 * Compiled with -ftls-model=initial-exec: the general-dynamic model would call __tls_get_addr, which
 * is Bionic's business and not this loader's, and this object must need only the relocations the
 * loader handles.
 */
__thread long tls_slot = 0x1111222233334444L;

long answer(void) { return 42; }

long tls_read(void) { return tls_slot; }

long tls_write(long v) {
    tls_slot = v;
    return tls_slot;
}
