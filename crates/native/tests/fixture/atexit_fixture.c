/* The atexit fixture (docs/DECISIONS.md entry 95): the C++ ABI's atexit list, its order, its dso scoping
 * and the thread-local variant.
 *
 * Everything the probe checks is a number this object wrote, not a claim in the shim:
 *
 *   - `atexit_log` is a sequence of tags, one per handler that ran, so the order is what the probe reads
 *     and not the fact that something ran. 1, 2 and 3 are this dso's three handlers in registration order;
 *     4 is the handler registered against a second dso handle; 5 is the thread-local one.
 *   - the second dso handle is a different object of this file's own, so "finalize this dso" can be asked
 *     and the other dso's handler must not run.
 *   - `__dso_handle` is defined here, as crtbegin would define it: the loader reads it to finalize this
 *     dso on unload, and a fixture that did not define it could not tell that path apart from no path.
 *
 * Built -nostdlib like the other fixtures, so every call it makes is an import the shim answers.
 */

extern int __cxa_atexit(void (*)(void *), void *, void *);
extern void __cxa_finalize(void *);
extern int __cxa_thread_atexit_impl(void (*)(void *), void *, void *);
extern int puts(const char *);

/* This object's handle, pointing at itself, which is what crtbegin emits. */
void *__dso_handle = &__dso_handle;
/* A second dso's handle, for the scoping half. Nothing else in this file uses it. */
static void *other_dso = &other_dso;

unsigned long atexit_log[8];
long atexit_log_len;

static void mark(unsigned long tag) {
  if (atexit_log_len < 8) {
    atexit_log[atexit_log_len++] = tag;
  }
}

static void one(void *arg) {
  (void)arg;
  mark(1);
  puts("atexit: handler one");
}

static void two(void *arg) {
  (void)arg;
  mark(2);
  puts("atexit: handler two");
}

static void three(void *arg) {
  (void)arg;
  mark(3);
  puts("atexit: handler three");
}

static void other(void *arg) {
  (void)arg;
  mark(4);
  puts("atexit: handler of the other dso");
}

static void thread_one(void *arg) {
  (void)arg;
  mark(5);
  puts("atexit: thread-local handler");
}

/* Three handlers on this dso, in this order: one, two, three. */
int register_own(void) {
  int r = 0;
  r += __cxa_atexit(one, 0, &__dso_handle);
  r += __cxa_atexit(two, 0, &__dso_handle);
  r += __cxa_atexit(three, 0, &__dso_handle);
  return r;
}

/* One handler on the other dso. */
int register_other(void) { return __cxa_atexit(other, 0, other_dso); }

/* One handler for the calling thread. */
int register_thread_local(void) {
  return __cxa_thread_atexit_impl(thread_one, 0, &__dso_handle);
}

void finalize_own(void) { __cxa_finalize(&__dso_handle); }
void finalize_null(void) { __cxa_finalize(0); }
