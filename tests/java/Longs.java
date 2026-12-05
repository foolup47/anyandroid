// Apache-2.0. 64-bit arithmetic as used by hashes and random number generators.
public class Longs {
    static long xorshift(long x) { x ^= x << 13; x ^= x >>> 7; x ^= x << 17; return x; }
    static long fnv64(String s) {
        long h = 0xcbf29ce484222325L;
        for (int i = 0; i < s.length(); i++) { h ^= s.charAt(i); h *= 0x100000001b3L; }
        return h;
    }
    static int crc32(byte[] data) {
        int[] table = new int[256];
        for (int n = 0; n < 256; n++) { int c = n; for (int k = 0; k < 8; k++) c = (c & 1) != 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; table[n] = c; }
        int crc = 0xffffffff;
        for (byte b : data) crc = table[(crc ^ b) & 0xff] ^ (crc >>> 8);
        return ~crc;
    }
    static int adler(byte[] data) {
        int a = 1, b = 0;
        for (byte x : data) { a = (a + (x & 0xff)) % 65521; b = (b + a) % 65521; }
        return (b << 16) | a;
    }
    static long lcg(long s) { return s * 6364136223846793005L + 1442695040888963407L; }
    public static void main(String[] args) {
        long x = 88172645463325252L;
        for (int i = 0; i < 5; i++) { x = xorshift(x); System.out.println(x); }
        System.out.println(fnv64("hello") + " " + fnv64(""));
        byte[] msg = "The quick brown fox jumps over the lazy dog".getBytes();
        System.out.println(crc32(msg));
        System.out.println(adler(msg));
        long s = 1;
        for (int i = 0; i < 1000; i++) s = lcg(s);
        System.out.println(s + " " + (s >>> 33) + " " + (int) (s >> 40) + " " + Long.toString(s % 1000));
        long acc = 0;
        for (long i = -5; i < 5; i++) acc += i * i * i - (i << 3) + (i >> 1) + (i >>> 62);
        System.out.println(acc);
        double r = 1.0;
        for (int i = 0; i < 20; i++) r = (r + 2.0 / r) / 2.0;
        System.out.println((long) (r * 1e12));
        long cmp = 0;
        long[] vals = {Long.MIN_VALUE, -1, 0, 1, Long.MAX_VALUE};
        for (long a : vals) for (long b : vals) cmp = cmp * 3 + (a < b ? 1 : a == b ? 0 : -1);
        System.out.println(cmp);
        double[] dv = {-1.5, 0.0, 2.5, Double.NaN, Double.POSITIVE_INFINITY};
        int mask = 0;
        for (int i = 0; i < dv.length; i++) for (int j = 0; j < dv.length; j++) mask = mask * 2 + (dv[i] < dv[j] ? 1 : 0) + (dv[i] >= dv[j] ? 1 : 0) * 3;
        System.out.println(mask);
        float[] fv = {-1.5f, 0f, 2.5f, Float.NaN};
        int m2 = 0;
        for (float a : fv) for (float b : fv) m2 = m2 * 3 + (a > b ? 1 : a <= b ? 2 : 0);
        System.out.println(m2);
    }
}
