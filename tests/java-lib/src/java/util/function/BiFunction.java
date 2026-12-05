package java.util.function;

/** Written from the public API documentation. */
public interface BiFunction<T, U, R> {
    R apply(T t, U u);

    default <V> BiFunction<T, U, V> andThen(Function<? super R, ? extends V> after) {
        java.util.Objects.requireNonNull(after);
        return (T t, U u) -> after.apply(apply(t, u));
    }
}
