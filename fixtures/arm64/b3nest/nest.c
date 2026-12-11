/* A self-contained fixture for frame capture: nested local calls, nothing outside this translation unit.
 *
 * Every function is noinline so the calls really nest, and none of them calls a library routine or touches a
 * global, so the emulator can run the whole chain without resolving an import and without a relocation against a
 * data section. The arithmetic is what keeps the calls live: each level's result is used by the level above.
 */
__attribute__((noinline)) static int level3(int a)
{
    return a * 3 + 1;
}

__attribute__((noinline)) static int level2(int a)
{
    return level3(a + 1) + 2;
}

__attribute__((noinline)) static int level1(int a)
{
    return level2(a + 2) + 3;
}

__attribute__((noinline)) int nest_entry(int a)
{
    return level1(a + 4);
}
