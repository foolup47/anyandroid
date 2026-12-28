/* A guest of our own: a shared object whose JNI_OnLoad and whose exported function call back into Java through the
 * environment they are handed. It exists because the released Dolphin object never reaches a static call from any
 * export (docs/DECISIONS.md entry 395), so a call back into Java cannot be observed through it; this file is the guest
 * that does reach one, and it is a fixture, not evidence about any real application.
 *
 * It links against nothing: no libc, no imports at all, so the loader has nothing to bind and the only thing under test
 * is the call path. Every JNI entry is reached through the table the environment hands over.
 *
 * Build: cc -shared -fPIC -nostdlib -o guest.so guest.c
 */
typedef void *jobject;
typedef void *jclass;
typedef void *jmethodID;
typedef void *jstring;
typedef const void **JNIEnv; /* env points at a word holding the function table's address */
typedef const void **JavaVM;

#define ENTRY(env, index) (((const void **)(*(env)))[index])
#define ENTRY_VM(vm, index) (((const void **)(*(vm)))[index])

/* The table entries this guest calls, by index in the JNI 1.6 interface. */
#define FIND_CLASS 6
#define GET_STATIC_METHOD_ID 113
#define NEW_STRING 163
#define CALL_STATIC_VOID 141
#define THROW_NEW 14
#define EXCEPTION_CHECK 228
#define EXCEPTION_CLEAR 17
#define NEW_LOCAL_REF 25
#define DELETE_LOCAL_REF 23
#define IS_SAME_OBJECT 24
#define NEW_GLOBAL_REF 21
/* JavaVM interface indices: 4 is AttachCurrentThread. */
#define ATTACH_CURRENT_THREAD 4

typedef jclass (*find_class_t)(JNIEnv *, const char *);
typedef jmethodID (*get_static_method_id_t)(JNIEnv *, jclass, const char *, const char *);
typedef jstring (*new_string_t)(JNIEnv *, const unsigned short *, int);
typedef void (*call_static_void_t)(JNIEnv *, jclass, jmethodID, ...);
typedef int (*throw_new_t)(JNIEnv *, jclass, const char *);
typedef unsigned char (*exception_check_t)(JNIEnv *);
typedef void (*exception_clear_t)(JNIEnv *);
typedef jobject (*new_local_ref_t)(JNIEnv *, jobject);
typedef void (*delete_local_ref_t)(JNIEnv *, jobject);
typedef unsigned char (*is_same_object_t)(JNIEnv *, jobject, jobject);
typedef jobject (*new_global_ref_t)(JNIEnv *, jobject);

static const unsigned short MESSAGE[] = {'c', 'a', 'l', 'l', 'e', 'd'};

/* The call back into Java: find a class, find a static method on it, make a string, and call the method with the
 * string and a boolean. Answers 0 when every step was made, and the index of the step that was not otherwise. */
int guest_callback(JNIEnv *env) {
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  get_static_method_id_t get_method = (get_static_method_id_t)ENTRY(env, GET_STATIC_METHOD_ID);
  new_string_t make_string = (new_string_t)ENTRY(env, NEW_STRING);
  call_static_void_t call = (call_static_void_t)ENTRY(env, CALL_STATIC_VOID);

  jclass cls = find_class(env, "anyandroid/Fixture");
  if (cls == 0) return 1;
  jmethodID method = get_method(env, cls, "displayToastMsg", "(Ljava/lang/String;Z)V");
  if (method == 0) return 2;
  jstring text = make_string(env, MESSAGE, 6);
  if (text == 0) return 3;
  call(env, cls, method, text, 1);
  return 0;
}

/* An exported entry point, in the shape a native method has. */
int Java_anyandroid_fixture_Guest_call(JNIEnv *env, jclass ignored) {
  (void)ignored;
  return guest_callback(env);
}

/* The failure side: the same call with a signature the argument does not match. The environment decodes `(I)V` and is
 * handed a string where an int belongs, and it must refuse rather than read the reference as an integer. */
int Java_anyandroid_fixture_Guest_mismatch(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  get_static_method_id_t get_method = (get_static_method_id_t)ENTRY(env, GET_STATIC_METHOD_ID);
  new_string_t make_string = (new_string_t)ENTRY(env, NEW_STRING);
  call_static_void_t call = (call_static_void_t)ENTRY(env, CALL_STATIC_VOID);
  jclass cls = find_class(env, "anyandroid/Fixture");
  jmethodID method = get_method(env, cls, "count", "(Ljava/lang/String;I)V");
  jstring text = make_string(env, MESSAGE, 6);
  /* Two words, and the second one is a string where the signature declares an int. */
  call(env, cls, method, text, text);
  return 0;
}

/* Raise an exception through ThrowNew and then call an entry outside the specification's safe set, which must be refused
 * before it runs. */
int Java_anyandroid_fixture_Guest_raise(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  throw_new_t throw_new = (throw_new_t)ENTRY(env, THROW_NEW);
  jclass cls = find_class(env, "anyandroid/Fixture");
  if (throw_new(env, cls, "raised by the guest") != 0) return 1;
  /* Outside the safe set, with an exception pending: the environment must refuse this call. */
  find_class(env, "anyandroid/Fixture");
  return 0;
}

/* Raise, see the pending exception, clear it, and carry on: the call after the clear must be delivered. */
int Java_anyandroid_fixture_Guest_raise_clear(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  throw_new_t throw_new = (throw_new_t)ENTRY(env, THROW_NEW);
  exception_check_t check = (exception_check_t)ENTRY(env, EXCEPTION_CHECK);
  exception_clear_t clear = (exception_clear_t)ENTRY(env, EXCEPTION_CLEAR);
  jclass cls = find_class(env, "anyandroid/Fixture");
  if (throw_new(env, cls, "raised then cleared") != 0) return 1;
  if (check(env) == 0) return 2;
  clear(env);
  if (check(env) != 0) return 3;
  return guest_callback(env);
}

/* Free a local reference correctly: a second local naming the same class is made and deleted, and the reference
 * FindClass issued is deleted too. The call answers 0, and what the environment holds afterwards is the harness's
 * count rather than this file's word for it (docs/DECISIONS.md entry 775). */
int Java_anyandroid_fixture_Guest_free(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  new_local_ref_t new_local = (new_local_ref_t)ENTRY(env, NEW_LOCAL_REF);
  delete_local_ref_t delete_local = (delete_local_ref_t)ENTRY(env, DELETE_LOCAL_REF);
  jclass cls = find_class(env, "anyandroid/Fixture");
  if (cls == 0) return 1;
  jobject copy = new_local(env, cls);
  if (copy == 0) return 2;
  delete_local(env, copy);
  delete_local(env, cls);
  return 0;
}

/* Use a local reference after freeing it: the environment must refuse the use rather than answer it, and the process
 * stops there. This is the half the interface leaves undefined, so the refusal is this environment's own decision and
 * the row asserts it by name (docs/DECISIONS.md entry 775). */
int Java_anyandroid_fixture_Guest_freed_use(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  delete_local_ref_t delete_local = (delete_local_ref_t)ENTRY(env, DELETE_LOCAL_REF);
  new_global_ref_t new_global = (new_global_ref_t)ENTRY(env, NEW_GLOBAL_REF);
  jclass cls = find_class(env, "anyandroid/Fixture");
  if (cls == 0) return 1;
  delete_local(env, cls);
  /* Promoting a local that was deleted: the environment must refuse rather than answer a global for a handle whose
   * reference is gone. IsSameObject would not do here: its NULL argument short-circuits before the dead handle is
   * resolved, so the refusal has to come from an entry that resolves the argument itself. */
  new_global(env, cls);
  return 0;
}

/* The VM the guest was handed, kept because a thread the guest creates has to attach through it (docs/DECISIONS.md entry
 * 792). */
static JavaVM *saved_vm = 0;

/* pthread_create and pthread_join come from the shim the loader binds this object against, not from a C library: this
 * object links against nothing. */
extern int pthread_create(void **thread, const void *attr, void *(*start)(void *), void *arg);
extern int pthread_join(void *thread, void **retval);

/* What the guest's own thread runs: attach through the VM, call back into Java through the environment the attach
 * answered, and answer 0 when the call completed. */
static void *thread_body(void *arg) {
  (void)arg;
  void *env = 0;
  if (saved_vm == 0) return (void *)9;
  int (*attach)(JavaVM *, void **, void *) =
      (int (*)(JavaVM *, void **, void *))ENTRY_VM(saved_vm, ATTACH_CURRENT_THREAD);
  if (attach(saved_vm, &env, 0) != 0 || env == 0) return (void *)1;
  int rc = guest_callback((JNIEnv *)env);
  return (void *)(long)rc;
}

/* Create the thread and answer what it answered: 0 means a thread this guest made attached and called back into Java. */
int Java_anyandroid_fixture_Guest_thread(JNIEnv *env, jclass ignored) {
  (void)env;
  (void)ignored;
  void *thread = 0;
  void *retval = 0;
  if (pthread_create(&thread, 0, thread_body, 0) != 0) return 1;
  if (pthread_join(thread, &retval) != 0) return 2;
  return (int)(long)retval;
}

/* The global reference across threads (docs/DECISIONS.md entry 829): a global issued on the loading thread and used on
 * the thread the guest creates, and a global issued on that thread and used back here. Each use resolves the handle
 * against a class the using thread looked up itself, so a handle the environment had not kept would be refused rather
 * than silently accepted. The answer is 0 only when both uses resolved. */
static jobject loading_global = 0;
static jobject guest_global = 0;

static void *global_body(void *arg) {
  (void)arg;
  void *env = 0;
  if (saved_vm == 0) return (void *)9;
  int (*attach)(JavaVM *, void **, void *) =
      (int (*)(JavaVM *, void **, void *))ENTRY_VM(saved_vm, ATTACH_CURRENT_THREAD);
  if (attach(saved_vm, &env, 0) != 0 || env == 0) return (void *)1;
  find_class_t find_class = (find_class_t)ENTRY((JNIEnv *)env, FIND_CLASS);
  new_global_ref_t new_global = (new_global_ref_t)ENTRY((JNIEnv *)env, NEW_GLOBAL_REF);
  is_same_object_t same = (is_same_object_t)ENTRY((JNIEnv *)env, IS_SAME_OBJECT);
  jclass mine = find_class((JNIEnv *)env, "anyandroid/Fixture");
  if (mine == 0) return (void *)2;
  /* The loading thread's global, resolved on this thread. */
  if (!same((JNIEnv *)env, loading_global, mine)) return (void *)3;
  /* A global this thread issues, for the loading thread to resolve. */
  guest_global = new_global((JNIEnv *)env, mine);
  if (guest_global == 0) return (void *)4;
  return (void *)0;
}

int Java_anyandroid_fixture_Guest_global_across(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  new_global_ref_t new_global = (new_global_ref_t)ENTRY(env, NEW_GLOBAL_REF);
  is_same_object_t same = (is_same_object_t)ENTRY(env, IS_SAME_OBJECT);
  jclass cls = find_class(env, "anyandroid/Fixture");
  if (cls == 0) return 1;
  loading_global = new_global(env, cls);
  if (loading_global == 0) return 2;
  void *thread = 0;
  void *retval = 0;
  if (pthread_create(&thread, 0, global_body, 0) != 0) return 5;
  if (pthread_join(thread, &retval) != 0) return 6;
  if ((long)retval != 0) return 7;
  /* The guest thread's global, resolved here. */
  if (!same(env, guest_global, cls)) return 8;
  return 0;
}

/* The negative case: a local reference this thread issued, used on the thread the guest created. The argument is the
 * reference itself, so the thread's environment is handed a name from another environment and must refuse it rather
 * than resolve whatever it holds at that index. */
static void *foreign_body(void *arg) {
  void *env = 0;
  if (saved_vm == 0) return (void *)9;
  int (*attach)(JavaVM *, void **, void *) =
      (int (*)(JavaVM *, void **, void *))ENTRY_VM(saved_vm, ATTACH_CURRENT_THREAD);
  if (attach(saved_vm, &env, 0) != 0 || env == 0) return (void *)1;
  /* This thread issues a reference of its own first, so the index the other environment used is one this environment
   * also has: a name from another environment must still be refused. */
  find_class_t find_class = (find_class_t)ENTRY((JNIEnv *)env, FIND_CLASS);
  jclass mine = find_class((JNIEnv *)env, "anyandroid/Fixture");
  if (mine == 0) return (void *)2;
  new_global_ref_t new_global = (new_global_ref_t)ENTRY((JNIEnv *)env, NEW_GLOBAL_REF);
  new_global((JNIEnv *)env, (jobject)(unsigned long)arg);
  return (void *)0;
}

int Java_anyandroid_fixture_Guest_foreign_local(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  void *thread = 0;
  void *retval = 0;
  jclass cls = find_class(env, "anyandroid/Fixture");
  if (cls == 0) return 1;
  if (pthread_create(&thread, 0, foreign_body, (void *)(unsigned long)cls) != 0) return 2;
  if (pthread_join(thread, &retval) != 0) return 3;
  return 0;
}

/* The library's start-up entry point: ask the VM for the environment, then call back into Java through it. */
int JNI_OnLoad(JavaVM *vm, void *reserved) {
  (void)reserved;
  saved_vm = vm;
  void *env = 0;
  int (*get_env)(JavaVM *, void **, int) = (int (*)(JavaVM *, void **, int))ENTRY_VM(vm, 6);
  if (get_env(vm, &env, 0x10006) != 0 || env == 0) return -1;
  /* `env` now holds the JNIEnv * itself, which is what a native method is handed: the extra level of `&env` here made
   * the guest index the environment pointer as if it were the table and the run died before its first call. */
  guest_callback((JNIEnv *)env);
  return 0x10006;
}
