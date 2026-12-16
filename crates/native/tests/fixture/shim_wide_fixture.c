/* The widened shim's fixture (docs/DECISIONS.md entry 90): the names the table gained in this bundle,
 * called from the object's own code and checked by value.
 *
 * Built -fno-builtin, so every call below is a real call through the object's PLT and not a copy the
 * compiler made inline. Every function returns 1 when its own check passed and 0 when it did not, except
 * where a value is the answer, so a wrong implementation shows up as a wrong number rather than as a
 * crash somewhere else.
 *
 * `snprintf` is imported on purpose and is not in the shim's table: it is variadic, the shim refuses it by
 * name, and the probe loads this object twice - once with the table as it is, which has to refuse the
 * load and name snprintf, and once with a formatter the probe supplies, which has to format the same
 * bytes. That pair is what keeps the table a decision per name instead of a blanket allow.
 */

extern void *memchr(const void *s, int c, unsigned long n);
extern char *strchr(const char *s, int c);
extern char *strstr(const char *h, const char *n);
extern int strncmp(const char *a, const char *b, unsigned long n);
extern char *strncpy(char *dst, const char *src, unsigned long n);
extern long long strtoll(const char *s, char **end, int base);
extern double strtod(const char *s, char **end);
extern int atoi(const char *s);
extern double atof(const char *s);
extern void qsort(void *base, unsigned long n, unsigned long size, int (*cmp)(const void *, const void *));
extern void *bsearch(const void *key, const void *base, unsigned long n, unsigned long size,
                     int (*cmp)(const void *, const void *));
extern char *getenv(const char *name);
extern int *__errno(void);
extern void *__memcpy_chk(void *dst, const void *src, unsigned long n, unsigned long dstlen);
extern int clock_gettime(int clock, void *ts);
extern int gettimeofday(void *tv, void *tz);
extern double pow(double x, double y);
extern double fmod(double x, double y);
extern int snprintf(char *dst, unsigned long n, const char *fmt, ...);
extern int __android_log_write(int prio, const char *tag, const char *text);

static int numbers[8] = {7, 3, 9, 1, 8, 2, 6, 4};
static int sorted[8] = {1, 2, 3, 4, 6, 7, 8, 9};

static int compare_ints(const void *a, const void *b) {
  int x = *(const int *)a;
  int y = *(const int *)b;
  return (x > y) - (x < y);
}

/* A byte found at a known offset, and nothing found past the end. */
long memchr_offset(void) {
  const char *s = "abcdefghijq";
  const char *at = memchr(s, 'q', 11);
  if (at != s + 10) {
    return -1;
  }
  if (memchr(s, 'z', 11) != 0) {
    return -2;
  }
  return (long)(at - s);
}

long strchr_offset(void) {
  const char *s = "hello world";
  const char *at = strchr(s, 'd');
  if (at != s + 10) {
    return -1;
  }
  return (long)(at - s);
}

long strstr_offset(void) {
  const char *s = "hello world";
  const char *at = strstr(s, "world");
  if (at != s + 6) {
    return -1;
  }
  return (long)(at - s);
}

long strncmp_sign(void) {
  int lower = strncmp("abcx", "abcy", 3);
  int higher = strncmp("abz", "abcy", 3);
  int equal = strncmp("abc", "abc", 8);
  return (lower == 0 && higher > 0 && equal == 0) ? 1 : 0;
}

/* Five bytes copied and the rest padded with zeros, compared byte for byte. */
long strncpy_bytes(void) {
  char buf[8];
  for (int i = 0; i < 8; i++) {
    buf[i] = 'x';
  }
  strncpy(buf, "abcde", 8);
  const char want[8] = {'a', 'b', 'c', 'd', 'e', 0, 0, 0};
  for (int i = 0; i < 8; i++) {
    if (buf[i] != want[i]) {
      return 0;
    }
  }
  return 1;
}

/* -123456789012 parsed to the end of the string. */
long strtoll_value(void) {
  char *end = 0;
  long long v = strtoll("-123456789012", &end, 10);
  if (v != -123456789012LL) {
    return -1;
  }
  if (end == 0 || *end != 0) {
    return -2;
  }
  return 1;
}

/* 2.5e3 is exactly 2500.0 in binary, so the comparison is exact. */
long strtod_value(void) {
  char *end = 0;
  double v = strtod("2.5e3", &end);
  if (v != 2500.0) {
    return -1;
  }
  if (end == 0 || *end != 0) {
    return -2;
  }
  return 1;
}

long atoi_value(void) { return atoi("42"); }

/* 0.25 is exact in binary too. */
long atof_exact(void) { return atof("0.25") == 0.25 ? 1 : 0; }

/* The object's own array, sorted by the host's sort through the object's comparator. */
long qsort_sorts(void) {
  int work[8];
  for (int i = 0; i < 8; i++) {
    work[i] = numbers[i];
  }
  qsort(work, 8, sizeof(int), compare_ints);
  for (int i = 0; i < 8; i++) {
    if (work[i] != sorted[i]) {
      return 0;
    }
  }
  return 1;
}

/* Found at a known offset in the sorted array, and not found when it is not there. */
long bsearch_finds(void) {
  int key = 6;
  int *at = bsearch(&key, sorted, 8, sizeof(int), compare_ints);
  if (at == 0 || *at != 6 || (at - sorted) != 4) {
    return -1;
  }
  int missing = 5;
  if (bsearch(&missing, sorted, 8, sizeof(int), compare_ints) != 0) {
    return -2;
  }
  return 1;
}

/* ANDROID_ROOT is one of the five names the loader seeds, and its first byte is not a terminator. The host's PATH is
   deliberately not asked for: the guest must not see it (docs/DECISIONS.md entry 473). */
/* A name that exists only in the host's environment must not come back through the shim: the security property, and the
   one that would have caught the old forwarding behaviour (docs/DECISIONS.md entry 473). */
long getenv_host_only(void) {
  return getenv("ANYANDROID_HOST_ONLY") == 0 ? 1 : 0;
}

long getenv_known(void) {
  char *path = getenv("ANDROID_ROOT");
  if (path == 0) {
    return -1;
  }
  if (path[0] == 0) {
    return -2;
  }
  return 1;
}

/* The pointer is stable and the value written through it reads back. */
long errno_roundtrip(void) {
  int *first = __errno();
  int *second = __errno();
  if (first == 0 || first != second) {
    return -1;
  }
  *first = 77;
  return (*second == 77) ? 1 : 0;
}

/* The checked copy: 16 bytes into a buffer of 32, returned pointer and bytes both checked. */
long memcpy_chk_bytes(void) {
  unsigned char src[16];
  unsigned char dst[32];
  for (int i = 0; i < 16; i++) {
    src[i] = (unsigned char)(0x30 + i);
    dst[i] = 0;
  }
  void *returned = __memcpy_chk(dst, src, 16, 32);
  if (returned != (void *)dst) {
    return 0;
  }
  for (int i = 0; i < 16; i++) {
    if (dst[i] != src[i]) {
      return 0;
    }
  }
  return 1;
}

/* { int64 tv_sec; int64 tv_nsec }, read back and checked against a time after 2020. */
long clock_gettime_reads(void) {
  long long ts[2] = {0, 0};
  if (clock_gettime(0, ts) != 0) {
    return -1;
  }
  if (ts[0] < 1577836800LL) {
    return -2;
  }
  if (ts[1] < 0 || ts[1] >= 1000000000LL) {
    return -3;
  }
  return 1;
}

/* { int64 tv_sec; int32 tv_usec }, the same check. */
long gettimeofday_reads(void) {
  long long tv[2] = {0, 0};
  if (gettimeofday(tv, 0) != 0) {
    return -1;
  }
  if (tv[0] < 1577836800LL) {
    return -2;
  }
  return 1;
}

long pow_exact(void) { return pow(2.0, 10.0) == 1024.0 ? 1 : 0; }
long fmod_exact(void) { return fmod(7.5, 2.0) == 1.5 ? 1 : 0; }

/* The format the probe's formatter has to produce, byte for byte: "42-ok". */
long snprintf_bytes(void) {
  char buf[16];
  for (int i = 0; i < 16; i++) {
    buf[i] = 'x';
  }
  int n = snprintf(buf, sizeof buf, "%d-%s", 42, "ok");
  const char want[6] = {'4', '2', '-', 'o', 'k', 0};
  if (n != 5) {
    return -1;
  }
  for (int i = 0; i < 6; i++) {
    if (buf[i] != want[i]) {
      return 0;
    }
  }
  return 1;
}

/* Written to the process's standard error, so the line is in the row's output. */
long log_write_returns(void) {
  int n = __android_log_write(4, "shimwide", "the widened shim wrote this line");
  return (n > 0) ? n : 0;
}
