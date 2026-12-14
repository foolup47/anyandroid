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

typedef jclass (*find_class_t)(JNIEnv *, const char *);
typedef jmethodID (*get_static_method_id_t)(JNIEnv *, jclass, const char *, const char *);
typedef jstring (*new_string_t)(JNIEnv *, const unsigned short *, int);
typedef void (*call_static_void_t)(JNIEnv *, jclass, jmethodID, ...);
typedef int (*throw_new_t)(JNIEnv *, jclass, const char *);
typedef unsigned char (*exception_check_t)(JNIEnv *);
typedef void (*exception_clear_t)(JNIEnv *);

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

/* The library's start-up entry point: ask the VM for the environment, then call back into Java through it. */
int JNI_OnLoad(JavaVM *vm, void *reserved) {
  (void)reserved;
  void *env = 0;
  int (*get_env)(JavaVM *, void **, int) = (int (*)(JavaVM *, void **, int))ENTRY_VM(vm, 6);
  if (get_env(vm, &env, 0x10006) != 0 || env == 0) return -1;
  /* `env` now holds the JNIEnv * itself, which is what a native method is handed: the extra level of `&env` here made
   * the guest index the environment pointer as if it were the table and the run died before its first call. */
  guest_callback((JNIEnv *)env);
  return 0x10006;
}
