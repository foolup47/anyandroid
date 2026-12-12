/* A guest that links against the shim rather than loading it with dlopen: the C runtime names must resolve to the
 * shim at link time and forward to the host from there. This is the shape the earlier rows could not test, and the
 * one a real guest has (docs/NATIVE_SHIM_PLAN.md, section 7).
 *
 * Nothing here uses stdio: the shim exports stdout and stderr as its own objects, so a stdio call in this fixture
 * would be asking which object the symbol resolves to rather than testing the C layer. */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <string.h>
#include <unistd.h>

extern void *malloc(unsigned long);
extern void free(void *);
extern void *memcpy(void *, const void *, unsigned long);
extern int memcmp(const void *, const void *, unsigned long);
extern unsigned long strlen(const char *);
extern void *AAssetManager_fromJava(void *env, void *asset);

static void say(const char *s) {
    unsigned long n = 0;
    while (s[n]) n++;
    (void)write(1, s, n);
}

static const char *which(const void *p) {
    Dl_info info;
    if (dladdr(p, &info) && info.dli_fname) return info.dli_fname;
    return "?";
}

int main(void) {
    /* Sized from the text it copies, not from a constant: the first version asked for 32 bytes and copied 92, which
     * glibc 2.35 tolerated as heap slack and glibc 2.39 caught as `malloc(): corrupted top size` (entry 318). */
    const char *text = "linked: a linked guest gets its C runtime from the host and the bionic names from the shim\n";
    char *buf = (char *)malloc(strlen(text) + 1);
    if (!buf) { say("linked: malloc returned nothing\n"); return 1; }
    /* The C runtime is the host's on purpose: this shim does not export malloc, so the call lands on glibc's,
       which is a real allocator, and the loader's own allocation path is not interposed on. */
    const char *malloc_from = which((const void *)malloc);
    if (strstr(malloc_from, "libanyandroid_shim") != NULL) {
        say("linked: malloc resolved into the shim, which is not what this shim is for\n");
        return 1;
    }
    /* A bionic-only name is the shim's: this reference resolves at link time to the shim's export, which is the
       other half of the same decision. */
    if (&AAssetManager_fromJava == NULL) {
        say("linked: the shim does not export a bionic-only name\n");
        return 1;
    }
    memcpy(buf, text, strlen(text) + 1);
    if (strlen(buf) != strlen(text)) { say("linked: the copied text is not the text\n"); return 1; }
    say(buf);
    free(buf);
    return 0;
}
