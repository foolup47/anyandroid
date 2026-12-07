/* One EGL name and one OpenSLES name, imported and never called, or imported and called (entry 93).
 *
 * The first build is the load-tolerance half: both names are taken by address, so the loader has to resolve
 * them and the object runs. The second build (-DPLATFORM_CALL) is the call half: it calls eglGetDisplay,
 * which is a stand-in, and the row runs it as a child process because a call that aborts cannot be asserted
 * inside the probe's own process.
 */

extern void *eglGetDisplay(unsigned int);
extern int slCreateEngine(void **engine, int num_options, const void *options, int num_interfaces,
                          const void *ids, const void *req);

#ifdef PLATFORM_CALL
long long call_egl(void) {
  void *display = eglGetDisplay(0);
  return (long long)(display != 0);
}
#else
long long imports_only(void) {
  return (long long)((unsigned long)&eglGetDisplay + (unsigned long)&slCreateEngine);
}
#endif
