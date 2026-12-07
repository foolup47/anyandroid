/* The second object the loader test loads (docs/DECISIONS.md entry 85).
 *
 * The first fixture defines everything it calls. This one defines almost nothing: it calls two
 * functions the host provides — one with two arguments whose result the object checks, one returning a
 * pointer the object reads through — and it reaches its thread-local through __tls_get_addr instead of
 * a fixed offset, which is the model a real Android object uses for its own thread-locals.
 *
 * It also calls a third host function that the first load attempt in the probe deliberately does not
 * provide, so the load has to fail and name it. A slot left at zero would be the defect that row
 * exists to catch: the call would go to a null and the object would fault somewhere else entirely.
 *
 * -ftls-model=global-dynamic on purpose: initial-exec would bake the offset in at link time and there
 * would be nothing for the loader to resolve.
 */
struct tls_index {
    unsigned long ti_module;
    unsigned long ti_offset;
};
extern void *__tls_get_addr(struct tls_index *);

extern long host_sum(long a, long b);
extern const unsigned char *host_buffer(void);
extern long missing_on_purpose(long v);

__thread long gd_slot = 0x0b0dc0de12345678L;

long check_sum(long a, long b) { return host_sum(a, b) == a + b ? 1 : 0; }

long check_buffer(void) {
    const unsigned char *p = host_buffer();
    return (long)p[0] | ((long)p[1] << 8) | ((long)p[2] << 16);
}

long gd_read(void) { return gd_slot; }

long gd_write(long v) {
    gd_slot = v;
    return gd_slot;
}

long call_missing(long v) { return missing_on_purpose(v); }
