// A guest a Windows host can build and load: three exported functions, and imports only from the shim's own table.
//
// Why it exists: A4's subject is a System V guest running on a Windows host, and item 9 of entry 417 is the row that makes
// that claim measurable. The guest is an ELF object because the loader maps ELF; the host is Windows because that is the
// platform the stage names. This file is deliberately trivial - two integers added - so that what the row measures is the
// boundary and not the guest: if a sum of two integers does not come back, nothing more complicated will
// (docs/DECISIONS.md entry 422).
//
// Build on the Windows host: clang --target=x86_64-unknown-linux-gnu -nostdlib -shared -fPIC -o windows-guest.so windows-guest.c

// Two arguments, both in registers, no floating point, no stack arguments: the simplest crossing there is.
int guest_sum(int a, int b) {
  return a + b;
}

// One argument that is a pointer, so the row can also show that a pointer survives the crossing.
int guest_deref(const int *p) {
  return p == 0 ? -1 : *p;
}

// The imports. Nothing else in this object is linked: these three names are resolved from the shim's own table, which is
// the path a guest's call takes through the DLL's exports (docs/DECISIONS.md entry 860).
typedef struct GuestFile GuestFile;
extern GuestFile *fopen(const char *path, const char *mode);
extern unsigned long fread(void *ptr, unsigned long size, unsigned long nmemb, GuestFile *stream);
extern int fclose(GuestFile *stream);

// The file's length, or -1 when `fopen` answered nothing. Two pointers and a length, so the arguments cross the boundary
// and the answer comes back from a body that had to read them in the right registers.
int guest_c_calls(const char *path) {
  char buf[64];
  GuestFile *f = fopen(path, "rb");
  unsigned long n;
  if (f == 0) {
    return -1;
  }
  n = fread(buf, 1, sizeof buf, f);
  fclose(f);
  return (int)n;
}

// Sixteen calls to one export from one site with nothing in between: the shape the repeat counter exists to name, and the
// shape a self-recursion has from outside. It leaks the handles on purpose - a `fclose` between two `fopen` calls would put a
// second export in the sequence, and the counter counts one export arriving again and again with no other in between
// (docs/DECISIONS.md entry 865).
int guest_repeat(const char *path) {
  int i;
  for (i = 0; i < 16; i++) {
    if (fopen(path, "rb") == 0) {
      return -1;
    }
  }
  return i;
}

// A recursion, so the guest's stack pointer descends one frame per level: the shape the ring exists to name, because no pair
// of calls repeats there and the counter cannot see it. Each level calls the same export from the same site.
static int descend(const char *path, int depth) {
  GuestFile *f = fopen(path, "rb");
  if (f == 0) {
    return -1;
  }
  if (depth == 0) {
    return 1;
  }
  return descend(path, depth - 1) + 1;
}

int guest_descent(const char *path) {
  return descend(path, 8);
}
