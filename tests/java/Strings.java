// Apache-2.0. java.lang.String, StringBuilder and boxing, with UTF-16 units compared as numbers.
public class Strings {
    static boolean palindrome(String s) {
        int i = 0, j = s.length() - 1;
        while (i < j) { if (s.charAt(i++) != s.charAt(j--)) return false; }
        return true;
    }
    static int count(String s, char c) { int n = 0; for (int i = 0; i < s.length(); i++) if (s.charAt(i) == c) n++; return n; }
    static String caesar(String s, int k) {
        StringBuilder sb = new StringBuilder();
        for (char ch : s.toCharArray()) {
            if (ch >= 'a' && ch <= 'z') sb.append((char) ('a' + (ch - 'a' + k) % 26));
            else if (ch >= 'A' && ch <= 'Z') sb.append((char) ('A' + (ch - 'A' + k) % 26));
            else sb.append(ch);
        }
        return sb.toString();
    }
    static int kind(String s) {
        switch (s) { case "apple": return 1; case "banana": return 2; case "cherry": return 3; default: return 0; }
    }
    static String hex(int v) {
        String digits = "0123456789abcdef";
        if (v == 0) return "0";
        StringBuilder sb = new StringBuilder();
        while (v != 0) { sb.append(digits.charAt(v & 15)); v >>>= 4; }
        return sb.reverse().toString();
    }
    public static void main(String[] args) {
        System.out.println(palindrome("racecar") + " " + palindrome("abca"));
        System.out.println(count("mississippi", 's') + " " + count("mississippi", 'p'));
        System.out.println(caesar("Hello, World!", 3));
        System.out.println(caesar(caesar("Hello, World!", 3), 23));
        System.out.println(kind("apple") + "" + kind("banana") + kind("cherry") + kind("durian"));
        System.out.println(hex(255) + " " + hex(48879) + " " + hex(0) + " " + hex(-1));
        String s = "The quick brown fox";
        System.out.println(s.length() + " " + s.indexOf('q') + " " + s.indexOf("brown") + " " + s.indexOf("cat") + " " + s.lastIndexOf('o'));
        System.out.println(s.substring(4) + "|" + s.substring(4, 9) + "|" + s.charAt(0));
        System.out.println(s.toUpperCase() + " " + s.toLowerCase());
        System.out.println("  padded  ".trim() + "|" + "x".concat("y") + "|" + "".isEmpty() + "|" + s.isEmpty());
        System.out.println("abc".compareTo("abd") + " " + "abd".compareTo("abc") + " " + "abc".compareTo("abc") + " " + "ab".compareTo("abcd"));
        System.out.println("hello".hashCode() + " " + "".hashCode() + " " + "The quick brown fox".hashCode());
        System.out.println("Hello".equals("Hello") + " " + "Hello".equals("hello") + " " + "Hello".equalsIgnoreCase("hELLO") + " " + "x".equals(null));
        System.out.println(s.startsWith("The") + " " + s.endsWith("fox") + " " + s.contains("quick") + " " + s.contains("slow"));
        String a = "lit", b = "lit";
        System.out.println(a == b);
        String built = new StringBuilder("li").append("t").toString();
        System.out.println(a.equals(built));
        // concatenation of every primitive type, and null
        String nul = null;
        long big = 1L << 40;
        char ch = 'z';
        boolean flag = true;
        System.out.println("v=" + 42 + "," + big + "," + ch + "," + flag + "," + nul + "," + -7);
        // StringBuilder
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 10; i++) sb.append(i).append(i % 2 == 0 ? "e" : "o");
        System.out.println(sb + " " + sb.length() + " " + sb.charAt(3));
        sb.setLength(5);
        sb.setCharAt(0, 'X');
        System.out.println(sb.reverse());
        // UTF-16: print code units as numbers (stdout encoding differs between hosts)
        String u = "a\u00e9\u0645\ud83d\ude00z";
        StringBuilder codes = new StringBuilder();
        for (int i = 0; i < u.length(); i++) codes.append((int) u.charAt(i)).append(' ');
        System.out.println(u.length() + ": " + codes.toString().trim());
        System.out.println(new StringBuilder(u).reverse().length());
        // boxing
        Integer i1 = Integer.valueOf(127), i2 = Integer.valueOf(127);
        System.out.println(i1.equals(i2) + " " + i1.intValue() + " " + i1.hashCode() + " " + i1);
        Long l1 = Long.valueOf(1L << 33);
        System.out.println(l1 + " " + l1.longValue() + " " + l1.hashCode());
        Boolean t = Boolean.valueOf(true);
        Character c = Character.valueOf('q');
        System.out.println(t + " " + t.booleanValue() + " " + c + " " + c.charValue() + " " + t.hashCode());
        System.out.println(Character.isDigit('7') + " " + Character.isLetter('x') + " " + Character.isUpperCase('x') + " " + Character.toUpperCase('x') + " " + Character.isWhitespace(' '));
        System.out.println(String.valueOf(12) + String.valueOf(true) + String.valueOf('c') + String.valueOf(5L) + String.valueOf((Object) null));
        char[] cs = {'o', 'k'};
        System.out.println(String.valueOf(cs) + new String(cs).length());
        try { Integer.parseInt("12x"); } catch (NumberFormatException e) { System.out.println(e.getMessage()); }
        try { Integer.parseInt(""); } catch (NumberFormatException e) { System.out.println(e.getMessage()); }
        try { "abc".charAt(5); } catch (StringIndexOutOfBoundsException e) { System.out.println("sioobe"); }
        try { "abc".substring(2, 1); } catch (IndexOutOfBoundsException e) { System.out.println("ioobe"); }
        System.out.println(Integer.parseInt("+77") + Integer.parseInt("-0"));
    }
}
