// Apache-2.0. More instruction forms: three-operand and two-address int/long/float/double ops with
// variable operands, super calls with six arguments, object registers above v15.
public class Forms2 {
    static class A { int calc(int a, int b, int c, int d, int e, int f) { return a + b * 2 + c * 3 + d * 4 + e * 5 + f * 6; } }
    static class B extends A {
        int calc(int a, int b, int c, int d, int e, int f) { return super.calc(a, b, c, d, e, f) * 10 + 1; }
    }
    static int ints(int a, int b, int c) {
        int r1 = a & b, r2 = a | b, r3 = a ^ b, r4 = a << (b & 31), r5 = a >> (b & 31), r6 = a >>> (b & 31);
        int x = a; x *= b; x &= c; x |= b; x ^= c; x <<= (b & 7); x >>= (c & 3); x >>>= (a & 3); x -= b; x += c; x /= (b | 1); x %= (c | 1);
        return r1 + r2 + r3 + r4 + r5 + r6 + x;
    }
    static long longs(long a, long b, long c) {
        long x = a; x *= b; x -= c; x ^= b; x <<= (c & 7); x >>= (b & 7); x >>>= (a & 7); x &= ~c; x |= a; x += b; x /= (c | 1); x %= (b | 1);
        return x + a * b - c;
    }
    static double doubles(double a, double b, double c) {
        double x = a; x *= b; x -= c; x += b; x /= (c + 10); x %= 7.0;
        float f = (float) a, g = (float) b, h = (float) c;
        f *= g; f -= h; f += g; f /= (h + 10); f %= 3f;
        return x + f + a * b - c / 3;
    }
    static int objects(String s) {
        String o0 = s + "0";
        String o1 = s + "1";
        String o2 = s + "2";
        String o3 = s + "3";
        String o4 = s + "4";
        String o5 = s + "5";
        String o6 = s + "6";
        String o7 = s + "7";
        String o8 = s + "8";
        String o9 = s + "9";
        String o10 = s + "10";
        String o11 = s + "11";
        String o12 = s + "12";
        String o13 = s + "13";
        String o14 = s + "14";
        String o15 = s + "15";
        String o16 = s + "16";
        String o17 = s + "17";
        String o18 = s + "18";
        String o19 = s + "19";
        String o20 = s + "20";
        String o21 = s + "21";
        String o22 = s + "22";
        String o23 = s + "23";
        String o24 = s + "24";
        String o25 = s + "25";
        String o26 = s + "26";
        String o27 = s + "27";
        String o28 = s + "28";
        String o29 = s + "29";
        String o30 = s + "30";
        String o31 = s + "31";
        String o32 = s + "32";
        String o33 = s + "33";
        String o34 = s + "34";
        String o35 = s + "35";
        String o36 = s + "36";
        String o37 = s + "37";
        String o38 = s + "38";
        String o39 = s + "39";
        int n = 0;
        n += o0.length() + o1.length() + o2.length() + o3.length() + o4.length() + o5.length() + o6.length() + o7.length() + o8.length() + o9.length();
        n += o10.length() + o11.length() + o12.length() + o13.length() + o14.length() + o15.length() + o16.length() + o17.length() + o18.length() + o19.length();
        n += o20.length() + o21.length() + o22.length() + o23.length() + o24.length() + o25.length() + o26.length() + o27.length() + o28.length() + o29.length();
        n += o30.length() + o31.length() + o32.length() + o33.length() + o34.length() + o35.length() + o36.length() + o37.length() + o38.length() + o39.length();
        for (String t : new String[]{o0, o1, o2, o3, o4, o5, o6, o7}) n += t.hashCode() & 7;
        return n;
    }
    static int[] six(int a, int b, int c, int d, int e, int f) { return new int[]{a, b, c, d, e, f}; }
    static String[] sixS(String a, String b, String c, String d, String e, String f) { return new String[]{a, b, c, d, e, f}; }
    public static void main(String[] args) {
        System.out.println(new A().calc(1, 2, 3, 4, 5, 6) + " " + new B().calc(1, 2, 3, 4, 5, 6));
        System.out.println(ints(1234567, 89, 0xf0f0) + " " + ints(-77, 5, 99) + " " + ints(0, 31, -1));
        System.out.println(longs(123456789012345L, 77, 5) + " " + longs(-9, 3, 1L << 40));
        System.out.println((long) (doubles(1.5, 2.5, 3.5) * 1000) + " " + (long) (doubles(-100.25, 0.125, 9) * 1000));
        System.out.println(objects("seed") + " " + objects("x"));
        int[] arr = six(9, 8, 7, 6, 5, 4);
        String[] sa = sixS("a", "bb", "ccc", "d", "ee", "f");
        int t = 0;
        for (int v : arr) t = t * 10 + v;
        for (String v : sa) t += v.length();
        System.out.println(t);
    }
}
