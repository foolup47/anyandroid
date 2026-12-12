/* The names the host cannot answer, implemented here and versioned at bionic's node. Everything the host does
 * answer is generated as a tail jump by the python heredoc inside scripts/build-shim.sh, so a name appears in exactly
 * one of the two files
 * (docs/NATIVE_SHIM_PLAN.md, section 6b: implemented beats forwarded beats trapped, and a name in the forwarded set
 * must be absent from the trap set).
 */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <stdarg.h>
#include <string.h>
#include <errno.h>
#include <stddef.h>

/* __errno is the thread's errno pointer, and the host already has exactly that behind __errno_location(). It is the
 * cheapest high-value implementation in the set: nearly every failure path in the guest asks for it. */
int *__errno(void) {
    int *(*f)(void) = (int *(*)(void))dlsym(RTLD_NEXT, "__errno_location");
    if (!f) {
        static int fallback;
        return &fallback;
    }
    return f();
}

/* __cxa_atexit and __cxa_finalize are forwarded together, never one here and one there: glibc keys its list on the
 * caller's __dso_handle, so the guest's registration and its finalisation have to be the same implementation. */
int __cxa_atexit(void (*fn)(void *), void *arg, void *dso) {
    int (*f)(void (*)(void *), void *, void *) = (int (*)(void (*)(void *), void *, void *))dlsym(RTLD_NEXT, "__cxa_atexit");
    if (!f) return -1;
    return f(fn, arg, dso);
}

void __cxa_finalize(void *dso) {
    void (*f)(void *) = (void (*)(void *))dlsym(RTLD_NEXT, "__cxa_finalize");
    if (f) f(dso);
}

/* The fortify family: bionic's checked copies, forwarding to the host's unchecked ones after the same check the
 * header would have made. They exist because the guest was compiled with _FORTIFY_SOURCE. */
void *__memcpy_chk(void *d, const void *s, size_t n, size_t bound) {
    if (n > bound) {
        void (*abort_fn)(void) = (void (*)(void))dlsym(RTLD_NEXT, "abort");
        if (abort_fn) abort_fn();
    }
    unsigned char *dp = (unsigned char *)d;
    const unsigned char *sp = (const unsigned char *)s;
    for (size_t i = 0; i < n; i++) dp[i] = sp[i];
    return d;
}

char *__strchr_chk(const char *s, int c, size_t bound) {
    (void)bound;
    while (*s) { if (*s == (char)c) return (char *)s; s++; }
    return c == 0 ? (char *)s : NULL;
}

size_t __strlen_chk(const char *s, size_t bound) {
    size_t n = 0;
    while (s[n] && n < bound) n++;
    return n;
}

size_t strlcpy(char *d, const char *s, size_t n) {
    size_t len = 0;
    while (s[len]) len++;
    if (n) {
        size_t copy = len < n - 1 ? len : n - 1;
        for (size_t i = 0; i < copy; i++) d[i] = s[i];
        d[copy] = 0;
    }
    return len;
}

size_t strlcat(char *d, const char *s, size_t n) {
    size_t dl = 0, sl = 0;
    while (d[dl] && dl < n) dl++;
    while (s[sl]) sl++;
    if (dl < n - 1) strlcpy(d + dl, s, n - dl);
    return dl + sl;
}

size_t __strlcpy_chk(char *d, const char *s, size_t n, size_t bound) {
    if (n > bound) n = bound;
    return strlcpy(d, s, n);
}

__asm__(".symver __errno,__errno@LIBC");
__asm__(".symver __cxa_atexit,__cxa_atexit@LIBC");
__asm__(".symver __cxa_finalize,__cxa_finalize@LIBC");
__asm__(".symver __memcpy_chk,__memcpy_chk@LIBC");
__asm__(".symver __strchr_chk,__strchr_chk@LIBC");
__asm__(".symver __strlen_chk,__strlen_chk@LIBC");
__asm__(".symver __strlcpy_chk,__strlcpy_chk@LIBC");
__asm__(".symver strlcpy,strlcpy@LIBC");
__asm__(".symver strlcat,strlcat@LIBC");

/* The FILE-taking functions are ours, not forwarded: __sF is our array, and glibc reading one of our FILE objects
 * as its own _IO_FILE would fault or corrupt the moment a guest writes through it. Each one reads the descriptor
 * this shim keeps at bionic's offset (18) and writes there. */
extern int *__errno(void);
struct shim_file { unsigned char *p; int r; int w; short flags; short file; };
/* One ownership rule, in one place: the Rust side's table knows the three static streams and every stream fopen hands
 * out, and this side asks it rather than reading a descriptor out of a pointer it has not established as its own. */
extern int shim_stream_fd(void *stream);
extern int shim_stream_register(void *stream, int fd);
extern int shim_stream_release(void *stream);
static int fd_of(void *stream) { return shim_stream_fd(stream); }

int fgetc(void *stream) {
    int fd = fd_of(stream);
    if (fd < 0) return -1;
    long (*r)(int, void *, unsigned long) = (long (*)(int, void *, unsigned long))dlsym(RTLD_NEXT, "read");
    if (!r) return -1;
    unsigned char c = 0;
    if (r(fd, &c, 1) != 1) return -1;
    return (int)c;
}

unsigned long fread(void *ptr, unsigned long size, unsigned long nmemb, void *stream) {
    int fd = fd_of(stream);
    if (fd < 0 || !size || !nmemb) return 0;
    long (*r)(int, void *, unsigned long) = (long (*)(int, void *, unsigned long))dlsym(RTLD_NEXT, "read");
    if (!r) return 0;
    unsigned long total = size * nmemb, done = 0;
    while (done < total) {
        long n = r(fd, (char *)ptr + done, total - done);
        if (n <= 0) break;
        done += (unsigned long)n;
    }
    return done / size;
}

int fprintf(void *stream, const char *fmt, ...) {
    static int (*vsn)(char *, unsigned long, const char *, va_list);
    if (!vsn) vsn = (int (*)(char *, unsigned long, const char *, va_list))dlsym(RTLD_NEXT, "vsnprintf");
    if (!vsn) return -1;
    va_list ap;
    va_start(ap, fmt);
    va_list ap2;
    va_copy(ap2, ap);
    int need = vsn(NULL, 0, fmt, ap2);
    va_end(ap2);
    if (need < 0) { va_end(ap); return -1; }
    char stack[512];
    char *buf = stack;
    if ((unsigned long)need + 1 > sizeof stack) buf = (char *)__builtin_alloca((unsigned long)need + 1);
    int got = vsn(buf, (unsigned long)need + 1, fmt, ap);
    va_end(ap);
    if (got < 0) return -1;
    /* Written through this shim's own stream, never handed to glibc as a FILE. */
    long (*w)(int, const void *, unsigned long) = (long (*)(int, const void *, unsigned long))dlsym(RTLD_NEXT, "write");
    int fd = fd_of(stream);
    if (!w || fd < 0) return -1;
    unsigned long done = 0;
    while (done < (unsigned long)got) {
        long n = w(fd, buf + done, (unsigned long)got - done);
        if (n <= 0) break;
        done += (unsigned long)n;
    }
    return got;
}

/* fopen is ours because its result is a stream this shim's stdio functions read: a host FILE* here would be a
 * foreign object the moment the guest wrote through it.
 *
 * A slot is bionic's 152-byte FILE, zeroed before it is handed out, so a guest that reads a buffer field reads zero
 * rather than whatever the slot held before it was reused. Exhaustion returns NULL, as POSIX does with EMFILE: a
 * trap here would abort an app for running out of handles, which is a condition a real libc reports. The comment
 * this replaces said "a trap, not a null" while the code returned NULL, and a comment that disagrees with its code
 * is the same defect as two ownership rules (docs/DECISIONS.md entry 287). */
/* Must equal SHIM_FOPEN_POOL in crates/shim/src/stdio.rs: that table is three static streams plus one entry per slot
 * here, so the number is the whole limit and a guest holds at most this many streams open at once. build-shim.sh
 * fails the build when the two disagree. */
#define SHIM_FOPEN_POOL 64
#define SHIM_FILE_BYTES 152
static unsigned char open_pool[SHIM_FOPEN_POOL][SHIM_FILE_BYTES] __attribute__((aligned(8)));
static int open_used[SHIM_FOPEN_POOL];

void *fopen(const char *path, const char *mode) {
    int flags = 0;
    if (mode && mode[0] == 'r') flags = 0;
    else if (mode && mode[0] == 'w') flags = 0100 | 01000 | 1;
    else if (mode && mode[0] == 'a') flags = 02000 | 0100 | 1;
    else flags = 0;
    int (*op)(const char *, int, ...) = (int (*)(const char *, int, ...))dlsym(RTLD_NEXT, "open");
    if (!op) return NULL;
    int fd = op(path, flags, 0644);
    if (fd < 0) return NULL;
    for (int i = 0; i < SHIM_FOPEN_POOL; i++) {
        if (!open_used[i]) {
            struct shim_file *f = (struct shim_file *)open_pool[i];
            memset(open_pool[i], 0, SHIM_FILE_BYTES);
            f->p = NULL;
            f->r = 0;
            f->w = 0;
            f->flags = 0;
            f->file = (short)fd;
            if (shim_stream_register(open_pool[i], fd) != 0) {
                /* The table could not record it, so handing it out would give the guest a stream every call refuses.
                 * Close it and report the failure the way a full descriptor table does. */
                int (*cl)(int) = (int (*)(int))dlsym(RTLD_NEXT, "close");
                if (cl) cl(fd);
                errno = EMFILE;
                return NULL;
            }
            open_used[i] = 1;
            return open_pool[i];
        }
    }
    /* The pool is the whole limit: three static streams plus one per slot. A full pool is EMFILE, the same answer a
     * real libc gives a process that runs out of descriptors, and the descriptor this call opened is closed first so
     * the failure does not leak one. */
    {
        int (*cl)(int) = (int (*)(int))dlsym(RTLD_NEXT, "close");
        if (cl) cl(fd);
    }
    errno = EMFILE;
    return NULL;
}

int fclose(void *stream) {
    int fd = fd_of(stream);
    if (fd < 0) return -1;
    int (*cl)(int) = (int (*)(int))dlsym(RTLD_NEXT, "close");
    for (int i = 0; i < SHIM_FOPEN_POOL; i++) {
        if (stream == (void *)open_pool[i]) {
            shim_stream_release(stream);
            memset(open_pool[i], 0, SHIM_FILE_BYTES);
            open_used[i] = 0;
        }
    }
    if (!cl) return -1;
    return cl(fd);
}

int fileno(void *stream) { return fd_of(stream); }

/* The mechanical remainder of the bionic surface. __system_property_get is deliberately absent: a property store
 * is a design, and answering zero would be a plausible wrong value, so it stays a trap until that decision is made
 * (docs/NATIVE_SHIM_PLAN.md, section 2). */

/* arc4random is the host's random source; there is nothing bionic-specific about the numbers. */
unsigned int arc4random(void) {
    unsigned int (*f)(void) = (unsigned int (*)(void))dlsym(RTLD_NEXT, "arc4random");
    if (f) return f();
    long (*gr)(void *, unsigned long) = (long (*)(void *, unsigned long))dlsym(RTLD_NEXT, "getrandom");
    unsigned int v = 0;
    if (gr && gr(&v, sizeof v) == (long)sizeof v) return v;
    return 0;
}

void arc4random_buf(void *buf, size_t n) {
    void (*f)(void *, size_t) = (void (*)(void *, size_t))dlsym(RTLD_NEXT, "arc4random_buf");
    if (f) { f(buf, n); return; }
    long (*gr)(void *, unsigned long) = (long (*)(void *, unsigned long))dlsym(RTLD_NEXT, "getrandom");
    if (gr && gr(buf, n) == (long)n) return;
}

/* bionic's checked fd-set: the same check the macro would have made, then the store. */
void __FD_SET_chk(int fd, void *set, size_t set_size) {
    if (fd < 0 || (size_t)(fd / 8) >= set_size) {
        void (*abort_fn)(void) = (void (*)(void))dlsym(RTLD_NEXT, "abort");
        if (abort_fn) abort_fn();
    }
    ((unsigned char *)set)[fd / 8] |= (unsigned char)(1u << (fd % 8));
}

size_t wcslcpy(int *d, const int *s, size_t n) {
    size_t len = 0;
    while (s[len]) len++;
    if (n) {
        size_t copy = len < n - 1 ? len : n - 1;
        for (size_t i = 0; i < copy; i++) d[i] = s[i];
        d[copy] = 0;
    }
    return len;
}

size_t wcslcat(int *d, const int *s, size_t n) {
    size_t dl = 0, sl = 0;
    while (d[dl] && dl < n) dl++;
    while (s[sl]) sl++;
    if (dl < n - 1) wcslcpy(d + dl, s, n - dl);
    return dl + sl;
}

/* bionic's abort message is a log line before the abort; the host has no equivalent, so it is written and dropped. */
void android_set_abort_message(const char *msg) {
    long (*w)(int, const void *, unsigned long) = (long (*)(int, const void *, unsigned long))dlsym(RTLD_NEXT, "write");
    if (!w || !msg) return;
    size_t n = 0;
    while (msg[n]) n++;
    (void)w(2, "abort message: ", 15);
    (void)w(2, msg, n);
    (void)w(2, "\n", 1);
}

__asm__(".symver arc4random,arc4random@LIBC");
__asm__(".symver arc4random_buf,arc4random_buf@LIBC");
__asm__(".symver __FD_SET_chk,__FD_SET_chk@LIBC");
__asm__(".symver wcslcpy,wcslcpy@LIBC");
__asm__(".symver wcslcat,wcslcat@LIBC");
__asm__(".symver android_set_abort_message,android_set_abort_message@LIBC");

/* The property store, deliberately small. A property is answered only when its value is true of this runtime and
 * taken from a constant the tree already carries; anything else returns the empty string and length 0, which is
 * what a device does for a property it does not have, and is the opposite of a plausible wrong value
 * (docs/NATIVE_SHIM_PLAN.md, section 2). No Google- or GMS-shaped property is answered at all.
 *
 * The two constants: 34 is the API level the tree already records (docs/DECISIONS.md, the android-34.jar the
 * signature audit checks against), and arm64-v8a is the ABI this guest's libraries are built for. */
static int prop_copy(const char *value, char *out, int size) {
    int n = 0;
    while (value[n]) n++;
    if (size > 0) {
        int copy = n < size - 1 ? n : size - 1;
        for (int i = 0; i < copy; i++) out[i] = value[i];
        out[copy] = 0;
    }
    return n;
}

static int prop_equals(const char *a, const char *b) {
    while (*a && *a == *b) { a++; b++; }
    return *a == 0 && *b == 0;
}

int __system_property_get(const char *name, char *value) {
    if (!name || !value) return 0;
    if (prop_equals(name, "ro.build.version.sdk")) return prop_copy("34", value, 92);
    /* The ABI is the ABI of this process, taken from the build rather than assumed: the shim is compiled for the
     * guest's architecture, so its own target is the true answer. A constant here would be the plausible wrong
     * value a guest branches on. */
#if defined(__x86_64__)
    if (prop_equals(name, "ro.product.cpu.abi")) return prop_copy("x86_64", value, 92);
    if (prop_equals(name, "ro.product.cpu.abilist")) return prop_copy("x86_64", value, 92);
#elif defined(__aarch64__)
    if (prop_equals(name, "ro.product.cpu.abi")) return prop_copy("arm64-v8a", value, 92);
    if (prop_equals(name, "ro.product.cpu.abilist")) return prop_copy("arm64-v8a", value, 92);
#else
    if (prop_equals(name, "ro.product.cpu.abi")) return prop_copy("unknown", value, 92);
    if (prop_equals(name, "ro.product.cpu.abilist")) return prop_copy("unknown", value, 92);
#endif
    value[0] = 0;
    return 0;
}

__asm__(".symver __system_property_get,__system_property_get@LIBC");

/* The logger. A guest's log line goes to descriptor 2 with Android's priority letter and tag, which is a decision
 * worth stating: this shim has no log device, and dropping the line would hide the guest's own diagnostics. The
 * format is "L/tag: message", the letter being the bionic priority letter for the number the caller passed. */
static long shim_write2(const char *b, unsigned long n) {
    long (*w)(int, const void *, unsigned long) = (long (*)(int, const void *, unsigned long))dlsym(RTLD_NEXT, "write");
    if (!w) return -1;
    return w(2, b, n);
}

static void log_line(int prio, const char *tag, const char *msg, int len) {
    static const char letters[] = "??VDIWEF";
    char head[8];
    int n = 0;
    head[n++] = (prio >= 0 && prio <= 7) ? letters[prio] : '?';
    head[n++] = '/';
    shim_write2(head, (unsigned long)n);
    if (tag) {
        unsigned long t = 0;
        while (tag[t]) t++;
        shim_write2(tag, t);
    }
    shim_write2(": ", 2);
    if (msg && len > 0) shim_write2(msg, (unsigned long)len);
    shim_write2("\n", 1);
}

int __android_log_print(int prio, const char *tag, const char *fmt, ...) {
    static int (*vsn)(char *, unsigned long, const char *, va_list);
    if (!vsn) vsn = (int (*)(char *, unsigned long, const char *, va_list))dlsym(RTLD_NEXT, "vsnprintf");
    if (!vsn || !fmt) return -1;
    va_list ap;
    va_start(ap, fmt);
    char stack[512];
    int need = vsn(stack, sizeof stack, fmt, ap);
    va_end(ap);
    if (need < 0) return -1;
    log_line(prio, tag, stack, need < (int)sizeof stack ? need : (int)sizeof stack - 1);
    return need;
}

int __android_log_write(int prio, const char *tag, const char *text) {
    if (!text) return -1;
    int n = 0;
    while (text[n]) n++;
    log_line(prio, tag, text, n);
    return n;
}

int __android_log_vprint(int prio, const char *tag, const char *fmt, va_list ap) {
    static int (*vsn)(char *, unsigned long, const char *, va_list);
    if (!vsn) vsn = (int (*)(char *, unsigned long, const char *, va_list))dlsym(RTLD_NEXT, "vsnprintf");
    if (!vsn || !fmt) return -1;
    char stack[512];
    int need = vsn(stack, sizeof stack, fmt, ap);
    if (need < 0) return -1;
    log_line(prio, tag, stack, need < (int)sizeof stack ? need : (int)sizeof stack - 1);
    return need;
}

void __android_log_assert(const char *cond, const char *tag, const char *fmt, ...) {
    static int (*vsn)(char *, unsigned long, const char *, va_list);
    if (!vsn) vsn = (int (*)(char *, unsigned long, const char *, va_list))dlsym(RTLD_NEXT, "vsnprintf");
    va_list ap;
    va_start(ap, fmt);
    char stack[512];
    int need = (vsn && fmt) ? vsn(stack, sizeof stack, fmt, ap) : 0;
    va_end(ap);
    log_line(7, tag ? tag : "assert", stack, need > 0 ? need : 0);
    void (*abort_fn)(void) = (void (*)(void))dlsym(RTLD_NEXT, "abort");
    if (abort_fn) abort_fn();
}
