/* The Windows answers for the names the shim implements in C, compiled into the PE DLL and nowhere else.
 *
 * Why this file exists: crates/shim/c/versions.c implements 21 of the names in crates/shim/implemented.txt and cannot
 * be compiled for Windows - it forwards through dlsym and carries the `.symver` block that puts each name on bionic's
 * LIBC node, and both are ELF features. The export list is generated from implemented.txt, so the Windows link asks
 * the image for all 75 names; 15 of them are in the luanti guest's LIBC requirement and 6 are not, and a name the
 * guest requires that the image does not carry is not a check to narrow - it is a load failure, because the Windows
 * host has no bionic to bind it against (docs/DECISIONS.md entry 519 measured the 15 and the 6; entry 520 is this
 * file).
 *
 * Why not a second versions.c: moving those definitions out of versions.c would change which object each symbol lands
 * in, and that is what moved six of the guest's answers from the object to a host image the first time the C side was
 * split (docs/DECISIONS.md entry 515). So versions.c is untouched and the Windows link gets its own translation unit.
 *
 * Every name below is a real implementation or a documented answer. None of them is a stub that returns zero to make a
 * check green; where Windows has no equivalent at all, the function says what it does instead and why, in place.
 */
#define WIN32_LEAN_AND_MEAN 1
#include <windows.h>
#include <bcrypt.h>
#include <errno.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* A fortify violation has to stop the process the way glibc's __chk_fail does, and it has to say which name saw it:
 * a silent abort in the middle of a guest's call is the shape that reads as a shim bug later. */
static void shim_fortify_fail(const char *name) {
    fprintf(stderr, "anyandroid-shim: %s: the copy or the search would exceed the bound the caller declared\n", name);
    abort();
}

/* ---------------------------------------------------------------- stdio and errno
 *
 * The CRT has all of these under these exact names, which is the problem: a definition of `fopen` in this object
 * satisfies the symbol for the whole image, so a call to `fopen` from inside the DLL would reach this function and
 * recurse. Each one therefore goes through the CRT entry point that has a different name - the `_nolock` forms and
 * `fopen_s` - rather than through the name being defined here.
 */
FILE *anyandroid_c_fopen(const char *path, const char *mode) {
    FILE *stream = NULL;
    if (fopen_s(&stream, path, mode) != 0) {
        return NULL;
    }
    return stream;
}

int anyandroid_c_fclose(FILE *stream) { return _fclose_nolock(stream); }

size_t anyandroid_c_fread(void *ptr, size_t size, size_t nmemb, FILE *stream) {
    return _fread_nolock(ptr, size, nmemb, stream);
}

int anyandroid_c_fgetc(FILE *stream) { return _fgetc_nolock(stream); }

/* `fprintf` used to be defined here as a forwarder to the CRT's `vfprintf`, and that compiled only while the CRT's own
 * headers were unreachable. With them reachable, ucrt's stdio.h defines `fprintf` inline in every translation unit that
 * includes it, so a definition at this line is C2084 with a note pointing at stdio.h(830) (docs/DECISIONS.md entry 736).
 *
 * Which `fprintf` the shim means, decided rather than renamed: the CRT's. The forwarder added nothing - it took a va_list
 * and handed it to `vfprintf`, so a guest that called it got the CRT's formatting through one extra frame - so it is gone
 * rather than renamed, and `fprintf` stays in crates/shim/implemented.txt so the export list still asks for the name. What
 * answers that export is now the CRT's own definition, and this host cannot compile this file at all, so the link is what
 * says whether it does (docs/DECISIONS.md entry 736). crates/shim/c/versions.c keeps its own fprintf because that file is
 * built by a compiler whose stdio.h declares the name instead of defining it.
 */

/* `fileno` is the POSIX spelling of the CRT's `_fileno`, and `__errno` is the bionic spelling of `_errno`, which
 * returns the address of the thread's errno rather than a copy. */
int anyandroid_c_fileno(FILE *stream) { return _fileno(stream); }

int *anyandroid_c___errno(void) { return _errno(); }

/* ---------------------------------------------------------------- the fortify wrappers
 *
 * bionic's headers rewrite these calls when the compiler knows a bound, so the guest asks for them in normal
 * operation: a trap or a stub here would break ordinary string handling rather than catch a bug. Each does the check
 * the Linux implementation does and then the operation, and each reads no further than the bound it was given.
 */
void *anyandroid_c___memcpy_chk(void *d, const void *s, size_t n, size_t bound) {
    if (n > bound) {
        shim_fortify_fail("__memcpy_chk");
    }
    return memcpy(d, s, n);
}

char *anyandroid_c___strchr_chk(const char *s, int c, size_t bound) {
    size_t k;
    for (k = 0; k < bound; k++) {
        if (s[k] == (char)c) {
            return (char *)(s + k);
        }
    }
    if (c == 0) {
        return (char *)(s + bound);
    }
    shim_fortify_fail("__strchr_chk");
    return NULL;
}

char *anyandroid_c___strncpy_chk2(char *dst, const char *src, size_t n, size_t dst_len, size_t src_len) {
    size_t k = 0;
    if (n > dst_len) {
        shim_fortify_fail("__strncpy_chk2");
    }
    while (k < n && k < src_len && src[k] != '\0') {
        k++;
    }
    if (k) {
        memcpy(dst, src, k);
    }
    while (k < n) {
        dst[k++] = '\0';
    }
    return dst;
}

/* bionic's fd_set is a bit array, and the guest's call passes the size of the set it declared. Windows' fd_set from
 * winsock2 is a different type (a count plus an array of SOCKETs), so this works on the bits the way bionic does and
 * does not include that header: the name's contract is about a bit array, not about this host's sockets. */
void anyandroid_c___FD_SET_chk(int fd, void *set, size_t set_size) {
    if (fd < 0 || (size_t)fd >= set_size * 8) {
        shim_fortify_fail("__FD_SET_chk");
    }
    ((unsigned char *)set)[fd >> 3] |= (unsigned char)(1u << (fd & 7));
}

/* ---------------------------------------------------------------- randomness
 *
 * Real randomness from the system CSPRNG, not a deterministic fill: the guest uses these to seed things that must not
 * be guessable, and a stub that returned zero would look like a working call. BCryptGenRandom with the
 * system-preferred RNG is the documented way to ask Windows for that. The link carries bcrypt.lib for it.
 */
unsigned int anyandroid_c_arc4random(void) {
    unsigned int value = 0;
    if (BCryptGenRandom(NULL, (PUCHAR)&value, (ULONG)sizeof value, BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0) {
        fprintf(stderr, "anyandroid-shim: arc4random: BCryptGenRandom failed\n");
        abort();
    }
    return value;
}

void anyandroid_c_arc4random_buf(void *buf, size_t n) {
    if (n == 0) {
        return;
    }
    if (BCryptGenRandom(NULL, (PUCHAR)buf, (ULONG)n, BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0) {
        fprintf(stderr, "anyandroid-shim: arc4random_buf: BCryptGenRandom failed\n");
        abort();
    }
}

/* ---------------------------------------------------------------- the C++ exit pair
 *
 * One implementation, never split: the guest's registration and its finalisation have to reach the same list. The dso
 * handle is ignored because Windows has no per-image destructor list here; registration goes through the CRT's atexit
 * once, and the entry list is walked last-in-first-out, which is the order __cxa_atexit promises.
 */
#define SHIM_ATEXIT_MAX 128

static struct {
    void (*fn)(void *);
    void *arg;
} shim_atexit_entries[SHIM_ATEXIT_MAX];
static size_t shim_atexit_count = 0;

static void shim_atexit_run(void) {
    while (shim_atexit_count > 0) {
        shim_atexit_count--;
        shim_atexit_entries[shim_atexit_count].fn(shim_atexit_entries[shim_atexit_count].arg);
    }
}

int anyandroid_c___cxa_atexit(void (*fn)(void *), void *arg, void *dso) {
    (void)dso;
    if (shim_atexit_count >= SHIM_ATEXIT_MAX) {
        return -1;
    }
    if (shim_atexit_count == 0 && atexit(shim_atexit_run) != 0) {
        return -1;
    }
    shim_atexit_entries[shim_atexit_count].fn = fn;
    shim_atexit_entries[shim_atexit_count].arg = arg;
    shim_atexit_count++;
    return 0;
}

void anyandroid_c___cxa_finalize(void *dso) {
    (void)dso;
    shim_atexit_run();
}

/* ---------------------------------------------------------------- what Windows does not have
 *
 * There is no property store on Windows, so a get is answered with the empty value and a length of 0 - which is what
 * bionic returns for a property that does not exist. The alternative, a trap or a missing symbol, would make every
 * guest that asks a question about its own build fail at load.
 */
int anyandroid_c___system_property_get(const char *name, char *value) {
    (void)name;
    if (value != NULL) {
        value[0] = '\0';
    }
    return 0;
}

/* The abort path has no reporter of its own on Windows, so the message is kept where a reader can find it and printed
 * at the moment it is set, rather than dropped. */
static char shim_abort_message[512];

void anyandroid_c_android_set_abort_message(const char *msg) {
    if (msg == NULL) {
        return;
    }
    {
        size_t k = 0;
        while (k + 1 < sizeof shim_abort_message && msg[k] != '\0') {
            shim_abort_message[k] = msg[k];
            k++;
        }
        shim_abort_message[k] = '\0';
    }
    fprintf(stderr, "anyandroid-shim: abort message: %s\n", shim_abort_message);
    OutputDebugStringA("anyandroid-shim: abort message: ");
    OutputDebugStringA(shim_abort_message);
    OutputDebugStringA("\n");
}

/* ---------------------------------------------------------------- logcat
 *
 * These are diagnostics, and a silent drop would make a guest's failure look like a shim bug later. They go to stderr
 * and to the debugger's output, with the priority and the tag the caller passed, in logcat's own order.
 */
static const char *shim_log_priority(int prio) {
    switch (prio) {
        case 2: return "VERBOSE";
        case 3: return "DEBUG";
        case 4: return "INFO";
        case 5: return "WARN";
        case 6: return "ERROR";
        case 7: return "FATAL";
        default: return "UNKNOWN";
    }
}

/* No formatted-output symbol of this object's own, and no buffer built with one. `snprintf` and `_snprintf` have both
 * been unresolved here in turn, because the name an object asks for has to be the name the CRT that links it exports, and
 * this object has been built by two different toolchains; `vfprintf` resolved on both runs, so the log path writes
 * straight through it and the debugger gets the pieces separately. A log line built by concatenation carries no
 * dependency on a formatter resolving against a CRT the object was not compiled for (docs/DECISIONS.md entry 522). */
static void shim_log_emit(int prio, const char *tag, const char *message) {
    fprintf(stderr, "anyandroid-shim: %s/%s: %s\n", shim_log_priority(prio), tag == NULL ? "(null)" : tag,
            message == NULL ? "(null)" : message);
    OutputDebugStringA("anyandroid-shim: ");
    OutputDebugStringA(shim_log_priority(prio));
    OutputDebugStringA("/");
    OutputDebugStringA(tag == NULL ? "(null)" : tag);
    OutputDebugStringA(": ");
    OutputDebugStringA(message == NULL ? "(null)" : message);
    OutputDebugStringA("\n");
}

/* The same path for a caller that hands a format string and its arguments: the prefix through fprintf, then the
 * caller's own format through the CRT's formatter with its own va_list.
 *
 * `vfprintf` by that name is not used here, and the reason is a collision rather than a preference: the shim exports a
 * guest-facing `vfprintf` (crates/native/src/shim/hostforwards_gen.rs carries the name because crates/shim/build.rs puts
 * it in the host column), and the DLL's static CRT also defines `vfprintf`, so cl's object calling it made link.exe answer
 * LNK2005 "vfprintf already defined in anyandroid_shim-...rcgu.0.rcgu.o" (docs/DECISIONS.md entry 741). Two callers with
 * two meanings want the name: a guest calling `vfprintf` must reach the shim's forwarder, and this file formatting its own
 * log line must reach the CRT. The CRT's is the one that has another name, `_vfprintf_l`, so this file uses it - the same
 * move the stdio section above makes with `fopen_s` and `_fclose_nolock` (docs/DECISIONS.md entry 736). */
static void shim_log_emit_formatted(int prio, const char *tag, const char *fmt, va_list ap) {
    fprintf(stderr, "anyandroid-shim: %s/%s: ", shim_log_priority(prio), tag == NULL ? "(null)" : tag);
    if (fmt != NULL) {
        _vfprintf_l(stderr, fmt, NULL, ap);
    }
    fprintf(stderr, "\n");
    OutputDebugStringA("anyandroid-shim: ");
    OutputDebugStringA(shim_log_priority(prio));
    OutputDebugStringA("/");
    OutputDebugStringA(tag == NULL ? "(null)" : tag);
    OutputDebugStringA(": (see stderr; the message was formatted by the CRT's formatter)\n");
}

int anyandroid_c___android_log_write(int prio, const char *tag, const char *text) {
    shim_log_emit(prio, tag, text);
    return 0;
}

int anyandroid_c___android_log_vprint(int prio, const char *tag, const char *fmt, va_list ap) {
    shim_log_emit_formatted(prio, tag, fmt, ap);
    return 0;
}

int __android_log_print(int prio, const char *tag, const char *fmt, ...) {
    va_list ap;
    int written;
    va_start(ap, fmt);
    written = anyandroid_c___android_log_vprint(prio, tag, fmt, ap);
    va_end(ap);
    return written;
}

/* A failed assertion is not a message to log and continue: bionic's log assert aborts, and so does this, after the
 * message has been emitted so the reason survives the abort. */
void __android_log_assert(const char *cond, const char *tag, const char *fmt, ...) {
    va_list ap;
    if (fmt != NULL) {
        va_start(ap, fmt);
        shim_log_emit_formatted(7, tag, fmt, ap);
        va_end(ap);
    } else {
        shim_log_emit(7, tag, cond == NULL ? "assertion failed" : cond);
    }
    abort();
}
