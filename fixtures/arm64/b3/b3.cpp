// B3 fixture object: a C++ shared object whose exception crosses guest frames.
// Nothing here talks to a host: the throw, the frames it unwinds through, the
// landing pad and the cleanup are all inside this object.

struct Payload { int code; double weight; };

struct Guard {
    int *log;
    int  tag;
    explicit Guard(int *l, int t) : log(l), tag(t) {}
    ~Guard() { *log = *log * 10 + tag; }   // runs while the stack unwinds
};

static int inner(int n, int *log) {
    Guard g(log, 3);
    if (n > 0) throw Payload{n, 1.5};
    return -1;
}

static int middle(int n, int *log) {
    Guard g(log, 2);
    return inner(n, log);
}

extern "C" int b3_catch(int n, int *log) {
    Guard g(log, 1);
    try {
        return middle(n, log);
    } catch (const Payload &p) {
        return p.code * 100 + (int)(p.weight * 10.0);
    }
}

extern "C" int b3_rethrow(int n, int *log) {
    try {
        try {
            return middle(n, log);
        } catch (const Payload &p) {
            throw;
        }
    } catch (const Payload &p) {
        return p.code + 7;
    }
}
