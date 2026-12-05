# AnyAndroid: Architecture (draft 0.1)

Run Android APKs inside a normal Windows 10/11 x64 process. No VM, no full Android OS. Think "Wine for Android".

**Legal note.** AnyAndroid is for interoperability and research. Users supply their own APKs. No Google code, no Play Services (GMS). Android framework code (`android.*`) is written clean-room or taken from AOSP under Apache-2.0 with attribution (NOTICE file). The Java core library (`java.*`) is written clean-room from the public API documentation and observed JVM behaviour: AOSP's `libcore/ojluni` is derived from OpenJDK and is GPLv2 with the Classpath Exception, so it is not copied into this Apache-2.0 project.

## 1. Honest scope

- Windows has no Linux kernel. Android apps expect Bionic libc, Binder, ashmem, a Zygote-forked ART and about 40k framework APIs. We replace those with our own implementations, which is a very large job.
- Realistic goal: pure-Java/Kotlin apps with simple UIs first. Apps with x86_64 .so files later. ARM64-only apps need a binary translator (not planned before M5+).
- Apps that need GMS, Binder-heavy system services, WebView, DRM or Play Integrity will not work.

## 2. Diagram

```
 +-------------------------------------------------------------+
 |  Launcher (small GUI)  ->  anyandroid.exe <app.apk>          |
 +----------------------------+--------------------------------+
                              |
 +----------------------------v--------------------------------+
 | 1 APK loader   zip, binary AndroidManifest.xml, resources.arsc, |
 |                classes*.dex, lib/<abi>/*.so                  |
 +--------+-------------------+--------------------+-----------+
          |                   |                    |
 +--------v--------+  +-------v---------+  +-------v----------+
 | 2 DEX runtime   |  | 3 Framework shim|  | 5 ELF loader     |
 | interpreter     |<>| Activity/Service|  | Bionic shim,     |
 | (JIT later)     |  | Intent, Context |  | SysV<->MS x64    |
 | java.*, kotlin  |  | View system     |  | thunks           |
 +--------+--------+  +-------+---------+  +-------+----------+
          |   4 JNI bridge     |                    |
          +--------------------+--------------------+
                              |
 +----------------------------v--------------------------------+
 | 6 Platform services                                          |
 | Win32 window+input -> touch | Skia CPU raster -> StretchDIBits |
 | WASAPI audio | WinHTTP/sockets | sandboxed storage | sensors |
 | GLES -> ANGLE (D3D11)                                        |
 +-------------------------------------------------------------+
                     Windows 10/11 x64 (one process)
```

## 3. Components

| # | Component | M1 | Later |
|---|-----------|----|-------|
| 1 | APK loader | zip + binary XML manifest parser | resources.arsc, multi-dex, split APKs |
| 2 | DEX runtime | none | interpreter (M2), JIT after M5 |
| 3 | Framework shim | none | Activity (M3), Views (M4) |
| 4 | JNI bridge | none | after DEX runtime |
| 5 | ELF loader | none | x86_64 only |
| 6 | Platform | none | window M3, input M4 |

## 4. Comparison

| | AnyAndroid (goal) | WSA | Waydroid | Anbox |
|---|---|---|---|---|
| Host | Windows | Windows 11 | Linux (Wayland) | Linux |
| Method | Re-implement runtime in-process | Hyper-V VM with Android | LXC container with full Android | LXC container with full Android |
| Full Android OS | No | Yes | Yes | Yes |
| Compatibility | Very low at start | High | High | Low |
| Status | Not started | Removed from Microsoft Store March 5, 2025 | Active | Archived Feb 13, 2024 |

Sources: learn.microsoft.com/en-us/previous-versions/windows/android/wsa/ , github.com/anbox/anbox , androidhire.com/best-android-emulator-for-linux (Nov 18, 2026).

## 5. Technology choices (need your decision)

1. **Language.** Rust (memory safety, Cargo, good for parsers) or C++ (easier with Skia, ART, Windows APIs). Recommendation: Rust core, C++ only where a library forces it.
2. **DEX runtime.** Write our own interpreter, or port a small existing one. Own interpreter is slower to start but legally simplest. Porting ART is huge. Recommendation: own interpreter.
3. **Rendering.** DECIDED (user, 2026-12-05): CPU raster first, GPU later. skia-safe without a GPU backend, bitmap shown with StretchDIBits, all drawing behind a `Renderer` trait so a GPU backend can be added without touching the framework. Correction to the earlier text: skia-safe's Direct3D backend (feature `d3d`) uses Direct3D 12 (its Cargo.toml pulls Win32_Graphics_Direct3D12), not D3D11; D3D11 would only be reachable through GL on ANGLE. M4 text: enable `textlayout` (HarfBuzz+ICU) from the start, ship Roboto in NOTICE (correction: current Roboto is SIL OFL 1.1; Apache-2.0 was Roboto v2), record Skia (BSD-3) in NOTICE. Source: rust-skia skia-safe/Cargo.toml and README.
4. **Java core libs.** Write our own subset from the public API documentation (Javadoc) and observed JVM behaviour. Do not use AOSP libcore's `java.*`/`javax.*` (`libcore/ojluni`): that code is derived from OpenJDK and is GPLv2 with the Classpath Exception, so it cannot be relicensed under Apache-2.0. (Other parts of libcore are Apache-2.0, but the `java.*` classes we need are the ojluni ones.) Decision (2026-12-05): own implementations, split by a boundary rule: Rust natives where the VM or the host must represent the object (`Object`, `Class`, `String`, `StringBuilder`, `Throwable`, `System`, `Math`, `Array.newInstance`, `System.arraycopy`), Java compiled to a boot DEX for pure logic (`ArrayList`, `HashMap`, `Collections`, `Objects`, boxing). See docs/LIBRARY_PLAN.md.
5. **License.** Apache-2.0 (matches AOSP) vs GPL. Recommendation: Apache-2.0.

## 6. Repository layout (Cargo workspace)

```
anyandroid/
  Cargo.toml
  crates/apk/        zip, binary XML, arsc
  crates/cli/        anyandroid-cli (M1: `info app.apk`)
  crates/dex/        (M2)
  crates/framework/  (M3+)
  crates/elf/        (later)
  docs/ARCHITECTURE.md, docs/COMPAT.md
  compat/tracker.json
  .github/workflows/ci.yml   (windows-latest + ubuntu: build, test)
  LICENSE, NOTICE, DISCLAIMER.md
```

## 7. Milestones

M1 parse APK, print manifest info. M2 Hello World DEX. M2.5 verify the interpreter against real compilers (javac + d8, real APK functions) and build the Java core library. M3 empty Activity window. M4 TextView/Button with touch. M5 a real open-source app (for example a calculator).

## 8. M1 validation so far

A Python prototype of the binary manifest parser read a real F-Droid APK (org.fossify.notes 1.7.0) correctly: package, version, minSdk 26, targetSdk 36, permissions, activities, ABIs (arm64-v8a, armeabi-v7a, x86, x86_64). The Rust implementation will follow the same logic.

## M3 3b: Activity without a window

- `android.*` shim classes live in the same boot DEX as `java.*` (`tests/java-lib/src/android/...`). Activity, Context and Handler are simplified and written for AnyAndroid, not copied.
- One UI thread. `Looper.dispatchDue()` delivers every message that is due at `SystemClock.uptimeMillis()` and returns the next due time (or -1). There is no blocking `loop()`: the host decides how to wait.
- Rust owns the process side (`anyandroid_vm::host::ActivityHost`): `launch` instantiates the class, attaches it, calls `performCreate`, `performStart`, `performResume` (which call `onCreate`, `onStart`, `onResume`); `pump` runs `dispatchDue` and, once the Activity called `finish()`, `performPause`, `performStop`, `performDestroy`. The clock is `Vm::uptime_ms`: tests jump it (`run_virtual`), the Win32 loop in 3c will set it from the real clock and sleep until the returned time.
- A lifecycle override that skips `super.onX()` fails with `SuperNotCalledException`, as on Android.
- `anyandroid run-activity [--realtime] <file.dex> <Lcls;>` runs it on Linux. Not done yet: APK launch (manifest main activity), Intent extras, saved state, config changes, Fragments, Views (M4).

## M3 3c: an empty window (Windows only, no Skia)

Crate `anyandroid-platform`: `WindowHost` trait (on_created / tick / on_close_requested) so the
Android-side logic never sees Win32; `win32.rs` is the only Windows code.

- WndProc: `extern "system"`, body in `catch_unwind` (a panic is stored and ends the loop with an error).
  State is a pointer in GWLP_USERDATA set at WM_NCCREATE (CREATESTRUCT.lpCreateParams). Before that, or
  on a re-entrant call, the procedure only calls DefWindowProc. State uses `Cell`s, never `&mut`.
- Close: WM_CLOSE only records the request. The loop calls `ActivityHost::request_close`
  (`Activity.finish()`, then onPause, onStop, onDestroy), and only then DestroyWindow -> WM_DESTROY -> PostQuitMessage.
  That logic is tested without Win32 (`closing_the_window_finishes_and_runs_the_teardown_in_order`).
- Waiting: MsgWaitForMultipleObjectsEx, timeout clamped to u32. Precision is the system tick (~15.6 ms).
  For 60 fps (M4) use a high-resolution waitable timer (CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, Win10 1803+): not done.
- DPI: SetProcessDpiAwarenessContext(per-monitor v2) at start; window size 360x800 dp converted with GetDpiForSystem.
  The exe manifest entry (the stronger form) is NOT embedded yet. Per-monitor DPI change (WM_DPICHANGED) is not handled.
- WM_PAINT fills the client area with fixed white. No Skia here; the M4 rendering decision is recorded in section 3 above.
- Status: built for the gnu target; ran under Wine; not tried on real Windows. msvc: type-check only.
- Call-weighted API metric: `JAVAUSE_ANDROID_OUT=u.txt cargo run --release -p anyandroid-vm --example javause -- a.apk b.apk c.apk`
  then `python3 scripts/api-tracker.py --usage u.txt` (share of android.* calls, not distinct methods). Not yet run on the
  3 APKs: they are not in this sandbox.

## Pre-M4: java.util.function and default methods

- Added java.util.function (Function, BiFunction, UnaryOperator, BinaryOperator, Consumer, BiConsumer, Predicate,
  BiPredicate, Supplier and the Boolean/Int/Long/Double suppliers, IntFunction, IntPredicate, IntUnaryOperator,
  IntBinaryOperator, IntConsumer, ToInt/ToLong/ToDouble functions, ToIntBiFunction, ObjIntConsumer). Not added: the other
  primitive specialisations (Long*/Double* functions, etc.).
- Default methods: Map (getOrDefault, putIfAbsent, forEach, replaceAll, remove/replace, computeIfAbsent, computeIfPresent,
  compute, merge), Collection.removeIf, Iterable.forEach, Iterator.remove/forEachRemaining. A Map subclass that only
  implements the abstract methods inherits them. Not added: Collection.stream/spliterator, List.sort/replaceAll,
  Comparator.naturalOrder/reversed/thenComparing, Integer.sum/max/min (found missing by FunctionTest).
- d8 is now run with --min-api 24 for the boot DEX, the test apps and fixtures (was 21): at 21 d8 rewrites default methods
  into companion classes, which the VM did not resolve. At 24 default methods stay in the DEX and the VM runs them.
  Lambdas are still desugared by d8 (below 26), so no invoke-custom support is needed yet. A real APK with minSdk >= 26
  and invoke-custom is still unsupported; the 3 APKs' histogram has none (docs/OPCODE_HISTOGRAM.txt).
- Test: tests/java-lib/FunctionTest.java, output compared with a real JVM (the oracle), replayed by cargo test.

## M4 4a: resources.arsc and compiled layouts

- `arsc.rs`: ResTable (packages, types, entries by configuration, simple and map entries, references, sparse tables).
  `resolve` picks the best configuration for a `DeviceConfig` with a simplified order (locale, orientation, night,
  density, sdk), not Android's full precedence table. `dump` prints in the format of `aapt2 dump resources`.
- `layout.rs`: compiled layout XML as a tree (namespaces, attribute resource ids from the XML resource map, typed values,
  line numbers). `dump` prints in the format of `aapt2 dump xmltree`.
- Oracle: both dumps are compared byte for byte with aapt2's own output on a fixture (Arabic, emoji, locale and landscape
  variants, plurals, style, references). `scripts/make-res-fixture.sh` regenerates it.
- Bug found by the oracle and fixed: string pools store characters outside the BMP as CESU-8 (surrogate pairs of 3-byte
  sequences); the old manifest reader turned emoji into garbage.
- Not yet: `setContentView(R.layout.x)` and `Resources` in the android.* shim. They need View/ViewGroup (4b), so 4a stops at
  "the layout can be read and its resources resolved".
- CLI: `anyandroid info` now prints invoke-custom call sites. Finding: d8 removes lambdas at --min-api 24, 26 and 30 alike;
  invoke-custom only survives with `--no-desugaring` or other compilers (tests/dynamic_invokes.rs).

## M4 4b: view tree and renderer (crates/ui)

Built and tested on Linux only. Nothing built for Windows msvc, nothing run under Wine, nothing tried on real Windows.

- The View tree is Rust-native: `View` with kinds Plain, LinearLayout (vertical/horizontal, weights), TextView, Button (min 88x48 dp, padding 16/8 dp). `MeasureSpec` (exactly / at most / unspecified) follows Android's documented rules; measure, layout, draw are separate passes on one UI thread.
- `inflate` turns a compiled layout (crates/apk layout.rs) plus resources.arsc into the tree, resolving @dimen/@color/@string refs against a `DeviceConfig` and density.
- `Renderer` trait (clear, fill_rect, measure_text, draw_text, pixels_bgra, encode_png). `SkiaRenderer` is Skia CPU raster with `textlayout` (HarfBuzz + ICU), using only bundled fonts (Roboto; Noto Sans Arabic; Noto Emoji, monochrome). Colour emoji is not supported. Roboto has no Arabic or emoji glyphs, hence the fallbacks. Fonts are fetched by scripts/fetch-fonts.sh (pinned commit, sha256) and are not stored in the repository.
- Platform: `WindowHost::frame()` returns a BGRA `Frame`; win32.rs blits it with StretchDIBits in WM_PAINT. It compiles for windows-gnu but is not exercised: Skia has no windows-gnu prebuilt, so the app with a renderer needs msvc (GitHub Windows runner). The cli `render` feature is therefore off by default.
- Not done: the Java-facing android.view.* classes (setContentView, findViewById, setOnClickListener from app code, Resources in the shim) are not bound to this tree yet.
- `anyandroid render-layout <apk> <layout> <out.png>` draws a layout on Linux.

## M4 4c: Java views, touch and click

Built and run on Linux (interpreter plus view tree plus Skia, headless). The Win32 side is built for windows-gnu and its message path ran under Wine with synthetic messages only. Nothing tried on real Windows, nothing built for msvc.

- Java side (boot DEX, `tests/java-lib/src/android/{view,widget}`): View, ViewGroup, LinearLayout, TextView, Button, MotionEvent, `View.OnClickListener`, `View.OnTouchListener`, `Activity.setContentView(int)`, `Activity.findViewById(int)`. Each Java view is a wrapper around an integer handle into the Rust view tree (pre-order index, root 0). `android.view.ViewHost` has the natives and keeps one wrapper per handle, so `findViewById` returns the same object each time.
- Rust side: `anyandroid_vm::ui::UiBridge` (trait, in the vm crate) and `anyandroid_ui::bridge::Bridge` (implementation over the view tree). The vm crate does not depend on the renderer.
- Touch: the window loop turns left-button messages into `WindowHost::on_mouse` (Down, Move, Up, Cancel, with SetCapture so a drag that leaves the window still ends). The host calls `ActivityHost::touch`, which calls `ViewHost.dispatchTouch` on the UI thread. Dispatch follows Android's documented rules: the DOWN goes to children from last to first, the first that handles it becomes the target for the gesture, coordinates are translated into the target's own system, a view with no click listener and no clickable flag does not handle the touch, and the click fires on UP only if the press started and ended inside the view. Not modelled: touch slop, onInterceptTouchEvent, multi-touch, scrolling, a pressed visual state, long click, hover.
- DPI: mouse coordinates are client pixels and the tree is laid out in the same pixels, so they agree. 1 dp = dpi/96 px (1 dp = 1 px at 100%), the same rule as the window size. `WM_DPICHANGED` calls `WindowHost::on_dpi`; the cli host re-inflates the layout at the new density, keeps the texts the app set, and lays out again. This is covered by no test on Windows; on Linux only the density-aware layout is tested.
- Not implemented (throws UnsupportedOperationException, listed in the tracker): creating views with constructors, `setContentView(View)`, adding or removing children, `Context.getResources()`, styles/themes, `setEnabled`, `setVisibility`.
