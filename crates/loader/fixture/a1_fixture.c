/* The object A1's acceptance lines are measured on (docs/PLAN-M6.md's A1, docs/DECISIONS.md entry 121).
 *
 * Built by scripts/loader-fixture.sh, never committed: it is an ELF64 x86_64 shared object and the machine that
 * builds it is whatever `cc` is on the runner. Three things in it are deliberate.
 *
 * The data layout is known: four words at fixed values, so a load that lands at the wrong bias reads something
 * else rather than reading nothing.
 *
 * The constructors record their order in a second array instead of printing, because a shared object built
 * with -nostdlib has no stdio to print with. The probe reads the array back after it has called the entries.
 *
 * a1_value is positional, not additive: the constructors running in the declared order give 0xa1d00102, the
 * other order gives 0xa1d00201, and a skipped constructor leaves a zero in one of the two places. A function
 * that returned a constant would pass with both constructors skipped.
 */
typedef unsigned long u64;

/* Known data layout. */
u64 a1_data[4] = {0x5aa1c0deUL, 0x11223344UL, 0x55667788UL, 0x99aabbccUL};

/* What the constructors did, in the order they did it. 0 means "did not run". */
u64 a1_order[2] = {0, 0};

static void a1_first(void) { a1_order[0] = 1; }
static void a1_second(void) { a1_order[1] = 2; }

/* Two entries in .init_array, in this order, so a loader that runs them backwards or skips one is caught by the
 * value a1_value returns rather than by a count. */
__attribute__((section(".init_array"), used)) static void (*const a1_ctor_first)(void) = a1_first;
__attribute__((section(".init_array"), used)) static void (*const a1_ctor_second)(void) = a1_second;

u64 a1_value(void) { return 0xa1d00000UL + a1_order[0] * 256UL + a1_order[1]; }

u64 *a1_data_at(void) { return a1_data; }

u64 *a1_order_at(void) { return a1_order; }
