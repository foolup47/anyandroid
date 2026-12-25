mod apkres;
mod theme;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "AnyAndroid {}\nusage: anyandroid info [--json] <app.apk>\n       anyandroid resources <app.apk>   (dump resources.arsc like aapt2)\n       anyandroid theme <app.apk> [--package NAME] [--style <style/Name|0xID>] [--json] [--aapt2-format] [--diff <aapt2-dump.txt>]   (what theme the app declares and what it resolves to; read-only)\n       anyandroid layout <app.apk> <res/layout/x.xml>   (dump a compiled layout)\n       anyandroid render-layout <app.apk> <res/layout/x.xml> <out.png> [--size WxH] [--density D] [--fonts DIR] [--window [--auto-close-ms N] [--verify-paint] [--frame-out PATH]]   (needs the `render` build feature; --window is Windows only)\n       anyandroid api-usage [--json] [--filter TEXT] <app.apk>   (which android.* and java.* members the app references)\n       anyandroid run-dex [--boot <boot.dex>] [--native-library PATH]... <file.dex> <Lpkg/Class;>   (runs static main)\n       anyandroid run-activity [--boot <boot.dex>] [--native-library PATH]... [--package <name>] [--realtime | --window [--auto-close-ms N] [--apk app.apk --fonts DIR] [--click MS,X,Y] [--verify-paint] [--test-pattern] [--frame-out PATH]] <file.dex> <Lpkg/Activity;>   (no window yet)",
        env!("CARGO_PKG_VERSION")
    );
    ExitCode::from(2)
}

fn histogram(apks: &[String]) -> ExitCode {
    let mut h = anyandroid_vm::stats::Histogram::new();
    for a in apks {
        if a.ends_with(".dex") {
            match std::fs::read(a).map(anyandroid_dex::Dex::parse) {
                Ok(Ok(d)) => h.add_dex(&d),
                _ => eprintln!("{a}: cannot read as dex"),
            }
            continue;
        }
        for i in 0..32 {
            let name = if i == 0 {
                "classes.dex".to_string()
            } else {
                format!("classes{}.dex", i + 1)
            };
            let Ok(f) = std::fs::File::open(a) else {
                eprintln!("cannot open {a}");
                return ExitCode::from(1);
            };
            let Ok(bytes) = anyandroid_apk::read_entry(f, &name, 256 << 20) else {
                continue;
            };
            match anyandroid_dex::Dex::parse(bytes) {
                Ok(d) => h.add_dex(&d),
                Err(e) => eprintln!("{a}:{name}: {e}"),
            }
        }
    }
    let implemented: std::collections::HashSet<u8> =
        anyandroid_vm::IMPLEMENTED.iter().copied().collect();
    println!(
        "methods with code: {}  instructions: {}",
        h.methods_with_code, h.instructions
    );
    let mut rows: Vec<(usize, u64, u64)> = (0..256)
        .filter(|&o| h.per_opcode[o].0 > 0)
        .map(|o| (o, h.per_opcode[o].0, h.per_opcode[o].1))
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1));
    println!("opcode  count  methods  implemented");
    for (o, c, m) in rows {
        println!(
            "0x{o:02x}  {c}  {m}  {}",
            if implemented.contains(&(o as u8)) {
                "yes"
            } else {
                "NO"
            }
        );
    }
    ExitCode::SUCCESS
}

fn run_dex(args: &[String], activity: bool) -> ExitCode {
    // Run on a thread with a large stack so deep Java recursion works in any build profile.
    let args = args.to_vec();
    anyandroid_vm::on_big_stack(move || run_dex_inner(&args, activity))
}

/// Launch an Activity (no window yet) and pump its message queue until nothing is pending.
/// Default is virtual time (the clock jumps to each due time, deterministic); `--realtime` sleeps.
/// Print the Java frames of an uncaught exception, then return the error's text. Every path that
/// turns a VM error into a message goes through here, the windowed host included: the frames used to
/// be printed only by the headless path, so a windowed run printed "thrown at:" with nothing after it,
/// which reads as "no frames" when there were several (docs/DECISIONS.md entry 47). An exception with
/// no recorded frames says so instead of printing nothing.
fn vm_error_text(vm: &anyandroid_vm::Vm, e: &anyandroid_vm::VmError) -> String {
    for line in frame_lines(vm, e) {
        eprintln!("{line}");
    }
    e.to_string()
}

/// The `    at ...` lines for an error: the frames of an uncaught exception, innermost first, or one
/// line saying none were recorded. Empty for an error that is not an exception.
fn frame_lines(vm: &anyandroid_vm::Vm, e: &anyandroid_vm::VmError) -> Vec<String> {
    if !matches!(e, anyandroid_vm::VmError::Uncaught { .. }) {
        return Vec::new();
    }
    let frames = vm.uncaught_frames();
    if frames.is_empty() {
        return vec!["    at <no Java frames recorded for this exception>".to_string()];
    }
    frames.iter().map(|f| format!("    at {f}")).collect()
}

fn run_activity(
    vm: &mut anyandroid_vm::Vm,
    class: &str,
    package: &str,
    realtime: bool,
    key: Option<i32>,
) -> Result<(), anyandroid_vm::VmError> {
    use anyandroid_vm::host::{ActivityHost, Pump};
    let mut host = ActivityHost::launch(vm, class, package)?;
    if let Some(code) = key {
        // Type before the pump loop, so the post the app schedules is delivered by the same run.
        host.type_character(vm, code)?;
    }
    let start = std::time::Instant::now();
    loop {
        if realtime {
            vm.uptime_ms = start.elapsed().as_millis() as u64;
        }
        match host.pump(vm)? {
            Pump::Idle => return Ok(()),
            Pump::WaitUntil(t) => {
                if realtime {
                    let now = start.elapsed().as_millis() as u64;
                    if t > now {
                        std::thread::sleep(std::time::Duration::from_millis(t - now));
                    }
                } else if t > vm.uptime_ms {
                    vm.uptime_ms = t;
                }
            }
        }
    }
}

/// The Activity inside a Win32 window: the platform loop owns the clock and the waiting.
struct WindowedApp<'a, 'd> {
    vm: &'a mut anyandroid_vm::Vm<'d>,
    class: String,
    package: String,
    host: Option<anyandroid_vm::host::ActivityHost>,
    /// The window's view tree (only with the `render` feature and `--apk`).
    #[cfg(feature = "render")]
    ui: Option<anyandroid_ui::bridge::Shared>,
    /// When the current mouse press started (ms), for MotionEvent.getDownTime.
    down_time: u64,
    /// `--key CODE`: one synthesised character typed after launch, before the first pump, so the
    /// post the app schedules is delivered by this same run (docs/DECISIONS.md entry 58).
    key: Option<i32>,
    /// `--test-pattern`: show a gradient instead of the view tree (checks the blit without Skia).
    test_pattern: bool,
    #[cfg(feature = "render")]
    frames_logged: u32,
}

impl WindowedApp<'_, '_> {
    fn pump(&mut self, now_ms: u64) -> Result<anyandroid_platform::Wake, String> {
        use anyandroid_platform::Wake;
        use anyandroid_vm::host::{Phase, Pump};
        self.vm.uptime_ms = now_ms;
        let host = self.host.as_mut().ok_or("no activity")?;
        let p = host.pump(self.vm).map_err(|e| vm_error_text(self.vm, &e))?;
        if host.phase == Phase::Destroyed {
            return Ok(Wake::Quit);
        }
        Ok(match p {
            Pump::Idle => Wake::Idle,
            Pump::WaitUntil(t) => Wake::At(t),
        })
    }
}

impl WindowedApp<'_, '_> {
    #[cfg(not(feature = "render"))]
    fn view_frame(&mut self, _w: i32, _h: i32) -> Option<anyandroid_platform::Frame> {
        None
    }
    #[cfg(feature = "render")]
    fn view_frame(&mut self, width: i32, height: i32) -> Option<anyandroid_platform::Frame> {
        let ui = self.ui.as_ref()?;
        let got = ui.borrow_mut().frame(width, height);
        // Say what Skia produced, so a blank window can be told from a failed blit.
        if self.frames_logged < 3 {
            self.frames_logged += 1;
            match &got {
                Some((px, w, h)) => {
                    let non_white = px.chunks(4).filter(|p| p[..3] != [255, 255, 255]).count();
                    eprintln!(
                        "host: skia frame {w}x{h}, {non_white} of {} pixels not white",
                        w * h
                    );
                }
                None => eprintln!("host: skia frame is None (no view tree yet, or empty window)"),
            }
        }
        let (bgra, width, height) = got?;
        Some(anyandroid_platform::Frame {
            width,
            height,
            bgra,
        })
    }
}

impl anyandroid_platform::WindowHost for WindowedApp<'_, '_> {
    fn on_created(&mut self, now_ms: u64) -> Result<anyandroid_platform::Wake, String> {
        self.vm.uptime_ms = now_ms;
        let mut h = anyandroid_vm::host::ActivityHost::launch(self.vm, &self.class, &self.package)
            .map_err(|e| vm_error_text(self.vm, &e))?;
        if let Some(code) = self.key {
            // Typed here, before the first pump, so the post the app schedules is delivered by this
            // same run; the window's own clock advances past UPDATE_DELAY on later ticks.
            if let Err(e) = h.type_character(self.vm, code) {
                let text = vm_error_text(self.vm, &e);
                return Err(text);
            }
        }
        self.host = Some(h);
        self.pump(now_ms)
    }
    fn tick(&mut self, now_ms: u64) -> Result<anyandroid_platform::Wake, String> {
        self.pump(now_ms)
    }
    fn on_dpi(&mut self, dpi: u32) {
        // 1 dp = 1 px at 100% scale (96 DPI), as for the window size.
        eprintln!("host: dpi {dpi}");
        #[cfg(feature = "render")]
        if let Some(ui) = &self.ui {
            ui.borrow_mut().set_density(dpi as f32 / 96.0);
        }
    }
    fn on_mouse(
        &mut self,
        kind: anyandroid_platform::Mouse,
        x: i32,
        y: i32,
        now_ms: u64,
    ) -> Result<anyandroid_platform::Wake, String> {
        use anyandroid_platform::Mouse;
        self.vm.uptime_ms = now_ms;
        let action = match kind {
            Mouse::Down => 0,
            Mouse::Up => 1,
            Mouse::Move => 2,
            Mouse::Cancel => 3,
        };
        if kind == Mouse::Down {
            self.down_time = now_ms;
        }
        if self.vm.ui.is_none() {
            // No view tree in this build or run: say what arrived, so a smoke test can see it.
            eprintln!("host: mouse {kind:?} at {x},{y} (no view tree)");
            return Ok(anyandroid_platform::Wake::Idle);
        }
        if let Some(h) = self.host.as_mut() {
            h.touch(self.vm, action, x as f32, y as f32, self.down_time, now_ms)
                .map_err(|e| vm_error_text(self.vm, &e))?;
        }
        // A click listener may have posted messages or called finish().
        self.pump(now_ms)
    }
    fn frame(&mut self, width: i32, height: i32) -> Option<anyandroid_platform::Frame> {
        if self.test_pattern {
            let mut bgra = Vec::with_capacity((width.max(0) * height.max(0) * 4) as usize);
            for y in 0..height {
                for x in 0..width {
                    let edge = x == 0 || y == 0 || x == width - 1 || y == height - 1;
                    let (r, g, b) = if edge {
                        (0, 0, 0)
                    } else {
                        (
                            (x * 255 / width.max(1)) as u8,
                            (y * 255 / height.max(1)) as u8,
                            128,
                        )
                    };
                    bgra.extend_from_slice(&[b, g, r, 255]);
                }
            }
            return Some(anyandroid_platform::Frame {
                width,
                height,
                bgra,
            });
        }
        self.view_frame(width, height)
    }
    fn on_close_requested(&mut self, now_ms: u64) -> Result<(), String> {
        self.vm.uptime_ms = now_ms;
        match self.host.as_mut() {
            Some(h) => h
                .request_close(self.vm)
                .map_err(|e| vm_error_text(self.vm, &e)),
            None => Ok(()),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_activity_windowed(
    vm: &mut anyandroid_vm::Vm,
    class: &str,
    package: &str,
    auto_close_ms: Option<u64>,
    key: Option<i32>,
    clicks: Vec<(u64, i32, i32)>,
    verify_paint: bool,
    test_pattern: bool,
    frame_out: Option<std::path::PathBuf>,
    #[cfg(feature = "render")] ui: Option<anyandroid_ui::bridge::Shared>,
) -> Result<(), String> {
    let mut app = WindowedApp {
        vm,
        class: class.to_string(),
        package: package.to_string(),
        host: None,
        #[cfg(feature = "render")]
        ui: ui.clone(),
        down_time: 0,
        key,
        test_pattern,
        #[cfg(feature = "render")]
        frames_logged: 0,
    };
    let opts = anyandroid_platform::WindowOptions {
        title: package.to_string(),
        auto_close_ms,
        synthetic_clicks: clicks,
        verify_paint,
        ..Default::default()
    };
    let result = anyandroid_platform::run_window(&opts, &mut app).map_err(|e| e.to_string());
    // Written after the loop, from the renderer's own surface. If no frame was drawn there is
    // nothing to write, and the run says so rather than leaving an empty file behind.
    if let Some(path) = frame_out {
        #[cfg(feature = "render")]
        match ui.as_ref().and_then(|u| u.borrow_mut().frame_png()) {
            Some(png) => match std::fs::write(&path, &png) {
                Ok(()) => eprintln!(
                    "host: wrote the last frame to {} ({} bytes, PNG)",
                    path.display(),
                    png.len()
                ),
                Err(e) => eprintln!("host: could not write the frame to {}: {e}", path.display()),
            },
            None => eprintln!("host: no frame was produced, so --frame-out wrote nothing"),
        }
        #[cfg(not(feature = "render"))]
        eprintln!(
            "host: --frame-out {} needs a build with --features render, so nothing was written",
            path.display()
        );
    }
    result
}

/// The directory `java.io.File` sees as `/storage/emulated/0` (docs/DECISIONS.md entry 40). This is the
/// one place it is chosen: `ANYANDROID_SANDBOX=<dir>` names a directory to use (created if missing and
/// never deleted: it is yours), otherwise the run makes `<temp>/anyandroid-sandbox-<pid>` and removes it
/// when it ends.
struct Sandbox {
    root: std::path::PathBuf,
    remove_on_drop: bool,
}

impl Sandbox {
    fn create() -> Result<Sandbox, String> {
        let (root, remove_on_drop) = match std::env::var_os("ANYANDROID_SANDBOX") {
            Some(d) if !d.is_empty() => (std::path::PathBuf::from(d), false),
            _ => (
                std::env::temp_dir().join(format!("anyandroid-sandbox-{}", std::process::id())),
                true,
            ),
        };
        match std::fs::create_dir_all(&root) {
            Ok(()) => Ok(Sandbox {
                root,
                remove_on_drop,
            }),
            // Fatal everywhere: a run with no sandbox would show the app an empty filesystem and a
            // wall it hit could be an artifact of that, which a green run would hide (entry 42).
            Err(e) => Err(format!(
                "cannot create the file sandbox at {}: {e}",
                root.display()
            )),
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

fn run_dex_inner(args: &[String], activity: bool) -> ExitCode {
    // run-dex [--boot <boot.dex>]... <file.dex> <LClass;>
    let mut boot_paths: Vec<&String> = vec![];
    // --native-library PATH: a library whose Java_* entry points the DEX's native methods reach. Loaded
    // before the entry point runs, which is where System.loadLibrary would have done it.
    let mut native_libraries: Vec<String> = vec![];
    let mut rest: Vec<&String> = vec![];
    let mut realtime = false;
    let mut trace = false;
    // --words: count every executed instruction word for this run and print the counts. The probe for B1's execution
    // measure (docs/DECISIONS.md entry 796). The counters live behind the vm crate's `wordcount` feature, which this
    // binary turns on; without the feature there is no counter and no branch in the dispatch.
    let mut words = false;
    let mut key: Option<i32> = None;
    let mut window = false;
    let mut auto_close: Option<u64> = None;
    let mut package = "app".to_string();
    let mut apk_path: Option<String> = None;
    let mut verify_paint = false;
    let mut test_pattern = false;
    let mut clicks: Vec<(u64, i32, i32)> = vec![];
    let mut fonts = std::path::PathBuf::from("assets/fonts");
    let mut frame_out: Option<std::path::PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--key" {
            // --key CODE: type one character, as its own code point, through the app's own key
            // dispatch. The host sets focus first, because this shim has no window-level dispatcher.
            match args.get(i + 1).and_then(|v| v.parse().ok()) {
                Some(v) => key = Some(v),
                None => return usage(),
            }
            i += 2;
        } else if args[i] == "--trace" {
            // --trace: print every call the app makes and the value we returned, bounded. A
            // development instrument for a divergence between the bytecode and the run
            // (docs/DECISIONS.md entry 55). It changes nothing about the run itself.
            trace = true;
            i += 1;
        } else if args[i] == "--words" {
            words = true;
            i += 1;
        } else if args[i] == "--window" {
            window = true;
            i += 1;
        } else if args[i] == "--auto-close-ms" {
            match args.get(i + 1).and_then(|v| v.parse().ok()) {
                Some(v) => auto_close = Some(v),
                None => return usage(),
            }
            i += 2;
        } else if args[i] == "--apk" {
            match args.get(i + 1) {
                Some(p) => apk_path = Some(p.to_string()),
                None => return usage(),
            }
            i += 2;
        } else if args[i] == "--verify-paint" {
            verify_paint = true;
            i += 1;
        } else if args[i] == "--test-pattern" {
            test_pattern = true;
            i += 1;
        } else if args[i] == "--frame-out" {
            // --frame-out PATH: keep the last frame as a PNG. Additive: it changes nothing the run
            // reports and nothing about when the app stops.
            match args.get(i + 1) {
                Some(p) => frame_out = Some(p.into()),
                None => return usage(),
            }
            i += 2;
        } else if args[i] == "--fonts" {
            match args.get(i + 1) {
                Some(p) => fonts = p.into(),
                None => return usage(),
            }
            i += 2;
        } else if args[i] == "--click" {
            // --click DELAY_MS,X,Y: smoke tests post a press and release as window messages.
            let v: Option<Vec<i64>> = args
                .get(i + 1)
                .map(|s| s.split(',').filter_map(|n| n.parse().ok()).collect());
            match v.as_deref() {
                Some([d, x, y]) if *d >= 0 => clicks.push((*d as u64, *x as i32, *y as i32)),
                _ => return usage(),
            }
            i += 2;
        } else if args[i] == "--realtime" {
            realtime = true;
            i += 1;
        } else if args[i] == "--package" {
            match args.get(i + 1) {
                Some(p) => package = p.to_string(),
                None => return usage(),
            }
            i += 2;
        } else if args[i] == "--native-library" {
            match args.get(i + 1) {
                Some(p) => native_libraries.push(p.to_string()),
                None => return usage(),
            }
            i += 2;
        } else if args[i] == "--boot" {
            match args.get(i + 1) {
                Some(p) => boot_paths.push(p),
                None => return usage(),
            }
            i += 2;
        } else {
            rest.push(&args[i]);
            i += 1;
        }
    }
    let [file, class] = rest.as_slice() else {
        return usage();
    };
    let mut boot = Vec::new();
    if boot_paths.is_empty() {
        match anyandroid_dex::Dex::parse(anyandroid_vm::builtin_boot_dex()) {
            Ok(d) => boot.push(d),
            Err(e) => {
                eprintln!("error: built-in boot dex: {e}");
                return ExitCode::from(1);
            }
        }
    }
    for p in &boot_paths {
        match std::fs::read(p).map(anyandroid_dex::Dex::parse) {
            Ok(Ok(d)) => boot.push(d),
            Ok(Err(e)) => {
                eprintln!("error: {p}: {e}");
                return ExitCode::from(1);
            }
            Err(e) => {
                eprintln!("error: {p}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let dex = match anyandroid_dex::Dex::parse(bytes) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let forbidden = anyandroid_vm::Vm::forbidden_app_classes(&dex);
    if !forbidden.is_empty() {
        eprintln!(
            "error: the app DEX defines platform classes, which belong to the boot DEX: {}",
            forbidden.join(", ")
        );
        return ExitCode::from(1);
    }
    let mut vm = anyandroid_vm::Vm::with_boot(&boot, &dex, Box::new(std::io::stdout()));
    if words {
        vm.start_word_count();
    }
    // How many calls `--trace` prints before it goes quiet.
    const TRACE_BOUND: u64 = 50_000;
    vm.trace = trace;
    vm.trace_budget = if trace { TRACE_BOUND } else { 0 };
    // The only host directory the app's files can reach, mounted at /storage/emulated/0. Kept alive
    // until this function returns, which removes a directory this run created.
    let sandbox = match Sandbox::create() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    vm.file_root = Some(sandbox.root.clone());
    // The resource table goes in for both paths. It used to be installed only when `!window`, which
    // made every Resources lookup on the windowed path fail with NotFoundException even though the
    // APK's own table held the resource (the editor's array/typefaces, 0x7f010000). One call site,
    // no branch: the windowed path resolves exactly what the no-window path resolves.
    if let Some(p) = apk_path.as_deref() {
        if let Err(e) = apkres::install(&mut vm, p) {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    }
    // The test library, before the entry point: a native method the DEX declares is resolved against
    // these and nothing else, so a missing library is reported here rather than at the first call.
    for path in &native_libraries {
        if let Err(e) = vm.load_library_file(path) {
            // A Java exception the host raised itself: print the class as Java names it, not as a
            // descriptor, because this line is read by a person.
            let text = match &e {
                anyandroid_vm::VmError::Java { class, msg } => format!(
                    "{}: {}",
                    anyandroid_vm::java_name(class),
                    msg.clone().unwrap_or_default()
                ),
                other => other.to_string(),
            };
            eprintln!("error: {text}");
            return ExitCode::from(1);
        }
    }
    vm.use_big_stack_budget();
    #[cfg(feature = "render")]
    let ui = match apk_path
        .as_deref()
        .map(|p| ui_for_apk(p, &fonts, Some(&activity_name(class))))
    {
        Some(Ok(ui)) => {
            vm.ui = Some(Box::new(anyandroid_ui::bridge::Bridge(ui.clone())));
            Some(ui)
        }
        Some(Err(e)) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
        None => None,
    };
    #[cfg(not(feature = "render"))]
    let _ = &fonts;
    // --apk is useful without a renderer too: it supplies the resource table that
    // android.content.res.Resources answers from. Only the windowed path needs `render`.
    #[cfg(not(feature = "render"))]
    if apk_path.is_some() && window {
        eprintln!("error: --window with --apk needs a build with --features render");
        return ExitCode::from(1);
    }
    if activity && window {
        return match run_activity_windowed(
            &mut vm,
            class,
            &package,
            auto_close,
            key,
            clicks,
            verify_paint,
            test_pattern,
            frame_out,
            #[cfg(feature = "render")]
            ui,
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(1)
            }
        };
    }
    let result = if activity {
        run_activity(&mut vm, class, &package, realtime, key)
    } else {
        vm.run_main(class)
    };
    // The counts go to stderr on their own line before the exit code is decided, so a run that ends in a vm error still
    // reports what it executed: a probe that only printed on success would be silent exactly where the measurement matters
    // (docs/DECISIONS.md entry 796). No numbers are asserted here; the row asserts the shape.
    if words {
        if let Some(t) = vm.word_counts() {
            let distinct = t.iter().filter(|&&n| n > 0).count();
            let dynamic: u64 = t.iter().sum();
            eprintln!(
                "words: distinct {distinct} word(s) of 65536, dynamic {dynamic} execution(s)"
            );
        } else {
            eprintln!("words: the run asked for counts and the vm has none, so this line is the absence and not a zero");
        }
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // The frames come first, so the last line is still the "vm error" line that the scripts
            // and the CI rows read with `tail -1` (docs/DECISIONS.md entry 43).
            let text = vm_error_text(&vm, &e);
            eprintln!("vm error: {text}");
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("opcode-histogram") {
        return histogram(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("api-usage") {
        return api_usage(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("run-dex") {
        return run_dex(&args[1..], false);
    }
    if args.first().map(String::as_str) == Some("run-activity") {
        return run_dex(&args[1..], true);
    }
    if args.first().map(String::as_str) == Some("theme") {
        return theme::theme_cmd(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("render-layout") {
        return render_layout(&args[1..]);
    }
    if matches!(
        args.first().map(String::as_str),
        Some("resources" | "layout")
    ) {
        return resources_cmd(&args);
    }
    if args.first().map(String::as_str) != Some("info") {
        return usage();
    }
    let json = args.iter().any(|a| a == "--json");
    let Some(path) = args[1..].iter().find(|a| !a.starts_with("--")) else {
        return usage();
    };
    let dynamic = dynamic_invokes(Path::new(path));
    match anyandroid_apk::read_info_path(Path::new(path)) {
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
        Ok(i) if json => {
            let mut v = serde_json::to_value(&i).unwrap();
            v["invoke_custom_call_sites"] = dynamic.0.into();
            v["invoke_polymorphic_call_sites"] = dynamic.1.into();
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            ExitCode::SUCCESS
        }
        Ok(i) => {
            let d = |o: &Option<String>| o.clone().unwrap_or_else(|| "-".into());
            println!("package:        {}", d(&i.package));
            println!(
                "version:        {} (code {})",
                d(&i.version_name),
                d(&i.version_code)
            );
            println!("minSdk/target:  {} / {}", d(&i.min_sdk), d(&i.target_sdk));
            println!("main activity:  {}", d(&i.main_activity));
            println!(
                "ABIs:           {}",
                if i.abis.is_empty() {
                    "none (pure Java/Kotlin)".into()
                } else {
                    i.abis.join(", ")
                }
            );
            println!("dex files:      {}", i.dex_files.join(", "));
            println!("resources.arsc: {}", i.has_resources_arsc);
            println!(
                "invoke-custom:  {} call sites{}",
                dynamic.0,
                if dynamic.0 > 0 {
                    " (lambdas/string concat kept by d8: AnyAndroid cannot run these yet)"
                } else {
                    ""
                }
            );
            if dynamic.1 > 0 {
                println!(
                    "invoke-polymorphic: {} call sites (not supported yet)",
                    dynamic.1
                );
            }
            println!("permissions ({}):", i.permissions.len());
            for p in &i.permissions {
                println!("  {p}");
            }
            println!("activities ({}):", i.activities.len());
            for a in &i.activities {
                println!("  {}", d(&a.name));
            }
            ExitCode::SUCCESS
        }
    }
}

/// invoke-custom / invoke-polymorphic instruction counts over every classes*.dex of the APK
/// (or of a bare .dex); (0, 0) when nothing can be read.
fn dynamic_invokes(path: &Path) -> (u64, u64) {
    let mut dexes = Vec::new();
    if path.extension().is_some_and(|e| e == "dex") {
        if let Ok(Ok(d)) = std::fs::read(path).map(anyandroid_dex::Dex::parse) {
            dexes.push(d);
        }
    } else {
        for i in 0..32 {
            let name = if i == 0 {
                "classes.dex".to_string()
            } else {
                format!("classes{}.dex", i + 1)
            };
            let Ok(f) = std::fs::File::open(path) else {
                break;
            };
            if let Ok(bytes) = anyandroid_apk::read_entry(f, &name, 256 << 20) {
                if let Ok(d) = anyandroid_dex::Dex::parse(bytes) {
                    dexes.push(d);
                }
            }
        }
    }
    dexes.iter().fold((0, 0), |a, d| {
        let c = anyandroid_vm::stats::count_dynamic_invokes(d);
        (a.0 + c.0, a.1 + c.1)
    })
}

/// `resources <apk>` and `layout <apk> <entry>`: dumps in the format of `aapt2 dump`.
fn resources_cmd(args: &[String]) -> ExitCode {
    let (Some(cmd), Some(apk)) = (args.first(), args.get(1)) else {
        return usage();
    };
    let entry = if cmd == "resources" {
        "resources.arsc".to_string()
    } else {
        match args.get(2) {
            Some(e) => e.clone(),
            None => return usage(),
        }
    };
    let bytes = match std::fs::File::open(apk)
        .map_err(anyandroid_apk::ApkError::from)
        .and_then(|f| anyandroid_apk::read_entry(f, &entry, 256 << 20))
    {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {entry}: {e}");
            return ExitCode::from(1);
        }
    };
    let text = if cmd == "resources" {
        anyandroid_apk::arsc::ResTable::parse(&bytes).map(|t| anyandroid_apk::arsc::dump(&t))
    } else {
        anyandroid_apk::layout::parse(&bytes).map(|l| anyandroid_apk::layout::dump(&l))
    };
    match text {
        Ok(t) => {
            print!("{t}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(not(feature = "render"))]
fn render_layout(_args: &[String]) -> ExitCode {
    eprintln!("error: this build has no renderer (build with --features render)");
    ExitCode::from(1)
}

/// `render-layout <apk> <entry> <out.png>`: inflate a compiled layout and draw it with Skia CPU raster.
#[cfg(feature = "render")]
fn render_layout(args: &[String]) -> ExitCode {
    use anyandroid_apk::arsc::{DeviceConfig, ResTable};
    use anyandroid_ui::{
        inflate::{inflate, Context},
        skia::SkiaRenderer,
        Renderer,
    };
    let mut pos = Vec::new();
    let (mut w, mut h, mut density) = (360i32, 640i32, 1.0f32);
    let mut fonts = std::path::PathBuf::from("assets/fonts");
    let mut window = false;
    let mut auto_close: Option<u64> = None;
    let mut verify_paint = false;
    let mut frame_out: Option<std::path::PathBuf> = None;
    let mut density_given = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--window" => window = true,
            "--verify-paint" => verify_paint = true,
            "--auto-close-ms" => match it.next().and_then(|v| v.parse().ok()) {
                Some(v) => auto_close = Some(v),
                None => return usage(),
            },
            "--frame-out" => match it.next() {
                Some(p) => frame_out = Some(p.into()),
                None => return usage(),
            },
            "--size" => {
                let v = it.next().and_then(|v| v.split_once('x'));
                match v.and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))) {
                    Some((a, b)) => (w, h) = (a, b),
                    None => return usage(),
                }
            }
            "--density" => match it.next().and_then(|v| v.parse().ok()) {
                Some(d) => {
                    density = d;
                    density_given = true;
                }
                None => return usage(),
            },
            "--fonts" => match it.next() {
                Some(d) => fonts = d.into(),
                None => return usage(),
            },
            _ => pos.push(a.clone()),
        }
    }
    let [apk, entry, out] = pos.as_slice() else {
        return usage();
    };
    if window {
        if density_given {
            eprintln!(
                "render-layout: --density is ignored with --window; the window's monitor DPI sets the \
                 density, exactly as it does for the app"
            );
        }
        return render_layout_window(
            apk,
            entry,
            frame_out.unwrap_or_else(|| out.into()),
            (w, h),
            auto_close,
            verify_paint,
            &fonts,
        );
    }
    let read = |name: &str| {
        std::fs::File::open(apk)
            .map_err(anyandroid_apk::ApkError::from)
            .and_then(|f| anyandroid_apk::read_entry(f, name, 256 << 20))
    };
    let run = || -> Result<(), String> {
        let table = ResTable::parse(&read("resources.arsc").map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let lay = anyandroid_apk::layout::parse(&read(entry).map_err(|e| format!("{entry}: {e}"))?)
            .map_err(|e| e.to_string())?;
        let device = DeviceConfig::default();
        // The app's theme, so a `?attr` in this layout answers the way the app's own run answers it.
        let theme_id = read("AndroidManifest.xml")
            .ok()
            .and_then(|m| theme::app_theme_id(&m, &table, None))
            .unwrap_or(0);
        let ctx = Context {
            theme_id,
            notes: std::cell::RefCell::new(Vec::new()),
            report: std::cell::RefCell::new(Vec::new()),
            table: &table,
            device: &device,
            density,
        };
        let mut view = inflate(&lay, &ctx).map_err(|e| e.to_string())?;
        // Same report the app path prints: what this layout carried and the inflater did not apply.
        // A tool that renders a layout and says nothing about the attributes it dropped hides exactly
        // the gap it was built to show.
        for line in ctx.report.borrow().iter() {
            eprintln!("inflater: did not apply {line}");
        }
        for line in ctx.notes.borrow().iter() {
            eprintln!("inflater: {line}");
        }
        let (pw, ph) = ((w as f32 * density) as i32, (h as f32 * density) as i32);
        let mut r = SkiaRenderer::new(pw, ph, &fonts).map_err(|e| {
            format!(
                "fonts in {}: {e:?} (run scripts/fetch-fonts.sh)",
                fonts.display()
            )
        })?;
        view.measure_and_layout(&mut r, pw, ph);
        r.clear(0xFFFF_FFFF);
        view.draw(&mut r, 0.0, 0.0);
        std::fs::write(out, r.encode_png()).map_err(|e| e.to_string())
    };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// The window, with no app in it: the window tree (the action bar, then this layout as the content) is
/// presented on the real platform, the same blit and readback path the app uses. This is what proves
/// the paint path on Windows with the target app's own layout and resources. It does NOT run the
/// app's own `onCreate` and it is not the app drawing its own first screen; see docs/DECISIONS.md
/// entry 30, where those two sentences are kept apart on purpose.
#[cfg(feature = "render")]
fn render_layout_window(
    apk: &str,
    entry: &str,
    out: std::path::PathBuf,
    (w, h): (i32, i32),
    auto_close_ms: Option<u64>,
    verify_paint: bool,
    fonts: &std::path::Path,
) -> ExitCode {
    // No activity: this path names a layout, not a class, so there is no activity-level theme to
    // read and the application's android:theme is the only one that applies.
    let ui = match ui_for_apk(apk, fonts, None) {
        Ok(ui) => ui,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let handle = match ui.borrow_mut().inflate_path(entry) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    eprintln!(
        "render-layout: window tree is the action bar and {entry} as content (content handle {handle}), \
         {w}x{h} dp"
    );
    let mut host = LayoutWindow { ui: ui.clone() };
    let opts = anyandroid_platform::WindowOptions {
        title: format!("AnyAndroid render-layout {entry}"),
        width_dp: w,
        height_dp: h,
        auto_close_ms,
        synthetic_clicks: Vec::new(),
        verify_paint,
    };
    if let Err(e) = anyandroid_platform::run_window(&opts, &mut host) {
        eprintln!("error: {e}");
        return ExitCode::from(1);
    }
    // The frame that was presented, from the renderer's own surface: the same pixels that were
    // blitted, not a second drawing of the tree.
    let png = ui.borrow_mut().frame_png();
    match png {
        Some(png) => match std::fs::write(&out, &png) {
            Ok(()) => {
                eprintln!(
                    "render-layout: wrote the presented frame to {} ({} bytes, PNG)",
                    out.display(),
                    png.len()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: could not write {}: {e}", out.display());
                ExitCode::from(1)
            }
        },
        None => {
            eprintln!(
                "error: no frame was drawn, so {} was not written",
                out.display()
            );
            ExitCode::from(1)
        }
    }
}

/// The host side of the window loop for `render-layout --window`: no VM, no activity, just the tree.
#[cfg(feature = "render")]
struct LayoutWindow {
    ui: anyandroid_ui::bridge::Shared,
}

#[cfg(feature = "render")]
impl anyandroid_platform::WindowHost for LayoutWindow {
    fn on_created(&mut self, _now_ms: u64) -> Result<anyandroid_platform::Wake, String> {
        Ok(anyandroid_platform::Wake::Idle)
    }

    fn tick(&mut self, _now_ms: u64) -> Result<anyandroid_platform::Wake, String> {
        Ok(anyandroid_platform::Wake::Idle)
    }

    fn on_dpi(&mut self, dpi: u32) {
        // The same density rule as the app path: 96 DPI is 1.0. The tree is rebuilt from the layout
        // path it was inflated with, so the content follows the monitor too.
        eprintln!("render-layout: dpi {dpi}");
        self.ui.borrow_mut().set_density(dpi as f32 / 96.0);
    }

    fn frame(&mut self, width: i32, height: i32) -> Option<anyandroid_platform::Frame> {
        let mut s = self.ui.borrow_mut();
        s.frame(width, height)
            .map(|(bgra, width, height)| anyandroid_platform::Frame {
                width,
                height,
                bgra,
            })
    }

    fn on_close_requested(&mut self, _now_ms: u64) -> Result<(), String> {
        Ok(())
    }
}

/// The manifest names an activity the way Java does (`org.example.Main`); the command line names it
/// as a dex descriptor (`Lorg/example/Main;`). `declared_themes` keys activities by the manifest's
/// form, so the descriptor is converted here, once, rather than at each comparison.
#[cfg(feature = "render")]
fn activity_name(descriptor: &str) -> String {
    let t = descriptor.strip_prefix('L').unwrap_or(descriptor);
    let t = t.strip_suffix(';').unwrap_or(t);
    t.replace('/', ".")
}

/// The view tree for an APK: its resources, its layouts, and a Skia renderer with the bundled fonts.
#[cfg(feature = "render")]
fn ui_for_apk(
    apk: &str,
    fonts: &std::path::Path,
    activity: Option<&str>,
) -> Result<anyandroid_ui::bridge::Shared, String> {
    use anyandroid_apk::arsc::{DeviceConfig, ResTable};
    let bytes = std::fs::read(apk).map_err(|e| format!("{apk}: {e}"))?;
    let read = {
        let bytes = bytes.clone();
        move |name: &str| {
            anyandroid_apk::read_entry(std::io::Cursor::new(bytes.clone()), name, 256 << 20).ok()
        }
    };
    let table = ResTable::parse(&read("resources.arsc").ok_or("the APK has no resources.arsc")?)
        .map_err(|e| e.to_string())?;
    let fonts = fonts.to_path_buf();
    // Fail early, with the fix, instead of at the first frame.
    anyandroid_ui::skia::SkiaRenderer::new(8, 8, &fonts).map_err(|e| {
        format!(
            "fonts in {}: {e:?} (run scripts/fetch-fonts.sh)",
            fonts.display()
        )
    })?;
    let make = Box::new(move |w: i32, h: i32| -> Box<dyn anyandroid_ui::Renderer> {
        Box::new(
            anyandroid_ui::skia::SkiaRenderer::new(w, h, &fonts).expect("fonts checked at start"),
        )
    });
    // The theme the activity runs with, so the inflater can answer `?attr` values: an app's own
    // style answers from its own table, and a framework style answers from the documented table in
    // anyandroid_ui::theme.
    let theme_id = read("AndroidManifest.xml")
        .and_then(|m| theme::app_theme_id(&m, &table, activity))
        .unwrap_or(0);
    let mut state = anyandroid_ui::bridge::UiState::new(
        table,
        DeviceConfig::default(),
        1.0,
        Box::new(read),
        make,
        360,
        800,
    );
    state.theme_id = theme_id;
    Ok(std::rc::Rc::new(std::cell::RefCell::new(state)))
}

/// Members of one API side (`android.*` or `java.*`) that a set of dex files references.
///
/// A member is identified by class, name and prototype (or field type), so overloads that differ only
/// by parameter types count separately. References anywhere in the dex count, including code the app
/// bundles from a library, so this is an upper bound on what the launch path needs.
#[derive(Default)]
struct UsageSide {
    methods: BTreeSet<String>,
    fields: BTreeSet<String>,
}

impl UsageSide {
    fn members(&self) -> usize {
        self.methods.len() + self.fields.len()
    }

    fn class_count(&self) -> usize {
        let mut set = BTreeSet::new();
        for sig in self.methods.iter().chain(self.fields.iter()) {
            if let Some((cls, _)) = sig.split_once("->") {
                set.insert(cls);
            }
        }
        set.len()
    }

    /// (package, methods, fields, classes) per package, most members first.
    fn packages(&self) -> Vec<(String, usize, usize, usize)> {
        let mut m: BTreeMap<String, (usize, usize, BTreeSet<&str>)> = BTreeMap::new();
        for (sig, is_method) in self
            .methods
            .iter()
            .map(|s| (s, true))
            .chain(self.fields.iter().map(|s| (s, false)))
        {
            let Some((cls, _)) = sig.split_once("->") else {
                continue;
            };
            let e = m.entry(package_of(cls)).or_default();
            if is_method {
                e.0 += 1;
            } else {
                e.1 += 1;
            }
            e.2.insert(cls);
        }
        let mut v: Vec<_> = m
            .into_iter()
            .map(|(k, (a, b, c))| (k, a, b, c.len()))
            .collect();
        v.sort_by(|x, y| (y.1 + y.2).cmp(&(x.1 + x.2)).then(x.0.cmp(&y.0)));
        v
    }

    /// (class descriptor, members) per class, most referenced first.
    fn classes(&self) -> Vec<(String, usize)> {
        let mut m: BTreeMap<&str, usize> = BTreeMap::new();
        for sig in self.methods.iter().chain(self.fields.iter()) {
            if let Some((cls, _)) = sig.split_once("->") {
                *m.entry(cls).or_default() += 1;
            }
        }
        let mut v: Vec<(String, usize)> = m.into_iter().map(|(k, n)| (k.to_string(), n)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }
}

/// `Landroid/widget/TextView;` becomes `android.widget`.
fn package_of(cls: &str) -> String {
    let inner = cls.strip_prefix('L').unwrap_or(cls);
    let inner = inner.strip_suffix(';').unwrap_or(inner);
    match inner.rsplit_once('/') {
        Some((pkg, _)) => pkg.replace('/', "."),
        None => inner.to_string(),
    }
}

fn count_side(dex: &anyandroid_dex::Dex, sides: &mut Sides) {
    for i in 0..dex.methods.len() {
        let Ok(sig) = dex.method_sig(i as u32) else {
            continue;
        };
        sides.add(&sig, true);
    }
    for i in 0..dex.fields.len() {
        let Ok(sig) = dex.field_sig(i as u32) else {
            continue;
        };
        sides.add(&sig, false);
    }
}

/// The three sides a member can be on. `android.support.*` is the old support library, which the app
/// bundles inside its own dex: that is library code, not framework API, so it is counted apart.
#[derive(Default)]
struct Sides {
    android: UsageSide,
    support: UsageSide,
    java: UsageSide,
}

impl Sides {
    fn add(&mut self, sig: &str, is_method: bool) {
        let Some((cls, _)) = sig.split_once("->") else {
            return;
        };
        let side = if cls.starts_with("Landroid/support/") {
            &mut self.support
        } else if cls.starts_with("Landroid/") {
            &mut self.android
        } else if cls.starts_with("Ljava/") {
            &mut self.java
        } else {
            return;
        };
        if is_method {
            side.methods.insert(sig.to_string());
        } else {
            side.fields.insert(sig.to_string());
        }
    }
}

/// Every `classes*.dex` of an APK, or a bare `.dex`, with the entry name each came from.
fn load_dexes(path: &Path) -> Result<Vec<(String, anyandroid_dex::Dex)>, String> {
    let mut out = Vec::new();
    if path.extension().is_some_and(|e| e == "dex") {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let dex =
            anyandroid_dex::Dex::parse(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        out.push((name, dex));
        return Ok(out);
    }
    for i in 0..32 {
        let name = if i == 0 {
            "classes.dex".to_string()
        } else {
            format!("classes{}.dex", i + 1)
        };
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let Ok(bytes) = anyandroid_apk::read_entry(file, &name, 256 << 20) else {
            break;
        };
        let dex = anyandroid_dex::Dex::parse(bytes).map_err(|e| format!("{name}: {e}"))?;
        out.push((name, dex));
    }
    if out.is_empty() {
        return Err(format!("{}: no classes.dex", path.display()));
    }
    Ok(out)
}

fn side_json(side: &UsageSide) -> serde_json::Value {
    let by_package = side
        .packages()
        .into_iter()
        .map(|(pkg, m, f, c)| {
            (
                pkg,
                serde_json::json!({ "methods": m, "fields": f, "classes": c, "members": m + f }),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    let by_class = side
        .classes()
        .into_iter()
        .map(|(cls, n)| (cls, n.into()))
        .collect::<serde_json::Map<_, _>>();
    serde_json::json!({
        "methods": side.methods.len(),
        "fields": side.fields.len(),
        "members": side.members(),
        "classes": side.class_count(),
        "by_package": by_package,
        "by_class": by_class,
    })
}

/// `api-usage <apk|dex> [--json]`: the android.* and java.* members an app's dex files reference.
///
/// This is the measuring instrument the M5 brief asks for: it replaces an estimate of the API surface
/// with a count from the chosen APK. The number to read is `android.members`; the M5 gate is about 300.
fn api_usage(args: &[String]) -> ExitCode {
    let json = args.iter().any(|a| a == "--json");
    // `--filter <text>` lists the matching member signatures instead of the summary. Its value is not
    // the input path, so the path search below skips it.
    let filter_pos = args.iter().position(|a| a == "--filter");
    let filter = filter_pos.and_then(|i| args.get(i + 1)).cloned();
    let Some(path) = args
        .iter()
        .enumerate()
        .find(|(i, a)| !a.starts_with("--") && Some(*i) != filter_pos.map(|p| p + 1))
        .map(|(_, a)| a)
    else {
        return usage();
    };
    let path = Path::new(path);
    let dexes = match load_dexes(path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let mut sides = Sides::default();
    let mut classes = 0usize;
    let mut names = Vec::new();
    for (name, dex) in &dexes {
        names.push(name.clone());
        classes += dex.class_defs.len();
        count_side(dex, &mut sides);
    }
    let (android, support, java) = (&sides.android, &sides.support, &sides.java);
    if let Some(f) = &filter {
        let mut hits: Vec<&String> = [android, support, java]
            .into_iter()
            .flat_map(|s| s.methods.iter().chain(s.fields.iter()))
            .filter(|s| s.contains(f.as_str()))
            .collect();
        hits.sort();
        for s in &hits {
            println!("{s}");
        }
        println!("{} members match {f}", hits.len());
        return ExitCode::SUCCESS;
    }
    if json {
        let v = serde_json::json!({
            "path": path.display().to_string(),
            "dex_files": names,
            "classes": classes,
            "android": side_json(android),
            "support": side_json(support),
            "java": side_json(java),
        });
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return ExitCode::SUCCESS;
    }
    println!("apk:            {}", path.display());
    println!("dex files:      {} ({})", names.join(", "), names.len());
    println!("classes:        {classes}");
    println!(
        "android.*:      {} methods, {} fields, {} classes, {} distinct members",
        android.methods.len(),
        android.fields.len(),
        android.class_count(),
        android.members()
    );
    println!(
        "java.*:         {} methods, {} fields, {} classes, {} distinct members",
        java.methods.len(),
        java.fields.len(),
        java.class_count(),
        java.members()
    );
    println!(
        "android.support.* (bundled library code, not framework): {} members in {} classes",
        support.members(),
        support.class_count()
    );
    println!();
    println!("android.* by package, most members first:");
    for (pkg, m, f, c) in android.packages() {
        println!(
            "  {:5} members  {:<28} {m} methods, {f} fields, {c} classes",
            m + f,
            pkg
        );
    }
    println!();
    println!("android.* classes, most referenced first (top 25):");
    for (cls, n) in android.classes().into_iter().take(25) {
        println!("  {n:5}  {cls}");
    }
    println!();
    println!("java.* by package, most members first:");
    for (pkg, m, f, c) in java.packages() {
        println!(
            "  {:5} members  {:<28} {m} methods, {f} fields, {c} classes",
            m + f,
            pkg
        );
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod api_usage_tests {
    use super::*;
    use anyandroid_dex::build::{build, Class, Method, Op};

    fn sample_dex() -> anyandroid_dex::Dex {
        let dex = build(&[Class {
            name: "Lapp/Main;",
            superclass: "Ljava/lang/Object;",
            methods: vec![Method {
                sig: "Lapp/Main;->run()V",
                access: 9,
                regs: 2,
                ins: 0,
                outs: 1,
                direct: true,
                code: vec![
                    Op::InvokeStatic(
                        vec![],
                        "Landroid/widget/TextView;->setText(Ljava/lang/CharSequence;)V",
                    ),
                    Op::InvokeStatic(
                        vec![],
                        "Landroid/widget/TextView;->setText(Ljava/lang/CharSequence;)V",
                    ),
                    Op::InvokeStatic(
                        vec![],
                        "Landroid/widget/TextView;->setText(Ljava/lang/String;)V",
                    ),
                    Op::InvokeStatic(vec![], "Landroid/os/SystemClock;->uptimeMillis()J"),
                    Op::InvokeStatic(vec![], "Ljava/lang/String;->length()I"),
                    Op::InvokeStatic(vec![], "Ljava/util/ArrayList;->size()I"),
                    Op::ReturnVoid,
                ],
            }],
        }]);
        anyandroid_dex::Dex::parse(dex).expect("built dex parses")
    }

    #[test]
    fn counts_distinct_members_per_package() {
        let dex = sample_dex();
        let mut sides = Sides::default();
        count_side(&dex, &mut sides);
        let (a, j) = (&sides.android, &sides.java);
        // setText appears twice with the same prototype: one member. The String overload is a second.
        assert_eq!(a.methods.len(), 3);
        assert_eq!(a.fields.len(), 0);
        assert_eq!(a.members(), 3);
        assert_eq!(a.class_count(), 2);
        assert_eq!(j.methods.len(), 2);
        let pkgs = a.packages();
        assert_eq!(pkgs[0].0, "android.widget");
        assert_eq!((pkgs[0].1, pkgs[0].2, pkgs[0].3), (2, 0, 1));
        assert_eq!(pkgs[1].0, "android.os");
    }

    #[test]
    fn package_names_come_from_descriptors() {
        assert_eq!(package_of("Landroid/widget/TextView;"), "android.widget");
        assert_eq!(package_of("Ljava/lang/String;"), "java.lang");
        assert_eq!(package_of("Landroid/app/Activity$1;"), "android.app");
        assert_eq!(package_of("Lfoo;"), "foo");
    }
}

#[cfg(test)]
mod install_path_tests {
    // The needle is assembled from two pieces on purpose: if it were written whole, this file would
    // contain it and the check would match itself.
    fn installs_behind_a_window_only_guard(src: &str) -> bool {
        src.contains(concat!("if !", "window"))
    }

    /// The resource table is installed for every run that names an APK. A window-only guard here is
    /// what made the editor's own `array/typefaces` fail with `Resources$NotFoundException` on the
    /// window row while the APK's table held the array. This pair fails if that guard comes back.
    #[test]
    fn the_guarded_shape_is_recognised() {
        let before = [
            "        if !",
            "window {\n            apkres::install(vm, p)?;\n",
        ]
        .concat();
        assert!(installs_behind_a_window_only_guard(&before));
    }

    #[test]
    fn the_resource_table_is_installed_on_both_paths() {
        let src = include_str!("main.rs");
        assert!(
            !installs_behind_a_window_only_guard(src),
            "the APK's resource table must be installed on the windowed path too"
        );
        assert!(src.contains("apkres::install(&mut vm, p)"));
    }
}

#[cfg(all(test, feature = "render"))]
mod theme_id_tests {
    use super::*;

    #[test]
    fn a_dex_descriptor_becomes_the_manifest_activity_name() {
        assert_eq!(
            activity_name("Lorg/billthefarmer/editor/Editor;"),
            "org.billthefarmer.editor.Editor"
        );
        // A name already in manifest form is left alone, and so is one with no package.
        assert_eq!(activity_name("org.example.Main"), "org.example.Main");
        assert_eq!(activity_name("LMain;"), "Main");
    }
}

#[cfg(test)]
mod frame_lines_tests {
    use super::*;
    use anyandroid_dex::build::{build, Class, Method, Op};

    fn throwing_dex() -> anyandroid_dex::Dex {
        let m = |sig: &'static str, regs, outs, code| Method {
            sig,
            access: 9,
            regs,
            ins: 0,
            outs,
            direct: true,
            code,
        };
        anyandroid_dex::Dex::parse(build(&[Class {
            name: "LT;",
            superclass: "Ljava/lang/Object;",
            methods: vec![
                m(
                    "LT;->inner()V",
                    1,
                    1,
                    vec![
                        Op::Const4(0, 0),
                        Op::InvokeVirtual(vec![0], "Ljava/lang/String;->hashCode()I"),
                        Op::ReturnVoid,
                    ],
                ),
                m(
                    "LT;->outer()V",
                    0,
                    0,
                    vec![Op::InvokeStatic(vec![], "LT;->inner()V"), Op::ReturnVoid],
                ),
            ],
        }]))
        .unwrap()
    }

    #[test]
    fn an_uncaught_exception_yields_its_frames_and_never_an_empty_list() {
        let dex = throwing_dex();
        let mut vm = anyandroid_vm::Vm::with_output(&dex, Box::new(std::io::sink()));
        let e = vm.run_static("LT;", "outer", "()V", &[]).unwrap_err();
        assert_eq!(
            frame_lines(&vm, &e),
            ["    at LT;->inner()V +0x1", "    at LT;->outer()V +0x0"]
        );
        // An uncaught exception whose record is not there says so; it does not print nothing.
        let fresh = anyandroid_vm::Vm::with_output(&dex, Box::new(std::io::sink()));
        let lost = anyandroid_vm::VmError::Uncaught {
            class: "x".into(),
            message: String::new(),
        };
        assert_eq!(
            frame_lines(&fresh, &lost),
            ["    at <no Java frames recorded for this exception>"]
        );
        // Not an exception (an unresolved method, say): no lines, and no claim of frames.
        let other = anyandroid_vm::VmError::UnresolvedMethod("LX;->y()V".into());
        assert!(frame_lines(&fresh, &other).is_empty());
    }
}
