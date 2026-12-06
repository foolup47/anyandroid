# M5 brief: a real APK on Windows

Proposal for review, 2026-12-06. No M5 code has been written. Correct any line.

Every number below is either measured, with where it was measured, or marked as an estimate.

## 0. Where M5 starts

| Capability | State today | Evidence |
| --- | --- | --- |
| APK reading | zip (stored and deflate), binary AndroidManifest.xml, resources.arsc with every value type decoded and device-config matching, layout XML | `crates/apk`, commands `info`, `resources`, `layout` |
| DEX parsing and execution | all 218 base opcodes, real exception objects, try/catch, conservative GC, 142 native methods, step and stack limits | `crates/vm`, the javac/d8/JVM diff harness |
| Java core library | 66 classes in a boot DEX built by pinned tools (JDK 11, R8 8.3.37): java.util collections, iterators, function interfaces, Enum, Objects, Arrays, Collections, Comparator | `tests/java-lib`, `scripts/build-boot-dex.sh` |
| android.* shim | 21 classes, 158 declared public and protected members; by the AOSP android-14 signature list 74 of those match a public member by class, name and arity, against 49,201 public members in 2,897 classes (0.15%). Nine members are stubs that throw a named message | `compat/tracker.json`, `scripts/api-tracker.py` |
| Window, lifecycle, UI thread | one thread, Handler and Looper on it, onCreate to onDestroy in order, synthetic mouse reaching Java listeners | run #6, Windows job |
| Layout inflation | 4 view classes (View, TextView, Button, LinearLayout), 10 framework attributes | `crates/ui/src/inflate.rs` |
| Renderer | Skia CPU raster behind a `Renderer` trait, text layout on, bundled OFL fonts; frame presented and read back from the window's own DC on Windows | paint probe and screenshot step, run #6 |
| CI | Linux job green, Windows job nine probes green, run #6 (commit aaa008b), Linux 1m27s, Windows 2m10s | workflow run |

What has never run: any real app's dex. Every rendering test so far is our own fixture, written by us.

## 1. What M5 delivers, as a claim that can be proven false

M5 is done when one real, publicly released APK, fetched by CI from its official source and pinned by sha256, runs its own launcher activity on the Windows runner and draws its own first screen: our interpreter executes that APK's classes.dex, our resource resolver reads its own res/ values and its own launcher layout, and the CI capture of the window shows the app's own text with at least 20,000 non-white pixels in the client band, with no uncaught exception in the log.

Four parts make that checkable:

1. The dex is the app's. The log names the APK sha256, the number of classes loaded from each dex, the first app method the interpreter enters, and the instruction count it executed. A run that renders a picture without those lines proves nothing.
2. The resources are the app's. The log names the layout resource id resolved from the manifest's launcher activity, the string and color ids drawn, and a count of resolved resource entries.
3. The pixels are on the window. The paint probe's readback from the window's own DC and the screenshot's non-white count over the client band, both from the same run.
4. Nothing threw. Exit code 0 and no "uncaught" line in the log.

Any of these makes the claim false: a blank or white window, an exception during onCreate, a required native library, or a lifecycle that never reaches onResume.

The 20,000 non-white threshold is a proposal. Today's fixture scores 84,024 of 102,000 sampled points, so 20,000 is a low bar that still rules out a blank window. The real threshold gets pinned after the first capture of the chosen app.

## 2. The pipeline, in the order it will be built

**Step 1, APK intake and validation.**
Exists: zip reading, `info` (manifest fields, SDK levels, activities, launcher, ABIs, dex list, entry count), size caps on entry reads.
New: sha256 of the APK and of each dex recorded in the log; an `--expect-sha256` flag so CI fails if the artifact changed; refusal of split APKs and APK sets (no manifest, or split attributes present). Signatures v1/v2/v3 are not verified, and the brief says so out loud: we never install the APK, we fetch it over TLS from the vendor and pin the hash.
Exit test: `info --json` prints every field for the chosen APK and the logged sha256 matches the pin.

**Step 2, zip, manifest, resources.**
Exists: axml parsing, arsc parsing with all value types and device-config matching, `resources` and `layout` dumps, inflate of layouts with 10 attributes.
New: `Resources`, `AssetManager` and `Configuration` objects reachable from `Context`; `getString`, `getColor`, `getDrawable`, `getDimension`; the app's theme and styles resolved as far as drawing needs them (colors, text size, background); one density for the whole run (160 dpi, which `render-layout --density` can override), with arsc already choosing the best matching qualifier for that value.
Exit test: a unit test resolves 100 resource ids from the chosen APK's arsc, and its launcher layout inflates and renders to a PNG offline, with no window involved.

**Step 3, dex parsing and multi-dex.**
Exists: parser with limits and checksum, class data cached on first use, boot-first lookup, one app dex.
New: load classes.dex, classes2.dex and so on in order into one class space, with duplicate-class detection and a clear error naming both files.
Exit test: a three-dex fixture where a class in dex 1 calls a class in dex 3, and a boot class still wins over an app class of the same name.

**Step 4, class loading and launch.**
Exists: Activity lifecycle, window creation, single UI thread, Handler and Looper, click dispatch to Java listeners, `setContentView(int)`.
New: `Application` instantiation (`attachBaseContext`, `onCreate`) when the app declares one; the launcher `Intent` built from the manifest; the manifest theme applied before the activity is created.
Exit test: a fixture app whose Application writes a marker and whose Activity reads it back.

**Step 5, resource resolution for the first screen.** The big one.
Exists: 10 framework attributes, 4 view classes.
New: whatever the chosen app's layouts actually use, measured rather than guessed: attribute and view coverage, drawables (ColorDrawable, GradientDrawable, BitmapDrawable, StateListDrawable), themes, styles, dimens, colors, strings.
Exit test: the app's launcher layout renders offline to a PNG that a person compares with the same screen on a phone.

**Step 6, launch on Windows.**
Exists: everything up to the window, the paint probe, the screenshot step.
New: nothing structural. This step is the integration and the acceptance test.
Exit test: the four parts of section 1 hold in one CI run.

## 3. The API surface M5 needs, and its size

Today: 158 declared members across 21 android classes. Counted against the AOSP list: 74 of 49,201 (0.15%).

The launch path for a simple app needs roughly this, by package. The right-hand numbers are estimates. `anyandroid api-usage` now exists and replaces them with counts from the chosen APK; measured on the app chosen for M5 it reports 267 distinct framework members in 74 classes, plus 38 members of bundled `android.support` code counted separately.

| Package | Today | M5 estimate, new members | What the launch path needs |
| --- | --- | --- | --- |
| android.app | 27 | 6 to 12 | Application, Activity.getWindow, getResources, runOnUiThread, findViewById, finish, isFinishing |
| android.content | 13 | 20 to 30 | Intent extras and component, ComponentName, PackageManager (own package only), Context.getResources, getAssets, getPackageName |
| android.content.res | 0 | 35 to 50 | Resources, AssetManager, Configuration, TypedArray, ColorStateList |
| android.graphics | 0 | 70 to 100 | Bitmap, BitmapFactory, Canvas, Paint, Color, Rect, Typeface |
| android.graphics.drawable | 0 | 15 to 25 | ColorDrawable, GradientDrawable, BitmapDrawable, StateListDrawable |
| android.text | 0 | 15 to 25 | TextUtils, StaticLayout, Spannable and Editable, minimal |
| android.util | 5 | 15 to 25 | Log, DisplayMetrics, AttributeSet, TypedValue, SparseArray |
| android.view | 45 | 30 to 45 | LayoutInflater, Window and PhoneWindow, Gravity, View additions (visibility, background, onClick, padding, enabled) |
| android.widget | 8 | 25 to 40 | FrameLayout, RelativeLayout, ImageView, EditText, ScrollView, ProgressBar, Toast |
| android.os | 60 | 8 to 12 | Build, Process, Handler timing edge cases |
| android.net | 0 | 5 to 8 | Uri |
| **Total** | **158** | **roughly 250 to 370** | |

So M5 more than doubles the shim, and most of the growth is graphics and resources, not app or os. That is the expected shape: our app and os surface is already enough for a lifecycle, and almost nothing draws an app's own screen yet.

The java.* side is measured, not estimated. Three real APKs referenced 188,487 java.* members, 2,640 distinct, and the top 200 cover 88.3% (`docs/JAVA_USAGE.txt`). Our boot library covers a slice of that. Expect 100 to 250 more java.* members for one app's launch path, mostly String and StringBuilder overloads, boxing, and collection methods.

The tail, stated plainly: after M5 the shim will still be a few hundred members against 49,201, and the tracker will still say a fraction of a percent. M5 does not aim at coverage. It aims at one app's first screen, and anything that app does not touch is not built.

The measurement instrument, which M5 wrote first:

    anyandroid api-usage app.apk [--json]

It reads every `classes*.dex` of the APK, takes the method and field references from the dex id tables, and counts the distinct members the app references, by class, name and prototype. Overloads that differ only by parameter types count separately. Members under `android.support.*` are the old support library bundled inside the app's own dex, so they are counted apart from framework API. The output lists totals, a per-package breakdown and the most referenced classes; `--json` has all of it. That turns section 3 from a proposal into a number, and it is also the gate in section 6.

Measured on the three finalists from the candidate sweep (2026-12-06), whole dex, not just the launch path:

| app | framework members | in classes | `android.support` | `java.*` members |
| --- | --- | --- | --- | --- |
| org.billthefarmer.editor 1.98 | 267 | 74 | 38 | 259 |
| org.billthefarmer.notes 1.42 | 310 | 91 | 38 | 315 |
| org.billthefarmer.currency 1.58 | 378 | 96 | 0 | 202 |

These are upper bounds: a reference anywhere in the dex counts, including code the app bundles from a library, whether or not the launch path reaches it.

## 4. Native code

M5 ignores `lib/*.so`. `info` already lists ABIs, and prints "none (pure Java/Kotlin)" when there is no lib directory.

We do not fake it. `System.loadLibrary` and any native method resolve to a named error that says what is missing, for example:

    native method not linked: Lcom/example/Native;->init()V (libexample.so is not loaded in M5)

It shows up in one of two places: early, in a static initializer that calls `System.loadLibrary`, so before onCreate; or late, at the first native call. In CI the run exits non-zero with that one line and the step fails with it. There is no stub that returns zero and no silent skip.

Out of scope here: ELF parsing, JNI, ARM emulation, other ABIs. If the chosen app needs native code, the choices are a different app, or an M6 that starts with an x86_64 ELF loader and a JNI bridge.

## 5. Out of scope for M5

- Signature verification and installation. The APK is read, never installed.
- Permissions enforcement. Declared permissions are listed and ignored.
- ContentProviders, Services beyond the main-thread Looper, BroadcastReceivers, JobScheduler, WorkManager.
- Anything beyond the launcher activity's first screen, unless a second activity is one click away and cheap.
- Google Play services, any network, location, camera, sensors, notifications.
- Input methods. An EditText accepts synthetic clicks and characters only.
- Animations, frame callbacks, accessibility, RTL mirroring beyond text direction.
- GPU rendering. CPU raster only.
- Multiple densities, multiple monitors, DPI changes at runtime.
- ARM devices. x86_64 host only.
- ART, JIT, AOT, profiles. The interpreter is the engine.
- App updates, split APKs, APK sets.

## 6. The minSdk check with `info`

What `info` prints today: package, version name and code, minSdk and targetSdk, main activity, ABIs (or "none (pure Java/Kotlin)"), dex files, whether resources.arsc is present, invoke-custom and invoke-polymorphic call site counts with warnings, the permission list and the activity list. `--json` carries all of it plus the entry count.

The invoke-custom line is the most useful gate `info` already has. d8 keeps lambdas and some string concatenation as invoke-custom, and the interpreter does not implement it. An app with a nonzero count cannot run at all until that changes, so it is the first number to read.

Why minSdk gates the choice: it is a proxy for API breadth. A low minSdk app was written against older, smaller APIs, closer to what we have. A high targetSdk app expects newer behaviour (exported flags, scoped storage, newer resource attributes) that we do not model. It is a proxy, not a rule; the real measure is api-usage.

What M5 adds to `info`: the APK sha256 and per-dex sha256; dex count with class and method counts; whether lib/ exists and for which ABIs; the layout count and the distinct framework attribute ids across all layouts; and the api-usage totals.

The gate, as agreed. Accept an APK when all of these hold:

- the manifest parses and a launcher activity is present;
- the launcher activity extends `android.app.Activity`, not `AppCompatActivity`. Six of the eight candidates measured on 2026-12-06 failed this one. Running AppCompatActivity brings FragmentActivity, FragmentManager, the AppCompat delegate and theme and attribute resolution in before the first frame, which is a far larger surface than the screen itself;
- minSdk is 26 or lower and targetSdk is 33 or lower;
- invoke-custom call sites are 0. d8 keeps lambdas and some string concatenation as invoke-custom and the interpreter does not implement it, so a nonzero count means the app cannot run at all;
- `lib/` is absent or empty;
- there are 4 or fewer dex files;
- `api-usage` reports about 300 or fewer distinct framework members. The first draft said 250; the app chosen for M5 measures 267, so 300 is the agreed ceiling;
- the APK is 15 MB or smaller.

## 7. How we will know it worked, in three levels

| Level | What is claimed | Where the evidence is |
| --- | --- | --- |
| Built | Linux and Windows (msvc, with Skia) builds compile and the 53 tests pass | CI job logs, commit sha, run URL |
| Ran under Wine | the gnu build runs the app's dex, the lifecycle order is correct, a frame is blitted and read back from the window DC | Linux job, `scripts/wine-smoke.sh` output. Proves our code paths, says nothing about Windows |
| Ran on real Windows | the Windows job runs the same app: the section 1 log lines, the paint readback, the screenshot's non-white count, the uploaded artifact | Windows job log and the windows-evidence artifact |

The caveat to keep attached to the third row: the runner is a Windows Server VM with a virtual display. "Real Windows" here means the Windows API surface and the real msvc and Skia build, not a physical desktop and not a GPU.

What we will not claim: a physical Windows 10 or 11 machine, DPI scaling on a real monitor, frame rate or performance, GPU rendering, multi-monitor behaviour, or any app other than the one under test.

## 8. Risks, ranked, each with the cheap test that settles it early

1. **Framework API breadth.** The largest risk by size. Cheap test: `api-usage` on the candidate APK. If the launch path needs more than about 300 new framework members, either the app is too big for M5 or M5 splits into M5a (resources and graphics) and M5b (launch).
2. **Resource and theme complexity.** Styles, `?attr/` references and drawables are where real layouts differ from our fixture. Cheap test: `layout` dump of the launcher layout, count distinct attribute ids, then inflate and render it offline. The first error names the missing piece.
3. **Native code.** Cheap test: `info` shows ABIs; if lib/ exists, decide before any code is written.
4. **Multi-dex and class order.** Cheap test: a three-dex fixture with cross-dex calls and a boot override, plus `info`'s dex count.
5. **Interpreter speed.** A real onCreate may execute tens of millions of instructions. Cheap test: measure instructions per second on the boot library test suite, set a budget (a proposal: 30 million per second), and put a timeout on the CI step that prints the count when it trips. That figure is a budget for the dex interpreter only. It does not apply to native code, which M6 would run directly on the CPU.
6. **Uncaught framework gaps.** An app calls something we do not have and the run dies early. Cheap test: run under Wine first, where a loop is seconds, and read the first exception. Every such gap becomes either a real implementation or a tracker entry, never a silent stub.
7. **Our own blind spots.** M2.5 showed that a builder and an interpreter can share one wrong reading of the spec. For the app there is no oracle, so the oracle for M5 is a person comparing our screenshot with the app's own first screen on a phone. That comparison has to be part of acceptance, not an afterthought.
8. **Legal and reproducibility.** We must not commit APKs to the repository. Cheap test: CI downloads the APK from the vendor's official release URL, verifies the pinned sha256, and never writes it into the tree.

## What is decided, and what is not

Decided: the acceptance claim in section 1, the three-level evidence split in section 7, and that native code is out of scope for M5.

Open, and needed before code starts:

1. Which APK. The brief is written to work without it; the gate in section 6 runs the moment one is named.
2. Whether native code waits for M6, or the app must have none.
3. Whether `Application` support is in M5 or deferred until an app needs it.
4. The gate numbers in section 6 and the acceptance threshold in section 1, which are proposals.
