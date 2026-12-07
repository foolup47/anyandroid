/* The variadic fixture (docs/DECISIONS.md entry 97): calls whose arguments exercise every path through the
 * register save area, and whose expected output is written here rather than computed.
 *
 * Four cases, and each one is a property of the forwarding rather than of the format:
 *   - more integer arguments than the six registers, so the rest come from the overflow area;
 *   - nine doubles, so the eight vector registers are used and the ninth comes from the overflow area;
 *   - a string, a pointer and a width taken from an argument, so the list is walked out of order;
 *   - one call whose expected bytes are a literal in this file, compared against what was produced;
 *   - one call whose output is longer than the forward's first buffer and whose arguments are ints, strings
 *     and doubles, so the list has to be read a second time from the descriptor the stub built.
 *
 * The buffer each call writes is exported, so the probe reads the produced bytes out of the object's own
 * memory and compares them with the expected ones below.
 */

extern int snprintf(char *, unsigned long, const char *, ...);
extern int printf(const char *, ...);
extern int vsnprintf(char *, unsigned long, const char *, void *);

#define WIDTH 4096

char ints_out[WIDTH];
char floats_out[WIDTH];
char mixed_out[WIDTH];
char literal_out[WIDTH];

/* Nine integers: six fit the registers, three come from the overflow area. */
const char ints_expected[] = "1 2 3 4 5 6 7 8 9";

/* Nine doubles: eight fit the vector registers, the ninth comes from the overflow area. */
const char floats_expected[] = "1.500 2.500 3.500 4.500 5.500 6.500 7.500 8.500 9.500";

/* A string, a pointer and a width taken from an argument. The pointer's value is the buffer's own address,
 * so it is checked by the probe as a shape rather than a literal. */
const char mixed_expected[] = "name=shim width=7  42";

/* The literal case: what this file says it should be. */
const char literal_expected[] = "literal: 0x2a 42";

long ints_case(void) {
  return snprintf(ints_out, WIDTH, "%d %d %d %d %d %d %d %d %d", 1, 2, 3, 4, 5, 6, 7, 8, 9);
}

long floats_case(void) {
  return snprintf(floats_out, WIDTH, "%.3f %.3f %.3f %.3f %.3f %.3f %.3f %.3f %.3f", 1.5, 2.5, 3.5,
                  4.5, 5.5, 6.5, 7.5, 8.5, 9.5);
}

long mixed_case(void) {
  const char *name = "shim";
  int width = 7;
  int value = 42;
  return snprintf(mixed_out, WIDTH, "name=%s width=%d %*d", name, width, 3, value);
}

extern int __android_log_print(int, const char *, const char *, ...);

/* The log call: formatted through the same path and written where this project's log already goes. */
long log_case(void) {
  return __android_log_print(4, "shim", "log: %d %s %.2f", 7, "ok", 1.25);
}

long literal_case(void) {
  int value = 42;
  return snprintf(literal_out, WIDTH, "literal: 0x%x %d", 0x2a, value);
}

/* A line longer than the forward's first buffer (512 bytes), with arguments of three kinds: ints, strings and
 * doubles. The first pass ends because the buffer is too small, so the forward formats again, and the second
 * pass reads the list from the descriptor the stub built rather than from where the first pass left it. If
 * the descriptor is not copied per attempt, this case reads whatever the first pass left behind and the
 * produced bytes stop matching the literal below. */
#define TRIPLE "%d/%s/%.2f;"
#define TRIPLES_10 TRIPLE TRIPLE TRIPLE TRIPLE TRIPLE TRIPLE TRIPLE TRIPLE TRIPLE TRIPLE
#define TRIPLES_80 \
  TRIPLES_10 TRIPLES_10 TRIPLES_10 TRIPLES_10 TRIPLES_10 TRIPLES_10 TRIPLES_10 TRIPLES_10
#define ARGS_10                                                                       \
  1, "a", 1.50, 2, "b", 2.50, 3, "c", 3.50, 4, "d", 4.50, 5, "e", 5.50, 6, "f", 6.50, \
      7, "g", 7.50, 8, "h", 8.50, 9, "i", 9.50, 10, "j", 10.50
#define CHUNK                                                                     \
  "1/a/1.50;2/b/2.50;3/c/3.50;4/d/4.50;5/e/5.50;6/f/6.50;7/g/7.50;8/h/8.50;9/i/9.50;" \
  "10/j/10.50;"
const char long_args_expected[] = CHUNK CHUNK CHUNK CHUNK CHUNK CHUNK CHUNK CHUNK;

long long_args_case(void) {
  return printf(TRIPLES_80, ARGS_10, ARGS_10, ARGS_10, ARGS_10, ARGS_10, ARGS_10, ARGS_10, ARGS_10);
}
