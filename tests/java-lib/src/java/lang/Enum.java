package java.lang;

/** Base class of every enum. Written from the public API documentation. */
public abstract class Enum<E extends Enum<E>> implements Comparable<E> {
    private final String name;
    private final int ordinal;

    protected Enum(String name, int ordinal) {
        this.name = name;
        this.ordinal = ordinal;
    }

    public final String name() {
        return name;
    }

    public final int ordinal() {
        return ordinal;
    }

    public String toString() {
        return name;
    }

    public final boolean equals(Object other) {
        return this == other;
    }

    public final int hashCode() {
        return System.identityHashCode(this);
    }

    public final int compareTo(E other) {
        return ordinal - ((Enum<?>) other).ordinal;
    }

    /** The enum class. (An enum constant with its own body would report its subclass: see compat/tracker.json.) */
    public final Class<E> getDeclaringClass() {
        @SuppressWarnings("unchecked")
        Class<E> r = (Class<E>) getClass();
        return r;
    }

    /** The compiler-generated Foo.valueOf(String) calls this. */
    public static <T extends Enum<T>> T valueOf(Class<T> enumClass, String name) {
        if (name == null) throw new NullPointerException("Name is null");
        T[] all = enumClass.getEnumConstants();
        for (int i = 0; i < all.length; i = i + 1) {
            if (all[i].name().equals(name)) return all[i];
        }
        throw new IllegalArgumentException("No enum constant " + enumClass.getCanonicalName() + "." + name);
    }
}
