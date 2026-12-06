package android.os;

/**
 * Build information (written for AnyAndroid from the public API documentation). Only
 * Build.VERSION.SDK_INT exists, because the app references nothing else yet.
 */
public class Build {
    public static class VERSION {
        /**
         * The API level AnyAndroid reports: 34, the level of the android-34.jar every signature here
         * is checked against (docs/DECISIONS.md entry 39). Our choice, not a measurement of any device.
         * It is the one place the number lives. It is a real static field, initialised at run time
         * rather than a compile-time constant, so a caller's read is a field read the VM resolves and
         * not a literal the compiler folded in. If an app branches on it into something not
         * implemented, that is a wall to report: the number is not changed to route around it.
         */
        public static final int SDK_INT = level();

        private static int level() {
            return 34;
        }
    }
}
