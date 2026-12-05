package java.lang;

/** Written from the public API documentation. */
public interface Iterable<T> {
    java.util.Iterator<T> iterator();

    default void forEach(java.util.function.Consumer<? super T> action) {
        java.util.Objects.requireNonNull(action);
        for (java.util.Iterator<T> it = iterator(); it.hasNext(); ) {
            action.accept(it.next());
        }
    }
}
