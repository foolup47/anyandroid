/* A shared object whose PLT slot names a symbol nothing in the object defines (docs/DECISIONS.md entry 320).
 *
 * Why: the loader binds eagerly, so a symbol nothing provides fails at load rather than at the first call. That is a
 * divergence a guest can observe, and this fixture is what makes it measurable instead of described: the row loads this
 * object with a resolver that answers nothing and prints where the failure lands, then with a resolver that answers and
 * prints what the call returns.
 *
 * Built with -nostdlib and no headers, so the object is freestanding and the only thing it imports is a1_absent. */
extern int a1_absent(int value);

int a1_call_absent(int value) {
    return a1_absent(value) + 1;
}
