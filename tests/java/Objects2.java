// Apache-2.0. Classes, fields, dispatch, interfaces, static initialisation.
interface Shape { int area(); default String describe() { return name() + ":" + area(); } String name(); }
abstract class Base implements Shape {
    static int created = 0;
    protected final int id;
    Base() { id = ++created; }
    public String name() { return "base" + id; }
    public String toString() { return "<" + describe() + ">"; }
}
class Rect extends Base {
    final int w, h;
    Rect(int w, int h) { super(); this.w = w; this.h = h; }
    Rect(int s) { this(s, s); }
    public int area() { return w * h; }
    public String name() { return "rect" + id; }
}
class Sq extends Rect {
    Sq(int s) { super(s); }
    public String name() { return "sq/" + super.name(); }
}
class Circle extends Base {
    final long r;
    Circle(long r) { this.r = r; }
    public int area() { return (int) (3 * r * r); }
}
class Wide {
    long l = 0x1122334455667788L;
    double d = 2.5;
    float f = 1.25f;
    byte b = -3;
    short s = -300;
    char c = 'k';
    boolean z = true;
    int[] arr = new int[2];
    String str = "init";
}
class Node { int val; Node next; Node(int v, Node n) { val = v; next = n; } }
class Tree {
    int key; Tree left, right;
    Tree(int k) { key = k; }
    static Tree insert(Tree t, int k) {
        if (t == null) return new Tree(k);
        if (k < t.key) t.left = insert(t.left, k); else t.right = insert(t.right, k);
        return t;
    }
    static void inorder(Tree t, StringBuilder sb) {
        if (t == null) return;
        inorder(t.left, sb); sb.append(t.key).append(' '); inorder(t.right, sb);
    }
    static int height(Tree t) { return t == null ? 0 : 1 + Math.max(height(t.left), height(t.right)); }
}
class Config {
    static final int LIMIT = 100;
    static final String NAME = "cfg";
    static final long BIG = 1L << 40;
    static final double RATIO = 0.5;
    static final boolean ON = true;
    static final char SEP = ';';
    static int counter;
    static int[] table = new int[5];
    static String computed;
    static { for (int i = 0; i < table.length; i++) table[i] = i * i; counter = 10; computed = NAME + LIMIT; }
    static int next() { return ++counter; }
}
public class Objects2 {
    interface Op { int apply(int a, int b); }
    static class Add implements Op { public int apply(int a, int b) { return a + b; } }
    static class Mul implements Op { public int apply(int a, int b) { return a * b; } }
    private int secret = 7;
    private int bump() { return ++secret; }
    class Inner { int peek() { return secret * 2 + bump(); } }
    static int fold(Op op, int[] xs, int init) { int r = init; for (int x : xs) r = op.apply(r, x); return r; }
    public static void main(String[] args) {
        Shape[] shapes = { new Rect(3, 4), new Sq(5), new Circle(2), new Rect(2) };
        int total = 0;
        for (Shape s : shapes) { System.out.println(s); total += s.area(); }
        System.out.println(total + " " + Base.created);
        Object o = shapes[1];
        System.out.println((o instanceof Rect) + " " + (o instanceof Sq) + " " + (o instanceof Circle) + " " + (o instanceof Shape) + " " + (o instanceof Base));
        System.out.println(o.getClass().getName() + " " + o.getClass().getSimpleName());
        Rect r = (Rect) o;
        System.out.println(r.w + r.h);
        Wide w = new Wide();
        System.out.println(w.l + " " + w.d + " " + w.f + " " + w.b + " " + w.s + " " + (int) w.c + " " + w.z + " " + w.arr.length + " " + w.str);
        w.l += 1; w.d *= 2; w.b--; w.s -= 5; w.c++; w.z = !w.z; w.str += "!";
        System.out.println(w.l + " " + w.d + " " + w.f + " " + w.b + " " + w.s + " " + (int) w.c + " " + w.z + " " + w.str);
        Node head = null;
        for (int i = 1; i <= 5; i++) head = new Node(i * i, head);
        int sum = 0, len = 0;
        for (Node n = head; n != null; n = n.next) { sum += n.val; len++; }
        System.out.println(sum + " " + len + " " + head.val);
        Tree t = null;
        int[] keys = {50, 30, 70, 20, 40, 60, 80, 35, 45, 65};
        for (int k : keys) t = Tree.insert(t, k);
        StringBuilder sb = new StringBuilder();
        Tree.inorder(t, sb);
        System.out.println(sb.toString().trim() + " h=" + Tree.height(t));
        System.out.println(Config.LIMIT + " " + Config.NAME + " " + Config.BIG + " " + (int) (Config.RATIO * 10) + " " + Config.ON + " " + Config.SEP);
        System.out.println(Config.counter + " " + Config.next() + " " + Config.next() + " " + Config.table[4] + " " + Config.computed);
        System.out.println(fold(new Add(), new int[]{1, 2, 3, 4}, 0) + " " + fold(new Mul(), new int[]{1, 2, 3, 4}, 1));
        Op sub = new Op() { public int apply(int a, int b) { return a - b; } };
        System.out.println(fold(sub, new int[]{1, 2, 3}, 100));
        Objects2 outer = new Objects2();
        Objects2.Inner in = outer.new Inner();
        System.out.println(in.peek() + " " + outer.secret);
        Object a = "str", b = Integer.valueOf(5);
        System.out.println(a.equals("str") + " " + b.equals(Integer.valueOf(5)) + " " + a.hashCode() + " " + b.hashCode());
        Object same = shapes[0];
        System.out.println(same.equals(shapes[0]) + " " + same.equals(shapes[1]));
    }
}
