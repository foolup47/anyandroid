/* Drives the shim's ANativeWindow surface: a window the host registers, read back, resized, and released.
 *
 *     shim-window-harness <shim.so>
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>

typedef void *(*reg_fn)(int, int, int);
typedef void *(*fromsurface_fn)(void *, void *);
typedef int (*get_fn)(void *);
typedef int (*set_fn)(void *, int, int, int);
typedef void (*release_fn)(void *);

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: %s <shim.so>\n", argv[0]); return 2; }
    void *shim = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!shim) { fprintf(stderr, "harness: dlopen: %s\n", dlerror()); return 1; }
    reg_fn reg = (reg_fn)dlsym(shim, "anyandroid_window_register");
    fromsurface_fn fromsurface = (fromsurface_fn)dlsym(shim, "ANativeWindow_fromSurface");
    get_fn width = (get_fn)dlsym(shim, "ANativeWindow_getWidth");
    get_fn height = (get_fn)dlsym(shim, "ANativeWindow_getHeight");
    get_fn format = (get_fn)dlsym(shim, "ANativeWindow_getFormat");
    set_fn set = (set_fn)dlsym(shim, "ANativeWindow_setBuffersGeometry");
    release_fn release = (release_fn)dlsym(shim, "ANativeWindow_release");
    if (!reg || !fromsurface || !width || !height || !format || !set || !release) {
        fprintf(stderr, "harness: a symbol is missing from the shim: %s\n", dlerror()); return 1;
    }

    void *surface = fromsurface(NULL, NULL);
    printf("harness: fromSurface answered %s\n", surface ? "a window" : "null");
    if (surface) { fprintf(stderr, "harness: fromSurface fabricated a window\n"); return 1; }

    void *window = reg(640, 480, 1);
    if (!window) { fprintf(stderr, "harness: the shim refused to register a window\n"); return 1; }
    printf("harness: registered %dx%d format %d\n", width(window), height(window), format(window));
    if (width(window) != 640 || height(window) != 480 || format(window) != 1) {
        fprintf(stderr, "harness: the registered geometry did not come back\n"); return 1;
    }

    int rc = set(window, 800, 600, 2);
    printf("harness: setBuffersGeometry answered %d, and the window is now %dx%d format %d\n", rc, width(window), height(window), format(window));
    if (rc != 0 || width(window) != 800 || height(window) != 600 || format(window) != 2) {
        fprintf(stderr, "harness: setBuffersGeometry did not take\n"); return 1;
    }

    int refused = set(window, 0, 600, 2);
    printf("harness: setBuffersGeometry with a zero width answered %d\n", refused);
    if (refused != -1) { fprintf(stderr, "harness: a zero-width geometry was not refused\n"); return 1; }

    release(window);
    printf("harness: after release the handle answers width %d\n", width(window));
    if (width(window) != -1) { fprintf(stderr, "harness: a released window still answers\n"); return 1; }

    printf("harness: the null window answers width %d\n", width(NULL));
    return 0;
}
