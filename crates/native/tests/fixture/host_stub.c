/* The link-time stand-in for the host's versioned symbols (docs/DECISIONS.md entry 87).
 *
 * It is never loaded: the process is the provider at run time, and this object exists so the fixture
 * can be linked against symbols that carry versions. The linker is the only thing that can write a
 * version into a reference — a shared object that asks for `name@VERSION` has to have been linked
 * against something that defines `name` at `VERSION` — so the versions have to exist in a file at link
 * time even though the addresses come from the host's table at run time.
 *
 * It shares the dependency's soname on purpose: the fixture's DT_NEEDED names the dependency it will
 * really run against, and the versions are recorded against that name.
 *
 * HOST_2 is the default version (`@@`), HOST_1 is not (`@`). host_gone@HOST_9 exists here and is left
 * out of the host's table at run time, which is the version the loader has to refuse by name and
 * version.
 */
long host_ver_v1(long v) { return v + 100; }
long host_ver_v2(long v) { return v + 200; }
long host_gone_v9(long v) { return v + 900; }

__asm__(".symver host_ver_v1,host_ver@HOST_1");
__asm__(".symver host_ver_v2,host_ver@@HOST_2");
__asm__(".symver host_gone_v9,host_gone@HOST_9");
