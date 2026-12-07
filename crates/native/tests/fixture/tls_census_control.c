/* The control object the relocation census is proved against (docs/DECISIONS.md entry 110).
 *
 * One thread-local variable and two functions that reach it, so every TLS access model has something to
 * emit. scripts/tls-census.sh builds this file three times, once per model, and each build has to be
 * counted into the bucket that model predicts: a counter that is blind prints a plausible zero, and a
 * zero is the answer that would read as "the guest never touches %fs". Nothing loads these objects; they
 * exist to be read by the counter, and `main` is here for the local-exec build, which cannot be a shared
 * object because its offset is a link-time constant.
 */
__thread int tls_counter;

int tls_bump(void) {
    tls_counter += 1;
    return tls_counter;
}

int *tls_addr(void) {
    return &tls_counter;
}

int main(void) {
    return tls_bump() > 0 ? 0 : 1;
}
