/* The dependency object (docs/DECISIONS.md entry 87).
 *
 * A real object names what it depends on in DT_NEEDED and calls into it; the loader has to find the
 * module by the name the file gives, or refuse the load. This one exports a single unversioned symbol,
 * so the resolution path it exercises is the dependency lookup and not a version match.
 *
 * Linked with --hash-style=gnu on purpose: a real NDK-built object carries DT_GNU_HASH and may carry no
 * DT_HASH at all, which is the table the loader has to read.
 */
long dep_answer(void) { return 0x0d3b; }
