/* The start-up fixture (docs/DECISIONS.md entry 88): the object's own code, which a real loader runs
 * before anything calls into it, and the protection the GOT lives under.
 *
 * Three things are set up so that a value nothing else writes proves what ran:
 *
 *   - `init_order` is a sequence, not a flag. Each start-up function appends its own number, so the
 *     order the loader called them in is what the probe prints, not the fact that they were called.
 *   - `ctor_slot` is written by one constructor and by nothing else, so an exported call that returns
 *     it proves the constructor ran before the first call.
 *   - `dtor_slot` is written by one destructor, so it stays 0 until the object is unloaded.
 *
 * DT_INIT and DT_FINI come from the linker's -init and -fini options; the .init_array and .fini_array
 * entries come from the constructor and destructor attributes. A real loader runs DT_INIT first and
 * then .init_array in ascending order, and at unload runs .fini_array in descending order and then
 * DT_FINI. That is the order this object is built to make visible.
 *
 * Built -z relro -z now, so the file asks for the read-only GOT and for eager binding, and the probe
 * can read the protection back from the platform rather than take the loader's word for it.
 */

/* Appended to by every start-up function, in the order they run. Exported so the probe can read it
 * directly, through the loader's own read, without calling into the object first. */
unsigned long init_order[8];
long init_order_len;

/* Written by one constructor and one destructor, and by nothing else. */
unsigned long ctor_slot;
unsigned long dtor_slot;

static void push(unsigned long v) {
  if (init_order_len < 8) {
    init_order[init_order_len++] = v;
  }
}

/* DT_INIT: the linker's -init entry, which a loader runs before the array. */
void init_call(void) { push(1); }

/* .init_array, in the order the compiler emits them. */
__attribute__((constructor)) static void ctor_a(void) {
  push(2);
  ctor_slot = 0x0c0de1234;
}

__attribute__((constructor)) static void ctor_b(void) { push(3); }

/* .fini_array. A loader runs this array backwards, so dtor_b runs before dtor_a. */
__attribute__((destructor)) static void dtor_a(void) {
  push(5);
  dtor_slot = 0x0f1f1f1f1;
}

__attribute__((destructor)) static void dtor_b(void) { push(4); }

/* DT_FINI: the linker's -fini entry, which a loader runs after the array. */
void fini_call(void) { push(6); }

/* What the probe calls. Each returns a value only the start-up code could have put there. */
long order_len_value(void) { return init_order_len; }

long order_at(long i) {
  if (i < 0 || i >= init_order_len) {
    return -1;
  }
  return (long)init_order[i];
}

long ctor_value(void) { return (long)ctor_slot; }

long dtor_value(void) { return (long)dtor_slot; }
