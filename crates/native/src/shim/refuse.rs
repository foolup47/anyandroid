//! The names the loader refuses, grouped by why, with the measurement each refusal turns on
//! (docs/DECISIONS.md entry 90).
//!
//! This is the other half of the table in `super`: a name is either provided with the shape that makes it
//! safe or refused with the reason it is not, and the measurement row fails on a name that is in neither.
//! `measure` names a width from `super::host_sizes()`, which the probe prints next to the reason, so a
//! refusal that turns on a size shows the size instead of asserting it.

/// One reason, and the names it covers.
pub struct Group {
    /// What the refusal is about, in a few words.
    pub what: &'static str,
    /// Why these names are not provided.
    pub why: &'static str,
    /// The width from `super::host_sizes()` this refusal turns on, or the empty string when the reason is
    /// structural and no width is involved.
    pub measure: &'static str,
    /// Every name in the group, as the object imports it, without the version.
    pub names: &'static [&'static str],
}

/// Every refusal on this host.
pub fn groups() -> Vec<Group> {
    #[allow(unused_mut)]
    let mut out = vec![
        Group {
            what: "a variable argument list",
            why: "the host's function is variadic, and a fixed-signature trampoline cannot forward an argument list it cannot see: the two conventions disagree about where those arguments are, and open, openat, fcntl and ioctl are variadic in the host's headers because their last argument is optional. openlog and closelog are not variadic, and they are here because the one call that makes them useful, syslog, is",
            measure: "",
            names: &[
            "printf", "fprintf", "snprintf", "sscanf", "syslog", "openlog", "closelog",
            "__android_log_print", "fcntl", "ioctl", "open", "openat", "syscall",
            ],
        },
        Group {
            what: "a va_list",
            why: "the call takes a va_list, which is an array of register-save state on this host and a pointer on the other, and there is no way to build one from a trampoline",
            measure: "",
            names: &[
            "vsnprintf", "vsprintf", "vfprintf", "vasprintf", "vsscanf", "__vsnprintf_chk",
            "__vsprintf_chk", "swprintf",
            ],
        },
        Group {
            what: "a struct the caller allocates and then reads",
            why: "the object allocates the struct and reads its fields, so the two sides have to agree on its layout byte for byte, and they do not: this host's struct tm carries tm_gmtoff and tm_zone where Bionic's has its own set, struct stat, struct dirent, struct passwd, struct addrinfo, struct pollfd, sigset_t and fd_set all differ in size or in field order, and a call that filled in the host's layout would hand the object a struct it would read as garbage",
            measure: "",
            names: &[
            "stat", "lstat", "fstat", "statvfs", "sysinfo", "poll", "select", "__FD_SET_chk",
            "__FD_ISSET_chk", "localtime", "localtime_r", "gmtime", "gmtime_r", "mktime",
            "timegm", "strftime", "strftime_l", "readdir", "opendir", "closedir", "fdopendir",
            "getpwuid_r", "getaddrinfo", "freeaddrinfo", "gethostbyname", "localeconv",
            "dl_iterate_phdr", "sigaction", "sigaltstack", "sigemptyset", "epoll_create",
            "epoll_ctl", "epoll_wait",
            ],
        },
        Group {
            what: "the host's socket subsystem",
            why: "a socket call needs the host's socket layer initialised and its handle type, which is a file descriptor on one host and a SOCKET on the other, and the address structs it reads and writes are the host's",
            measure: "",
            names: &[
            "socket", "bind", "listen", "connect", "accept", "accept4", "getpeername",
            "getsockname", "getsockopt", "setsockopt", "recvfrom", "sendto", "sendmsg",
            "shutdown",
            ],
        },
        Group {
            what: "a pthread type the object allocates",
            why: "pthread_mutex_t, pthread_cond_t, pthread_rwlock_t and their attributes are structs the object allocates and the C library owns; the size is the same and the internals are not, and the MSVC runtime has no pthreads at all. A mutex the loader owns is its own stage, not a name in this table",
            measure: "",
            names: &[
            "pthread_attr_destroy", "pthread_attr_getstack", "pthread_cond_broadcast",
            "pthread_cond_destroy", "pthread_cond_signal", "pthread_cond_timedwait",
            "pthread_cond_wait", "pthread_create", "pthread_detach", "pthread_getattr_np",
            "pthread_getspecific", "pthread_join", "pthread_key_create", "pthread_key_delete",
            "pthread_mutex_destroy", "pthread_mutex_init", "pthread_mutex_lock",
            "pthread_mutex_trylock", "pthread_mutex_unlock", "pthread_mutexattr_destroy",
            "pthread_mutexattr_init", "pthread_mutexattr_settype", "pthread_once",
            "pthread_rwlock_rdlock", "pthread_rwlock_unlock", "pthread_rwlock_wrlock",
            "pthread_self", "pthread_setname_np", "pthread_setspecific",
            ],
        },
        Group {
            what: "the C++ ABI's atexit list",
            why: "the registration list belongs to whoever owns the object's shutdown: glibc exports __cxa_atexit and __cxa_finalize, the MSVC CRT exports neither, and the ordering, the dso handle and the thread safety of that list are the loader's to own before a name can be answered from the host",
            measure: "",
            names: &[
            "__cxa_atexit", "__cxa_finalize", "__cxa_thread_atexit_impl",
            ],
        },
        Group {
            what: "the process's own exit",
            why: "exit ends the process and runs the C library's atexit handlers, and the loader has no such list yet: a call to it from inside a loaded object would end the probe rather than the object, so it is refused until the shutdown list is the loader's",
            measure: "",
            names: &[
                "exit",
            ],
        },
        Group {
            what: "Bionic's own data symbol",
            why: "__sF is not a function: it is Bionic's array of FILE objects, and its layout is Bionic's",
            measure: "",
            names: &[
            "__sF",
            ],
        },
        Group {
            what: "the application's own dependency",
            why: "the ZSTD tracing hooks are the application's statically linked zstd, not the C runtime; they belong to the app, not to this shim",
            measure: "",
            names: &[
            "ZSTD_trace_compress_begin", "ZSTD_trace_compress_end",
            "ZSTD_trace_decompress_begin", "ZSTD_trace_decompress_end",
            ],
        },
        Group {
            what: "the platform's graphics and audio stacks",
            why: "ANativeWindow, EGL and OpenSLES are the platform's window, graphics and audio stacks, not the C runtime: they need the platform's own libraries and they are their own stage",
            measure: "",
            names: &[
            "ANativeWindow_fromSurface", "ANativeWindow_getHeight", "ANativeWindow_getWidth",
            "ANativeWindow_release", "ANativeWindow_setBuffersGeometry", "SL_IID_BUFFERQUEUE",
            "SL_IID_ENGINE", "SL_IID_PLAY", "SL_IID_VOLUME", "eglBindAPI", "eglChooseConfig",
            "eglCreateContext", "eglCreatePbufferSurface", "eglCreateWindowSurface",
            "eglDestroyContext", "eglDestroySurface", "eglGetConfigAttrib",
            "eglGetCurrentContext", "eglGetCurrentSurface", "eglGetDisplay", "eglGetError",
            "eglGetProcAddress", "eglInitialize", "eglMakeCurrent", "eglQueryString",
            "eglQuerySurface", "eglSwapBuffers", "eglSwapInterval", "eglTerminate",
            "slCreateEngine",
            ],
        },
        Group {
            what: "Bionic's abort-message API",
            why: "android_set_abort_message sets the message a crash report shows; there is no such report on this host, and a call that stored the message nowhere would be a lie about what happened",
            measure: "",
            names: &[
            "android_set_abort_message",
            ],
        },
        Group {
            what: "long double",
            why: "the object's long double is the x87 80-bit format in 16 bytes and this host's is 8 bytes in the MSVC C runtime, so a value parsed here would come back in a format the object would read as garbage",
            measure: "",
            names: &[
            "strtold", "strtold_l", "wcstold",
            ],
        },
    ];
    #[cfg(windows)]
    out.extend(vec![
        Group {
            what: "this host's long is 4 bytes",
            why: "the object's long is 8 bytes, which is Bionic's, and this host's C runtime returns 4: the upper half of the register would carry whatever was there before the call",
            measure: "long",
            names: &[
            "fseek", "ftell", "labs", "lround", "lroundf", "strtol", "strtoul", "wcstol",
            "wcstoul",
            ],
        },
        Group {
            what: "this host's wchar_t is 2 bytes",
            why: "the object's wchar_t is 4 bytes, which is Bionic's, and this host's is 2: a wide string would be read at half its length",
            measure: "wchar_t",
            names: &[
            "btowc", "iswalpha_l", "iswblank_l", "iswcntrl_l", "iswdigit_l", "iswlower_l",
            "iswprint_l", "iswpunct_l", "iswspace_l", "iswupper_l", "iswxdigit_l", "mbrlen",
            "mbrtowc", "mbsnrtowcs", "mbsrtowcs", "mbtowc", "towlower_l", "towupper_l",
            "wcrtomb", "wcscoll_l", "wcslen", "wcsnrtombs", "wcstod", "wcstof", "wcstol",
            "wcstoll", "wcstoul", "wcstoull", "wcsxfrm_l", "wctob", "wmemchr", "wmemcmp",
            ],
        },
        Group {
            what: "this host has no POSIX locale objects",
            why: "newlocale, uselocale and the _l variants are POSIX; the MSVC C runtime has no such objects, and a locale the shim made up would be a Bionic-shaped object by another name",
            measure: "",
            names: &[
            "freelocale", "newlocale", "strcoll_l", "strtoll_l", "strtoull_l", "strxfrm_l",
            "uselocale",
            ],
        },
        Group {
            what: "this host's C runtime has no such call",
            why: "the name is POSIX or GNU and the MSVC C runtime does not export it; it is refused rather than emulated, because an emulation of a call the object made is a promise about behaviour this shim has not measured",
            measure: "",
            names: &[
            "__ctype_get_mb_cur_max", "__open_2", "__read_chk", "basename", "chdir",
            "clock_gettime", "close", "dirname", "dlclose", "dlerror", "dlopen", "dlsym",
            "dup", "eventfd", "eventfd_read", "eventfd_write", "execvp", "fchmod", "fchmodat",
            "fdopen", "fileno", "fork", "fseeko", "fsync", "ftello", "ftruncate", "getcwd",
            "geteuid", "getpid", "gettimeofday", "if_nametoindex", "inet_addr", "inet_ntoa",
            "inet_ntop", "inet_pton", "inotify_add_watch", "inotify_init1", "link", "memrchr",
            "mkdir", "mmap", "mprotect", "munmap", "nanosleep", "pathconf", "posix_memalign",
            "pread", "pwrite", "raise", "read", "readlink", "realpath", "sched_yield",
            "sendfile", "sincos", "sincosf", "strcasecmp", "strdup", "strerror_r",
            "strncasecmp", "strnlen", "symlink", "sysconf", "truncate", "unlink", "unlinkat",
            "usleep", "utimensat", "waitpid", "write",
            ],
        },
    ]);
    out
}
