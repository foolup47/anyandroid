import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Runs the same way on a JVM and on the interpreter with our library as the boot DEX. */
public class RegexTest {
    private static void show(String label, String value) {
        System.out.println(label + " = " + value);
    }

    private static void show(String label, boolean value) {
        System.out.println(label + " = " + value);
    }

    private static void show(String label, int value) {
        System.out.println(label + " = " + value);
    }

    private static void findAll(String regex, int flags, String input) {
        Matcher m = Pattern.compile(regex, flags).matcher(input);
        StringBuilder b = new StringBuilder();
        while (m.find()) {
            b.append('[');
            b.append(m.start());
            b.append(',');
            b.append(m.end());
            b.append(' ');
            b.append(m.group());
            b.append(']');
        }
        System.out.println(regex + " / " + input + " -> " + b.toString());
    }

    public static void main(String[] args) {
        findAll("a+b", 0, "xxaaab yy ab");
        findAll("[A-Za-z_][A-Za-z0-9_]*", 0, "foo_bar123 + baz");
        findAll("[^0-9]+", 0, "ab12cd345");
        findAll("\\d+", 0, "a1 bb22 ccc333");
        findAll("\\w+", 0, "one two_3 four");
        findAll("\\s+", 0, "a b\tc\nd");
        findAll("\\S+", 0, " a b ");
        findAll("\\bcat\\b", 0, "cat cats cat.");
        findAll("a{2,3}", 0, "a aa aaa aaaa");
        findAll("a{2}", 0, "a aa aaa");
        findAll("a{2,}", 0, "a aa aaa");
        findAll("a+?", 0, "aaa");
        findAll("a|ab", 0, "ab");
        findAll("colou?r", 0, "color colour");
        findAll("a.c", 0, "abc a c a\nc");
        findAll("a.c", Pattern.DOTALL, "a\nc");
        findAll("abc", Pattern.CASE_INSENSITIVE, "ABC abc AbC");
        findAll("(?i)abc", 0, "ABC abc");
        findAll("^abc$", 0, "abc\nabc");
        findAll("^abc$", Pattern.MULTILINE, "abc\nabc");
        findAll("abc$", 0, "abc\n");
        findAll("\\Aab", 0, "abc ab");
        findAll("bc\\z", 0, "abc bc\n");
        findAll("bc\\Z", 0, "abc bc\n");
        findAll("[a-]+", 0, "a-b-c");
        findAll("\\t\\n\\x41\\u0042", 0, "\t\nAB");
        findAll("\\Qa.c\\E", 0, "a.c abc");
        findAll("a*", 0, "baaac");
        findAll("(?:ab)+", 0, "ababab x ab");
        findAll("(a(b|c)+d)", 0, "zzabcd abdd");
        findAll("([a-z]+)@([a-z]+)", 0, "mail bob@example and eve@host");
        findAll("x(y)?z", 0, "xyz xz");
        findAll("a*a", 0, "aaa");
        findAll("a*+a", 0, "aaa");
        findAll("a++a", 0, "aaa");
        findAll("a{1,2}+a", 0, "aaa");
        findAll("(?>a+)a", 0, "aaa");
        findAll("(?>a|ab)c", 0, "abc ac");
        findAll("\\d++x", 0, "123x 123");
        findAll("(a+)+b", 0, "aaab");
        findAll("(\\w+) \\1", 0, "hi hi ho ho");
        findAll("(a)(b)\\2\\1", 0, "abba abab");
        findAll("(x)?y\\1", 0, "y xy xyx");
        findAll("(([*~/+=]+)\\b(\\w| )+?\\b\\2)|(\\b(_{1,2})(\\w| )+?\\5\\b)", 0,
                "see ~/docs and __bold text__ here");

        Matcher m = Pattern.compile("(\\d+)-(\\d+)").matcher("tel 12-345 x");
        show("find", m.find());
        show("group0", m.group());
        show("group1", m.group(1));
        show("group2", m.group(2));
        show("groupCount", m.groupCount());
        show("start1", m.start(1));
        show("end2", m.end(2));
        show("find again", m.find());

        Matcher alt = Pattern.compile("(a)|(b)").matcher("b");
        show("alt find", alt.find());
        show("alt g1", alt.group(1));
        show("alt g2", alt.group(2));
        show("alt start1", alt.start(1));

        Matcher mt = Pattern.compile("abc").matcher("abc");
        show("matches", mt.matches());
        show("matches again", Pattern.compile("ab").matcher("abc").matches());
        show("lookingAt", Pattern.compile("ab").matcher("abc").lookingAt());

        Matcher rep = Pattern.compile("(\\w+)@(\\w+)").matcher("bob@example");
        show("replaceAll", rep.replaceAll("$2 at $1"));
        show("replaceAll lit", Pattern.compile("a+").matcher("aa b aaa").replaceAll("-"));
        show("replaceAll none", Pattern.compile("zz").matcher("abc").replaceAll("-"));
        show("replaceAll empty", Pattern.compile("a*").matcher("baaac").replaceAll("-"));

        Matcher reg = Pattern.compile("b").matcher("aabbcc");
        reg.region(2, 4);
        show("region find", reg.find());
        show("region start", reg.start());
        show("regionStart", reg.regionStart());
        show("regionEnd", reg.regionEnd());
        show("region after", reg.find());

        Matcher rs = Pattern.compile("c").matcher("abc");
        show("reset find", rs.find());
        rs.reset("cba");
        show("reset again", rs.find());
        show("reset start", rs.start());

        Matcher up = Pattern.compile("a").matcher("bbb");
        show("usePattern before", up.find());
        up.usePattern(Pattern.compile("b"));
        show("usePattern after", up.find());
        show("usePattern group", up.group());
        show("usePattern count", up.groupCount());

        Matcher fi = Pattern.compile("a").matcher("aXa");
        show("find(1)", fi.find(1));
        show("find(1) start", fi.start());
        show("find(2)", fi.find(2));

        show("pattern", Pattern.compile("x+", Pattern.MULTILINE).pattern());
        show("flags", Pattern.compile("x+", Pattern.MULTILINE | Pattern.DOTALL).flags());
        show("toString", Pattern.compile("q").toString());

        String[] bad = {"(", "*a", "a{3,1}", "[a", "a)b", "(?<name"};
        for (int i = 0; i < bad.length; i = i + 1) {
            try {
                Pattern.compile(bad[i]);
                show("bad " + bad[i], "no exception");
            } catch (RuntimeException e) {
                show("bad " + bad[i], e.getClass().getName());
            }
        }
    }
}
