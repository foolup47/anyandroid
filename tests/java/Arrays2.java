// Apache-2.0. Arrays of every element type, in the shapes real code uses.
public class Arrays2 {
    static void bubble(int[] a) {
        for (int i = 0; i < a.length; i++)
            for (int j = 0; j + 1 < a.length - i; j++)
                if (a[j] > a[j + 1]) { int t = a[j]; a[j] = a[j + 1]; a[j + 1] = t; }
    }
    static int bsearch(int[] a, int key) {
        int lo = 0, hi = a.length - 1;
        while (lo <= hi) { int mid = (lo + hi) >>> 1; if (a[mid] < key) lo = mid + 1; else if (a[mid] > key) hi = mid - 1; else return mid; }
        return -(lo + 1);
    }
    static String join(int[] a) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < a.length; i++) { if (i > 0) sb.append(','); sb.append(a[i]); }
        return sb.toString();
    }
    static int[][] matmul(int[][] a, int[][] b, int n) {
        int[][] c = new int[n][];
        for (int i = 0; i < n; i++) {
            c[i] = new int[n];
            for (int j = 0; j < n; j++) { int s = 0; for (int k = 0; k < n; k++) s += a[i][k] * b[k][j]; c[i][j] = s; }
        }
        return c;
    }
    static int sum(int... xs) { int s = 0; for (int x : xs) s += x; return s; }
    public static void main(String[] args) {
        int[] a = {5, 3, 9, 1, 7, 2, 8, 6, 4, 0};
        bubble(a);
        System.out.println(join(a));
        System.out.println(bsearch(a, 7) + " " + bsearch(a, 11) + " " + bsearch(a, -3));
        boolean[] comp = new boolean[100];
        int count = 0;
        for (int i = 2; i < 100; i++) {
            if (!comp[i]) { count++; for (int j = i * i; j < 100; j += i) comp[j] = true; }
        }
        System.out.println(count);
        byte[] b = new byte[4];
        b[0] = (byte) 200; b[1] = 127; b[2] = (byte) -128; b[3] = (byte) 0xff;
        int bs = 0;
        for (int i = 0; i < 4; i++) bs = bs * 3 + b[i];
        System.out.println(bs + " " + (b[0] & 0xff));
        short[] s = {1, -2, 30000, (short) 40000};
        System.out.println(s[0] + s[1] + s[2] + s[3]);
        char[] c = "hello world".toCharArray();
        for (int i = 0, j = c.length - 1; i < j; i++, j--) { char t = c[i]; c[i] = c[j]; c[j] = t; }
        System.out.println(new String(c));
        System.out.println(String.valueOf(c).length());
        long[] fibs = new long[60];
        fibs[1] = 1;
        for (int i = 2; i < 60; i++) fibs[i] = fibs[i - 1] + fibs[i - 2];
        System.out.println(fibs[59]);
        double[] ds = {1.5, 2.5, 3.5};
        double ts = 0;
        for (double d : ds) ts += d;
        System.out.println((int) (ts * 10));
        float[] fs = new float[3];
        fs[0] = 0.5f; fs[1] = fs[0] * 3; fs[2] = fs[1] + fs[0];
        System.out.println((int) (fs[2] * 10));
        String[] names = {"delta", "alpha", "charlie", "bravo"};
        for (int i = 0; i < names.length; i++)
            for (int j = i + 1; j < names.length; j++)
                if (names[j].compareTo(names[i]) < 0) { String t = names[i]; names[i] = names[j]; names[j] = t; }
        StringBuilder sb = new StringBuilder();
        for (String n : names) sb.append(n).append(' ');
        System.out.println(sb.toString().trim());
        int[][] m = {{1, 2}, {3, 4}};
        int[][] p = matmul(m, m, 2);
        System.out.println(p[0][0] + " " + p[0][1] + " " + p[1][0] + " " + p[1][1]);
        int[] src = {1, 2, 3, 4, 5, 6, 7, 8};
        int[] dst = new int[8];
        System.arraycopy(src, 2, dst, 1, 5);
        System.out.println(join(dst));
        System.arraycopy(src, 0, src, 1, 7);
        System.out.println(join(src));
        int[] cl = src.clone();
        cl[0] = 99;
        System.out.println(src[0] + " " + cl[0] + " " + cl.length);
        System.out.println(sum() + " " + sum(1) + " " + sum(1, 2, 3, 4));
        Object o = a;
        System.out.println(o instanceof int[]);
        System.out.println(o instanceof long[]);
        Object[] objs = new Object[3];
        objs[0] = "x"; objs[1] = Integer.valueOf(7); objs[2] = null;
        int n = 0;
        for (Object x : objs) if (x != null) n++;
        System.out.println(n + " " + objs[1]);
        int[] big = new int[100000];
        for (int i = 0; i < big.length; i++) big[i] = i * 3;
        long total = 0;
        for (int v : big) total += v;
        System.out.println(total);
    }
}
