// A guest that walks the loaded objects the way an unwinder does.
//
// Why it exists: the unwinder inside a statically linked C++ guest asks `dl_iterate_phdr` where the loaded
// objects are and reads each object's load bias and program headers to find its `.eh_frame_hdr`. A wrong bias
// does not fail, it unwinds in the wrong place, so the value this shim hands over is measured against the bias
// the loader recorded before anything is built on it (docs/DECISIONS.md entry 404).
//
// Build: cc -shared -fPIC -o phdr-guest.so phdr-guest.c

#define _GNU_SOURCE
#include <link.h>
#include <stddef.h>
#include <stdio.h>

static unsigned long want_bias;
static unsigned int want_phnum;
static int seen;

static int print_object(struct dl_phdr_info *info, size_t size, void *data) {
  (void)data;
  seen++;
  printf("phdr-guest: the callback was handed size %zu, and the struct is %zu bytes here\n", size, sizeof(struct dl_phdr_info));
  if (size != sizeof(struct dl_phdr_info))
    printf("phdr-guest: SIZE MISMATCH the callback's size argument is not the size of the struct\n");
  printf("phdr-guest: object %s bias %#lx phdr %p phnum %u\n",
         info->dlpi_name, (unsigned long)info->dlpi_addr,
         (const void *)info->dlpi_phdr, (unsigned)info->dlpi_phnum);
  if (info->dlpi_addr == want_bias && (unsigned)info->dlpi_phnum == want_phnum) {
    printf("phdr-guest: this object's bias and program-header count are the ones the loader recorded\n");
  } else {
    printf("phdr-guest: MISMATCH bias %#lx phnum %u, the loader recorded %#lx and %u\n",
           (unsigned long)info->dlpi_addr, (unsigned)info->dlpi_phnum, want_bias, want_phnum);
  }
  return 0;
}

static int stop_at_once(struct dl_phdr_info *info, size_t size, void *data) {
  (void)size;
  (void)data;
  seen++;
  printf("phdr-guest: stopping callback saw %s and returns 7\n", info->dlpi_name);
  return 7;
}

// Walks the objects twice: once with a callback that keeps going, and once with one that stops the walk.
int guest_walk_phdr(unsigned long bias, unsigned int phnum) {
  want_bias = bias;
  want_phnum = phnum;
  seen = 0;
  int walked = dl_iterate_phdr(print_object, NULL);
  printf("phdr-guest: the walk returned %d after %d object(s)\n", walked, seen);
  seen = 0;
  int stopped = dl_iterate_phdr(stop_at_once, NULL);
  printf("phdr-guest: the stopping walk returned %d after %d object(s)\n", stopped, seen);
  return walked;
}
