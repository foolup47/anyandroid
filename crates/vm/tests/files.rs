//! `java.io.File` against a real directory: the sandbox mounted at /storage/emulated/0.
//!
//! Written from the docs and from docs/DECISIONS.md entry 40, no device oracle for the IO half (the
//! path half has one: tests/java-lib/FileTest.java against a real JVM). The hard requirement is that
//! nothing outside the sandbox root is read, changed or deleted, so the test makes a sentinel next to
//! the root, runs the fixture's escape attempts and checks the sentinel and the root afterwards.

use anyandroid_dex::Dex;
use anyandroid_vm::files::{host_path, MOUNT};
use anyandroid_vm::{on_big_stack, Vm};
use std::path::{Path, PathBuf};

fn unhex(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

#[derive(Clone, Default)]
struct Buf(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
impl std::io::Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A scratch directory that is removed when the test ends, even when it fails.
struct Scratch(PathBuf);
impl Scratch {
    fn new(tag: &str) -> Scratch {
        let p = std::env::temp_dir().join(format!("anyandroid-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Scratch(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn translation_refuses_everything_that_is_not_under_the_mount() {
    let tmp = Scratch::new("translate");
    let root = tmp.0.join("root");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(tmp.0.join("sentinel.txt"), "keep").unwrap();

    let ok = |p: &str| host_path(&root, p);
    // Inside the mount: the same relative place under the root.
    assert_eq!(ok(MOUNT), Some(root.clone()));
    assert_eq!(
        ok("/storage/emulated/0/a/b.txt"),
        Some(root.join("a").join("b.txt"))
    );

    // Outside the mount, or not canonical: refused. Each of these names a way out.
    let sentinel_host = tmp.0.join("sentinel.txt").to_string_lossy().into_owned();
    let refused = [
        "/",
        "/storage",
        "/storage/emulated",
        "/storage/emulated/00",
        "/storage/emulated/0x/a",
        "/storage/emulated/1/a",
        "/storage/emulated/0/../sentinel.txt",
        "/storage/emulated/0/./a",
        "/storage/emulated/0//a",
        "/storage/emulated/0/a/",
        "/storage/emulated/0/..",
        "storage/emulated/0/a",
        "C:\\Windows",
        "C:/Windows",
        "/C:/Windows",
        "\\\\server\\share\\x",
        "//server/share/x",
        "/storage/emulated/0/C:/x",
        "/storage/emulated/0/a\\b",
        "/storage/emulated/0/..\\..\\sentinel.txt",
        "/storage/emulated/0/a:stream",
        "/storage/emulated/0/NUL",
        "/storage/emulated/0/nul.txt",
        "/storage/emulated/0/COM1",
        "/storage/emulated/0/lpt9.log",
        "/storage/emulated/0/dot.",
        "/storage/emulated/0/space ",
        "/storage/emulated/0/a\u{0}b",
        "/storage/emulated/0/a|b",
        "/storage/emulated/0/a?b",
        "",
        sentinel_host.as_str(),
    ];
    for p in refused {
        assert_eq!(host_path(&root, p), None, "must refuse {p:?}");
    }
    assert!(tmp.0.join("sentinel.txt").exists());
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_sandbox_cannot_lead_out_of_it() {
    let tmp = Scratch::new("link");
    let root = tmp.0.join("root");
    let outside = tmp.0.join("outside");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
    assert_eq!(host_path(&root, "/storage/emulated/0/link"), None);
    assert_eq!(
        host_path(&root, "/storage/emulated/0/link/secret.txt"),
        None
    );
    assert_eq!(host_path(&root, "/storage/emulated/0/link/new/dir"), None);
    // a real directory next to it still resolves
    std::fs::create_dir_all(root.join("real")).unwrap();
    assert!(host_path(&root, "/storage/emulated/0/real/x").is_some());
}

fn run_fixture(root: Option<&Path>) -> String {
    let root = root.map(|p| p.to_path_buf());
    on_big_stack(move || {
        let boot = [Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap()];
        let app = Dex::parse(unhex(include_str!("fixtures/file/classes.dex.hex"))).unwrap();
        let buf = Buf::default();
        let mut vm = Vm::with_boot(&boot, &app, Box::new(buf.clone()));
        vm.use_big_stack_budget();
        vm.file_root = root;
        vm.run_static("LFileIoTest;", "main", "([Ljava/lang/String;)V", &[0])
            .expect("the file fixture runs");
        let out = buf.0.lock().unwrap().clone();
        String::from_utf8(out).unwrap()
    })
}

fn tree(dir: &Path, base: &Path, out: &mut Vec<String>) {
    let mut es: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    es.sort();
    for p in es {
        let rel = p
            .strip_prefix(base)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if p.is_dir() && !p.is_symlink() {
            out.push(format!("{rel}/"));
            tree(&p, base, out);
        } else {
            out.push(rel);
        }
    }
}

#[test]
fn file_io_answers_for_the_sandbox_and_touches_nothing_else() {
    let tmp = Scratch::new("io");
    let root = tmp.0.join("root");
    std::fs::create_dir_all(root.join("seed/sub")).unwrap();
    std::fs::write(root.join("seed/a.txt"), "hello").unwrap();
    std::fs::write(root.join("seed/gone2.txt"), "x").unwrap();
    std::fs::write(tmp.0.join("sentinel.txt"), "keep").unwrap();
    let outside = tmp.0.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "secret").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();

    let out = run_fixture(Some(&root));

    // Through the link (unix only) nothing is visible: it is refused, so the answer is "nothing there".
    let nothing = "false,false,false,false,0,0,false,false,null";
    let expected = format!(
        "\
manager=true
root=/storage/emulated/0,true,true
seed=true,false
a=true,true,5,true,true
list=a.txt;gone2.txt;sub/;
list-of-file=null
missing=false,0,0,false
empty-path=false
mkdirs=true,true,false
delete-nonempty=false
delete-chain=true,true,true,false
delete-file=false
delete-seeded-file=true,false
climb-out={nothing}
climb-and-return=true,true,5,true
dots-above-root={nothing}
relative={nothing}
other-mount={nothing}
sdcard={nothing}
drive-letter={nothing}
drive-slash={nothing}
unc-backslash={nothing}
unc-slash={nothing}
colon-segment={nothing}
backslash-segment={nothing}
stream-name={nothing}
device-name={nothing}
trailing-dot={nothing}
root-delete=false
root-after=true,true
link-escape=false,false,0,false
link-dir=false,false,0,false
"
    );
    assert_eq!(out, expected);

    // What is on the host afterwards: the seed is intact apart from what the fixture deleted, the
    // directories it made are gone, and nothing it was refused was created anywhere.
    let mut left = Vec::new();
    tree(&root, &root, &mut left);
    let mut want = vec!["seed/", "seed/a.txt", "seed/sub/"];
    if cfg!(unix) {
        want.insert(0, "link");
    }
    assert_eq!(left, want, "the sandbox after the run");
    assert_eq!(
        std::fs::read_to_string(tmp.0.join("sentinel.txt")).unwrap(),
        "keep"
    );
    assert_eq!(
        std::fs::read_to_string(outside.join("secret.txt")).unwrap(),
        "secret"
    );
    let mut beside = Vec::new();
    tree(&tmp.0, &tmp.0, &mut beside);
    assert!(
        beside
            .iter()
            .all(|p| { p.starts_with("root") || p.starts_with("outside") || p == "sentinel.txt" }),
        "nothing new beside the root: {beside:?}"
    );
}

#[test]
fn with_no_sandbox_every_file_is_an_empty_place() {
    let out = run_fixture(None);
    assert!(
        out.contains("root=/storage/emulated/0,false,false\n"),
        "{out}"
    );
    assert!(out.contains("mkdirs=false,false,false\n"), "{out}");
    assert!(out.contains("root-delete=false\n"), "{out}");
}
