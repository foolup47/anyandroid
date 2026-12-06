package java.util.regex;

/**
 * A compiled regular expression.
 *
 * Written from the public API documentation and from behaviour observed on a real JVM, not from
 * OpenJDK source. The engine is a small backtracking virtual machine over a compiled instruction
 * array, which is enough for the patterns real apps use and small enough to read.
 *
 * Supported: literals, '.', character classes with ranges, negation and the \d \D \w \W \s \S
 * shorthand classes, the anchors ^ $ \A \z \Z, capturing and (?:...) groups, alternation,
 * greedy and lazy quantifiers (* + ? {n} {n,} {n,m}, each optionally followed by '?'), the
 * boundary assertions \b and \B, escapes, and the flags CASE_INSENSITIVE, MULTILINE, DOTALL,
 * COMMENTS, LITERAL, UNIX_LINES and UNICODE_CASE (folded like CASE_INSENSITIVE for ASCII).
 *
 * Not supported, and reported as a PatternSyntaxException when the pattern asks for it:
 * backreferences (\1), named groups ((?<name>...) and \k<name>), possessive quantifiers are
 * accepted and treated as greedy, \p{...} property classes, \Q...\E quoting, and the
 * CANON_EQ and UNICODE_CHARACTER_CLASS flags.
 */
public final class Pattern {
    public static final int UNIX_LINES = 0x01;
    public static final int CASE_INSENSITIVE = 0x02;
    public static final int COMMENTS = 0x04;
    public static final int MULTILINE = 0x08;
    public static final int LITERAL = 0x10;
    public static final int DOTALL = 0x20;
    public static final int UNICODE_CASE = 0x40;
    public static final int CANON_EQ = 0x80;
    public static final int UNICODE_CHARACTER_CLASS = 0x100;

    // Instructions are three ints wide: opcode, argument a, argument b.
    static final int OP_MATCH = 0;
    static final int OP_CHAR = 1;
    static final int OP_ANY = 2;
    static final int OP_CLASS = 3;
    static final int OP_SPLIT = 4;
    static final int OP_JMP = 5;
    static final int OP_SAVE = 6;
    static final int OP_BOL = 7;
    static final int OP_EOL = 8;
    static final int OP_BOS = 9;
    static final int OP_EOS = 10;
    static final int OP_EOS_LINE = 11;
    static final int OP_WB = 12;
    static final int OP_NWB = 13;
    static final int OP_BACKREF = 14;
    static final int OP_CUT_START = 15;
    static final int OP_CUT_END = 16;

    // Node kinds for the parsed tree.
    private static final int N_LITERAL = 0;
    private static final int N_ANY = 1;
    private static final int N_CLASS = 2;
    private static final int N_CONCAT = 3;
    private static final int N_ALT = 4;
    private static final int N_GROUP = 5;
    private static final int N_REPEAT = 6;
    private static final int N_BOL = 7;
    private static final int N_EOL = 8;
    private static final int N_BOS = 9;
    private static final int N_EOS = 10;
    private static final int N_EOS_LINE = 11;
    private static final int N_WB = 12;
    private static final int N_NWB = 13;
    private static final int N_EMPTY = 14;
    private static final int N_BACKREF = 15;
    private static final int N_ATOMIC = 16;

    private final String regex;
    private final int flags;
    final int[] prog;
    final int[][] classes;
    final int groupCount;

    private Pattern(String regex, int flags) {
        this.regex = regex;
        this.flags = flags;
        Parser p = new Parser(regex, flags);
        Node root = p.parseAll();
        this.groupCount = p.groups;
        this.classes = p.classTable();
        Emitter e = new Emitter();
        e.emit(Pattern.OP_SAVE, 0, 0);
        e.emitNode(root);
        e.emit(Pattern.OP_SAVE, 1, 0);
        e.emit(Pattern.OP_MATCH, 0, 0);
        this.prog = e.done();
    }

    public static Pattern compile(String regex) {
        return new Pattern(regex, 0);
    }

    public static Pattern compile(String regex, int flags) {
        return new Pattern(regex, flags);
    }

    public Matcher matcher(CharSequence input) {
        return new Matcher(this, input);
    }

    public String pattern() {
        return regex;
    }

    public int flags() {
        return flags;
    }

    public String toString() {
        return regex;
    }

    // ---------------------------------------------------------------- parse tree

    private static final class Node {
        int kind;
        int ch;
        int classIndex;
        Node[] kids;
        Node child;
        int group;
        int min;
        int max;
        boolean greedy;
        int flags;
        int backref;

        Node(int kind) {
            this.kind = kind;
        }
    }

    // ---------------------------------------------------------------- parser

    private static final class Parser {
        private final String src;
        private final int flags;
        private int pos;
        private int groups;
        private int[][] classes = new int[8][];
        private int classCount;
        private int cur;
        private int[] backrefs = new int[4];
        private int backrefCount;

        Parser(String src, int flags) {
            this.src = src;
            this.flags = flags;
            this.cur = flags;
        }

        int[][] classTable() {
            int[][] out = new int[classCount][];
            for (int i = 0; i < classCount; i = i + 1) out[i] = classes[i];
            return out;
        }

        Node parseAll() {
            Node n = parseAlternation();
            if (pos < src.length()) throw error("Unmatched closing ')'", pos);
            for (int i = 0; i < backrefCount; i = i + 1) {
                if (backrefs[i] > groups) {
                    throw error("Backreference to non-existent group", 0);
                }
            }
            return n;
        }

        private PatternSyntaxException error(String desc, int at) {
            return new PatternSyntaxException(desc, src, at);
        }

        private boolean atEnd() {
            return pos >= src.length();
        }

        private char peek() {
            return src.charAt(pos);
        }

        private char next() {
            return src.charAt(pos++);
        }

        /** COMMENTS mode: whitespace and #-to-end-of-line are ignored outside character classes. */
        private void skipIgnorable() {
            if ((cur & COMMENTS) == 0) return;
            while (pos < src.length()) {
                char c = src.charAt(pos);
                if (c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f' || c == 0x0B) {
                    pos = pos + 1;
                } else if (c == '#') {
                    while (pos < src.length() && src.charAt(pos) != '\n') pos = pos + 1;
                } else {
                    return;
                }
            }
        }

        private Node parseAlternation() {
            Node first = parseConcat();
            if (atEnd() || peek() != '|') return first;
            Node alt = new Node(N_ALT);
            Node[] list = new Node[4];
            int n = 0;
            list[n++] = first;
            while (!atEnd() && peek() == '|') {
                pos = pos + 1;
                if (n == list.length) list = growNodes(list);
                list[n++] = parseConcat();
            }
            Node[] kids = new Node[n];
            for (int i = 0; i < n; i = i + 1) kids[i] = list[i];
            alt.kids = kids;
            return alt;
        }

        private static Node[] growNodes(Node[] a) {
            Node[] b = new Node[a.length * 2];
            for (int i = 0; i < a.length; i = i + 1) b[i] = a[i];
            return b;
        }

        private Node parseConcat() {
            Node[] list = new Node[4];
            int n = 0;
            while (true) {
                skipIgnorable();
                if (atEnd()) break;
                char c = peek();
                if (c == '|' || c == ')') break;
                Node atom = parseAtom();
                if (atom == null) continue;
                atom = parseQuantifier(atom);
                if (n == list.length) list = growNodes(list);
                list[n++] = atom;
            }
            if (n == 0) return new Node(N_EMPTY);
            if (n == 1) return list[0];
            Node concat = new Node(N_CONCAT);
            Node[] kids = new Node[n];
            for (int i = 0; i < n; i = i + 1) kids[i] = list[i];
            concat.kids = kids;
            return concat;
        }

        private Node parseQuantifier(Node atom) {
            skipIgnorable();
            if (atEnd()) return atom;
            char c = peek();
            int min;
            int max;
            if (c == '*') {
                pos = pos + 1;
                min = 0;
                max = -1;
            } else if (c == '+') {
                pos = pos + 1;
                min = 1;
                max = -1;
            } else if (c == '?') {
                pos = pos + 1;
                min = 0;
                max = 1;
            } else if (c == '{') {
                int save = pos;
                int[] bounds = parseBounds();
                if (bounds == null) {
                    pos = save;
                    return atom;
                }
                min = bounds[0];
                max = bounds[1];
            } else {
                return atom;
            }
            boolean greedy = true;
            boolean possessive = false;
            if (!atEnd()) {
                char m = peek();
                if (m == '?') {
                    pos = pos + 1;
                    greedy = false;
                } else if (m == '+') {
                    pos = pos + 1;
                    possessive = true;
                }
            }
            Node rep = new Node(N_REPEAT);
            rep.child = atom;
            rep.min = min;
            rep.max = max;
            rep.greedy = greedy;
            if (!possessive) return rep;
            // A possessive repeat is an atomic group around a greedy one: once it has matched, the
            // engine may not backtrack into it.
            rep.greedy = true;
            Node atomic = new Node(N_ATOMIC);
            atomic.child = rep;
            return atomic;
        }

        /** Parses {n}, {n,} or {n,m} at the cursor; returns {min, max} or null when it is not one. */
        private int[] parseBounds() {
            int start = pos;
            if (atEnd() || peek() != '{') return null;
            pos = pos + 1;
            int min = parseNumber();
            if (min < 0) {
                pos = start;
                return null;
            }
            int max = min;
            if (!atEnd() && peek() == ',') {
                pos = pos + 1;
                if (!atEnd() && peek() == '}') {
                    max = -1;
                } else {
                    max = parseNumber();
                    if (max < 0) {
                        pos = start;
                        return null;
                    }
                }
            }
            if (atEnd() || peek() != '}') {
                pos = start;
                return null;
            }
            pos = pos + 1;
            if (max >= 0 && max < min) throw error("Illegal repetition range", start);
            return new int[] {min, max};
        }

        private int parseNumber() {
            int value = 0;
            int digits = 0;
            while (!atEnd()) {
                char c = peek();
                if (c < '0' || c > '9') break;
                value = value * 10 + (c - '0');
                if (value > 100000) value = 100000;
                digits = digits + 1;
                pos = pos + 1;
            }
            return digits == 0 ? -1 : value;
        }

        private Node parseAtom() {
            skipIgnorable();
            char c = peek();
            if (c == '(') return parseGroup();
            if (c == '[') return parseClass();
            if (c == '.') {
                pos = pos + 1;
                return flagged(N_ANY);
            }
            if (c == '^') {
                pos = pos + 1;
                return flagged(N_BOL);
            }
            if (c == '$') {
                pos = pos + 1;
                return flagged(N_EOL);
            }
            if (c == '\\') return parseEscape();
            if (c == '*' || c == '+' || c == '?') throw error("Dangling meta character '" + c + "'", pos);
            if (c == '{') {
                int save = pos;
                if (parseBounds() != null) throw error("Dangling meta character '{'", save);
                pos = save;
            }
            pos = pos + 1;
            Node lit = flagged(N_LITERAL);
            lit.ch = c;
            return lit;
        }

        private Node flagged(int kind) {
            Node n = new Node(kind);
            n.flags = cur;
            return n;
        }

        private Node parseGroup() {
            int start = pos;
            pos = pos + 1;
            int savedFlags = cur;
            boolean capturing = true;
            if (!atEnd() && peek() == '?') {
                pos = pos + 1;
                if (atEnd()) throw error("Unclosed group", start);
                char k = peek();
                if (k == ':') {
                    pos = pos + 1;
                    capturing = false;
                } else if (k == '=' || k == '!') {
                    throw error("lookahead is not implemented in AnyAndroid", start);
                } else if (k == '>') {
                    pos = pos + 1;
                    Node body2 = parseAlternation();
                    if (atEnd() || peek() != ')') throw error("Unclosed group", start);
                    pos = pos + 1;
                    cur = savedFlags;
                    Node atomic = new Node(N_ATOMIC);
                    atomic.child = body2;
                    return atomic;
                } else if (k == '<') {
                    pos = pos + 1;
                    if (atEnd()) throw error("Unclosed group", start);
                    char k2 = peek();
                    if (k2 == '=' || k2 == '!') {
                        throw error("lookbehind is not implemented in AnyAndroid", start);
                    }
                    while (!atEnd() && peek() != '>') pos = pos + 1;
                    if (atEnd()) throw error("Unclosed group", start);
                    pos = pos + 1;
                } else {
                    boolean on = true;
                    int set = 0;
                    int clear = 0;
                    while (!atEnd()) {
                        char f = peek();
                        int bit = 0;
                        if (f == 'i') bit = CASE_INSENSITIVE;
                        else if (f == 'd') bit = UNIX_LINES;
                        else if (f == 'm') bit = MULTILINE;
                        else if (f == 's') bit = DOTALL;
                        else if (f == 'x') bit = COMMENTS;
                        else if (f == 'u') bit = UNICODE_CASE;
                        else if (f == 'U') bit = UNICODE_CHARACTER_CLASS;
                        if (bit != 0) {
                            if (on) set = set | bit;
                            else clear = clear | bit;
                            pos = pos + 1;
                            continue;
                        }
                        if (f == '-') {
                            on = false;
                            pos = pos + 1;
                            continue;
                        }
                        break;
                    }
                    cur = (cur | set) & ~clear;
                    if (atEnd()) throw error("Unclosed group", start);
                    if (peek() == ')') {
                        pos = pos + 1;
                        return new Node(N_EMPTY);
                    }
                    if (peek() != ':') throw error("Unknown inline modifier", pos);
                    pos = pos + 1;
                    capturing = false;
                }
            }
            int index = 0;
            if (capturing) {
                groups = groups + 1;
                index = groups;
            }
            Node body = parseAlternation();
            if (atEnd() || peek() != ')') throw error("Unclosed group", start);
            pos = pos + 1;
            cur = savedFlags;
            if (!capturing) return body;
            Node g = new Node(N_GROUP);
            g.group = index;
            g.child = body;
            return g;
        }

        private Node parseClass() {
            int start = pos;
            pos = pos + 1;
            boolean negated = false;
            if (!atEnd() && peek() == '^') {
                negated = true;
                pos = pos + 1;
            }
            int[] ranges = new int[8];
            int n = 0;
            boolean first = true;
            while (true) {
                if (atEnd()) throw error("Unclosed character class", start);
                char c = peek();
                if (c == ']' && !first) {
                    pos = pos + 1;
                    break;
                }
                first = false;
                if (c == '&' && pos + 1 < src.length() && src.charAt(pos + 1) == '&') {
                    throw error("character class intersection is not implemented in AnyAndroid", pos);
                }
                int lo;
                int hi;
                if (c == '\\') {
                    int[] shorthand = shorthandRanges();
                    if (shorthand != null) {
                        for (int i = 0; i < shorthand.length; i = i + 2) {
                            ranges = addRange(ranges, n, shorthand[i], shorthand[i + 1]);
                            n = n + 2;
                        }
                        continue;
                    }
                    lo = parseClassEscape();
                    hi = lo;
                } else {
                    pos = pos + 1;
                    lo = c;
                    hi = c;
                }
                if (!atEnd() && peek() == '-' && pos + 1 < src.length() && src.charAt(pos + 1) != ']') {
                    pos = pos + 1;
                    if (peek() == '\\') {
                        if (shorthandRanges() != null) throw error("Illegal character range", pos);
                        hi = parseClassEscape();
                    } else {
                        hi = peek();
                        pos = pos + 1;
                    }
                    if (hi < lo) throw error("Illegal character range", pos);
                }
                ranges = addRange(ranges, n, lo, hi);
                n = n + 2;
            }
            int[] entry = new int[n + 1];
            entry[0] = negated ? 1 : 0;
            for (int i = 0; i < n; i = i + 1) entry[i + 1] = ranges[i];
            return classNode(entry);
        }

        private static int[] addRange(int[] a, int n, int lo, int hi) {
            int[] out = a;
            if (n + 2 > a.length) {
                out = new int[a.length * 2];
                for (int i = 0; i < a.length; i = i + 1) out[i] = a[i];
            }
            out[n] = lo;
            out[n + 1] = hi;
            return out;
        }

        private Node classNode(int[] entry) {
            if (classCount == classes.length) {
                int[][] bigger = new int[classes.length * 2][];
                for (int i = 0; i < classes.length; i = i + 1) bigger[i] = classes[i];
                classes = bigger;
            }
            classes[classCount] = entry;
            Node node = new Node(N_CLASS);
            node.flags = cur;
            node.classIndex = classCount;
            classCount = classCount + 1;
            return node;
        }

        /** Reads \\d, \\w or \\s at the cursor and returns its ranges as lo/hi pairs, or null. */
        private int[] shorthandRanges() {
            if (atEnd() || peek() != '\\' || pos + 1 >= src.length()) return null;
            char c = src.charAt(pos + 1);
            if (c != 'd' && c != 'w' && c != 's') return null;
            int[] base = baseRanges(c);
            pos = pos + 2;
            return base;
        }

        /** Ranges for d/w/s and their negated forms D/W/S, or null. */
        private static int[] baseRanges(char c) {
            if (c == 'd' || c == 'D') return new int[] {'0', '9'};
            if (c == 'w' || c == 'W') return new int[] {'a', 'z', 'A', 'Z', '0', '9', '_', '_'};
            if (c == 's' || c == 'S') {
                return new int[] {' ', ' ', '\t', '\t', '\n', '\n', 0x0B, 0x0B, '\f', '\f', '\r', '\r'};
            }
            return null;
        }

        private Node classNodeFor(int[] base, boolean negated) {
            int[] entry = new int[base.length + 1];
            entry[0] = negated ? 1 : 0;
            for (int i = 0; i < base.length; i = i + 1) entry[i + 1] = base[i];
            return classNode(entry);
        }

        private int parseClassEscape() {
            int start = pos;
            pos = pos + 1;
            if (atEnd()) throw error("Unclosed character class", start);
            char c = next();
            if (c == 't') return '\t';
            if (c == 'n') return '\n';
            if (c == 'r') return '\r';
            if (c == 'f') return '\f';
            if (c == 'a') return 7;
            if (c == 'e') return 27;
            if (c == 'b') return 8;
            if (c == '0') return 0;
            if (c == 'x') return parseHex(2);
            if (c == 'u') return parseHex(4);
            if (c == 'c') {
                if (atEnd()) throw error("Illegal control escape", start);
                return next() ^ 0x40;
            }
            return c;
        }

        private int parseHex(int digits) {
            if (!atEnd() && peek() == '{') {
                pos = pos + 1;
                int v = 0;
                while (!atEnd() && peek() != '}') {
                    int d = hexDigit(next());
                    if (d < 0) throw error("Illegal hexadecimal escape", pos);
                    v = v * 16 + d;
                }
                if (atEnd()) throw error("Illegal hexadecimal escape", pos);
                pos = pos + 1;
                return v;
            }
            int v = 0;
            for (int i = 0; i < digits; i = i + 1) {
                if (atEnd()) throw error("Illegal hexadecimal escape", pos);
                int d = hexDigit(next());
                if (d < 0) throw error("Illegal hexadecimal escape", pos);
                v = v * 16 + d;
            }
            return v;
        }

        private static int hexDigit(char c) {
            if (c >= '0' && c <= '9') return c - '0';
            if (c >= 'a' && c <= 'f') return c - 'a' + 10;
            if (c >= 'A' && c <= 'F') return c - 'A' + 10;
            return -1;
        }

        private Node literal(char c) {
            Node n = flagged(N_LITERAL);
            n.ch = c;
            return n;
        }

        private Node parseEscape() {
            int start = pos;
            int[] shorthand = shorthandRanges();
            if (shorthand != null) return classNodeFor(shorthand, false);
            if (pos + 1 < src.length()) {
                char k = src.charAt(pos + 1);
                if (k == 'D' || k == 'W' || k == 'S') {
                    pos = pos + 2;
                    return classNodeFor(baseRanges(k), true);
                }
            }
            pos = pos + 1;
            if (atEnd()) throw error("Illegal/unsupported escape sequence", start);
            char c = next();
            if (c == 'b') return new Node(N_WB);
            if (c == 'B') return new Node(N_NWB);
            if (c == 'A') return new Node(N_BOS);
            if (c == 'z') return new Node(N_EOS);
            if (c == 'Z') return flagged(N_EOS_LINE);
            if (c == 'G') throw error("\\G is not implemented in AnyAndroid", start);
            if (c == 'p' || c == 'P') {
                throw error("\\p{...} character classes are not implemented in AnyAndroid", start);
            }
            if (c == 'k') throw error("named backreferences are not implemented in AnyAndroid", start);
            if (c >= '1' && c <= '9') {
                int num = c - '0';
                if (!atEnd()) {
                    char d = peek();
                    if (d >= '0' && d <= '9') {
                        int two = num * 10 + (d - '0');
                        if (two <= groups) {
                            pos = pos + 1;
                            num = two;
                        }
                    }
                }
                if (backrefCount == backrefs.length) {
                    int[] bigger = new int[backrefs.length * 2];
                    for (int i = 0; i < backrefs.length; i = i + 1) bigger[i] = backrefs[i];
                    backrefs = bigger;
                }
                backrefs[backrefCount] = num;
                backrefCount = backrefCount + 1;
                Node ref = flagged(N_BACKREF);
                ref.backref = num;
                return ref;
            }
            if (c == 'Q') {
                Node[] list = new Node[8];
                int n = 0;
                while (!atEnd()) {
                    if (peek() == '\\' && pos + 1 < src.length() && src.charAt(pos + 1) == 'E') {
                        pos = pos + 2;
                        break;
                    }
                    if (n == list.length) list = growNodes(list);
                    list[n] = literal(next());
                    n = n + 1;
                }
                if (n == 0) return new Node(N_EMPTY);
                if (n == 1) return list[0];
                Node cat = new Node(N_CONCAT);
                Node[] kids = new Node[n];
                for (int i = 0; i < n; i = i + 1) kids[i] = list[i];
                cat.kids = kids;
                return cat;
            }
            if (c == 't') return literal('\t');
            if (c == 'n') return literal('\n');
            if (c == 'r') return literal('\r');
            if (c == 'f') return literal('\f');
            if (c == 'a') return literal((char) 7);
            if (c == 'e') return literal((char) 27);
            if (c == '0') return literal((char) 0);
            if (c == 'x') return literal((char) parseHex(2));
            if (c == 'u') return literal((char) parseHex(4));
            if (c == 'c') {
                if (atEnd()) throw error("Illegal control escape", start);
                return literal((char) (next() ^ 0x40));
            }
            return literal(c);
        }
    }

    // ---------------------------------------------------------------- emitter

    private static final class Emitter {
        private int[] code = new int[96];
        private int len;

        int here() {
            return len / 3;
        }

        int emit(int op, int a, int b) {
            if (len + 3 > code.length) {
                int[] bigger = new int[code.length * 2];
                for (int i = 0; i < code.length; i = i + 1) bigger[i] = code[i];
                code = bigger;
            }
            int index = len / 3;
            code[len] = op;
            code[len + 1] = a;
            code[len + 2] = b;
            len = len + 3;
            return index;
        }

        void patch(int index, int a, int b) {
            code[index * 3 + 1] = a;
            code[index * 3 + 2] = b;
        }

        int[] done() {
            int[] out = new int[len];
            for (int i = 0; i < len; i = i + 1) out[i] = code[i];
            return out;
        }

        void emitNode(Node n) {
            if (n == null) return;
            int kind = n.kind;
            if (kind == N_LITERAL) {
                emit(OP_CHAR, n.ch, n.flags);
            } else if (kind == N_ANY) {
                emit(OP_ANY, 0, n.flags);
            } else if (kind == N_CLASS) {
                emit(OP_CLASS, n.classIndex, n.flags);
            } else if (kind == N_BOL) {
                emit(OP_BOL, 0, n.flags);
            } else if (kind == N_EOL) {
                emit(OP_EOL, 0, n.flags);
            } else if (kind == N_BOS) {
                emit(OP_BOS, 0, 0);
            } else if (kind == N_EOS) {
                emit(OP_EOS, 0, 0);
            } else if (kind == N_EOS_LINE) {
                emit(OP_EOS_LINE, 0, n.flags);
            } else if (kind == N_WB) {
                emit(OP_WB, 0, 0);
            } else if (kind == N_NWB) {
                emit(OP_NWB, 0, 0);
            } else if (kind == N_BACKREF) {
                emit(OP_BACKREF, n.backref, n.flags);
            } else if (kind == N_ATOMIC) {
                emit(OP_CUT_START, 0, 0);
                emitNode(n.child);
                emit(OP_CUT_END, 0, 0);
            } else if (kind == N_CONCAT) {
                for (int i = 0; i < n.kids.length; i = i + 1) emitNode(n.kids[i]);
            } else if (kind == N_ALT) {
                Node[] kids = n.kids;
                for (int i = 0; i < kids.length - 1; i = i + 1) {
                    int split = emit(OP_SPLIT, 0, 0);
                    int body = here();
                    emitNode(kids[i]);
                    emit(OP_JMP, 0, 0);
                    int jmp = here() - 1;
                    int nextBranch = here();
                    patch(split, body, nextBranch);
                    pendingJumps = addJump(pendingJumps, pendingJumpCount, jmp);
                    pendingJumpCount = pendingJumpCount + 1;
                }
                emitNode(kids[kids.length - 1]);
                for (int i = 0; i < pendingJumpCount; i = i + 1) patch(pendingJumps[i], here(), 0);
                pendingJumpCount = 0;
            } else if (kind == N_GROUP) {
                emit(OP_SAVE, n.group * 2, 0);
                emitNode(n.child);
                emit(OP_SAVE, n.group * 2 + 1, 0);
            } else if (kind == N_REPEAT) {
                for (int i = 0; i < n.min; i = i + 1) emitNode(n.child);
                if (n.max < 0) {
                    int split = emit(OP_SPLIT, 0, 0);
                    int body = here();
                    emitNode(n.child);
                    emit(OP_JMP, split, 0);
                    int after = here();
                    if (n.greedy) patch(split, body, after);
                    else patch(split, after, body);
                } else {
                    optionalChain(n.child, n.max - n.min, n.greedy);
                }
            }
        }

        private void optionalChain(Node child, int count, boolean greedy) {
            if (count <= 0) return;
            int split = emit(OP_SPLIT, 0, 0);
            int body = here();
            emitNode(child);
            optionalChain(child, count - 1, greedy);
            int after = here();
            if (greedy) patch(split, body, after);
            else patch(split, after, body);
        }

        private int[] pendingJumps = new int[4];
        private int pendingJumpCount;

        private static int[] addJump(int[] a, int n, int value) {
            int[] out = a;
            if (n + 1 > a.length) {
                out = new int[a.length * 2];
                for (int i = 0; i < a.length; i = i + 1) out[i] = a[i];
            }
            out[n] = value;
            return out;
        }
    }
}
