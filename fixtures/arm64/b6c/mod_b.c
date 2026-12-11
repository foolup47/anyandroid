// Rung B6 fixture, third slice, module B: a second module with its own `__thread` variable, compiled on its own
// and given its own module id. Two modules are what makes the module part of the lookup observable: a resolver
// that ignored which module it was asked about would put both variables in one block.

__thread long tls_b;

long probe_b(long seed) {
    tls_b = seed;
    return tls_b + 2;
}

__asm__("stop_b:\n"
        "    b stop_b\n");
