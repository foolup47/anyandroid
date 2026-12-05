package java.util;

/**
 * A resizable array. Written from the public API documentation and from behaviour observed on a
 * real JVM, not from OpenJDK source.
 */
public class ArrayList<E> extends AbstractCollection<E> implements List<E> {
    private Object[] data;
    private int size;

    public ArrayList() {
        this(10);
    }

    public ArrayList(int initialCapacity) {
        if (initialCapacity < 0) initialCapacity = 0;
        data = new Object[initialCapacity];
    }

    public ArrayList(Collection<? extends E> c) {
        Object[] a = c.toArray();
        data = new Object[a.length];
        System.arraycopy(a, 0, data, 0, a.length);
        size = a.length;
    }

    public int size() {
        return size;
    }

    public boolean isEmpty() {
        return size == 0;
    }

    public boolean add(E e) {
        if (size == data.length) grow(size + 1);
        data[size] = e;
        size = size + 1;
        return true;
    }

    public void add(int index, E e) {
        if (index < 0 || index > size) throw new IndexOutOfBoundsException("Index: " + index + ", Size: " + size);
        if (size == data.length) grow(size + 1);
        int i = size;
        while (i > index) {
            data[i] = data[i - 1];
            i = i - 1;
        }
        data[index] = e;
        size = size + 1;
    }

    @SuppressWarnings("unchecked")
    public E get(int index) {
        check(index);
        return (E) data[index];
    }

    @SuppressWarnings("unchecked")
    public E set(int index, E e) {
        check(index);
        E old = (E) data[index];
        data[index] = e;
        return old;
    }

    @SuppressWarnings("unchecked")
    public E remove(int index) {
        check(index);
        E old = (E) data[index];
        int i = index;
        while (i < size - 1) {
            data[i] = data[i + 1];
            i = i + 1;
        }
        size = size - 1;
        data[size] = null;
        return old;
    }

    public boolean remove(Object o) {
        int i = indexOf(o);
        if (i < 0) return false;
        remove(i);
        return true;
    }

    public boolean contains(Object o) {
        return indexOf(o) >= 0;
    }

    public int indexOf(Object o) {
        for (int i = 0; i < size; i = i + 1) {
            if (o == null ? data[i] == null : o.equals(data[i])) return i;
        }
        return -1;
    }

    public int lastIndexOf(Object o) {
        int i = size - 1;
        while (i >= 0) {
            if (o == null ? data[i] == null : o.equals(data[i])) return i;
            i = i - 1;
        }
        return -1;
    }

    public void clear() {
        for (int i = 0; i < size; i = i + 1) data[i] = null;
        size = 0;
    }

    public Object[] toArray() {
        Object[] out = new Object[size];
        System.arraycopy(data, 0, out, 0, size);
        return out;
    }

    public Iterator<E> iterator() {
        return new ArrayListIterator<E>(this);
    }

    public String toString() {
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < size; i = i + 1) {
            if (i > 0) sb.append(", ");
            sb.append(data[i]);
        }
        return sb.append("]").toString();
    }

    private void check(int index) {
        if (index < 0 || index >= size) {
            throw new IndexOutOfBoundsException("Index " + index + " out of bounds for length " + size);
        }
    }

    private void grow(int min) {
        int n = data.length + (data.length >> 1);
        if (n < min) n = min;
        Object[] d = new Object[n];
        System.arraycopy(data, 0, d, 0, size);
        data = d;
    }
}
