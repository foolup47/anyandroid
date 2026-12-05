public class L { public static void main(String[] a) { Runnable r = () -> System.out.println("x" + a.length); r.run(); } }
