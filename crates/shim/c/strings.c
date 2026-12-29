/* The shim's own portable implementations, included by versions.c and compiled on its own for the Windows link.
 *
 * These are the names bionic implements and the host does not, written in plain C with no dependency on the host's dynamic
 * linker. They lived inline in versions.c, which also carries dlsym-based implementations and the ELF symver block, so a PE link
 * could not compile that file at all and the DLL came out missing the names the crate implements - the export check found 72 of
 * 75 on Windows and named strlcpy, wcslcpy and wcslcat (docs/DECISIONS.md entry 515). The version nodes stay in versions.c, where
 * they belong: a PE image has none.
 */
#include <stddef.h>

size_t anyandroid_c___strlen_chk(const char *s, size_t bound) {
    size_t n = 0;
    while (s[n] && n < bound) n++;
    return n;
}

size_t anyandroid_c_strlcpy(char *d, const char *s, size_t n) {
    size_t len = 0;
    while (s[len]) len++;
    if (n) {
        size_t copy = len < n - 1 ? len : n - 1;
        for (size_t i = 0; i < copy; i++) d[i] = s[i];
        d[copy] = 0;
    }
    return len;
}

size_t anyandroid_c_strlcat(char *d, const char *s, size_t n) {
    size_t dl = 0, sl = 0;
    while (d[dl] && dl < n) dl++;
    while (s[sl]) sl++;
    if (dl < n - 1) anyandroid_c_strlcpy(d + dl, s, n - dl);
    return dl + sl;
}

size_t anyandroid_c___strlcpy_chk(char *d, const char *s, size_t n, size_t bound) {
    if (n > bound) n = bound;
    return anyandroid_c_strlcpy(d, s, n);
}

size_t anyandroid_c_wcslcpy(int *d, const int *s, size_t n) {
    size_t len = 0;
    while (s[len]) len++;
    if (n) {
        size_t copy = len < n - 1 ? len : n - 1;
        for (size_t i = 0; i < copy; i++) d[i] = s[i];
        d[copy] = 0;
    }
    return len;
}

size_t anyandroid_c_wcslcat(int *d, const int *s, size_t n) {
    size_t dl = 0, sl = 0;
    while (d[dl] && dl < n) dl++;
    while (s[sl]) sl++;
    if (dl < n - 1) anyandroid_c_wcslcpy(d + dl, s, n - dl);
    return dl + sl;
}
