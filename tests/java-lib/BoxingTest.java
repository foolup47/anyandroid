import java.util.HashSet;

/** Box caches: == on valueOf results, autoboxing, equals/hashCode/compareTo of the boxes. */
public class BoxingTest {
    public static void main(String[] args) {
        System.out.println((Integer.valueOf(100) == Integer.valueOf(100)) + " " + (Integer.valueOf(127) == Integer.valueOf(127))
            + " " + (Integer.valueOf(128) == Integer.valueOf(128)) + " " + (Integer.valueOf(-128) == Integer.valueOf(-128))
            + " " + (Integer.valueOf(-129) == Integer.valueOf(-129)));
        Integer a = 127;
        Integer b = 127;
        Integer c = 1000;
        Integer d = 1000;
        System.out.println((a == b) + " " + (c == d) + " " + c.equals(d) + " " + (c.intValue() == d.intValue()));
        Long l1 = 5L;
        Long l2 = 5L;
        Long l3 = 500L;
        Long l4 = 500L;
        System.out.println((l1 == l2) + " " + (l3 == l4) + " " + l3.equals(l4) + " " + l3.equals(Integer.valueOf(500)));
        System.out.println((Long.valueOf(-128L) == Long.valueOf(-128L)) + " " + (Long.valueOf(128L) == Long.valueOf(128L)));
        Short s1 = 10;
        Short s2 = 10;
        Short s3 = 1000;
        Short s4 = 1000;
        System.out.println((s1 == s2) + " " + (s3 == s4) + " " + s3.equals(s4) + " " + s3.shortValue());
        Byte y1 = (byte) -5;
        Byte y2 = (byte) -5;
        System.out.println((y1 == y2) + " " + y1.equals(y2) + " " + y1.byteValue() + " " + y1.hashCode());
        Character c1 = 'a';
        Character c2 = 'a';
        Character c3 = '\u1234';
        Character c4 = '\u1234';
        System.out.println((c1 == c2) + " " + (c3 == c4) + " " + c3.equals(c4) + " " + (Character.valueOf((char) 127) == Character.valueOf((char) 127))
            + " " + (Character.valueOf((char) 128) == Character.valueOf((char) 128)));
        Boolean t1 = true;
        Boolean t2 = Boolean.valueOf(true);
        System.out.println((t1 == t2) + " " + (t1 == Boolean.TRUE) + " " + (Boolean.valueOf(false) == Boolean.FALSE) + " " + t1.hashCode() + " " + Boolean.FALSE.hashCode());
        System.out.println(Integer.valueOf(5).hashCode() + " " + Long.valueOf(4294967297L).hashCode() + " " + Short.valueOf((short) -3).hashCode()
            + " " + Character.valueOf('A').hashCode());
        System.out.println(Integer.valueOf(3).compareTo(Integer.valueOf(9)) + " " + Integer.valueOf(9).compareTo(Integer.valueOf(3)) + " "
            + Integer.valueOf(4).compareTo(Integer.valueOf(4)) + " " + Long.valueOf(-1L).compareTo(Long.valueOf(1L))
            + " " + Character.valueOf('b').compareTo(Character.valueOf('a')));
        Comparable<Integer> cmp = Integer.valueOf(10);
        System.out.println(cmp.compareTo(Integer.valueOf(11)));
        Object o = Integer.valueOf(7);
        System.out.println((o instanceof Integer) + " " + (o instanceof Number) + " " + (o instanceof Long) + " " + (o instanceof Comparable));
        HashSet<Object> set = new HashSet<Object>();
        set.add(Integer.valueOf(1));
        set.add(Long.valueOf(1L));
        set.add(Short.valueOf((short) 1));
        System.out.println(set.size() + " " + set.contains(Integer.valueOf(1)) + " " + set.contains(Byte.valueOf((byte) 1)));
        int sum = 0;
        Integer boxed = 0;
        for (int i = 0; i < 200; i = i + 1) {
            boxed = boxed + 1;
            sum = sum + boxed;
        }
        System.out.println(sum + " " + boxed);
    }
}
