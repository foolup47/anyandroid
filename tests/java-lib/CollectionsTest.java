import java.util.ArrayList;
import java.util.Arrays;
import java.util.Iterator;
import java.util.List;
import java.util.Objects;

/** Runs the same way on a JVM and on the interpreter with our library as the boot DEX. */
public class CollectionsTest {
    public static void main(String[] args) {
        List<String> l = new ArrayList<String>();
        l.add("a");
        l.add("b");
        l.add("c");
        System.out.println(l.size());
        System.out.println(l.isEmpty());
        System.out.println(l);
        System.out.println(l.get(1));
        System.out.println(l.indexOf("c") + " " + l.lastIndexOf("a"));
        l.add(1, "x");
        System.out.println(l);
        System.out.println(l.set(0, "z"));
        System.out.println(l);
        System.out.println(l.remove(2));
        System.out.println(l);
        System.out.println(l.remove("x"));
        System.out.println(l);
        System.out.println(l.contains("b"));
        Iterator<String> it = l.iterator();
        while (it.hasNext()) {
            System.out.println(it.next());
        }
        l.clear();
        System.out.println(l.size() + " " + l);

        ArrayList<Integer> big = new ArrayList<Integer>();
        for (int i = 0; i < 100; i = i + 1) big.add(Integer.valueOf(i));
        System.out.println(big.size() + " " + big.get(99));
        Object[] arr = big.toArray();
        System.out.println(Arrays.toString(arr));
        System.out.println(Objects.equals(null, null) + " " + Objects.equals("a", "a") + " " + Objects.toString(null));
    }
}
