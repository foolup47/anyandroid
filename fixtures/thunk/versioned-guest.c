/* A guest that imports one symbol at a version, so the loader's version fallback is measured rather than described.
 *
 * `memcpy@GLIBC_2.2.5` is a name this tree's host table carries without a version, so the load has to decide what to do
 * with the version. The resolution line it records is what the row reads (docs/DECISIONS.md entry 402).
 *
 * Build: cc -shared -fPIC -nostdlib -o versioned-guest.so versioned-guest.c
 */
__asm__(".symver memcpy,memcpy@GLIBC_2.2.5");

extern void *memcpy(void *to, const void *from, unsigned long n);

void *guest_copy(void *to, const void *from, unsigned long n);

void *guest_copy(void *to, const void *from, unsigned long n) {
  return memcpy(to, from, n);
}
