// Apache-2.0. Integer, long, float and double semantics. Compiled by javac + d8, compared with a real JVM.
public class Arith {
    static int fib(int n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
    static long fact(int n) { return n <= 1 ? 1L : n * fact(n - 1); }
    static int gcd(int a, int b) { while (b != 0) { int t = a % b; a = b; b = t; } return a; }
    static int collatz(long n) { int s = 0; while (n != 1) { n = (n & 1) == 0 ? n >> 1 : 3 * n + 1; s++; } return s; }
    static int popcount(int x) { int c = 0; while (x != 0) { x &= x - 1; c++; } return c; }
    static int fnv(int h, int v) { h ^= v; h *= 16777619; return h; }
    static long mulmod(long a, long b, long m) { return (a * b) % m; }
    static long modpow(long b, long e, long m) {
        long r = 1; b %= m;
        while (e > 0) { if ((e & 1) == 1) r = mulmod(r, b, m); b = mulmod(b, b, m); e >>= 1; }
        return r;
    }
    static int sumTo(int n) { int s = 0; for (int i = 1; i <= n; i++) s += i; return s; }
    static boolean isPrime(int n) { if (n < 2) return false; for (int i = 2; i * i <= n; i++) if (n % i == 0) return false; return true; }
    static int sel(int x) {
        switch (x) { case 1: return 10; case 2: return 20; case 3: return 30; case 5: return 50; default: return -1; }
    }
    static int sparse(int x) {
        switch (x) { case 7: return 1; case 700: return 2; case -5: return 3; case 100000: return 4; default: return 0; }
    }
    public static void main(String[] args) {
        System.out.println(fib(20));
        System.out.println(fact(15));
        System.out.println(fact(21));
        System.out.println(gcd(1071, 462));
        System.out.println(collatz(27));
        System.out.println(collatz(837799L));
        System.out.println(popcount(0xF0F0F0F0));
        int h = 0x811c9dc5;
        for (int i = 0; i < 100; i++) h = fnv(h, i);
        System.out.println(h);
        System.out.println(modpow(2, 1000, 1000000007L));
        System.out.println(modpow(3, 123456789L, 998244353L));
        System.out.println(sumTo(100000));
        int primes = 0;
        for (int i = 0; i < 2000; i++) if (isPrime(i)) primes++;
        System.out.println(primes);
        for (int i = 0; i < 7; i++) System.out.println(sel(i));
        System.out.println(sparse(7) + sparse(700) * 10 + sparse(-5) * 100 + sparse(100000) * 1000 + sparse(8) * 10000);
        // integer edge cases
        int min = Integer.MIN_VALUE, max = Integer.MAX_VALUE;
        System.out.println(min / -1);
        System.out.println(min % -1);
        System.out.println(max + 1);
        System.out.println(-7 / 2);
        System.out.println(-7 % 2);
        System.out.println(7 % -2);
        System.out.println(1 << 33);
        System.out.println(-16 >> 2);
        System.out.println(-16 >>> 28);
        System.out.println((byte) 200);
        System.out.println((short) 70000);
        System.out.println((int) (char) -1);
        System.out.println((char) 65 + 1);
        System.out.println((int) 3.9e10);
        System.out.println((int) -3.9e10);
        System.out.println((long) -1e30);
        System.out.println((int) Double.NaN);
        System.out.println((int) 2.99f);
        System.out.println((int) -2.99f);
        // long edge cases
        long lmin = Long.MIN_VALUE, lmax = Long.MAX_VALUE;
        System.out.println(lmin / -1L);
        System.out.println(lmax + 1);
        System.out.println(-7L / 2L);
        System.out.println(-7L % 2L);
        System.out.println(1L << 65);
        System.out.println(-1L >>> 60);
        System.out.println(-1L >> 60);
        System.out.println(0x123456789abcdefL * 31L);
        System.out.println((int) 0x123456789abcdefL);
        System.out.println(Long.compare(3L, 5L) + Long.compare(5L, 3L) * 10 + Long.compare(4L, 4L) * 100);
        // float and double, printed as scaled integers to avoid formatting differences
        double d = 0;
        for (int i = 1; i <= 10; i++) d += 1.0 / i;
        System.out.println((long) (d * 1000000));
        float f = 0;
        for (int i = 1; i <= 10; i++) f += 1.0f / i;
        System.out.println((long) (f * 100000f));
        System.out.println((long) (Math.sqrt(2.0) * 1e9));
        double nan = 0.0 / 0.0;
        double inf = 1.0 / 0.0;
        System.out.println(nan != nan);
        System.out.println(nan < 1.0);
        System.out.println(nan > 1.0);
        System.out.println(inf > 1e308);
        System.out.println(-inf < -1e308);
        System.out.println((long) inf == Long.MAX_VALUE);
        System.out.println(5.5 % 2.0 == 1.5);
        System.out.println((int) (7.0f / 2));
        System.out.println(1.0f / 3 == 1.0f / 3.0f);
        int x = 5;
        double dx = x;
        float fx = x;
        long lx = x;
        System.out.println((int) (dx * 2.5) + (int) (fx * 2.5f) + (int) lx);
        System.out.println(Math.abs(-5) + Math.max(3, 9) + Math.min(3, 9));
        System.out.println(Math.abs(-5L) + Math.max(3L, 9L) + Math.min(3L, 9L));
        System.out.println(Math.floorMod(-7, 3) + " " + Math.floorDiv(-7, 3));
        System.out.println(Integer.MAX_VALUE + " " + Integer.MIN_VALUE + " " + Long.MAX_VALUE + " " + Long.MIN_VALUE);
        System.out.println(Integer.toHexString(-1) + " " + Integer.toBinaryString(10) + " " + Integer.bitCount(255));
        System.out.println(Integer.compare(3, 9) + " " + Integer.parseInt("-12345") + " " + Long.parseLong("9876543210"));
    }
}
