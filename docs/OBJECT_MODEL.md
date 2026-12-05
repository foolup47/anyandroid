# M2 decision: object model and heap (needs your choice)

The DEX interpreter needs a way to represent Java objects. Three options.

## A. Index handles into one heap (`ObjRef(u32)` into a `Vec`)
- Objects live in a single heap vector. Values hold a small integer handle, not a pointer.
- Pros: no unsafe, no lifetimes, trivial to pass to native code later (a handle fits in a jlong), easy to debug and snapshot, and a collector can be added later without changing the interpreter.
- Cons: you must write the collector yourself, and memory only goes back once you do.

## B. Rc<RefCell<Object>> (reference counting) plus an arena
- Pros: quick to write, memory frees itself for acyclic data.
- Cons: Java code creates cycles everywhere (listeners, parent/child views), so it leaks without a cycle collector. Runtime borrow panics are easy to hit. Rc is not Send, so it blocks later threads. Handles for JNI need extra tables.

## C. Simple tracing GC heap (mark and sweep, own implementation)
- Pros: correct semantics from day one, handles cycles, memory is reclaimed.
- Cons: the most work before M2 runs. Roots (interpreter stack, statics, JNI refs) must be tracked precisely. Bugs here are the hardest to find.

## Recommendation: A now, grow into C
Start with index handles (A) and a heap type that owns all objects. M2 (Hello World) allocates almost nothing, so it never needs to free. Put all allocation behind `Heap::alloc` and all access behind `Heap::get`, and keep every reference as `ObjRef`. Then add mark and sweep (C) before M4, when UIs create many objects, without touching the interpreter. Avoid B: cycles and threads make it the most expensive to undo.

Consequence to accept: until the collector lands, long-running apps will grow memory. That is fine for M2 and M3.
