package java.util;

/** Iterator over an ArrayList. Written from the public API documentation. */
class ArrayListIterator<E> implements Iterator<E> {
    private final ArrayList<E> list;
    private int cursor;
    private int last = -1;

    ArrayListIterator(ArrayList<E> list) {
        this.list = list;
    }

    public boolean hasNext() {
        return cursor < list.size();
    }

    public E next() {
        if (cursor >= list.size()) throw new NoSuchElementException();
        E e = list.get(cursor);
        last = cursor;
        cursor = cursor + 1;
        return e;
    }

    public void remove() {
        if (last < 0) throw new IllegalStateException();
        list.remove(last);
        cursor = last;
        last = -1;
    }
}
