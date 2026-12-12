/* The bionic fortify variant glibc does not carry.
 *
 * bionic's headers rewrite strncpy(dst, src, n) into __strncpy_chk2(dst, src, n, __bos(dst), __bos(src)) when the
 * compiler knows both bounds. glibc has __strncpy_chk, which takes only the destination bound, so a guest built
 * against bionic's headers asks for a name the host does not export.
 *
 * The contract implemented here is the one the name states: refuse when the copy would exceed the destination, and
 * never read past the source bound the caller declared. The copy itself is strncpy's: at most n bytes, and zero fill
 * to n. A violation aborts through the host's __chk_fail, which is what the host's own __*_chk functions do, so a
 * fortify violation looks the same whichever side of the boundary raised it.
 *
 * It is implemented rather than trapped because a trap aborts on a call the guest makes in normal operation: every
 * strncpy in a fortified bionic object goes through this name (docs/DECISIONS.md entry 282).
 */
#include <stddef.h>
#include <string.h>

extern void __chk_fail(void) __attribute__((noreturn));

char *__strncpy_chk2(char *dst, const char *src, size_t n, size_t dst_len, size_t src_len) {
    if (n > dst_len) {
        __chk_fail();
    }
    size_t k = 0;
    while (k < n && k < src_len && src[k] != '\0') {
        k++;
    }
    if (k) {
        memcpy(dst, src, k);
    }
    if (k < n) {
        memset(dst + k, 0, n - k);
    }
    return dst;
}
