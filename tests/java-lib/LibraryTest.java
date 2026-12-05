import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** Enum, Collections and Arrays against a real JVM. */
public class LibraryTest {
    enum Color { RED, GREEN, BLUE }

    enum Planet {
        MERCURY(3), VENUS(6);
        final int size;

        Planet(int size) {
            this.size = size;
        }
    }

    static void enums() {
        Color c = Color.GREEN;
        System.out.println(c + " " + c.name() + " " + c.ordinal() + " " + Color.values().length);
        System.out.println(Color.valueOf("BLUE") + " " + (Color.valueOf("RED") == Color.RED) + " " + c.equals(Color.GREEN) + " " + c.compareTo(Color.BLUE) + " " + Color.BLUE.compareTo(Color.RED));
        try {
            Color.valueOf("PURPLE");
        } catch (IllegalArgumentException e) {
            System.out.println("IAE " + e.getMessage());
        }
        try {
            Color.valueOf(null);
        } catch (NullPointerException e) {
            System.out.println("NPE " + e.getMessage());
        }
        System.out.println(Planet.VENUS.size + " " + Planet.valueOf("MERCURY") + " " + Planet.VENUS.getDeclaringClass().getName());
        switch (c) {
            case RED:
                System.out.println("red");
                break;
            case GREEN:
                System.out.println("green");
                break;
            default:
                System.out.println("other");
        }
        HashMap<Color, Integer> m = new HashMap<Color, Integer>();
        m.put(Color.BLUE, 1);
        System.out.println(m.get(Color.BLUE) + " " + m.get(Color.RED));
        List<Color> cs = new ArrayList<Color>(Arrays.asList(Color.BLUE, Color.RED, Color.GREEN));
        Collections.sort(cs);
        System.out.println(cs);
    }

    static void collections() {
        List<Integer> l = new ArrayList<Integer>();
        int[] v = {5, 3, 9, 1, 7, 3, 8, 2, 6, 4, 0, -4, 300, -300};
        for (int i = 0; i < v.length; i = i + 1) l.add(Integer.valueOf(v[i]));
        Collections.sort(l);
        System.out.println(l);
        Collections.reverse(l);
        System.out.println(l + " " + Collections.max(l) + " " + Collections.min(l));
        Collections.swap(l, 0, l.size() - 1);
        System.out.println(l);
        Collections.sort(l, Collections.<Integer>reverseOrder());
        System.out.println(l);
        List<String> w = new ArrayList<String>();
        String[] ws = {"pear", "fig", "apple", "kiwi", "date", "banana", "cherry"};
        for (int i = 0; i < ws.length; i = i + 1) w.add(ws[i]);
        Collections.sort(w);
        System.out.println(w);
        Collections.sort(w, new Comparator<String>() {
            public int compare(String a, String b) {
                return a.length() - b.length();
            }
        });
        System.out.println(w + " (stable by length)");
        List<String> ro = Collections.unmodifiableList(w);
        System.out.println(ro.size() + " " + ro.get(0) + " " + ro);
        try {
            ro.add("x");
        } catch (UnsupportedOperationException e) {
            System.out.println("UOE");
        }
        System.out.println(Collections.emptyList() + " " + Collections.singletonList("one") + " " + Collections.emptyMap() + " " + Collections.emptySet());
        try {
            Collections.emptyList().add(null);
        } catch (UnsupportedOperationException e) {
            System.out.println("UOE2");
        }
    }

    static void arrays() {
        int[] a = {4, 2, 9, 1, -5, 7, 7, 0, 100000, -100000};
        int[] b = Arrays.copyOf(a, 5);
        int[] c = Arrays.copyOf(a, 13);
        System.out.println(Arrays.toString(b) + " " + Arrays.toString(c));
        System.out.println(Arrays.toString(Arrays.copyOfRange(a, 2, 6)) + " " + Arrays.toString(Arrays.copyOfRange(a, 8, 14)));
        Arrays.sort(a);
        System.out.println(Arrays.toString(a));
        long[] ls = {5L, -1L, 4294967296L, 3L};
        Arrays.sort(ls);
        System.out.println(Arrays.toString(ls));
        String[] s = {"b", "c", "a", "d"};
        String[] s2 = Arrays.copyOf(s, 6);
        System.out.println(Arrays.toString(s2) + " " + s2.getClass().getSimpleName() + " " + s2.length);
        Arrays.sort(s);
        System.out.println(Arrays.toString(s));
        Integer[] boxed = {3, 1, 2};
        Arrays.sort(boxed, new Comparator<Integer>() {
            public int compare(Integer x, Integer y) {
                return y.compareTo(x);
            }
        });
        System.out.println(Arrays.toString(boxed));
        char[] ch = {'x', 'y'};
        byte[] by = {1, -2};
        boolean[] bo = {true, false};
        System.out.println(Arrays.toString(ch) + Arrays.toString(by) + Arrays.toString(bo) + Arrays.toString((int[]) null));
        int[] f = new int[4];
        Arrays.fill(f, 7);
        System.out.println(Arrays.toString(f) + " " + Arrays.equals(f, new int[] {7, 7, 7, 7}) + " " + Arrays.equals(f, new int[] {7}) + " " + Arrays.hashCode(f));
        List<String> asl = Arrays.asList("p", "q", "r");
        asl.set(1, "Q");
        System.out.println(asl + " " + asl.size() + " " + asl.indexOf("r") + " " + asl.contains("p"));
        try {
            asl.add("z");
        } catch (UnsupportedOperationException e) {
            System.out.println("UOE");
        }
        Object[] arr = asl.toArray();
        String[] sarr = asl.toArray(new String[0]);
        String[] big = asl.toArray(new String[5]);
        System.out.println(arr.length + " " + sarr.length + " " + Arrays.toString(big));
        ArrayList<String> al = new ArrayList<String>(asl);
        System.out.println(al + " " + al.containsAll(asl) + " " + al.addAll(asl) + " " + al.size());
        try {
            Arrays.copyOf(a, -1);
        } catch (NegativeArraySizeException e) {
            System.out.println("NASE " + e.getMessage());
        }
        Map<String, List<Integer>> multi = new HashMap<String, List<Integer>>();
        multi.put("k", Arrays.asList(1, 2));
        System.out.println(multi);
    }

    public static void main(String[] args) {
        enums();
        collections();
        arrays();
    }
}
