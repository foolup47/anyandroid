// A guest that unwinds: it raises a C++ exception, and the throw crosses whatever frames are between it and the catch.
//
// Why it exists: A4 inserts thunks between System V and Windows calling conventions, and the hazard named in the plan is
// unwinding across one. Before a thunk is written, the answer to "what does a guest see today when it unwinds across a
// boundary we inserted" has to be measured rather than assumed, so this fixture is the guest that unwinds
// (docs/DECISIONS.md entry 399).
//
// Build: g++ -shared -fPIC -o unwind-guest.so unwind-guest.cpp

#include <cstdio>

extern "C" int guest_throws(int depth);

// Raises, with a value the caller can look for. Nothing here catches it: the exception leaves this frame and has to
// cross whatever the caller put in the way.
extern "C" int guest_throws(int depth) {
  std::fprintf(stderr, "unwind-guest: about to throw from depth %d\n", depth);
  throw 42;
}
