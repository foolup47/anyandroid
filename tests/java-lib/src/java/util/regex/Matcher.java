package java.util.regex;

/**
 * Matches a compiled pattern against a character sequence.
 *
 * Written from the public API documentation and from behaviour observed on a real JVM, not from
 * OpenJDK source. Matching runs the pattern's instruction array on a backtracking machine with an
 * explicit stack, so long inputs cannot overflow the call stack.
 */
public final class Matcher {
    private Pattern pattern;
    private CharSequence input;
    private int regionStart;
    private int regionEnd;
    private int searchFrom;
    private int[] groups;
    private int matchStart = -1;
    private int matchEnd = -1;

    private int[] stackPc = new int[32];
    private int[] stackPos = new int[32];
    private int[] stackGroups = new int[64];
    private int[] stackCut = new int[32];
    private int[] cuts = new int[16];
    private int cutDepth;
    private int sp;

    Matcher(Pattern pattern, CharSequence input) {
        this.pattern = pattern;
        this.input = input;
        this.regionStart = 0;
        this.regionEnd = input.length();
        this.searchFrom = 0;
    }

    public Pattern pattern() {
        return pattern;
    }

    public Matcher usePattern(Pattern p) {
        if (p == null) throw new NullPointerException("pattern");
        pattern = p;
        return reset();
    }

    public Matcher reset() {
        searchFrom = regionStart;
        groups = null;
        matchStart = -1;
        matchEnd = -1;
        return this;
    }

    public Matcher reset(CharSequence s) {
        if (s == null) throw new NullPointerException("input");
        input = s;
        regionStart = 0;
        regionEnd = s.length();
        return reset();
    }

    public Matcher region(int start, int end) {
        if (start < 0 || start > input.length()) throw new IndexOutOfBoundsException("start");
        if (end < 0 || end > input.length()) throw new IndexOutOfBoundsException("end");
        if (start > end) throw new IndexOutOfBoundsException("start > end");
        regionStart = start;
        regionEnd = end;
        return reset();
    }

    public int regionStart() {
        return regionStart;
    }

    public int regionEnd() {
        return regionEnd;
    }

    public int groupCount() {
        return pattern.groupCount;
    }

    public boolean matches() {
        groups = null;
        matchStart = -1;
        matchEnd = -1;
        return run(regionStart, true);
    }

    public boolean lookingAt() {
        groups = null;
        matchStart = -1;
        matchEnd = -1;
        return run(regionStart, false);
    }

    public boolean find() {
        int from = searchFrom;
        while (from <= regionEnd) {
            if (run(from, false)) {
                searchFrom = matchEnd == matchStart ? matchEnd + 1 : matchEnd;
                return true;
            }
            from = from + 1;
        }
        groups = null;
        matchStart = -1;
        matchEnd = -1;
        return false;
    }

    public boolean find(int start) {
        if (start < 0 || start > input.length()) throw new IndexOutOfBoundsException("start");
        reset();
        searchFrom = start;
        return find();
    }

    public int start() {
        if (matchStart < 0) throw new IllegalStateException("No match available");
        return matchStart;
    }

    public int start(int group) {
        if (group < 0 || group > pattern.groupCount) throw new IndexOutOfBoundsException("group " + group);
        if (groups == null) throw new IllegalStateException("No match found");
        return groups[group * 2];
    }

    public int end() {
        if (matchEnd < 0) throw new IllegalStateException("No match available");
        return matchEnd;
    }

    public int end(int group) {
        if (group < 0 || group > pattern.groupCount) throw new IndexOutOfBoundsException("group " + group);
        if (groups == null) throw new IllegalStateException("No match found");
        return groups[group * 2 + 1];
    }

    public String group() {
        return group(0);
    }

    public String group(int group) {
        if (group < 0 || group > pattern.groupCount) throw new IndexOutOfBoundsException("group " + group);
        if (groups == null) throw new IllegalStateException("No match found");
        int s = groups[group * 2];
        int e = groups[group * 2 + 1];
        if (s < 0 || e < 0) return null;
        return slice(s, e);
    }

    public String replaceAll(String replacement) {
        if (replacement == null) throw new NullPointerException("replacement");
        reset();
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < regionStart; i = i + 1) out.append(input.charAt(i));
        int last = regionStart;
        while (find()) {
            for (int i = last; i < matchStart; i = i + 1) out.append(input.charAt(i));
            expand(out, replacement);
            last = matchEnd;
        }
        for (int i = last; i < input.length(); i = i + 1) out.append(input.charAt(i));
        return out.toString();
    }

    public String replaceFirst(String replacement) {
        if (replacement == null) throw new NullPointerException("replacement");
        reset();
        if (!find()) return input.toString();
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < matchStart; i = i + 1) out.append(input.charAt(i));
        expand(out, replacement);
        for (int i = matchEnd; i < input.length(); i = i + 1) out.append(input.charAt(i));
        return out.toString();
    }

    private void expand(StringBuilder out, String rep) {
        int i = 0;
        while (i < rep.length()) {
            char c = rep.charAt(i);
            if (c == '\\') {
                i = i + 1;
                if (i < rep.length()) out.append(rep.charAt(i));
                i = i + 1;
            } else if (c == '$') {
                i = i + 1;
                int num = 0;
                int digits = 0;
                while (i < rep.length()) {
                    char d = rep.charAt(i);
                    if (d < '0' || d > '9') break;
                    num = num * 10 + (d - '0');
                    digits = digits + 1;
                    i = i + 1;
                }
                if (digits == 0) throw new IllegalArgumentException("Illegal group reference");
                if (num > pattern.groupCount) {
                    throw new IndexOutOfBoundsException("No group " + num);
                }
                String g = group(num);
                if (g != null) out.append(g);
            } else {
                out.append(c);
                i = i + 1;
            }
        }
    }

    // ---------------------------------------------------------------- machine

    private boolean run(int from, boolean anchorEnd) {
        Pattern p = pattern;
        int[] prog = p.prog;
        int slots = (p.groupCount + 1) * 2;
        int[] cur = new int[slots];
        for (int i = 0; i < slots; i = i + 1) cur[i] = -1;
        sp = 0;
        push(0, from, cur, slots);
        long steps = 0;
        while (sp > 0) {
            sp = sp - 1;
            int pc = stackPc[sp];
            int pos = stackPos[sp];
            cutDepth = stackCut[sp];
            for (int i = 0; i < slots; i = i + 1) cur[i] = stackGroups[sp * slots + i];
            while (true) {
                steps = steps + 1;
                if (steps > 4000000L) return false;
                int op = prog[pc * 3];
                int a = prog[pc * 3 + 1];
                int b = prog[pc * 3 + 2];
                if (op == Pattern.OP_MATCH) {
                    if (anchorEnd && pos != regionEnd) break;
                    cur[1] = pos;
                    groups = cur;
                    matchStart = cur[0];
                    matchEnd = pos;
                    return true;
                }
                if (op == Pattern.OP_CHAR) {
                    if (pos < regionEnd && charMatches(charAt(pos), a, b)) {
                        pos = pos + 1;
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                if (op == Pattern.OP_ANY) {
                    if (pos < regionEnd && (((b & Pattern.DOTALL) != 0) || !isLineTerm(charAt(pos), b))) {
                        pos = pos + 1;
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                if (op == Pattern.OP_CLASS) {
                    if (pos < regionEnd && classMatches(p.classes[a], charAt(pos), b)) {
                        pos = pos + 1;
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                if (op == Pattern.OP_SPLIT) {
                    push(b, pos, cur, slots);
                    pc = a;
                    continue;
                }
                if (op == Pattern.OP_JMP) {
                    pc = a;
                    continue;
                }
                if (op == Pattern.OP_SAVE) {
                    cur[a] = pos;
                    pc = pc + 1;
                    continue;
                }
                if (op == Pattern.OP_BOL) {
                    if (atBol(pos, b)) {
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                if (op == Pattern.OP_EOL) {
                    if (atEol(pos, b)) {
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                if (op == Pattern.OP_BOS) {
                    if (pos == regionStart) {
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                if (op == Pattern.OP_EOS) {
                    if (pos == regionEnd) {
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                if (op == Pattern.OP_EOS_LINE) {
                    if (pos == regionEnd || (pos == regionEnd - 1 && isLineTerm(charAt(pos), b))) {
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                if (op == Pattern.OP_WB) {
                    if (atWordBoundary(pos)) {
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                if (op == Pattern.OP_CUT_START) {
                    if (cutDepth == cuts.length) {
                        int[] bigger = new int[cuts.length * 2];
                        for (int i = 0; i < cuts.length; i = i + 1) bigger[i] = cuts[i];
                        cuts = bigger;
                    }
                    cuts[cutDepth] = sp;
                    cutDepth = cutDepth + 1;
                    pc = pc + 1;
                    continue;
                }
                if (op == Pattern.OP_CUT_END) {
                    cutDepth = cutDepth - 1;
                    sp = cuts[cutDepth];
                    pc = pc + 1;
                    continue;
                }
                if (op == Pattern.OP_BACKREF) {
                    int gs = cur[a * 2];
                    int ge = cur[a * 2 + 1];
                    if (gs < 0 || ge < 0) break;
                    int len = ge - gs;
                    if (pos + len > regionEnd) break;
                    boolean ok = true;
                    for (int i = 0; i < len; i = i + 1) {
                        if (!charMatches(charAt(pos + i), charAt(gs + i), b)) {
                            ok = false;
                            break;
                        }
                    }
                    if (!ok) break;
                    pos = pos + len;
                    pc = pc + 1;
                    continue;
                }
                if (op == Pattern.OP_NWB) {
                    if (!atWordBoundary(pos)) {
                        pc = pc + 1;
                        continue;
                    }
                    break;
                }
                break;
            }
        }
        return false;
    }

    private void push(int pc, int pos, int[] cur, int slots) {
        if ((sp + 1) * slots > stackGroups.length) {
            int cap = (sp + 1) * 2 + 4;
            int[] gp = new int[cap * slots];
            for (int i = 0; i < sp * slots; i = i + 1) gp[i] = stackGroups[i];
            stackGroups = gp;
            int[] ppc = new int[cap];
            int[] ppos = new int[cap];
            int[] pcut = new int[cap];
            for (int i = 0; i < sp; i = i + 1) {
                ppc[i] = stackPc[i];
                ppos[i] = stackPos[i];
                pcut[i] = stackCut[i];
            }
            stackPc = ppc;
            stackPos = ppos;
            stackCut = pcut;
        }
        stackPc[sp] = pc;
        stackPos[sp] = pos;
        stackCut[sp] = cutDepth;
        for (int i = 0; i < slots; i = i + 1) stackGroups[sp * slots + i] = cur[i];
        sp = sp + 1;
    }

    // ---------------------------------------------------------------- helpers

    private char charAt(int i) {
        return input.charAt(i);
    }

    private String slice(int start, int end) {
        StringBuilder b = new StringBuilder(end - start);
        for (int i = start; i < end; i = i + 1) b.append(input.charAt(i));
        return b.toString();
    }

    private static char fold(char c) {
        if (c >= 'A' && c <= 'Z') return (char) (c + 32);
        return c;
    }

    private static boolean charMatches(char c, int expected, int flags) {
        if (c == expected) return true;
        if ((flags & Pattern.CASE_INSENSITIVE) != 0) return fold(c) == fold((char) expected);
        return false;
    }

    private static boolean classMatches(int[] entry, char c, int flags) {
        boolean negated = entry[0] != 0;
        boolean in = inRanges(entry, c);
        if (!in && (flags & Pattern.CASE_INSENSITIVE) != 0) {
            char f = fold(c);
            if (f != c) in = inRanges(entry, f);
        }
        return in != negated;
    }

    private static boolean inRanges(int[] entry, char c) {
        for (int i = 1; i + 1 < entry.length; i = i + 2) {
            if (c >= entry[i] && c <= entry[i + 1]) return true;
        }
        return false;
    }

    private static boolean isLineTerm(char c, int flags) {
        if (c == '\n') return true;
        if ((flags & Pattern.UNIX_LINES) != 0) return false;
        return c == '\r' || c == '\u0085' || c == '\u2028' || c == '\u2029';
    }

    private boolean atBol(int pos, int flags) {
        if (pos == regionStart) return true;
        if ((flags & Pattern.MULTILINE) == 0) return false;
        return isLineTerm(charAt(pos - 1), flags);
    }

    private boolean atEol(int pos, int flags) {
        if (pos == regionEnd) return true;
        if ((flags & Pattern.MULTILINE) != 0) return isLineTerm(charAt(pos), flags);
        return pos == regionEnd - 1 && isLineTerm(charAt(pos), flags);
    }

    private static boolean isWordChar(char c) {
        if (c >= 'a' && c <= 'z') return true;
        if (c >= 'A' && c <= 'Z') return true;
        if (c >= '0' && c <= '9') return true;
        return c == '_';
    }

    private boolean atWordBoundary(int pos) {
        boolean before = pos > regionStart && isWordChar(charAt(pos - 1));
        boolean after = pos < regionEnd && isWordChar(charAt(pos));
        return before != after;
    }
}
