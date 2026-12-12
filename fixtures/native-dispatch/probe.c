/* The C side of the native dispatch fixture: exactly one exported symbol, and an answer derived from the
 * two arguments so a stub returning a constant cannot pass.
 *
 * The name is standard JNI mangling of anyandroid.fixture.NativeProbe.probeAdd, with no underscores in the
 * package, class or method, so there is one correct spelling and no escaping.
 */
int Java_anyandroid_fixture_NativeProbe_probeAdd(void *env, void *clazz, int a, int b) {
    (void)env;
    (void)clazz;
    return a * 3 + b + 1;
}
