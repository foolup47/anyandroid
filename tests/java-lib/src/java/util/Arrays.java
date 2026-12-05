package java.util;

/** A subset, written from the public API documentation. */
public final class Arrays {
    private Arrays() {
    }

    // ----- toString ----------------------------------------------------------------------

    public static String toString(Object[] a) {
        if (a == null) return "null";
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < a.length; i = i + 1) {
            if (i > 0) sb.append(", ");
            sb.append(a[i]);
        }
        return sb.append("]").toString();
    }

    public static String toString(int[] a) {
        if (a == null) return "null";
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < a.length; i = i + 1) {
            if (i > 0) sb.append(", ");
            sb.append(a[i]);
        }
        return sb.append("]").toString();
    }

    public static String toString(long[] a) {
        if (a == null) return "null";
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < a.length; i = i + 1) {
            if (i > 0) sb.append(", ");
            sb.append(a[i]);
        }
        return sb.append("]").toString();
    }

    public static String toString(char[] a) {
        if (a == null) return "null";
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < a.length; i = i + 1) {
            if (i > 0) sb.append(", ");
            sb.append(a[i]);
        }
        return sb.append("]").toString();
    }

    public static String toString(byte[] a) {
        if (a == null) return "null";
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < a.length; i = i + 1) {
            if (i > 0) sb.append(", ");
            sb.append((int) a[i]);
        }
        return sb.append("]").toString();
    }

    public static String toString(boolean[] a) {
        if (a == null) return "null";
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < a.length; i = i + 1) {
            if (i > 0) sb.append(", ");
            sb.append(a[i]);
        }
        return sb.append("]").toString();
    }

    // ----- copying -----------------------------------------------------------------------

    /** Native: the copy has the same runtime array type as the original. */
    public static native <T> T[] copyOf(T[] original, int newLength);

    /** Native: the copy has the same runtime array type as the original. */
    public static native <T> T[] copyOfRange(T[] original, int from, int to);

    public static int[] copyOf(int[] a, int newLength) {
        if (newLength < 0) throw new NegativeArraySizeException(String.valueOf(newLength));
        int[] r = new int[newLength];
        System.arraycopy(a, 0, r, 0, a.length < newLength ? a.length : newLength);
        return r;
    }

    public static long[] copyOf(long[] a, int newLength) {
        if (newLength < 0) throw new NegativeArraySizeException(String.valueOf(newLength));
        long[] r = new long[newLength];
        System.arraycopy(a, 0, r, 0, a.length < newLength ? a.length : newLength);
        return r;
    }

    public static char[] copyOf(char[] a, int newLength) {
        if (newLength < 0) throw new NegativeArraySizeException(String.valueOf(newLength));
        char[] r = new char[newLength];
        System.arraycopy(a, 0, r, 0, a.length < newLength ? a.length : newLength);
        return r;
    }

    public static byte[] copyOf(byte[] a, int newLength) {
        if (newLength < 0) throw new NegativeArraySizeException(String.valueOf(newLength));
        byte[] r = new byte[newLength];
        System.arraycopy(a, 0, r, 0, a.length < newLength ? a.length : newLength);
        return r;
    }

    public static boolean[] copyOf(boolean[] a, int newLength) {
        if (newLength < 0) throw new NegativeArraySizeException(String.valueOf(newLength));
        boolean[] r = new boolean[newLength];
        System.arraycopy(a, 0, r, 0, a.length < newLength ? a.length : newLength);
        return r;
    }

    private static int checkRange(int length, int from, int to) {
        if (from > to) throw new IllegalArgumentException(from + " > " + to);
        if (from < 0 || from > length) throw new ArrayIndexOutOfBoundsException();
        return to - from;
    }

    public static int[] copyOfRange(int[] a, int from, int to) {
        int n = checkRange(a.length, from, to);
        int[] r = new int[n];
        System.arraycopy(a, from, r, 0, a.length - from < n ? a.length - from : n);
        return r;
    }

    public static byte[] copyOfRange(byte[] a, int from, int to) {
        int n = checkRange(a.length, from, to);
        byte[] r = new byte[n];
        System.arraycopy(a, from, r, 0, a.length - from < n ? a.length - from : n);
        return r;
    }

    public static char[] copyOfRange(char[] a, int from, int to) {
        int n = checkRange(a.length, from, to);
        char[] r = new char[n];
        System.arraycopy(a, from, r, 0, a.length - from < n ? a.length - from : n);
        return r;
    }

    // ----- fill, equals, hashCode ----------------------------------------------------------

    public static void fill(int[] a, int v) {
        for (int i = 0; i < a.length; i = i + 1) a[i] = v;
    }

    public static void fill(long[] a, long v) {
        for (int i = 0; i < a.length; i = i + 1) a[i] = v;
    }

    public static void fill(char[] a, char v) {
        for (int i = 0; i < a.length; i = i + 1) a[i] = v;
    }

    public static void fill(byte[] a, byte v) {
        for (int i = 0; i < a.length; i = i + 1) a[i] = v;
    }

    public static void fill(boolean[] a, boolean v) {
        for (int i = 0; i < a.length; i = i + 1) a[i] = v;
    }

    public static void fill(Object[] a, Object v) {
        for (int i = 0; i < a.length; i = i + 1) a[i] = v;
    }

    public static boolean equals(int[] a, int[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i = i + 1) {
            if (a[i] != b[i]) return false;
        }
        return true;
    }

    public static boolean equals(byte[] a, byte[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i = i + 1) {
            if (a[i] != b[i]) return false;
        }
        return true;
    }

    public static boolean equals(char[] a, char[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i = i + 1) {
            if (a[i] != b[i]) return false;
        }
        return true;
    }

    public static boolean equals(Object[] a, Object[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i = i + 1) {
            if (!Objects.equals(a[i], b[i])) return false;
        }
        return true;
    }

    public static int hashCode(int[] a) {
        if (a == null) return 0;
        int h = 1;
        for (int i = 0; i < a.length; i = i + 1) h = 31 * h + a[i];
        return h;
    }

    public static int hashCode(Object[] a) {
        if (a == null) return 0;
        int h = 1;
        for (int i = 0; i < a.length; i = i + 1) h = 31 * h + Objects.hashCode(a[i]);
        return h;
    }

    // ----- sorting (stable merge sort for objects; any correct sort gives the same ints) ------

    public static void sort(int[] a) {
        sort(a, 0, a.length);
    }

    public static void sort(int[] a, int from, int to) {
        checkRange(a.length, from, to);
        int[] tmp = new int[to - from];
        mergeInts(a, tmp, from, to);
    }

    private static void mergeInts(int[] a, int[] tmp, int lo, int hi) {
        if (hi - lo < 2) return;
        int mid = (lo + hi) >>> 1;
        mergeInts(a, tmp, lo, mid);
        mergeInts(a, tmp, mid, hi);
        int i = lo;
        int j = mid;
        int k = 0;
        while (i < mid && j < hi) {
            if (a[j] < a[i]) { tmp[k] = a[j]; j = j + 1; } else { tmp[k] = a[i]; i = i + 1; }
            k = k + 1;
        }
        while (i < mid) { tmp[k] = a[i]; i = i + 1; k = k + 1; }
        while (j < hi) { tmp[k] = a[j]; j = j + 1; k = k + 1; }
        System.arraycopy(tmp, 0, a, lo, k);
    }

    public static void sort(long[] a) {
        long[] tmp = new long[a.length];
        mergeLongs(a, tmp, 0, a.length);
    }

    private static void mergeLongs(long[] a, long[] tmp, int lo, int hi) {
        if (hi - lo < 2) return;
        int mid = (lo + hi) >>> 1;
        mergeLongs(a, tmp, lo, mid);
        mergeLongs(a, tmp, mid, hi);
        int i = lo;
        int j = mid;
        int k = 0;
        while (i < mid && j < hi) {
            if (a[j] < a[i]) { tmp[k] = a[j]; j = j + 1; } else { tmp[k] = a[i]; i = i + 1; }
            k = k + 1;
        }
        while (i < mid) { tmp[k] = a[i]; i = i + 1; k = k + 1; }
        while (j < hi) { tmp[k] = a[j]; j = j + 1; k = k + 1; }
        System.arraycopy(tmp, 0, a, lo, k);
    }

    public static void sort(Object[] a) {
        sort(a, null);
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void sort(Object[] a, Comparator c) {
        Object[] tmp = new Object[a.length];
        mergeObjects(a, tmp, 0, a.length, c);
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static void mergeObjects(Object[] a, Object[] tmp, int lo, int hi, Comparator c) {
        if (hi - lo < 2) return;
        int mid = (lo + hi) >>> 1;
        mergeObjects(a, tmp, lo, mid, c);
        mergeObjects(a, tmp, mid, hi, c);
        int i = lo;
        int j = mid;
        int k = 0;
        while (i < mid && j < hi) {
            if (Collections.compare(c, a[j], a[i]) < 0) { tmp[k] = a[j]; j = j + 1; } else { tmp[k] = a[i]; i = i + 1; }
            k = k + 1;
        }
        while (i < mid) { tmp[k] = a[i]; i = i + 1; k = k + 1; }
        while (j < hi) { tmp[k] = a[j]; j = j + 1; k = k + 1; }
        System.arraycopy(tmp, 0, a, lo, k);
    }

    // ----- asList --------------------------------------------------------------------------

    /** Fixed-size list backed by the array: set writes through, add and remove throw. */
    public static <T> List<T> asList(T... a) {
        return new ArrayAsList<T>(a);
    }

    private static final class ArrayAsList<E> extends AbstractCollection<E> implements List<E> {
        private final E[] a;

        ArrayAsList(E[] array) {
            a = Objects.requireNonNull(array);
        }

        public int size() {
            return a.length;
        }

        public E get(int index) {
            return a[index];
        }

        public E set(int index, E element) {
            E old = a[index];
            a[index] = element;
            return old;
        }

        public int indexOf(Object o) {
            for (int i = 0; i < a.length; i = i + 1) {
                if (Objects.equals(o, a[i])) return i;
            }
            return -1;
        }

        public int lastIndexOf(Object o) {
            for (int i = a.length - 1; i >= 0; i = i - 1) {
                if (Objects.equals(o, a[i])) return i;
            }
            return -1;
        }

        public void add(int index, E element) {
            throw new UnsupportedOperationException();
        }

        public E remove(int index) {
            throw new UnsupportedOperationException();
        }

        public Object[] toArray() {
            Object[] out = new Object[a.length];
            System.arraycopy(a, 0, out, 0, a.length);
            return out;
        }

        public Iterator<E> iterator() {
            return new ArrayAsListIterator<E>(a);
        }
    }

    private static final class ArrayAsListIterator<E> implements Iterator<E> {
        private final E[] a;
        private int i;

        ArrayAsListIterator(E[] a) {
            this.a = a;
        }

        public boolean hasNext() {
            return i < a.length;
        }

        public E next() {
            if (i >= a.length) throw new NoSuchElementException();
            E e = a[i];
            i = i + 1;
            return e;
        }

        public void remove() {
            throw new UnsupportedOperationException();
        }
    }
}
