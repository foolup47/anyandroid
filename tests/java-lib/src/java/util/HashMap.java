package java.util;

/**
 * A hash table with the iteration order of the JDK's HashMap. Written from the public API
 * documentation and from black-box runs on a real JVM (scripts/java-lib-test.sh compares the order
 * against it), not from OpenJDK source.
 *
 * What is matched on purpose, because apps can observe it: the table size is a power of two (16 at
 * first, doubled when the size passes capacity * load factor), keys are placed by the hash with its
 * high half folded in, a new key goes to the end of its bucket, a resize keeps the relative order of
 * the nodes that stay together, and iteration walks the buckets from index 0 up.
 * Known difference: a bucket that grows long in a big table is not turned into a tree here, so the
 * order inside such a bucket can differ (see compat/tracker.json).
 */
public class HashMap<K, V> implements Map<K, V> {
    static final int DEFAULT_CAPACITY = 16;
    static final int MAX_CAPACITY = 1 << 30;
    static final int LONG_BUCKET = 8;
    static final int BIG_TABLE = 64;

    static class Node<K, V> implements Map.Entry<K, V> {
        final int hash;
        final K key;
        V value;
        Node<K, V> next;

        Node(int hash, K key, V value, Node<K, V> next) {
            this.hash = hash;
            this.key = key;
            this.value = value;
            this.next = next;
        }

        public K getKey() {
            return key;
        }

        public V getValue() {
            return value;
        }

        public V setValue(V v) {
            V old = value;
            value = v;
            return old;
        }

        public String toString() {
            return key + "=" + value;
        }

        public int hashCode() {
            return Objects.hashCode(key) ^ Objects.hashCode(value);
        }

        public boolean equals(Object o) {
            if (o == this) return true;
            if (!(o instanceof Map.Entry)) return false;
            Map.Entry<?, ?> e = (Map.Entry<?, ?>) o;
            return Objects.equals(key, e.getKey()) && Objects.equals(value, e.getValue());
        }
    }

    Node<K, V>[] table;
    int size;
    int modCount;
    /** Next size at which the table grows; before the table exists, the capacity to start with (0 = default). */
    int threshold;
    final float loadFactor;

    public HashMap() {
        loadFactor = 0.75f;
    }

    public HashMap(int initialCapacity) {
        this(initialCapacity, 0.75f);
    }

    public HashMap(int initialCapacity, float loadFactor) {
        if (initialCapacity < 0) throw new IllegalArgumentException("Illegal initial capacity: " + initialCapacity);
        if (initialCapacity > MAX_CAPACITY) initialCapacity = MAX_CAPACITY;
        if (loadFactor <= 0 || loadFactor != loadFactor) {
            throw new IllegalArgumentException("Illegal load factor: " + loadFactor);
        }
        this.loadFactor = loadFactor;
        this.threshold = powerOfTwoAtLeast(initialCapacity);
    }

    public HashMap(Map<? extends K, ? extends V> m) {
        loadFactor = 0.75f;
        putMapEntries(m);
    }

    static int powerOfTwoAtLeast(int n) {
        int c = 1;
        while (c < n) c = c << 1;
        return c;
    }

    static int spread(Object key) {
        if (key == null) return 0;
        int h = key.hashCode();
        return h ^ (h >>> 16);
    }

    public int size() {
        return size;
    }

    public boolean isEmpty() {
        return size == 0;
    }

    final Node<K, V> findNode(Object key) {
        Node<K, V>[] tab = table;
        if (tab == null) return null;
        int h = spread(key);
        Node<K, V> n = tab[(tab.length - 1) & h];
        while (n != null) {
            if (n.hash == h && (n.key == key || (key != null && key.equals(n.key)))) return n;
            n = n.next;
        }
        return null;
    }

    public V get(Object key) {
        Node<K, V> n = findNode(key);
        return n == null ? null : n.value;
    }

    public V getOrDefault(Object key, V defaultValue) {
        Node<K, V> n = findNode(key);
        return n == null ? defaultValue : n.value;
    }

    public boolean containsKey(Object key) {
        return findNode(key) != null;
    }

    public boolean containsValue(Object value) {
        Node<K, V>[] tab = table;
        if (tab == null) return false;
        for (int i = 0; i < tab.length; i = i + 1) {
            Node<K, V> n = tab[i];
            while (n != null) {
                if (Objects.equals(value, n.value)) return true;
                n = n.next;
            }
        }
        return false;
    }

    public V put(K key, V value) {
        return putValue(key, value, true);
    }

    public V putIfAbsent(K key, V value) {
        return putValue(key, value, false);
    }

    final V putValue(K key, V value, boolean replace) {
        if (table == null || table.length == 0) resize();
        Node<K, V>[] tab = table;
        int h = spread(key);
        int i = (tab.length - 1) & h;
        Node<K, V> n = tab[i];
        if (n == null) {
            tab[i] = new Node<K, V>(h, key, value, null);
        } else {
            int chain = 1;
            Node<K, V> last = null;
            while (n != null) {
                if (n.hash == h && (n.key == key || (key != null && key.equals(n.key)))) {
                    V old = n.value;
                    if (replace || old == null) n.value = value;
                    return old;
                }
                last = n;
                n = n.next;
                chain = chain + 1;
            }
            last.next = new Node<K, V>(h, key, value, null);
            // chain now counts the new node. A long bucket in a small table grows the table instead.
            if (chain > LONG_BUCKET && tab.length < BIG_TABLE) resize();
        }
        modCount = modCount + 1;
        size = size + 1;
        if (size > threshold) resize();
        return null;
    }

    final void resize() {
        Node<K, V>[] old = table;
        int oldCap = old == null ? 0 : old.length;
        int oldThr = threshold;
        int newCap;
        int newThr;
        if (oldCap > 0) {
            if (oldCap >= MAX_CAPACITY) {
                threshold = Integer.MAX_VALUE;
                return;
            }
            newCap = oldCap << 1;
            newThr = oldCap >= DEFAULT_CAPACITY ? oldThr << 1 : 0;
        } else if (oldThr > 0) {
            newCap = oldThr;
            newThr = 0;
        } else {
            newCap = DEFAULT_CAPACITY;
            newThr = 12;
        }
        if (newThr == 0) {
            float ft = (float) newCap * loadFactor;
            newThr = newCap < MAX_CAPACITY && ft < (float) MAX_CAPACITY ? (int) ft : Integer.MAX_VALUE;
        }
        threshold = newThr;
        @SuppressWarnings("unchecked")
        Node<K, V>[] tab = (Node<K, V>[]) new Node[newCap];
        table = tab;
        if (old == null) return;
        for (int j = 0; j < oldCap; j = j + 1) {
            Node<K, V> e = old[j];
            if (e == null) continue;
            old[j] = null;
            Node<K, V> loHead = null;
            Node<K, V> loTail = null;
            Node<K, V> hiHead = null;
            Node<K, V> hiTail = null;
            while (e != null) {
                Node<K, V> next = e.next;
                if ((e.hash & oldCap) == 0) {
                    if (loTail == null) loHead = e; else loTail.next = e;
                    loTail = e;
                } else {
                    if (hiTail == null) hiHead = e; else hiTail.next = e;
                    hiTail = e;
                }
                e = next;
            }
            if (loTail != null) {
                loTail.next = null;
                tab[j] = loHead;
            }
            if (hiTail != null) {
                hiTail.next = null;
                tab[j + oldCap] = hiHead;
            }
        }
    }

    public void putAll(Map<? extends K, ? extends V> m) {
        putMapEntries(m);
    }

    final void putMapEntries(Map<? extends K, ? extends V> m) {
        int s = m.size();
        if (s <= 0) return;
        if (table == null) {
            float ft = (float) s / loadFactor + 1.0f;
            int t = ft < (float) MAX_CAPACITY ? (int) ft : MAX_CAPACITY;
            if (t > threshold) threshold = powerOfTwoAtLeast(t);
        } else {
            while (s > threshold && table.length < MAX_CAPACITY) resize();
        }
        Iterator<? extends Map.Entry<? extends K, ? extends V>> it = m.entrySet().iterator();
        while (it.hasNext()) {
            Map.Entry<? extends K, ? extends V> e = it.next();
            putValue(e.getKey(), e.getValue(), true);
        }
    }

    public V remove(Object key) {
        Node<K, V> n = removeNode(key);
        return n == null ? null : n.value;
    }

    final Node<K, V> removeNode(Object key) {
        Node<K, V>[] tab = table;
        if (tab == null) return null;
        int h = spread(key);
        int i = (tab.length - 1) & h;
        Node<K, V> n = tab[i];
        Node<K, V> prev = null;
        while (n != null) {
            if (n.hash == h && (n.key == key || (key != null && key.equals(n.key)))) {
                if (prev == null) tab[i] = n.next; else prev.next = n.next;
                modCount = modCount + 1;
                size = size - 1;
                return n;
            }
            prev = n;
            n = n.next;
        }
        return null;
    }

    public void clear() {
        modCount = modCount + 1;
        Node<K, V>[] tab = table;
        if (tab != null && size > 0) {
            for (int i = 0; i < tab.length; i = i + 1) tab[i] = null;
        }
        size = 0;
    }

    public Set<K> keySet() {
        return new KeySet<K, V>(this);
    }

    public Collection<V> values() {
        return new Values<K, V>(this);
    }

    public Set<Map.Entry<K, V>> entrySet() {
        return new EntrySet<K, V>(this);
    }

    public String toString() {
        Iterator<Map.Entry<K, V>> it = entrySet().iterator();
        if (!it.hasNext()) return "{}";
        StringBuilder sb = new StringBuilder("{");
        while (true) {
            Map.Entry<K, V> e = it.next();
            K k = e.getKey();
            V v = e.getValue();
            sb.append(k == this ? "(this Map)" : String.valueOf(k));
            sb.append("=");
            sb.append(v == this ? "(this Map)" : String.valueOf(v));
            if (!it.hasNext()) return sb.append("}").toString();
            sb.append(", ");
        }
    }

    public boolean equals(Object o) {
        if (o == this) return true;
        if (!(o instanceof Map)) return false;
        Map<?, ?> m = (Map<?, ?>) o;
        if (m.size() != size) return false;
        Iterator<Map.Entry<K, V>> it = entrySet().iterator();
        while (it.hasNext()) {
            Map.Entry<K, V> e = it.next();
            Object k = e.getKey();
            Object v = e.getValue();
            if (v == null) {
                if (!(m.get(k) == null && m.containsKey(k))) return false;
            } else if (!v.equals(m.get(k))) {
                return false;
            }
        }
        return true;
    }

    public int hashCode() {
        int h = 0;
        Iterator<Map.Entry<K, V>> it = entrySet().iterator();
        while (it.hasNext()) h = h + it.next().hashCode();
        return h;
    }

    // ----- iteration ---------------------------------------------------------------------

    /** Walks the buckets in index order. Fail-fast: a structural change by anyone else throws. */
    static final class NodeIterator<K, V> {
        final HashMap<K, V> map;
        Node<K, V> next;
        Node<K, V> current;
        int index;
        int expectedModCount;

        NodeIterator(HashMap<K, V> map) {
            this.map = map;
            expectedModCount = map.modCount;
            Node<K, V>[] t = map.table;
            if (t != null && map.size > 0) {
                while (index < t.length && next == null) {
                    next = t[index];
                    index = index + 1;
                }
            }
        }

        boolean hasNext() {
            return next != null;
        }

        Node<K, V> nextNode() {
            if (map.modCount != expectedModCount) throw new ConcurrentModificationException();
            Node<K, V> e = next;
            if (e == null) throw new NoSuchElementException();
            current = e;
            next = e.next;
            if (next == null) {
                Node<K, V>[] t = map.table;
                while (t != null && index < t.length && next == null) {
                    next = t[index];
                    index = index + 1;
                }
            }
            return e;
        }

        void removeCurrent() {
            if (current == null) throw new IllegalStateException();
            if (map.modCount != expectedModCount) throw new ConcurrentModificationException();
            map.removeNode(current.key);
            current = null;
            expectedModCount = map.modCount;
        }
    }

    static final class KeyIterator<K, V> implements Iterator<K> {
        final NodeIterator<K, V> it;

        KeyIterator(HashMap<K, V> m) {
            it = new NodeIterator<K, V>(m);
        }

        public boolean hasNext() {
            return it.hasNext();
        }

        public K next() {
            return it.nextNode().key;
        }

        public void remove() {
            it.removeCurrent();
        }
    }

    static final class ValueIterator<K, V> implements Iterator<V> {
        final NodeIterator<K, V> it;

        ValueIterator(HashMap<K, V> m) {
            it = new NodeIterator<K, V>(m);
        }

        public boolean hasNext() {
            return it.hasNext();
        }

        public V next() {
            return it.nextNode().value;
        }

        public void remove() {
            it.removeCurrent();
        }
    }

    static final class EntryIterator<K, V> implements Iterator<Map.Entry<K, V>> {
        final NodeIterator<K, V> it;

        EntryIterator(HashMap<K, V> m) {
            it = new NodeIterator<K, V>(m);
        }

        public boolean hasNext() {
            return it.hasNext();
        }

        public Map.Entry<K, V> next() {
            return it.nextNode();
        }

        public void remove() {
            it.removeCurrent();
        }
    }

    static final class KeySet<K, V> extends AbstractSet<K> {
        final HashMap<K, V> map;

        KeySet(HashMap<K, V> map) {
            this.map = map;
        }

        public int size() {
            return map.size;
        }

        public void clear() {
            map.clear();
        }

        public Iterator<K> iterator() {
            return new KeyIterator<K, V>(map);
        }

        public boolean contains(Object o) {
            return map.containsKey(o);
        }

        public boolean remove(Object o) {
            return map.removeNode(o) != null;
        }
    }

    static final class Values<K, V> extends AbstractCollection<V> {
        final HashMap<K, V> map;

        Values(HashMap<K, V> map) {
            this.map = map;
        }

        public int size() {
            return map.size;
        }

        public void clear() {
            map.clear();
        }

        public Iterator<V> iterator() {
            return new ValueIterator<K, V>(map);
        }

        public boolean contains(Object o) {
            return map.containsValue(o);
        }
    }

    static final class EntrySet<K, V> extends AbstractSet<Map.Entry<K, V>> {
        final HashMap<K, V> map;

        EntrySet(HashMap<K, V> map) {
            this.map = map;
        }

        public int size() {
            return map.size;
        }

        public void clear() {
            map.clear();
        }

        public Iterator<Map.Entry<K, V>> iterator() {
            return new EntryIterator<K, V>(map);
        }

        public boolean contains(Object o) {
            if (!(o instanceof Map.Entry)) return false;
            Map.Entry<?, ?> e = (Map.Entry<?, ?>) o;
            Node<K, V> n = map.findNode(e.getKey());
            return n != null && n.equals(e);
        }

        public boolean remove(Object o) {
            if (!contains(o)) return false;
            map.removeNode(((Map.Entry<?, ?>) o).getKey());
            return true;
        }
    }
}
