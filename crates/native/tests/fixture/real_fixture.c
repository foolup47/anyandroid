/* The third object the loader test loads (docs/DECISIONS.md entry 87): the shape a real NDK-built .so
 * has before anything Bionic is involved.
 *
 * It names a dependency in DT_NEEDED and calls into it, it is linked --hash-style=gnu so DT_GNU_HASH is
 * the only symbol table in the file, it imports three versioned symbols (the default version, a
 * non-default one, and one the host will not offer at run time), and it defines its own symbols under a
 * version script, so the file carries both a version-need and a version-definition section.
 *
 * Every function here returns what the resolved address did, not what the probe wants to see: the
 * versions answer with different numbers on purpose, so the value that comes back says which one ran.
 */
extern long dep_answer(void);

extern long host_ver(long v);
extern long host_old(long v);
extern long host_gone(long v);

/* The plain reference binds to the default version, HOST_2, at link time. */
/* The other two are explicit, and HOST_1 is not the default. */
__asm__(".symver host_old,host_ver@HOST_1");
__asm__(".symver host_gone,host_gone@HOST_9");

long real_dep(void) { return dep_answer(); }

long real_default(long v) { return host_ver(v); }

long real_old(long v) { return host_old(v); }

long real_gone(long v) { return host_gone(v); }
