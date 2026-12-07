/* Bionic's FILE as the object sees it, and the stdio family on top of it (docs/DECISIONS.md entry 92).
 *
 * The struct below is the object's own copy of the layout, written out from the header lines the shim
 * cites (`bionic/libc/stdio/local.h` lines 52-109 at tag android-14.0.0_r1, with `_flags` and `_file` as
 * `int` on LP64 per lines 65-67, and `fpos_t` an 8-byte `off_t`), and asserted at compile time against the
 * 152 bytes `libc/include/bits/struct_file.h` line 38 declares. The object reads `__sF`'s fields at those
 * offsets and runs the calls through the shim: if the shim's struct and this one disagreed about a single
 * offset, the numbers these checks return would be garbage rather than the expected ones.
 *
 * Every entry below returns one number, which is the value the check compared. Nothing is asserted here;
 * the probe prints and compares, so a failure shows the number that failed.
 */

typedef struct sbuf_ {
  unsigned char *base;
  unsigned long size; /* size_t on LP64: local.h lines 54-55 */
} sbuf_;

struct __sFILE {
  unsigned char *_p;
  int _r;
  int _w;
  int _flags; /* int on LP64, short on 32-bit: local.h lines 65-71 */
  int _file;
  sbuf_ _bf;
  int _lbfsize;
  void *_cookie;
  int (*_close)(void *);
  int (*_read)(void *, char *, int);
  long long (*_seek)(void *, long long, int);
  int (*_write)(void *, const char *, int);
  sbuf_ _ext;
  unsigned char *_up;
  int _ur;
  unsigned char _ubuf[3];
  unsigned char _nbuf[1];
  sbuf_ _lb;
  int _blksize;
  long long _unused_0;
};

_Static_assert(sizeof(struct __sFILE) == 152, "the object's FILE is 152 bytes on LP64");

extern struct __sFILE __sF[];
extern struct __sFILE *fopen(const char *, const char *);
extern int fclose(struct __sFILE *);
extern unsigned long fread(void *, unsigned long, unsigned long, struct __sFILE *);
extern unsigned long fwrite(const void *, unsigned long, unsigned long, struct __sFILE *);
extern int fflush(struct __sFILE *);
extern int feof(struct __sFILE *);
extern int ferror(struct __sFILE *);
extern int fgetc(struct __sFILE *);
extern int fputc(int, struct __sFILE *);
extern int fputs(const char *, struct __sFILE *);
extern int puts(const char *);
extern int fseek(struct __sFILE *, long, int);
extern long ftell(struct __sFILE *);
extern int fileno(struct __sFILE *);
extern int setvbuf(struct __sFILE *, char *, int, unsigned long);
extern int memcmp(const void *, const void *, unsigned long);

/* The scratch file both directions of the family are checked against. Relative on purpose: the gate and
 * the CI job run the probe from the repository root, and the directory is the one the fixtures live in. */
#define SCRATCH "target/native-fixture/stdio-scratch.txt"

static struct __sFILE *w; /* the scratch file, open for writing */
static struct __sFILE *r; /* the same file, open for reading */
static char buf[64];

/* --- the layout, read from the object's side ------------------------------------------------------- */

long long struct_size(void) { return (long long)sizeof(struct __sFILE); }
long long stride(void) { return (long long)((char *)&__sF[1] - (char *)&__sF[0]); }
long long stdin_file(void) { return (long long)__sF[0]._file; }
long long stdout_file(void) { return (long long)__sF[1]._file; }
long long stderr_file(void) { return (long long)__sF[2]._file; }
long long stdin_flags(void) { return (long long)__sF[0]._flags; }
long long stdout_flags(void) { return (long long)__sF[1]._flags; }
long long stderr_flags(void) { return (long long)__sF[2]._flags; }

/* --- the three standard streams -------------------------------------------------------------------- */

long long write_stdout(void) {
  static const char line[] = "the shim wrote this line through __sF[1]\n";
  return (long long)fwrite(line, 1, sizeof(line) - 1, &__sF[1]);
}

long long write_stderr(void) {
  static const char line[] = "the shim wrote this line through __sF[2]\n";
  return (long long)fwrite(line, 1, sizeof(line) - 1, &__sF[2]);
}

/* `puts` writes its string and one newline: the stream's own position moves by strlen + 1. */
long long puts_bytes(void) {
  long before = ftell(&__sF[1]);
  if (puts("puts wrote this line") < 0) {
    return -1;
  }
  return (long long)(ftell(&__sF[1]) - before);
}

long long fileno_stdout(void) { return (long long)fileno(&__sF[1]); }

/* --- a buffered write: what ftell says before and after the flush ---------------------------------- */

long long open_write(void) {
  w = fopen(SCRATCH, "wb");
  return w ? 1 : 0;
}

long long write_ten(void) { return (long long)fwrite("0123456789", 1, 10, w); }

long long ftell_before(void) { return (long long)ftell(w); }

/* The file on disk while ten bytes are still in the shim's write buffer: nothing yet. */
long long visible_before(void) {
  struct __sFILE *probe = fopen(SCRATCH, "rb");
  unsigned long n;
  if (!probe) {
    return -1;
  }
  n = fread(buf, 1, sizeof(buf), probe);
  fclose(probe);
  return (long long)n;
}

long long flush_rc(void) { return (long long)fflush(w); }

long long ftell_after(void) { return (long long)ftell(w); }

long long visible_after(void) {
  struct __sFILE *probe = fopen(SCRATCH, "rb");
  unsigned long n;
  if (!probe) {
    return -1;
  }
  n = fread(buf, 1, sizeof(buf), probe);
  fclose(probe);
  return (long long)n;
}

long long close_rc(void) { return (long long)fclose(w); }

/* The same pointer, closed: the second close answers -1 and does not close anything again. */
long long close_again_rc(void) { return (long long)fclose(w); }

/* --- a buffered read: items, EOF, seek and fgetc --------------------------------------------------- */

long long open_read(void) {
  r = fopen(SCRATCH, "rb");
  return r ? 1 : 0;
}

long long fread_items(void) { return (long long)fread(buf, 2, 5, r); }

long long fread_at_end(void) { return (long long)fread(buf, 2, 1, r); }

long long eof_flag(void) { return feof(r) ? 1 : 0; }

long long fseek_rc(void) { return (long long)fseek(r, 0, 0); }

long long eof_after_seek(void) { return feof(r) ? 1 : 0; }

long long seek_end_rc(void) { return (long long)fseek(r, 0, 2); }

long long fgetc_eof_value(void) { return (long long)fgetc(r); }

long long fgetc_eof_flag(void) { return feof(r) ? 1 : 0; }

/* --- a write-only handle read from, the descriptor, and a newline through a file -------------------- */

long long open_write_only(void) {
  w = fopen(SCRATCH, "wb");
  return w ? 1 : 0;
}

long long fread_on_write_only(void) { return (long long)fread(buf, 1, 4, w); }

long long ferror_after_bad_read(void) { return ferror(w) ? 1 : 0; }

long long fileno_file(void) { return (long long)fileno(w); }

/* The descriptor the shim reports, read out of the field Bionic keeps it in. */
long long file_field(void) { return (long long)w->_file; }

long long puts_to_file(void) {
  if (fputs("line", w) < 0) {
    return -1;
  }
  if (fputc('\n', w) < 0) {
    return -1;
  }
  return 0;
}

long long close_write_only(void) { return (long long)fclose(w); }

/* Five bytes back out of the file: "line" and the newline fputc wrote. */
long long last_byte(void) {
  struct __sFILE *probe = fopen(SCRATCH, "rb");
  unsigned long n;
  if (!probe) {
    return -1;
  }
  n = fread(buf, 1, 5, probe);
  fclose(probe);
  if (n != 5) {
    return -1;
  }
  return (long long)(unsigned char)buf[4];
}

/* --- setvbuf: the buffer is the caller's memory, not the shim's ------------------------------------ */

static char callerbuf[64];

long long setvbuf_open(void) {
  w = fopen(SCRATCH, "wb");
  return w ? 1 : 0;
}

long long setvbuf_rc(void) { return (long long)setvbuf(w, callerbuf, 0 /* _IOFBF */, sizeof(callerbuf)); }

long long setvbuf_write(void) { return (long long)fwrite("0123456789", 1, 10, w); }

/* The ten bytes are in the caller's own memory before any flush: that is what accepting the buffer means. */
long long setvbuf_in_caller(void) { return memcmp(callerbuf, "0123456789", 10) == 0 ? 1 : 0; }

long long setvbuf_flush(void) { return (long long)fflush(w); }

long long setvbuf_visible(void) {
  struct __sFILE *probe = fopen(SCRATCH, "rb");
  unsigned long n;
  if (!probe) {
    return -1;
  }
  n = fread(buf, 1, sizeof(buf), probe);
  fclose(probe);
  return (long long)n;
}

long long setvbuf_close(void) { return (long long)fclose(w); }
