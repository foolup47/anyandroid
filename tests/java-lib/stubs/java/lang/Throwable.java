package java.lang;

/**
 * Compile-time stub. d8 needs to see the superclass chain of the library's exceptions when it
 * desugars them, but the real java.lang.Throwable is provided by the interpreter, so this class is
 * passed to d8 as --classpath and never ends up in the boot DEX.
 */
public class Throwable {
    public Throwable() {
    }

    public Throwable(String message) {
    }

    public Throwable(String message, Throwable cause) {
    }

    public Throwable(Throwable cause) {
    }
}
