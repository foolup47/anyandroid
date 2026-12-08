/* The two objects that ask for names nothing provides (docs/DECISIONS.md entry 126).
 *
 * One source, two builds, because the resolver's two answers are a property of the reference and not of
 * the loader: the same name that fails a load when it is global loads fine when it is weak. Building both
 * from one file keeps everything but the binding the same, so a difference between the two rows is the
 * binding and nothing else.
 *
 * WEAK_STRONG: five global imports nothing defines. Each of them is a call site of its own, and
 * strong_sum calls all five, so the row can load this object five times, leave a different name out each
 * time, and check that the refusal names the one it left out rather than the first one in the file.
 *
 * Without the define: two weak function imports and one weak data import, none of them defined by
 * anything. The object asks whether each one is there before it uses it, which is what a weak import is
 * for, and it has one call site that does not ask - the row runs that one in a child, so a resolver that
 * answered the name with a stub returning zero would show up as a returned number where the process
 * should have faulted at the call.
 *
 * -fno-builtin and -fno-stack-protector for the reason the other fixtures carry them: a folded call or a
 * __stack_chk_fail import would change which names the object imports.
 */
#ifdef WEAK_STRONG

extern long absent_alpha(long v);
extern long absent_beta(long v);
extern long absent_gamma(long v);
extern long absent_delta(long v);
extern long absent_epsilon(long v);

long strong_call_alpha(long v) { return absent_alpha(v); }
long strong_call_beta(long v) { return absent_beta(v); }
long strong_call_gamma(long v) { return absent_gamma(v); }
long strong_call_delta(long v) { return absent_delta(v); }
long strong_call_epsilon(long v) { return absent_epsilon(v); }

long strong_sum(long v) {
    return absent_alpha(v) + absent_beta(v) + absent_gamma(v) + absent_delta(v) +
           absent_epsilon(v);
}

#else

extern long weak_probe_one(long v) __attribute__((weak));
extern long weak_probe_two(long v) __attribute__((weak));
extern long weak_probe_data[] __attribute__((weak));

/* What the object sees: 1 when the name is there, 0 when it is not. A weak import that resolved to a
 * stub would answer 1 here, which is the difference the row is about. */
long weak_one_present(void) { return weak_probe_one != 0; }
long weak_two_present(void) { return weak_probe_two != 0; }
long weak_data_present(void) { return weak_probe_data != 0; }

/* The guarded call, which is the shape a real object uses: ask, then call. */
long weak_call_one_guarded(long v) {
    if (weak_probe_one == 0) {
        return -1;
    }
    return weak_probe_one(v);
}

/* The unguarded call. The address goes through a volatile local so the compiler cannot decide the name
 * is null and skip the call: the slot's contents are what gets called, and the row runs this in a child
 * to see what a call through a zero slot does. */
long weak_call_one_unchecked(long v) {
    long (*volatile p)(long) = weak_probe_one;
    return p(v);
}

/* The data read, unguarded for the same reason: a weak data import that got a stub would read whatever
 * the stub is made of, and a zero slot faults instead. */
long weak_data_read(void) {
    const long *volatile p = weak_probe_data;
    return *p;
}

#endif
