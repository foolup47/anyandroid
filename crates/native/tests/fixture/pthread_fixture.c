/* The pthread fixture (docs/DECISIONS.md entry 96): Bionic's pthread layouts, declared here by hand, and a
 * canary after each one.
 *
 * The point of declaring them by hand is that this file is compiled with the host's headers: its own
 * pthread_mutex_t is glibc's, so using it would prove nothing about Bionic's layout. These are the sizes
 * Bionic's bits/pthread_types.h gives at android-14.0.0_r1 - a mutex is int32_t __private[10], 40 bytes -
 * and the canary immediately after the mutex is what catches a shim that writes past the object's bytes.
 *
 * The numbers this file returns are its own: the mutex calls' return codes, the canary, the start routine's
 * return value plus one, the once counter, and the tag a key destructor wrote when a thread finished.
 */

typedef struct {
  int __private[10];
} bionic_mutex_t; /* 40 bytes */

typedef struct {
  unsigned int flags;
  void *stack_base;
  unsigned long stack_size;
  unsigned long guard_size;
  int sched_policy;
  int sched_priority;
  char __reserved[16];
} bionic_attr_t; /* 56 bytes */

typedef int bionic_key_t;
typedef int bionic_once_t;
typedef long bionic_thread_t;

extern int pthread_mutex_init(bionic_mutex_t *, const long *);
extern int pthread_mutex_lock(bionic_mutex_t *);
extern int pthread_mutex_unlock(bionic_mutex_t *);
extern int pthread_mutex_destroy(bionic_mutex_t *);
extern int pthread_create(bionic_thread_t *, const bionic_attr_t *, void *(*)(void *), void *);
extern int pthread_join(bionic_thread_t, void **);
extern long pthread_self(void);
extern int pthread_key_create(bionic_key_t *, void (*)(void *));
extern int pthread_setspecific(bionic_key_t, const void *);
extern int pthread_once(bionic_once_t *, void (*)(void));

#define CANARY 0x5151515151515151UL

/* The mutex, and the canary immediately after it. Nothing but the shim writes the mutex's bytes. */
struct guarded_mutex {
  bionic_mutex_t mutex;
  unsigned long canary;
};

static struct guarded_mutex g_guarded = {{0}, CANARY};
static bionic_once_t g_once = 0; /* PTHREAD_ONCE_INIT */
static int g_once_count;
static bionic_key_t g_key;
static unsigned long g_key_tag;

static void once_routine(void) { g_once_count++; }
static void key_destructor(void *value) { g_key_tag = (unsigned long)value; }

static void *thread_body(void *arg) { return (void *)((unsigned long)arg + 1); }

static void *key_thread(void *arg) {
  (void)arg;
  pthread_setspecific(g_key, (void *)0xbeef);
  return (void *)0;
}

/* Init, lock, unlock, destroy: the four return codes, summed, so zero means all four were zero. */
long mutex_roundtrip(void) {
  int r = 0;
  r += pthread_mutex_init(&g_guarded.mutex, (const long *)0);
  r += pthread_mutex_lock(&g_guarded.mutex);
  r += pthread_mutex_unlock(&g_guarded.mutex);
  r += pthread_mutex_destroy(&g_guarded.mutex);
  return r;
}

/* What the bytes after Bionic's 40 still hold. */
unsigned long mutex_canary(void) { return g_guarded.canary; }

/* What this file thinks a Bionic mutex is. */
long mutex_size(void) { return (long)sizeof(bionic_mutex_t); }

/* A thread started through the shim, whose return value has to come back through join. 0x5eed + 1. */
long thread_roundtrip(void) {
  bionic_thread_t t = 0;
  void *retval = 0;
  int r = pthread_create(&t, (const bionic_attr_t *)0, thread_body, (void *)0x5eed);
  r += pthread_join(t, &retval);
  return (long)(unsigned long)retval + r;
}

/* The handle the shim answers with, and that it is stable. Zero if it is not. */
long self_stable(void) {
  long a = pthread_self();
  long b = pthread_self();
  return a == b ? a : 0;
}

/* The once routine runs once, however many times it is asked. */
long once_twice(void) {
  pthread_once(&g_once, once_routine);
  pthread_once(&g_once, once_routine);
  return (long)g_once_count;
}

/* A key's value, set in a thread, and the tag its destructor wrote when that thread finished. */
long key_roundtrip(void) {
  pthread_key_create(&g_key, key_destructor);
  bionic_thread_t t = 0;
  void *retval = 0;
  int r = pthread_create(&t, (const bionic_attr_t *)0, key_thread, (void *)0);
  r += pthread_join(t, &retval);
  return r == 0 ? (long)g_key_tag : -r;
}
