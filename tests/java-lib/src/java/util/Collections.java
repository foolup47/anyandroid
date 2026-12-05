package java.util;

/** A subset, written from the public API documentation. */
public final class Collections {
    private Collections() {
    }

    public static <T extends Comparable<? super T>> void sort(List<T> list) {
        sort(list, null);
    }

    public static <T> void sort(List<T> list, Comparator<? super T> c) {
        Object[] a = list.toArray();
        Arrays.sort(a, (Comparator) c);
        for (int i = 0; i < a.length; i = i + 1) {
            @SuppressWarnings("unchecked")
            T t = (T) a[i];
            list.set(i, t);
        }
    }

    public static void reverse(List<?> list) {
        @SuppressWarnings("unchecked")
        List<Object> l = (List<Object>) list;
        for (int i = 0, j = l.size() - 1; i < j; i = i + 1, j = j - 1) {
            Object t = l.get(i);
            l.set(i, l.get(j));
            l.set(j, t);
        }
    }

    public static void swap(List<?> list, int i, int j) {
        @SuppressWarnings("unchecked")
        List<Object> l = (List<Object>) list;
        l.set(i, l.set(j, l.get(i)));
    }

    public static <T> T max(Collection<? extends T> coll, Comparator<? super T> c) {
        Iterator<? extends T> it = coll.iterator();
        T best = it.next();
        while (it.hasNext()) {
            T t = it.next();
            if (compare(c, t, best) > 0) best = t;
        }
        return best;
    }

    public static <T> T min(Collection<? extends T> coll, Comparator<? super T> c) {
        Iterator<? extends T> it = coll.iterator();
        T best = it.next();
        while (it.hasNext()) {
            T t = it.next();
            if (compare(c, t, best) < 0) best = t;
        }
        return best;
    }

    public static <T extends Object & Comparable<? super T>> T max(Collection<? extends T> coll) {
        return max(coll, null);
    }

    public static <T extends Object & Comparable<? super T>> T min(Collection<? extends T> coll) {
        return min(coll, null);
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static int compare(Comparator c, Object a, Object b) {
        return c == null ? ((Comparable) a).compareTo(b) : c.compare(a, b);
    }

    public static <T> Comparator<T> reverseOrder() {
        return new ReverseComparator<T>(null);
    }

    public static <T> Comparator<T> reverseOrder(Comparator<T> c) {
        return new ReverseComparator<T>(c);
    }

    private static final class ReverseComparator<T> implements Comparator<T> {
        private final Comparator<T> inner;

        ReverseComparator(Comparator<T> inner) {
            this.inner = inner;
        }

        public int compare(T a, T b) {
            return Collections.compare(inner, b, a);
        }
    }

    public static <T> List<T> emptyList() {
        return new UnmodifiableList<T>(new ArrayList<T>(0));
    }

    public static <T> List<T> singletonList(T o) {
        ArrayList<T> l = new ArrayList<T>(1);
        l.add(o);
        return new UnmodifiableList<T>(l);
    }

    public static <T> List<T> unmodifiableList(List<? extends T> list) {
        @SuppressWarnings("unchecked")
        List<T> l = (List<T>) list;
        return new UnmodifiableList<T>(l);
    }

    public static <K, V> Map<K, V> emptyMap() {
        return new HashMap<K, V>(0);
    }

    public static <T> Set<T> emptySet() {
        return new HashSet<T>(0);
    }

    /** Read-only view of a list. Mutators throw UnsupportedOperationException. */
    static final class UnmodifiableList<E> extends AbstractCollection<E> implements List<E> {
        private final List<E> list;

        UnmodifiableList(List<E> list) {
            this.list = list;
        }

        public int size() {
            return list.size();
        }

        public boolean isEmpty() {
            return list.isEmpty();
        }

        public boolean contains(Object o) {
            return list.contains(o);
        }

        public E get(int index) {
            return list.get(index);
        }

        public int indexOf(Object o) {
            return list.indexOf(o);
        }

        public int lastIndexOf(Object o) {
            return list.lastIndexOf(o);
        }

        public Object[] toArray() {
            return list.toArray();
        }

        public String toString() {
            return list.toString();
        }

        public Iterator<E> iterator() {
            final Iterator<E> it = list.iterator();
            return new Iterator<E>() {
                public boolean hasNext() {
                    return it.hasNext();
                }

                public E next() {
                    return it.next();
                }

                public void remove() {
                    throw new UnsupportedOperationException();
                }
            };
        }

        public E set(int index, E element) {
            throw new UnsupportedOperationException();
        }

        public void add(int index, E element) {
            throw new UnsupportedOperationException();
        }

        public boolean add(E e) {
            throw new UnsupportedOperationException();
        }

        public E remove(int index) {
            throw new UnsupportedOperationException();
        }

        public boolean remove(Object o) {
            throw new UnsupportedOperationException();
        }

        public void clear() {
            throw new UnsupportedOperationException();
        }

        public boolean addAll(Collection<? extends E> c) {
            throw new UnsupportedOperationException();
        }

        public boolean removeAll(Collection<?> c) {
            throw new UnsupportedOperationException();
        }

        public boolean retainAll(Collection<?> c) {
            throw new UnsupportedOperationException();
        }
    }
}
