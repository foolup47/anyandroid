// Apache-2.0. Exceptions: VM-raised, user-defined, finally, nesting, unwinding.
public class Exceptions {
    static class AppException extends Exception {
        final int code;
        AppException(String m, int code) { super(m); this.code = code; }
        AppException(String m, Throwable cause) { super(m, cause); this.code = -1; }
    }
    static class Fatal extends RuntimeException { Fatal(String m) { super(m); } }
    static class Res implements AutoCloseable {
        final String name;
        Res(String n) { name = n; System.out.println("open " + n); }
        public void close() { System.out.println("close " + name); }
    }
    static int depth(int n) throws AppException {
        if (n == 0) throw new AppException("bottom", 42);
        return depth(n - 1) + 1;
    }
    static int fin(int mode) {
        try {
            if (mode == 0) return 1;
            if (mode == 1) throw new Fatal("f1");
            return 2;
        } catch (Fatal e) {
            return 3;
        } finally {
            System.out.println("finally " + mode);
        }
    }
    @SuppressWarnings("finally")
    static int override() { try { throw new Fatal("lost"); } finally { return 9; } }
    static String name(Throwable t) { return t.getClass().getName(); }
    static int divide(int a, int b) { return a / b; }
    static String run(int which) {
        try {
            switch (which) {
                case 0: return "" + divide(1, 0);
                case 1: { int[] a = new int[2]; a[2] = 1; return "x"; }
                case 2: { Object o = "s"; return "" + (Integer) o; }
                case 3: { String s = null; return "" + s.length(); }
                case 4: { int[] a = new int[-1]; return "x" + a.length; }
                case 5: { long z = 0; return "" + (5L % z); }
                case 6: throw null;
                case 7: { int[] a = null; return "" + a[0]; }
                case 8: { Node n = null; n.v = 1; return "x"; }
                case 9: return "" + "abc".charAt(10);
                case 10: return "" + Integer.parseInt("zz");
                default: return "none";
            }
        } catch (RuntimeException e) {
            return name(e);
        }
    }
    static class Node { int v; }
    public static void main(String[] args) {
        for (int i = 0; i <= 11; i++) System.out.println(i + " " + run(i));
        try { depth(5); } catch (AppException e) { System.out.println(e.getMessage() + " " + e.code); }
        System.out.println(fin(0) + " " + fin(1) + " " + fin(2));
        System.out.println(override());
        try {
            try { throw new IllegalStateException("inner"); }
            finally { System.out.println("cleanup"); }
        } catch (IllegalStateException e) { System.out.println("outer got " + e.getMessage()); }
        try {
            try { divide(1, 0); }
            catch (ArithmeticException e) { throw new AppException("wrapped", e); }
        } catch (AppException e) {
            System.out.println(e.getMessage() + " <- " + name(e.getCause()) + " " + (e.getCause() instanceof RuntimeException));
        }
        try { throw new Fatal("multi"); }
        catch (IllegalStateException | Fatal e) { System.out.println("multi-catch " + e.getMessage()); }
        try (Res a = new Res("A"); Res b = new Res("B")) {
            System.out.println("body");
            throw new Fatal("in body");
        } catch (Fatal e) { System.out.println("caught " + e.getMessage()); }
        Throwable t = new Fatal("tostring");
        System.out.println(t + " | " + new RuntimeException() + " | " + new AppException("m", 1));
        int caught = 0;
        for (int i = 0; i < 1000; i++) {
            try { if (i % 3 == 0) throw new Fatal("x" + i); caught--; }
            catch (Fatal e) { caught += 2; }
        }
        System.out.println(caught);
        try { Object o = new Object(); String s = (String) o; System.out.println(s); }
        catch (ClassCastException e) { System.out.println("cce"); }
        try { throw new Error("err"); } catch (Throwable th) { System.out.println(name(th) + " " + (th instanceof Exception)); }
    }
}
