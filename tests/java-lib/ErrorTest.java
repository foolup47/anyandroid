import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.NoSuchElementException;

/** Library exceptions: thrown from Java library code, caught by app code. */
public class ErrorTest {
    public static void main(String[] args) {
        List<String> l = new ArrayList<String>();
        try {
            l.get(3);
        } catch (IndexOutOfBoundsException e) {
            System.out.println("IOOBE " + e.getMessage());
        }
        l.add("a");
        l.add(null);
        Iterator<String> it = l.iterator();
        it.next();
        try {
            it.next();
        } catch (NoSuchElementException e) {
            System.out.println("NSEE");
        }
        it.remove();
        System.out.println("after remove " + l);
        System.out.println(l.indexOf(null));
        System.out.println(l);
        System.out.println(l.size());
    }
}
