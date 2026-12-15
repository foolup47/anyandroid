/* A guest that raises an exception through libgcc's unwinder, so a catch frame on the far side can accept it.
 *
 * The class is the one __gxx_personality_v0 accepts, and the raise function is handed in by the host rather than imported,
 * so the guest needs no libgcc of its own (docs/DECISIONS.md entry 436).
 */
typedef unsigned long long u64;

struct unwind_exception {
    u64 exception_class;
    void (*exception_cleanup)(int, struct unwind_exception *);
    u64 private_1;
    u64 private_2;
};

typedef int (*raise_fn)(struct unwind_exception *);

static struct unwind_exception exception = {
    0x474e5543432b2b00ULL, /* "GNUCC++\0" */
    0,
    0,
    0,
};

/* The pointer the host hands in arrives as an argument, so this object imports nothing. */
__attribute__((visibility("default"))) int guest_raise(u64 raise_address) {
    raise_fn raise = (raise_fn)raise_address;
    return raise(&exception);
}
