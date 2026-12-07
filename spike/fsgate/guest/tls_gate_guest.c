/* The guest object the TLS gate loads (docs/DECISIONS.md entry 112).
 *
 * It is not an Android library, and it does not exercise bionic's TLS layout beyond the canary at 0x28.
 * What it is: the smallest ELF64 x86_64 shared object that carries every way a guest can reach its
 * thread pointer, so that a partial pass cannot be read as a whole one. Three of them, and the loader
 * names which one each printed value came through:
 *
 *   initial-exec    the guest's own `%fs:offset` access, which needs no dynamic relocation and is what a
 *                   guest carrying a TPOFF64 relocation does (docs/DECISIONS.md entry 110's census);
 *   global-dynamic  the access that leaves through `__tls_get_addr`, the one mechanism 2 intercepts;
 *   the canary      `%fs:0x28`, which every function built with -fstack-protector-strong reads twice and
 *                   which needs no relocation at all, so a relocation census cannot see it.
 *
 * The JNI part is here for M6_NOTES section 3's second and third steps: `JNI_OnLoad` is entered with a
 * JavaVM and a JNIEnv the loader provides, it makes one real call through each table, and it touches the
 * thread-local state above before it returns a version. Nothing here is declared against a JDK: the two
 * tables are declared at the slots the JNI ABI gives them, so the loader has to honour the same layout
 * rather than pass a structure of its own shape.
 */

#define JNI_VERSION_1_6 0x00010006

/* The JNIEnv function table, up to GetVersion: JNINativeInterface has four reserved slots, then
 * GetVersion at index 4 (JNI specification, "Interface Function Table"). */
typedef struct JNIEnvTable {
    void *reserved0;
    void *reserved1;
    void *reserved2;
    void *reserved3;
    int (*GetVersion)(void *env);
} JNIEnvTable;

typedef const JNIEnvTable *JNIEnv;

/* The JavaVM function table, up to GetEnv: JNIInvokeInterface has three reserved slots, then
 * DestroyJavaVM, AttachCurrentThread, DetachCurrentThread and GetEnv at index 6. */
typedef struct JavaVMTable {
    void *reserved0;
    void *reserved1;
    void *reserved2;
    int (*DestroyJavaVM)(void *vm);
    int (*AttachCurrentThread)(void *vm, void **env, void *args);
    int (*DetachCurrentThread)(void *vm);
    int (*GetEnv)(void *vm, void **env, int version);
} JavaVMTable;

typedef const JavaVMTable *JavaVM;

/* The two thread-local variables, one per access model. Both are exported, because a static one nothing
 * outside reads is a variable a compiler is free to delete, and both carry the model explicitly: an
 * exported variable is preemptible, so without the attribute a compiler is entitled to reach it through
 * `__tls_get_addr` whatever model the file was built with, and the gate would then have two
 * general-dynamic variables and no initial-exec access at all. */
__thread int gate_initial_exec __attribute__((tls_model("initial-exec")));
__thread int gate_global_dynamic __attribute__((tls_model("global-dynamic")));

/* Write a value and read it back through the initial-exec model, so the read is the guest's own
 * `%fs:offset` access rather than a value the compiler kept in a register. */
int gate_initial_exec_roundtrip(int value) {
    gate_initial_exec = value;
    return gate_initial_exec;
}

/* The same through the general-dynamic model: this one compiles to a call to `__tls_get_addr`, which is
 * the loader's to answer and mechanism 2's only hook. */
int gate_global_dynamic_roundtrip(int value) {
    gate_global_dynamic = value;
    return gate_global_dynamic;
}

/* Reads, with no write in front of them. The loader plants a value in its own copy of the TLS image before
 * the call, so what comes back is the value the loader planted and not one this code put there: a round-trip
 * cannot tell a correct offset from a consistently wrong one, and a read can. These two are what the gate's
 * pass condition is measured through (docs/DECISIONS.md entry 113). */
int gate_read_initial_exec(void) {
    return gate_initial_exec;
}

int gate_read_global_dynamic(void) {
    return gate_global_dynamic;
}

/* A function with a local array, which is what -fstack-protector-strong instruments: the prologue reads
 * the canary from `%fs:0x28` and the epilogue compares it. Reaching the return means the check passed,
 * and a mismatch would have called `__stack_chk_fail` instead of returning. */
int gate_canary(void) {
    volatile char buffer[32];
    buffer[0] = 1;
    buffer[31] = 2;
    return buffer[0] + buffer[31];
}

/* JNI_OnLoad: entered by the loader, makes one call through the JavaVM table and one through the JNIEnv
 * table, touches both thread-local models and the canary, and returns the version it supports or a
 * negative code naming the step that failed. */
int JNI_OnLoad(JavaVM *vm, void *reserved) {
    (void)reserved;
    if (vm == 0) {
        return -1;
    }
    JNIEnv env = 0;
    if ((*vm)->GetEnv((void *)vm, (void **)&env, JNI_VERSION_1_6) != 0 || env == 0) {
        return -2;
    }
    if (env->GetVersion((void *)env) != JNI_VERSION_1_6) {
        return -3;
    }
    if (gate_initial_exec_roundtrip(0x11) != 0x11) {
        return -4;
    }
    if (gate_global_dynamic_roundtrip(0x22) != 0x22) {
        return -5;
    }
    if (gate_canary() != 3) {
        return -6;
    }
    return JNI_VERSION_1_6;
}
