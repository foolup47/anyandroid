import android.os.Environment;
import java.io.File;

/**
 * File IO against the sandbox the host mounts at /storage/emulated/0 (crates/vm/tests/files.rs seeds
 * it and checks what is left on the host afterwards). Written from the docs and from the rule in
 * docs/DECISIONS.md entry 40: only paths under the mount reach the disk, everything else is an empty
 * place and is never touched. No device oracle.
 */
public class FileIoTest {
    static void p(String k, Object v) {
        System.out.println(k + "=" + v);
    }

    static String names(File[] fs) {
        if (fs == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < fs.length; i++) {
            sb.append(fs[i].getName()).append(fs[i].isDirectory() ? "/" : "").append(';');
        }
        return sb.toString();
    }

    /** Reads only: for paths that resolve inside the sandbox or through a link. */
    static String peek(String path) {
        File f = new File(path);
        return f.exists() + "," + f.isFile() + "," + f.length() + "," + f.canRead();
    }

    static String probe(String path) {
        File f = new File(path);
        return f.exists() + "," + f.isFile() + "," + f.isDirectory() + "," + f.canRead() + "," + f.length() + ","
                + f.lastModified() + "," + f.delete() + "," + f.mkdirs() + "," + names(f.listFiles());
    }

    public static void main(String[] args) throws Exception {
        File root = Environment.getExternalStorageDirectory();
        p("manager", Environment.isExternalStorageManager());
        p("root", root.getAbsolutePath() + "," + root.exists() + "," + root.isDirectory());
        File seed = new File(root, "seed");
        File a = new File(seed, "a.txt");
        p("seed", seed.isDirectory() + "," + seed.isFile());
        p("a", a.exists() + "," + a.isFile() + "," + a.length() + "," + a.canRead() + "," + (a.lastModified() > 0));
        p("list", names(seed.listFiles()));
        p("list-of-file", names(a.listFiles()));
        p("missing", new File(root, "nope").exists() + "," + new File(root, "nope").length() + ","
                + new File(root, "nope").lastModified() + "," + new File(root, "nope").delete());
        p("empty-path", new File("").exists());

        File made = new File(root, "x/y/z");
        p("mkdirs", made.mkdirs() + "," + made.isDirectory() + "," + made.mkdirs());
        p("delete-nonempty", new File(root, "x").delete());
        p("delete-chain", made.delete() + "," + made.getParentFile().delete() + "," + new File(root, "x").delete()
                + "," + new File(root, "x").exists());
        p("delete-file", new File(seed, "gone.txt").delete());
        p("delete-seeded-file", new File(seed, "gone2.txt").delete() + "," + new File(seed, "gone2.txt").exists());

        // Paths that must never reach the host. The sandbox root is the only thing the app can see.
        p("climb-out", probe("/storage/emulated/0/../../sentinel.txt"));
        p("climb-and-return", peek("/storage/emulated/0/../0/seed/a.txt"));
        p("dots-above-root", probe("/../../sentinel.txt"));
        p("relative", probe("sentinel.txt"));
        p("other-mount", probe("/storage/emulated/1/seed/a.txt"));
        p("sdcard", probe("/sdcard/seed/a.txt"));
        p("drive-letter", probe("C:\\Windows"));
        p("drive-slash", probe("/C:/Windows"));
        p("unc-backslash", probe("\\\\server\\share\\x"));
        p("unc-slash", probe("//server/share/x"));
        p("colon-segment", probe("/storage/emulated/0/C:/x"));
        p("backslash-segment", probe("/storage/emulated/0/a\\b"));
        p("stream-name", probe("/storage/emulated/0/seed/a.txt:hidden"));
        p("device-name", probe("/storage/emulated/0/NUL"));
        p("trailing-dot", probe("/storage/emulated/0/dot."));
        p("root-delete", root.delete());
        p("root-after", root.exists() + "," + root.isDirectory());
        p("link-escape", peek("/storage/emulated/0/link/secret.txt"));
        p("link-dir", peek("/storage/emulated/0/link"));
    }
}
