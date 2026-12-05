import java.util.*;
import java.util.function.*;

/** java.util.function and the default methods of Map/Collection/Iterable/Iterator. Oracle: a real JVM. */
public class FunctionTest {
    static class MyMap extends HashMap<String, Integer> {}

    public static void main(String[] args) {
        Function<Integer, Integer> inc = x -> x + 1;
        Function<Integer, Integer> dbl = x -> x * 2;
        System.out.println(inc.andThen(dbl).apply(3) + " " + inc.compose(dbl).apply(3) + " " + Function.<String>identity().apply("id"));
        BiFunction<Integer, Integer, Integer> add = (a, b) -> a + b;
        System.out.println(add.andThen(dbl).apply(2, 3));
        Predicate<String> empty = String::isEmpty;
        System.out.println(empty.negate().test("x") + " " + empty.or(s -> s.length() > 3).test("long!") + " " + empty.and(s -> true).test("a")
            + " " + Predicate.isEqual("a").test("a") + " " + Predicate.not(empty).test(""));
        StringBuilder log = new StringBuilder();
        Consumer<String> c1 = s -> log.append("1").append(s);
        c1.andThen(s -> log.append("2").append(s)).accept("x");
        BiConsumer<String, Integer> bc = (k, v) -> log.append(k).append(v);
        bc.andThen((k, v) -> log.append("!")).accept("k", 5);
        System.out.println(log);
        Supplier<String> sup = () -> "sup";
        IntBinaryOperator mx = Math::max;
        System.out.println(sup.get() + " " + mx.applyAsInt(3, 9) + " " + BinaryOperator.<Integer>minBy((Comparator<Integer>) (p, q) -> p - q).apply(4, 2));

        Map<String, Integer> m = new HashMap<>();
        m.put("a", 1);
        m.computeIfAbsent("b", k -> 2);
        m.computeIfAbsent("a", k -> 99);
        m.computeIfPresent("a", (k, v) -> v + 10);
        m.compute("c", (k, v) -> v == null ? 7 : v + 1);
        m.compute("c", (k, v) -> v == null ? 7 : v + 1);
        m.merge("a", 5, (o, n) -> o + n);
        m.merge("d", 5, (o, n) -> o + n);
        System.out.println(m + " " + m.getOrDefault("zz", -1) + " " + m.putIfAbsent("a", 0) + " " + m.putIfAbsent("e", 0));
        System.out.println(m.remove("a", 0) + " " + m.remove("e", 0) + " " + m.replace("b", 2, 20) + " " + m.replace("b", 30) + " " + m.replace("nope", 1));
        m.replaceAll((k, v) -> v * 2);
        StringBuilder fe = new StringBuilder();
        m.forEach((k, v) -> fe.append(k).append('=').append(v).append(';'));
        System.out.println(fe);
        m.computeIfPresent("b", (k, v) -> null);
        m.compute("c", (k, v) -> null);
        System.out.println(m);
        // A Map subclass inherits the defaults.
        MyMap mm = new MyMap();
        mm.merge("x", 1, (o, n) -> o + n);
        mm.merge("x", 1, (o, n) -> o + n);
        System.out.println(mm);

        List<Integer> list = new ArrayList<>(Arrays.asList(1, 2, 3, 4, 5, 6));
        System.out.println(list.removeIf(x -> x % 2 == 0) + " " + list + " " + list.removeIf(x -> x > 100));
        StringBuilder it = new StringBuilder();
        list.forEach(x -> it.append(x).append(','));
        list.iterator().forEachRemaining(x -> it.append('<').append(x));
        System.out.println(it);
        Set<String> set = new HashSet<>(Arrays.asList("p", "q", "r"));
        set.removeIf(s -> s.equals("q"));
        System.out.println(set);
        try {
            m.merge("k", null, (o, n) -> o);
        } catch (NullPointerException e) {
            System.out.println("npe");
        }
    }
}
