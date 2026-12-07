/* The shim fixture (docs/DECISIONS.md entry 89): an object that imports its memory and string routines
 * from outside, the way an Android object imports them from Bionic.
 *
 * Every name below is imported and called for real: the object is built -fno-builtin, so the compiler
 * cannot turn `memcpy(dst, src, 32)` into an inline copy and leave the import unused. `strcpy` is
 * imported on purpose and is not in the shim's first slice: the probe loads this object once without it
 * and once with it, so the refusal is a row and the slice is not a blanket allow.
 *
 * Each function returns 1 when its own check passed and 0 when it did not, except where the value itself
 * is the answer (`strlen_value`), so a wrong implementation shows up as a wrong number rather than as a
 * crash somewhere else.
 */

extern void *memcpy(void *dst, const void *src, unsigned long n);
extern void *memmove(void *dst, const void *src, unsigned long n);
extern void *memset(void *dst, int c, unsigned long n);
extern int memcmp(const void *a, const void *b, unsigned long n);
extern unsigned long strlen(const char *s);
extern int strcmp(const char *a, const char *b);
extern void *malloc(unsigned long n);
extern void free(void *p);
extern void *realloc(void *p, unsigned long n);
extern void abort(void);
extern char *strcpy(char *dst, const char *src);

static unsigned char source[32];
static unsigned char target[32];

static void fill(void) {
  for (int i = 0; i < 32; i++) {
    source[i] = (unsigned char)(0x40 + i);
    target[i] = 0;
  }
}

/* A copy of 32 bytes, compared byte for byte, with the returned pointer checked as well: a memcpy that
 * copies the right bytes and returns something else is still wrong. */
long memcpy_roundtrip(void) {
  fill();
  void *returned = memcpy(target, source, 32);
  if (returned != (void *)target) {
    return 0;
  }
  for (int i = 0; i < 32; i++) {
    if (target[i] != source[i]) {
      return 0;
    }
  }
  return 1;
}

/* An overlapping move forward, which memcpy is allowed to get wrong and memmove is not. */
long memmove_overlap(void) {
  unsigned char buf[16];
  for (int i = 0; i < 16; i++) {
    buf[i] = (unsigned char)i;
  }
  memmove(buf + 4, buf, 8);
  for (int i = 0; i < 16; i++) {
    unsigned char want = i < 4 ? (unsigned char)i : (i < 12 ? (unsigned char)(i - 4) : (unsigned char)i);
    if (buf[i] != want) {
      return 0;
    }
  }
  return 1;
}

long memset_check(void) {
  unsigned char buf[64];
  for (int i = 0; i < 64; i++) {
    buf[i] = 0;
  }
  void *returned = memset(buf, 0xab, 64);
  if (returned != (void *)buf) {
    return 0;
  }
  for (int i = 0; i < 64; i++) {
    if (buf[i] != 0xab) {
      return 0;
    }
  }
  return 1;
}

/* "bionic shim" is 11 bytes. */
long strlen_value(void) { return (long)strlen("bionic shim"); }

long strcmp_sign(void) {
  int lower = strcmp("abc", "abd");
  int same = strcmp("abc", "abc");
  int higher = strcmp("abd", "abc");
  return (lower < 0 && same == 0 && higher > 0) ? 1 : 0;
}

long memcmp_sign(void) {
  unsigned char a[4] = {1, 2, 3, 4};
  unsigned char b[4] = {1, 2, 3, 5};
  int lower = memcmp(a, b, 4);
  int same = memcmp(a, a, 4);
  int higher = memcmp(b, a, 4);
  return (lower < 0 && same == 0 && higher > 0) ? 1 : 0;
}

/* Allocated, written, read back, freed. */
long malloc_roundtrip(void) {
  unsigned char *p = malloc(64);
  if (p == 0) {
    return 0;
  }
  for (int i = 0; i < 64; i++) {
    p[i] = (unsigned char)(i * 3);
  }
  int ok = 1;
  for (int i = 0; i < 64; i++) {
    if (p[i] != (unsigned char)(i * 3)) {
      ok = 0;
    }
  }
  free(p);
  return ok;
}

/* Grown from 8 bytes to 256: the first 8 have to survive the move. */
long realloc_grow(void) {
  unsigned char *p = malloc(8);
  if (p == 0) {
    return 0;
  }
  for (int i = 0; i < 8; i++) {
    p[i] = (unsigned char)(0x10 + i);
  }
  unsigned char *q = realloc(p, 256);
  if (q == 0) {
    free(p);
    return 0;
  }
  int ok = 1;
  for (int i = 0; i < 8; i++) {
    if (q[i] != (unsigned char)(0x10 + i)) {
      ok = 0;
    }
  }
  q[255] = 0x5a;
  if (q[255] != 0x5a) {
    ok = 0;
  }
  free(q);
  return ok;
}

/* The name the shim does not offer. This call is the reason the second load has to succeed. */
long strcpy_through(void) {
  char buf[16];
  char *returned = strcpy(buf, "shim");
  if (returned != buf) {
    return 0;
  }
  return (buf[0] == 's' && buf[1] == 'h' && buf[4] == 0) ? 1 : 0;
}

/* `abort` is imported so the name has to resolve, and called only on a value nothing passes. */
long abort_unless(long v) {
  if (v == 0x0dead) {
    abort();
  }
  return v + 1;
}
