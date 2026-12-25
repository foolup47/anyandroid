/* A guest whose export raises an exception and returns, so that a Java method which called it can catch it.
 *
 * It exists because the guest in fixtures/jni-guest/guest.c raises into an environment that records, not one that runs:
 * there the pending exception is something the guest checks and clears. Here the question is the other side of the
 * crossing - whether an exception raised in native code reaches Java, which is a try block and a catch in a DEX method
 * that called the native. It is a fixture, and it says nothing about any released application.
 *
 * It links against nothing: no libc, no imports at all, so the loader has nothing to bind and the only thing under test is
 * the call path. Every JNI entry is reached through the table the environment hands over.
 *
 * Build: cc -shared -fPIC -nostdlib -o catch.so catch.c
 */
typedef void *jobject;
typedef void *jclass;
typedef void *jmethodID;
typedef void *jstring;
typedef const void **JNIEnv; /* env points at a word holding the function table's address */

#define ENTRY(env, index) (((const void **)(*(env)))[index])

/* The table entries this guest calls, by index in the JNI 1.6 interface. */
#define FIND_CLASS 6
#define GET_STATIC_METHOD_ID 113
#define NEW_STRING 163
#define CALL_STATIC_VOID 141
#define THROW_NEW 14
#define EXCEPTION_OCCURRED 15
#define EXCEPTION_CHECK 228
#define EXCEPTION_CLEAR 17

typedef jclass (*find_class_t)(JNIEnv *, const char *);
typedef void *(*get_static_method_id_t)(JNIEnv *, jclass, const char *, const char *);
typedef void (*call_static_void_t)(JNIEnv *, jclass, void *, ...);
typedef jstring (*new_string_t)(JNIEnv *, const unsigned short *, int);
typedef int (*throw_new_t)(JNIEnv *, jclass, const char *);
typedef unsigned char (*exception_check_t)(JNIEnv *);
typedef void (*exception_clear_t)(JNIEnv *);
typedef void *(*exception_occurred_t)(JNIEnv *);

/* Raise a RuntimeException and return. Answers 0 when the raise was made, and the index of the step that was not
 * otherwise: 1 when the class could not be resolved, 2 when ThrowNew refused. A caller that reads the answer instead of
 * the exception learns which step failed, and a caller that catches learns nothing at all, which is the point. */
int Java_anyandroid_fixture_Catcher_raise(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  get_static_method_id_t get_method = (get_static_method_id_t)ENTRY(env, GET_STATIC_METHOD_ID);
  call_static_void_t call = (call_static_void_t)ENTRY(env, CALL_STATIC_VOID);
  throw_new_t throw_new = (throw_new_t)ENTRY(env, THROW_NEW);

  /* A call back into Java that calls a second native, before the raise: the environment this native is holding has to keep
   * answering while a second native is running inside it, which is the re-entry the adapter's pointer is about. The Java
   * side prints `reentered` from inside that call, so a run says whether it happened. */
  new_string_t make_string = (new_string_t)ENTRY(env, NEW_STRING);
  static const unsigned short GO[] = {'g', 'o'};
  jclass self = find_class(env, "anyandroid/fixture/Catcher");
  if (self == 0) return 1;
  jmethodID reenter = get_method(env, self, "reenter", "(Ljava/lang/String;I)V");
  if (reenter == 0) return 2;
  jstring go = make_string(env, GO, 2);
  if (go == 0) return 3;
  call(env, self, reenter, go, 1);

  jclass cls = find_class(env, "java/lang/RuntimeException");
  if (cls == 0) return 4;
  if (throw_new(env, cls, "raised by the native") != 0) return 5;
  return 0;
}

/* Raise, see the exception, clear it, and return: what the guest cleared is not an exception Java should ever see, and
 * the pickup that reads the environment after the call has to agree. Answers 0 when all four steps happened, and 1 to 4
 * name the step that did not. */
int Java_anyandroid_fixture_Catcher_clear(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  throw_new_t throw_new = (throw_new_t)ENTRY(env, THROW_NEW);
  exception_check_t check = (exception_check_t)ENTRY(env, EXCEPTION_CHECK);
  exception_clear_t clear = (exception_clear_t)ENTRY(env, EXCEPTION_CLEAR);
  jclass cls = find_class(env, "java/lang/RuntimeException");
  if (cls == 0) return 1;
  if (throw_new(env, cls, "raised then cleared") != 0) return 2;
  if (check(env) == 0) return 3;
  clear(env);
  if (check(env) != 0) return 4;
  return 0;
}

/* The native the call back into Java reaches. It answers 0 and does nothing else, so what the run measures is the crossing
 * and not this file's arithmetic. */
int Java_anyandroid_fixture_Catcher_second(JNIEnv *env, jclass ignored) {
  (void)env;
  (void)ignored;
  return 0;
}

/* Ask for a class this VM cannot name, and report what the environment did. Answers 0 when the entry answered NULL, the
 * environment has an exception pending, and that exception is there to be had - which is what a native sees on a VM when
 * a class is missing, and what it must not see here is a Class object for a name that does not exist, or the process
 * ending. 1, 2 and 3 name the step that was wrong. */
int Java_anyandroid_fixture_Missing_missing(JNIEnv *env, jclass ignored) {
  (void)ignored;
  find_class_t find_class = (find_class_t)ENTRY(env, FIND_CLASS);
  exception_check_t check = (exception_check_t)ENTRY(env, EXCEPTION_CHECK);
  exception_occurred_t occurred = (exception_occurred_t)ENTRY(env, EXCEPTION_OCCURRED);
  jclass cls = find_class(env, "java/lang/ThisClassDoesNotExist");
  if (cls != 0) return 1;
  if (check(env) == 0) return 2;
  if (occurred(env) == 0) return 3;
  return 0;
}
