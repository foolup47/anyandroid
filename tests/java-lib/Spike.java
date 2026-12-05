import java.util.ArrayList;

/** Spike program: uses our java.util.ArrayList the way an app would. Run on a JVM and on the VM. */
public class Spike {
    public static void main(String[] args) {
        ArrayList<String> l = new ArrayList<String>();
        for (int i = 0; i < 25; i = i + 1) l.add("v" + i);
        System.out.println(l.size());
        System.out.println(l.get(0) + "/" + l.get(24));
        System.out.println(l.indexOf("v17"));
        System.out.println(l.set(3, "X"));
        System.out.println(l.get(3));
        System.out.println(l);
        // Known deviation until the boxing classes are written in Java (docs/LIBRARY_PLAN.md, section 2).
        Integer a = Integer.valueOf(100);
        Integer b = Integer.valueOf(100);
        System.out.println("BOXCACHE " + (a == b));
    }
}
