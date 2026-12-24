#!/usr/bin/env bash
# The bionic fortify names, called with the bound satisfied, must do the work rather than abort.
#
# A fortify check that only fires on a violation is a check no row exercises: every existing row passes whether the
# function copies correctly or returns garbage, because none of them ever calls it with a valid bound. This row calls
# each name the osslspeedtest guest asks for with a passing case and checks the bytes that come back, then proves one
# violation aborts (docs/DECISIONS.md entry 282).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim fortify" "compiles a C fixture against the shim and dlopens the Linux .so"
cd "$(dirname "$0")/.."

d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
so=target/debug/libanyandroid_shim_osslspeedtest.so
# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-shim-fortify-shim-build.log
if ! SHIM_GUEST=osslspeedtest bash scripts/build-shim.sh "$so" > "$shim_build" 2>&1; then
  echo "row-shim-fortify: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
[ -f "$so" ] || { echo "shim fortify: the osslspeedtest build produced no shared object"; exit 1; }

cat > "$d/fixture.c" <<'C'
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/wait.h>

typedef char *(*chk_mem)(void *, const void *, size_t, size_t);
typedef char *(*chk_strncpy)(char *, const char *, size_t, size_t);
typedef char *(*chk_strncpy2)(char *, const char *, size_t, size_t, size_t);
typedef ssize_t (*chk_read)(int, void *, size_t, size_t);

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) { printf("shim fortify: load FAIL %s\n", dlerror()); return 2; }
    int bad = 0;

    chk_mem memcpy_chk = (chk_mem)dlsym(h, "__memcpy_chk");
    chk_mem memmove_chk = (chk_mem)dlsym(h, "__memmove_chk");
    chk_strncpy strncpy_chk = (chk_strncpy)dlsym(h, "__strncpy_chk");
    chk_strncpy2 strncpy_chk2 = (chk_strncpy2)dlsym(h, "__strncpy_chk2");
    chk_read read_chk = (chk_read)dlsym(h, "__read_chk");
    const char *missing = 0;
    if (!memcpy_chk) missing = "__memcpy_chk";
    else if (!memmove_chk) missing = "__memmove_chk";
    else if (!strncpy_chk) missing = "__strncpy_chk";
    else if (!strncpy_chk2) missing = "__strncpy_chk2";
    else if (!read_chk) missing = "__read_chk";
    if (missing) { printf("shim fortify: %s is not exported by the object\n", missing); return 3; }

    char dst[16];
    memset(dst, 0x7f, sizeof dst);
    memcpy_chk(dst, "hello", 6, sizeof dst);
    if (memcmp(dst, "hello", 6) != 0) { printf("shim fortify: __memcpy_chk moved the wrong bytes\n"); bad++; }

    memset(dst, 0x7f, sizeof dst);
    memmove_chk(dst + 2, "abc", 4, sizeof dst - 2);
    if (memcmp(dst + 2, "abc", 4) != 0) { printf("shim fortify: __memmove_chk moved the wrong bytes\n"); bad++; }

    memset(dst, 0x7f, sizeof dst);
    strncpy_chk(dst, "xy", 4, sizeof dst);
    if (dst[0] != 'x' || dst[1] != 'y' || dst[2] != 0 || dst[3] != 0) { printf("shim fortify: __strncpy_chk did not copy and zero fill\n"); bad++; }

    memset(dst, 0x7f, sizeof dst);
    strncpy_chk2(dst, "abc", 8, sizeof dst, 3);
    if (memcmp(dst, "abc", 3) != 0) { printf("shim fortify: __strncpy_chk2 copied the wrong bytes\n"); bad++; }
    for (int i = 3; i < 8; i++) if (dst[i] != 0) { printf("shim fortify: __strncpy_chk2 did not zero fill to n\n"); bad++; break; }
    if (dst[8] != 0x7f) { printf("shim fortify: __strncpy_chk2 wrote past n\n"); bad++; }

    /* The source bound: a buffer that is not NUL-terminated inside src_len must not be read past it. */
    char src[4] = { 'q', 'r', 's', 't' };
    memset(dst, 0x7f, sizeof dst);
    strncpy_chk2(dst, src, 6, sizeof dst, 4);
    if (memcmp(dst, src, 4) != 0 || dst[4] != 0 || dst[5] != 0) { printf("shim fortify: __strncpy_chk2 ignored the source bound\n"); bad++; }

    int p[2];
    if (pipe(p) != 0) { printf("shim fortify: pipe failed\n"); return 4; }
    if (write(p[1], "z", 1) != 1) { printf("shim fortify: write failed\n"); return 4; }
    char c = 0;
    ssize_t got = read_chk(p[0], &c, 1, 1);
    if (got != 1 || c != 'z') { printf("shim fortify: __read_chk returned %zd\n", got); bad++; }

    printf("shim fortify: __memcpy_chk, __memmove_chk, __read_chk, __strncpy_chk and __strncpy_chk2 each did the work with the bound satisfied%s\n", bad ? " (with failures above)" : "");

    /* The violation, in a child: n past the destination bound must abort, not copy. */
    pid_t pid = fork();
    if (pid == 0) {
        char small[4];
        strncpy_chk2(small, "abcdefgh", 8, sizeof small, 8);
        _exit(0);
    }
    int status = 0;
    waitpid(pid, &status, 0);
    if (WIFEXITED(status) && WEXITSTATUS(status) == 0) {
        printf("shim fortify: a copy past the destination bound returned instead of aborting\n");
        return 1;
    }
    printf("shim fortify: a copy past the destination bound aborted, %s\n",
           WIFSIGNALED(status) ? "by signal" : "by exit");
    return bad ? 1 : 0;
}
C
cc -O1 -o "$d/fixture" "$d/fixture.c" -ldl
"$d/fixture" "$PWD/$so"
