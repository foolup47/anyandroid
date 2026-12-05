import java.util.ArrayList;
import java.util.ConcurrentModificationException;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * HashMap/HashSet iteration order against a real JVM: many insertion sequences, sizes that cross the
 * resize thresholds, initial capacities, bulk constructors, removals, colliding keys.
 */
public class HashOrderTest {
    static int seed = 20261205;

    static int rnd(int n) {
        seed = seed * 1103515245 + 12345;
        return ((seed >>> 8) & 0x7fffff) % n;
    }

    /** Key whose hash code is chosen by the test, to force collisions. */
    static final class K {
        final int id;
        final int h;

        K(int id, int h) {
            this.id = id;
            this.h = h;
        }

        public int hashCode() {
            return h;
        }

        public boolean equals(Object o) {
            return o instanceof K && ((K) o).id == id;
        }

        public String toString() {
            return "K" + id;
        }
    }

    static void ints() {
        int[] sizes = {0, 1, 5, 12, 13, 24, 25, 48, 49, 100, 400};
        int[] ranges = {10, 100, 100000, 2000000000};
        for (int s = 0; s < sizes.length; s = s + 1) {
            for (int r = 0; r < ranges.length; r = r + 1) {
                HashMap<Integer, String> m = new HashMap<Integer, String>();
                HashSet<Integer> set = new HashSet<Integer>();
                for (int i = 0; i < sizes[s]; i = i + 1) {
                    int k = rnd(ranges[r]) - (r == 3 ? 1000000000 : 0);
                    m.put(Integer.valueOf(k), "v" + i);
                    set.add(Integer.valueOf(k));
                }
                System.out.println("ints " + sizes[s] + "/" + ranges[r] + " " + m.size() + " " + m.keySet());
                System.out.println("set " + set);
            }
        }
    }

    static void strings() {
        for (int n = 0; n < 60; n = n + 7) {
            HashMap<String, Integer> m = new HashMap<String, Integer>();
            for (int i = 0; i < n * 3; i = i + 1) {
                m.put("key" + rnd(n * 2 + 1) + (i % 3 == 0 ? "x" : ""), Integer.valueOf(i));
            }
            System.out.println("str " + n + " " + m);
        }
        HashSet<String> words = new HashSet<String>();
        String[] w = {"apple", "banana", "cherry", "date", "elderberry", "fig", "grape", "honeydew", "kiwi",
            "lemon", "mango", "nectarine", "orange", "papaya", "quince", "raspberry", "strawberry", "tangerine"};
        for (int i = 0; i < w.length; i = i + 1) {
            words.add(w[i]);
            System.out.println("words " + (i + 1) + " " + words);
        }
    }

    static void capacities() {
        int[] caps = {0, 1, 2, 3, 5, 8, 16, 17, 33, 100};
        for (int c = 0; c < caps.length; c = c + 1) {
            HashMap<Integer, Integer> m = new HashMap<Integer, Integer>(caps[c]);
            HashSet<Integer> s = new HashSet<Integer>(caps[c]);
            for (int i = 0; i < 70; i = i + 1) {
                int k = rnd(5000);
                m.put(Integer.valueOf(k), Integer.valueOf(i));
                s.add(Integer.valueOf(k));
                if (i == 0 || i == 2 || i == 6 || i == 13 || i == 26 || i == 69) {
                    System.out.println("cap " + caps[c] + " n=" + (i + 1) + " " + m.keySet() + " " + s);
                }
            }
        }
        HashMap<Integer, Integer> lf = new HashMap<Integer, Integer>(4, 2.0f);
        for (int i = 0; i < 30; i = i + 1) lf.put(Integer.valueOf(rnd(1000)), Integer.valueOf(i));
        System.out.println("lf2 " + lf.keySet());
        HashMap<Integer, Integer> lf2 = new HashMap<Integer, Integer>(16, 0.5f);
        for (int i = 0; i < 30; i = i + 1) lf2.put(Integer.valueOf(rnd(1000)), Integer.valueOf(i));
        System.out.println("lf.5 " + lf2.keySet());
    }

    static void bulk() {
        int[] sizes = {1, 3, 12, 13, 24, 25, 97, 200};
        for (int s = 0; s < sizes.length; s = s + 1) {
            ArrayList<Integer> src = new ArrayList<Integer>();
            HashMap<Integer, Integer> srcMap = new HashMap<Integer, Integer>();
            for (int i = 0; i < sizes[s]; i = i + 1) {
                int k = rnd(100000);
                src.add(Integer.valueOf(k));
                srcMap.put(Integer.valueOf(k), Integer.valueOf(i));
            }
            HashSet<Integer> fromList = new HashSet<Integer>(src);
            HashMap<Integer, Integer> copy = new HashMap<Integer, Integer>(srcMap);
            HashMap<Integer, Integer> into = new HashMap<Integer, Integer>();
            into.put(Integer.valueOf(7), Integer.valueOf(7));
            into.putAll(srcMap);
            HashMap<Integer, Integer> intoSmall = new HashMap<Integer, Integer>(2);
            intoSmall.putAll(srcMap);
            System.out.println("bulk " + sizes[s] + " " + fromList);
            System.out.println("copy " + copy.keySet());
            System.out.println("putAll " + into.keySet());
            System.out.println("putAllSmall " + intoSmall.keySet());
            HashSet<Integer> addAll = new HashSet<Integer>();
            addAll.addAll(src);
            System.out.println("addAll " + addAll);
        }
    }

    static void collisions() {
        // Not covered: a bucket holding 9+ nodes in a table of 64+ slots. The JDK turns it into a tree
        // whose iteration order differs from ours (listed in compat/tracker.json), so the all-in-one-bucket
        // modes stop at 10 keys, where the table has not reached 64 yet.
        for (int mode = 0; mode < 4; mode = mode + 1) {
            int[] sizes = mode == 0 || mode == 2 ? new int[] {5, 8, 9, 10} : new int[] {5, 8, 9, 10, 11, 17};
            for (int s = 0; s < sizes.length; s = s + 1) {
                HashMap<K, Integer> m = new HashMap<K, Integer>();
                for (int i = 0; i < sizes[s]; i = i + 1) {
                    int h = mode == 0 ? 42 : mode == 1 ? (i % 3) * 16 : mode == 2 ? i * 64 : rnd(4) * 65536 + i % 2;
                    m.put(new K(i, h), Integer.valueOf(i));
                }
                System.out.println("coll " + mode + "/" + sizes[s] + " " + m.keySet());
            }
        }
    }

    static void removals() {
        HashMap<Integer, Integer> m = new HashMap<Integer, Integer>();
        for (int i = 0; i < 60; i = i + 1) m.put(Integer.valueOf(rnd(300)), Integer.valueOf(i));
        System.out.println("rm0 " + m.keySet());
        for (int i = 0; i < 20; i = i + 1) m.remove(Integer.valueOf(rnd(300)));
        System.out.println("rm1 " + m.keySet());
        Iterator<Integer> it = m.keySet().iterator();
        while (it.hasNext()) {
            if (it.next().intValue() % 3 == 0) it.remove();
        }
        System.out.println("rm2 " + m.keySet() + " " + m.size());
        for (int i = 0; i < 40; i = i + 1) m.put(Integer.valueOf(rnd(300)), Integer.valueOf(i));
        System.out.println("rm3 " + m.keySet());
        m.clear();
        System.out.println("rm4 " + m + " " + m.isEmpty());
        for (int i = 0; i < 20; i = i + 1) m.put(Integer.valueOf(rnd(300)), Integer.valueOf(i));
        System.out.println("rm5 " + m);
        Iterator<Map.Entry<Integer, Integer>> eit = m.entrySet().iterator();
        while (eit.hasNext()) {
            Map.Entry<Integer, Integer> e = eit.next();
            if (e.getValue().intValue() % 2 == 0) eit.remove(); else e.setValue(Integer.valueOf(-1));
        }
        System.out.println("rm6 " + m);
        System.out.println("vals " + m.values());
        HashSet<Integer> s = new HashSet<Integer>();
        for (int i = 0; i < 30; i = i + 1) s.add(Integer.valueOf(rnd(100)));
        s.removeAll(firstTen(s));
        System.out.println("set-rm " + s);
    }

    static List<Integer> firstTen(Set<Integer> s) {
        ArrayList<Integer> l = new ArrayList<Integer>();
        Iterator<Integer> it = s.iterator();
        while (it.hasNext() && l.size() < 10) l.add(it.next());
        return l;
    }

    static void api() {
        HashMap<String, Integer> m = new HashMap<String, Integer>();
        System.out.println(m.put("a", Integer.valueOf(1)) + " " + m.put("a", Integer.valueOf(2)) + " " + m.get("a"));
        System.out.println(m.get("zz") + " " + m.getOrDefault("zz", Integer.valueOf(9)) + " " + m.containsKey("a") + " " + m.containsValue(Integer.valueOf(2)));
        System.out.println(m.putIfAbsent("a", Integer.valueOf(5)) + " " + m.putIfAbsent("b", Integer.valueOf(5)) + " " + m);
        m.put(null, Integer.valueOf(0));
        m.put("n", null);
        System.out.println(m + " " + m.get(null) + " " + m.containsKey("n") + " " + m.get("n") + " " + m.size());
        System.out.println(m.remove("a") + " " + m.remove("nope") + " " + m.remove(null) + " " + m);
        HashMap<String, Integer> o = new HashMap<String, Integer>();
        o.put("b", Integer.valueOf(5));
        o.put("n", null);
        System.out.println(m.equals(o) + " " + (m.hashCode() == o.hashCode()) + " " + m.keySet().equals(o.keySet()));
        System.out.println(m.keySet().contains("b") + " " + m.values().contains(null) + " " + m.entrySet().size());
        try {
            for (String k : m.keySet()) {
                m.put(k + "!", Integer.valueOf(1));
            }
            System.out.println("no CME");
        } catch (ConcurrentModificationException e) {
            System.out.println("CME " + e.getMessage());
        }
        Iterator<String> it = new HashSet<String>().iterator();
        try {
            it.next();
        } catch (java.util.NoSuchElementException e) {
            System.out.println("NSEE");
        }
        HashSet<String> hs = new HashSet<String>();
        System.out.println(hs.add("x") + " " + hs.add("x") + " " + hs.contains("x") + " " + hs.remove("x") + " " + hs.remove("x") + " " + hs);
        hs.add("p");
        hs.add("q");
        HashSet<String> hs2 = new HashSet<String>();
        hs2.add("q");
        hs2.add("p");
        System.out.println(hs.equals(hs2) + " " + (hs.hashCode() == hs2.hashCode()) + " " + hs.containsAll(hs2));
        Object[] arr = hs.toArray();
        System.out.println(arr.length + " " + java.util.Arrays.toString(hs.toArray(new String[0])));
        Set<Long> ls = new HashSet<Long>();
        for (long i = 0; i < 40; i = i + 1) ls.add(Long.valueOf(i * 4294967297L - 20));
        System.out.println("longs " + ls);
        Set<Character> cs = new HashSet<Character>();
        for (int i = 0; i < 26; i = i + 1) cs.add(Character.valueOf((char) ('z' - i * 3 % 26)));
        System.out.println("chars " + cs);
        Set<Boolean> bs = new HashSet<Boolean>();
        bs.add(Boolean.TRUE);
        bs.add(Boolean.FALSE);
        System.out.println("bools " + bs);
    }

    public static void main(String[] args) {
        ints();
        strings();
        capacities();
        bulk();
        collisions();
        removals();
        api();
    }
}
