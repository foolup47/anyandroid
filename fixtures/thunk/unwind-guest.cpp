// A guest that unwinds: it raises a C++ exception, and the throw crosses whatever frames are between it and the catch.
//
// Why it exists: A4 inserts thunks between System V and Windows calling conventions, and the hazard named in the plan is
// unwinding across one. Before a thunk is written, the answer to "what does a guest see today when it unwinds across a
// boundary we inserted" has to be measured rather than assumed, so this fixture is the guest that unwinds
// (docs/DECISIONS.md entry 399).
//
// Build: g++ -shared -fPIC -o unwind-guest.so unwind-guest.cpp

extern "C" int guest_throws(int depth);

// Raises, with a value the caller can look for. Nothing here catches it: the exception leaves this frame and has to
// cross whatever the caller put in the way.
extern "C" int guest_throws(int depth) {
  (void)depth;
  throw 42;
}

// The frames the guest's own walker collects for the backtrace row, and the tag the guest gives each one.
//
// Why the guest classifies its own frames: the row that measures a backtrace across the thunk must show which walker
// produced the frames, and the host's own `_Unwind_Backtrace` already exists and already passes. So the walk runs in the
// guest, the guest names what it can see of itself, and the host supplies only the one range the guest cannot know - the
// thunk's own bytes (docs/DECISIONS.md entry 480).
enum {
  TAG_OTHER = 0,
  TAG_GUEST_FAR = 1,
  TAG_GUEST_WALK = 2,
  TAG_GUEST_CALLER = 3,
  TAG_THUNK = 4,
};

static unsigned long *walk_ips = 0;
static int *walk_tags = 0;
static int walk_capacity = 0;
static int walk_count = 0;
static unsigned long walk_thunk_lo = 0;
static unsigned long walk_thunk_hi = 0;
static int walk_only = 0;

extern "C" __attribute__((ms_abi)) void guest_far(void);
extern "C" int guest_throw_across(void (*thunk)(void));

extern "C" void guest_arm_walk(unsigned long *ips, int *tags, int capacity, unsigned long thunk_lo,
                               unsigned long thunk_hi) {
  walk_ips = ips;
  walk_tags = tags;
  walk_capacity = capacity;
  walk_count = 0;
  walk_thunk_lo = thunk_lo;
  walk_thunk_hi = thunk_hi;
}

// Whether the far-side frame returns after walking instead of raising, so the control can read a walk that never raises.
extern "C" void guest_walk_only(int on) { walk_only = on; }

extern "C" int guest_walk_count(void) { return walk_count; }

// Walks the frames this guest can see, so the walk can be compared with the frames that are really there.
//
// Why it exists: an unwinder that is handed a wrong load bias does not fail, it produces a plausible but truncated
// trace. Before the throw is measured, the walk itself is measured: the guest prints every instruction pointer its own
// unwinder reports, and the probe prints where its own frame is, so the two can be compared rather than trusted
// (docs/DECISIONS.md entry 406).
#include <unwind.h>
#include <stdio.h>

// A breadcrumb written with a raw write(2), not through stdio.
//
// Why: this guest's printf goes through the shim's stdio into the host's FILE, and a process that dies inside a call never
// reaches a flush. A raw syscall cannot be buffered away, so a log that has a breadcrumb and nothing after it says the
// guest reached that point and died there (docs/DECISIONS.md entry 411).
// The write function the host installs, and the reason it exists: the raw syscall below is only serviced where the host
// services it. On Windows the loader does not yet service a guest's write(2), so a crumb written that way is silent there
// while the same line prints on Linux - which is what the gate-windows log of entry 474 showed, with the printf line
// present and not one crumb line in it. A guest that has a writer writes through the host's own code and needs no syscall
// at all; the syscall stays as the fallback for a host that installs nothing (docs/DECISIONS.md entry 476).
static void (*guest_writer)(const char *text, unsigned long length) = 0;

extern "C" void guest_set_writer(void (*writer)(const char *text, unsigned long length)) {
  guest_writer = writer;
}

static void crumb(const char *s) {
  unsigned long n = 0;
  while (s[n]) n++;
  if (guest_writer) {
    guest_writer(s, n);
    return;
  }
  __asm__ volatile("syscall" : : "a"(1L), "D"(2L), "S"(s), "d"(n) : "rcx", "r11", "memory");
}

struct walk {
  int seen;
};

static _Unwind_Reason_Code each_frame(struct _Unwind_Context *ctx, void *arg) {
  struct walk *w = static_cast<struct walk *>(arg);
  void *ip = reinterpret_cast<void *>(_Unwind_GetIP(ctx));
  // A raw write, like the crumbs: a death between the print and the flush can still eat a line, and this is the line
  // that says the callback ran (docs/DECISIONS.md entry 412).
  char line[96];
  int n = 0;
  const char *head = "unwind-guest: frame ";
  while (head[n]) { line[n] = head[n]; n++; }
  int digits[8];
  int d = 0;
  int seen = w->seen;
  do { digits[d++] = seen % 10; seen /= 10; } while (seen);
  while (d > 0) { line[n++] = (char)('0' + digits[--d]); }
  const char *mid = " ip 0x";
  for (int i = 0; mid[i]; i++) line[n++] = mid[i];
  unsigned long value = reinterpret_cast<unsigned long>(ip);
  char hex[16];
  int h = 0;
  do { hex[h++] = "0123456789abcdef"[value & 0xf]; value >>= 4; } while (value);
  while (h > 0) line[n++] = hex[--h];
  const char *tail = " cfa 0x";
  for (int i = 0; tail[i]; i++) line[n++] = tail[i];
  unsigned long cfa = static_cast<unsigned long>(_Unwind_GetCFA(ctx));
  h = 0;
  do { hex[h++] = "0123456789abcdef"[cfa & 0xf]; cfa >>= 4; } while (cfa);
  while (h > 0) line[n++] = hex[--h];
  line[n++] = '\n';
  line[n] = '\0';
  crumb(line);
  w->seen++;
  return w->seen >= 16 ? _URC_END_OF_STACK : _URC_NO_REASON;
}

// Returns how many frames the walk reported, and prints each one.
extern "C" int guest_backtrace(void) {
  struct walk w = {0};
  crumb("unwind-guest: entered guest_backtrace, before _Unwind_Backtrace\n");
  _Unwind_Backtrace(each_frame, &w);
  crumb("unwind-guest: _Unwind_Backtrace returned\n");
  return w.seen;
}

// One line through the guest's own write syscall, whether or not a writer is installed: the probe the throw row uses to
// decide whether this host services a guest's `write(2)` at all.
//
// Why it exists: the row's no-writer fallback used to infer "this host does not service the syscall" from the fallback's
// output being empty, and that inference hides the regression it stands next to - on a host that does service the syscall,
// a broken syscall path would also print nothing, the row would call it a skip, and the gate would stay green with the
// write path broken. So the premise is measured by this function on every host, and the skip is decided by what it wrote
// rather than by what something else failed to print (docs/DECISIONS.md entry 478).
extern "C" void guest_write_via_syscall(const char *text) {
  unsigned long n = 0;
  while (text[n]) n++;
  __asm__ volatile("syscall" : : "a"(1L), "D"(2L), "S"(text), "d"(n) : "rcx", "r11", "memory");
}

// The tagged collector: one entry per frame, with the address and the guest's own name for it.
static int classify(unsigned long ip) {
  if (ip >= walk_thunk_lo && ip < walk_thunk_hi) return TAG_THUNK;
  struct known {
    unsigned long at;
    int tag;
  } names[] = {
      {reinterpret_cast<unsigned long>(reinterpret_cast<void *>(&guest_far)), TAG_GUEST_FAR},
      {reinterpret_cast<unsigned long>(reinterpret_cast<void *>(&guest_backtrace)), TAG_GUEST_WALK},
      {reinterpret_cast<unsigned long>(reinterpret_cast<void *>(&guest_throw_across)), TAG_GUEST_CALLER},
  };
  int best = TAG_OTHER;
  unsigned long best_distance = 0x800 + 1;
  for (const struct known &name : names) {
    if (ip < name.at) continue;
    unsigned long distance = ip - name.at;
    if (distance < best_distance) {
      best_distance = distance;
      best = name.tag;
    }
  }
  return best;
}

static _Unwind_Reason_Code collect_tagged(struct _Unwind_Context *ctx, void *arg) {
  int *state = static_cast<int *>(arg);
  unsigned long ip = static_cast<unsigned long>(_Unwind_GetIP(ctx));
  if (walk_ips && *state < walk_capacity) {
    walk_ips[*state] = ip;
    walk_tags[*state] = classify(ip);
  }
  (*state)++;
  return *state >= walk_capacity ? _URC_END_OF_STACK : _URC_NO_REASON;
}

// A throw and a catch entirely inside this guest.
//
// Why it exists: before measuring a throw that has to cross a boundary we inserted, the unwinder has to be shown to be
// healthy on its own side. This is that measurement: the throw, the frames it walks and the catch are all the guest's
// own code, and nothing about this tree's loader is in the path except the memory it mapped (docs/DECISIONS.md entry
// 407).
static int raise_and_catch(int depth) {
  try {
    if (depth > 0) return raise_and_catch(depth - 1);
    throw 42;
  } catch (int value) {
    return value + depth;
  }
}

extern "C" int guest_throws_caught(int depth) {
  int caught = raise_and_catch(depth);
  printf("unwind-guest: caught %d inside the guest after walking %d frame(s) of its own\n", caught, depth + 1);
  fflush(stdout);
  return caught;
}

// The two entry points the host may call, so the guest's own unwinder is reachable across the thunk without exporting
// everything the guest happens to define. A statically linked guest keeps its 37 _Unwind* definitions local, so a named
// wrapper is the only way to reach them; --export-dynamic would expose the whole surface instead of a readable two
// (docs/DECISIONS.md entry 456).
extern "C" void __register_frame_info(const void *begin, void *object);

extern "C" int guest_register_frame(void *begin, void *object) {
  __register_frame_info(begin, object);
  printf("unwind-guest: registered a frame table through the guest's own __register_frame_info\n");
  fflush(stdout);
  return 1;
}

// The raise, and the throw that has to cross a thunk we inserted.
//
// Why it exists: A4 inserts thunks between System V and Windows conventions, and the hazard the stage is defined around is
// a guest that unwinds across one. This guest carries its own unwinder - it is linked against a static libstdc++ and
// libgcc, the way an APK's native library carries one - so the walk that has to cross the thunk is the guest's own, and
// the only description of the thunk's frame is the FDE the host registers through guest_register_frame
// (docs/DECISIONS.md entry 459).
//
// What guest_raise is, and what it is not: a bare call to _Unwind_RaiseException cannot be caught by a C++ catch, because
// the personality routine has to recognise the exception object as one __cxa_throw built (a _Unwind_Exception with a
// class, a cleanup, a type info and a landing pad's expectation of the register it is handed). So the wrapper raises
// through the guest's own __cxa_throw, which is the guest's own _Unwind_RaiseException called with the object a catch can
// accept. The value it raises is the value the row looks for.
static int guest_destructors = 0;

struct guard {
  ~guard() { guest_destructors++; }
};

extern "C" int guest_raise(int value) {
  throw value;
}

// Entered with the Windows convention, from the thunk: a Windows frame inside a System V guest, which is the shape a
// native library's thunk produces when it calls back into code the loader handed it.
// The walk from below the thunk, when the host asks for it: the guest's own unwinder is asked to report every frame it
// can see from here, which is the same frame chain the throw has to cross. Bounded by guest_backtrace's own sixteen
// frames, and printed as raw writes, so a walk that never returns is visible as a trail that stops rather than as a
// process that vanished (docs/DECISIONS.md entry 460).
static int walk_below = 0;

extern "C" void guest_walk_here(int on) { walk_below = on; }

// What the guest's own _Unwind_Find_FDE answers for one address, so a walk that does not advance can be told apart from a
// frame the unwinder never found: a null answer is a lookup that missed, and an address is the FDE the walker was handed
// (docs/DECISIONS.md entry 460).
extern "C" const void *_Unwind_Find_FDE(void *pc, void *bases);

extern "C" void *guest_find_fde(void *pc) {
  struct dwarf_eh_bases {
    void *tbase;
    unsigned long tsize;
    void *dbase;
    unsigned long dsize;
    void *func;
  } bases = {0, 0, 0, 0, 0};
  return const_cast<void *>(_Unwind_Find_FDE(pc, &bases));
}

extern "C" __attribute__((ms_abi)) void guest_far(void) {
  if (walk_below) {
    crumb("unwind-guest: walking from guest_far, below the thunk\n");
    guest_backtrace();
  }
  if (walk_ips) {
    // The walk the backtrace row reads: the guest's own unwinder, from this frame, with the host's thunk range supplied so
    // the guest can name the frame it cannot see into.
    int state = 0;
    _Unwind_Backtrace(collect_tagged, &state);
    walk_count = state < walk_capacity ? state : walk_capacity;
    walk_ips = 0;
    crumb("unwind-guest: the guest's own walker finished\n");
  }
  if (walk_only) return;
  guest_raise(4242);
}

// One line built and written by the guest itself: a heading, a decimal number and a tail, through the same raw write the
// crumbs use.
//
// Why not printf: this guest's printf is the shim's stdio, and the shim's variadic forward cannot build a `va_list` of the
// shape this guest's call site passes on every host - on Windows the call ends the process. A row measuring unwinding
// across a thunk must not stand on that, so the three facts it reads are written here with no format string at all, which
// also means the same guest prints them on every host (docs/DECISIONS.md entry 475).
static void say_int(const char *head, int value, const char *tail) {
  char line[128];
  int n = 0;
  while (*head) line[n++] = *head++;
  char digits[12];
  int d = 0;
  unsigned magnitude = value < 0 ? 0u - static_cast<unsigned>(value) : static_cast<unsigned>(value);
  do {
    digits[d++] = static_cast<char>('0' + magnitude % 10u);
    magnitude /= 10u;
  } while (magnitude);
  if (value < 0) line[n++] = '-';
  while (d > 0) line[n++] = digits[--d];
  while (*tail) line[n++] = *tail++;
  line[n++] = '\n';
  line[n] = '\0';
  crumb(line);
}

// Called by the host: a frame with a destructor in it, a call out through the thunk (System V), and a catch. The three
// facts the row reads are printed here, and only the catch prints the first of them, so a run that never caught cannot
// print it.
extern "C" int guest_throw_across(void (*thunk)(void)) {
  guest_destructors = 0;
  int caught = 0;
  crumb("unwind-guest: throw across: entered, about to call the thunk\n");
  try {
    guard held;
    thunk();
    crumb("unwind-guest: throw across: the thunk returned, so nothing was thrown\n");
  } catch (int value) {
    caught = value;
    crumb("unwind-guest: throw across: the catch was entered\n");
    crumb("unwind-guest: throw across: catch entered\n");
  }
  say_int("unwind-guest: throw across: value crossed ", caught, "");
  say_int("unwind-guest: throw across: destructors run ", guest_destructors, "");
  return caught;
}
