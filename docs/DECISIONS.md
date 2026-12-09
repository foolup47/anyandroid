# Decisions

One entry per decision a reviewer would ask about: what the alternatives were, what we chose, why,
and what it would have cost to be wrong. Short and factual; the work itself is in the commits.

## 1. Theme shape: split (option 3)

- **Alternatives.** (a) Theme in the Java shim: `setTheme` stores a style id and the shim implements
  `Theme`, `applyStyle` and attribute lookup itself. (b) Theme in the Rust ui crate: Rust owns style
  resolution and the shim is a thin id-based call. (c) Split: Rust resolves lookups out of the
  resource table, the shim owns the `Theme` object, the theme stack and the wrapper policy.
- **Chosen.** (c), by Ayman, 2026-12-06, on the same principle as the 3a line: raw data and parsing
  in Rust, logic in Java.
- **Why.** Style resolution is the only part with a real oracle (aapt2), so it belongs where it can
  be tested against one. The app-visible policy (`setTheme`, `getTheme`, propagation to the
  inflater) stays in Java where apps expect it, and the seam between them passes ids and typed
  values rather than Java objects.
- **Cost if wrong.** The seam is the M6 JNI boundary. Changing it after 6a code exists means
  reworking every thunk that crosses it.

## 2. aapt2 dump parity before the theme diagnostic

- **Alternatives.** Build the read-only `theme --diff` diagnostic first and accept whatever diff it
  printed; or make `resources` faithful to `aapt2 dump resources` first, then build the diagnostic
  on top of it.
- **Chosen.** Parity first. The diagnostic is the second item, not the first.
- **Why.** Our dump differed from aapt2 on the editor APK in 628 hunks across five systematic
  formats (style parent line, `<attr>` type, string-array layout, app-local attr names, multi-line
  strings). A diff at that level says nothing about the styles we care about, so the first item
  would have taught us nothing.
- **Cost if wrong.** A day of dump formatting before any theme code, and it only pays off because
  the dump is the thing we will diff against for every later step.
- **Which aapt2 produced the expected files.** CI has no aapt2, so what runs on every push is a
  comparison against the recorded `*.expected` files, which is a fair substitute only for the exact
  aapt2 build that wrote them: aapt2's output has changed shape between releases before. Each
  fixture now records that build in a `*.aapt2-version` sidecar (aapt2's own version line plus the
  sha256 of the android-34.jar used), stamped by `scripts/make-res-fixture.sh` when it regenerates.
  The live comparison against aapt2 is a local measurement, not a CI gate. When aapt2 moves:
  regenerate deliberately, read the diff, and decide; never re-bless the expected files blind.

## 3. Signature audit gate with a baseline

- **Alternatives.** Fail the build on any signature deviation; or keep a checked-in baseline of the
  deviations we already know and fail only on new ones.
- **Chosen.** `scripts/signature-audit.py` runs in both CI jobs as a blocking step and fails on a
  new deviation against `scripts/signature-audit.baseline`. A missing `android-34.jar` fails the
  step rather than skipping it, with a retry on the fetch and no `continue-on-error`.
- **Why.** A gate that cannot run must not pass quietly, and a gate that fails on day one for
  deviations we already accepted gets disabled within a week. The baseline records what we accept;
  new deviations are ours to fix.
- **Cost if wrong.** A stale baseline could hide a regression in a class we already listed. The
  audit prints the full table into `docs/SIGNATURE_AUDIT.md` on every run, so a changed count is
  visible in the log even when the step passes.

## 4. Editor-progress step as a ratchet

- **Alternatives.** Leave the editor launch path out of CI and rely on local runs; or make it
  blocking immediately; or add it as a progress meter that becomes blocking later.
- **Chosen.** A step in both jobs that fetches `org.billthefarmer.editor` 1.98 from F-Droid,
  verifies the pinned sha256, extracts `classes.dex`, runs it through `run-activity --apk`, prints a
  labelled block (exit status, last error, frame count, output lines) and deletes the APK.
  `continue-on-error: true` with a comment saying it becomes blocking at the first frame.
- **Why.** It turns "how far does the real app get" into something CI answers on every push, without
  a red build while the answer is still "not far". Fetch, hash and extract failures print
  `::error::` and exit 1, so flipping it to blocking is one line and cannot pass quietly.
- **Cost if wrong.** While it is non-blocking, a broken fetch does not fail the build. That is
  visible in the step's own log and in the block it prints.
- **Two rows, because the ratchet hit its ceiling.** On 2026-12-06 the no-window run reached
  `IllegalStateException: no window is attached: the host has not created a view tree` on both jobs:
  the no-window mode refuses `setContentView`, so that row can measure no further and says nothing
  about whether the app draws. The windows job now runs two rows on the same APK and activity: row 1
  keeps the no-window measurement, row 2 runs the window path with Skia (`--window
  --auto-close-ms 4000 --fonts assets/fonts`) and prints exit status, the exact last error, frames,
  what it drew, the output-line count and the last 20 log lines. Row 2 fails the step if the Skia
  binary is missing or the log is empty, so it cannot pass by printing nothing. The linux job keeps
  row 1 only, and says why: the window path is Windows-only.

## 5. m5m: one temp file per test, not a shared one

- **Alternatives.** Serialise the three `apkres` tests; retry the read; or give each call its own
  file.
- **Chosen.** Each call writes `anyandroid-respath-<pid>-<n>.apk` from an `AtomicUsize` and removes
  it after the assertions.
- **Why.** The linux CI failure was a real race: `std::process::id()` is constant across tests in one
  binary, so three parallel tests shared a path and `fs::write` truncated it under a reader. It
  reproduced locally (one failure in 30 runs at `--test-threads=16`) and disappeared with unique
  paths. Serialising would have hidden a test-hygiene bug behind a scheduling choice, and a retry
  would have hidden it behind luck.
- **Cost if wrong.** None identified; the files are per-process and removed.

## 6. Clean room over Robolectric source

- **Alternatives.** Use Robolectric as a secondary oracle for theme behaviour, reading its source
  where aapt2 leaves a question open; or treat it as a black box only; or not at all.
- **Chosen.** No Robolectric source is read, quoted or copied, and it is not a dependency. aapt2
  stays the only oracle for resources, and anything aapt2 cannot answer is decided explicitly and
  recorded here.
- **Why.** Robolectric is MIT overall, but a subset of its files are Apache-2.0 because they contain
  Android sources copied in. Reading those files as a reference for our implementation would break
  the clean-room line we have kept since 3a, whatever the licence permits.
- **Cost if wrong.** We give up a partial oracle for theme behaviour, so the attribute priority
  order has to be pinned by tests written from the documented order instead. That is weaker, and
  the tests say so.

## 7. Known dump deviations, accepted

`anyandroid resources` is byte-identical to `aapt2 dump resources` on the editor, notes and currency
APKs, on opensudoku, and on the resfix, respath and resstyle fixtures. Two deviations remain, both
deliberate:

- **Negative dimensions.** aapt2 prints the unsigned 24-bit mantissa: `-1dp` prints as
  `16777215.000000dp`, `-0.5dp` as `1.500000dp`. We print the value the bytes mean
  (`-1.000000dp`). Matching aapt2 here would mean reproducing a display bug, so we do not.
- **Config order within an entry.** We print the table's own order. APKs built by older aapt2 builds
  (justchess, counter, flashlight, dicer among the local set) store configs in an order that the
  current aapt2 prints differently; the lines are the same, only their order differs. Reproducing it
  means reimplementing aapt2's config comparator, which buys nothing for the theme work.

Everything else in the dump is the oracle's: style `parent=` lines (including framework parents as
bare ids), `<attr>` format masks spelled `reference|color`, enum and flag symbols with names and ids,
string arrays as one bracketed list four items per line, styled strings with their span ranges,
multi-line string indentation, `@empty`, `?attr/name`, `%g` float formatting, and the full set of
config qualifiers aapt2 names (mcc/mnc, BCP 47 locales with script and variant, packed three-letter
codes, layout direction, sw/w/h dp, screen size, long, round, ui mode, night, density, version).

## 8. Config-line order: resolved in the diagnostic, not in the dump

- **Alternatives.** (a) Reimplement aapt2's config comparator so the dump matches it line for line.
  (b) Sort config lines in the dump itself. (c) Keep the dump in the table's own order and make the
  comparison order-insensitive where the order is noise.
- **Chosen.** (c), by Ayman, 2026-12-06. `anyandroid theme --diff` compares each style's lines as a
  set, so a reordered block still matches; `anyandroid resources` keeps printing the table's own
  order. This resolves the second deviation in entry 7 at the diagnostic, not at the dump.
- **Why.** The order of config blocks inside one entry carries no meaning in the table: a config is
  a qualifier set and lookup matches qualifiers, not position. So the difference is display noise
  from an older aapt2 build, and the comparison is the only place it can mislead. Sorting the dump
  would have made it a copy of our opinion rather than of the table, and a comparator we wrote
  ourselves would have become a second oracle nobody verified.
- **Cost if wrong.** If config order ever did carry meaning, the diff would hide it. It does not:
  the same lines in a different order describe the same resource.

## 9. Three verdicts for `--diff`, and framework parents are not established

- **Alternatives.** (a) Report `identical` when the comparable styles match and ignore what could
  not be resolved. (b) Report a single `differs` verdict for both a content difference and an
  unresolved style. (c) Three outcomes: differs, no difference but not established, identical.
- **Chosen.** (c). `--diff` prints `differs in N of M style(s)` when lines differ, `no difference in
  the M style(s) both sides resolve, but the comparison could not cover everything: not a clean
  result` when a chain leaves the APK, and `identical in all M style(s)` only when every style in
  every chain was found in both dumps. Exit code 0 only for the last.
- **Why.** Every real app theme ends at a framework style (`0x01030224` for the editor's
  `AppDarkBaseTheme`, `0x01030241` for opensudoku's whole theme), and that style is not in the APK,
  so aapt2 cannot dump it either. Reporting a clean diff over the app-local part would claim a
  resolution we do not have; that is the failure mode Ayman named. The three verdicts keep the
  useful part visible without ever printing success for a comparison that stopped short.
- **Cost if wrong.** The tool exits non-zero on every real app, so it cannot be a CI gate as it
  stands. When we want one, the honest form is a flag that gates the app-local styles and reports
  the framework links separately; that is a later decision, not a silent default.

## 10. Framework attribute ids are labelled, not named

- **Alternatives.** (a) Print the bare id. (b) Print a name from a framework attribute table we
  generate. (c) Print the bare id with the fact attached.
- **Chosen.** (c): `0x0101069a (framework attribute)`. App-local attributes keep their real name.
- **Why.** A style in a real app sets framework attributes (`0x0101069a` in the notes theme), and a
  bare id reads like an app resource we failed to name. A name table would need a source: the
  attribute names live in AOSP's `attrs.xml`, which is exactly the AOSP-copying line we keep out of
  this repo unless the header is reviewed and logged in NOTICE, and android-34.jar carries
  signatures, not resource names.
- **Cost if wrong.** The output is less readable than aapt2's `android:…` names. If the priority
  order work needs to name framework attributes, that is the point to revisit, and it is a licence
  question for Ayman rather than a formatting one.

## 11. `--style` follows a style the manifest does not reach

- **Alternatives.** Only follow themes the manifest declares; or accept extra roots on the command
  line.
- **Chosen.** `--style <style/Name|0xID|decimal>` adds a chain, repeatable, deduplicated against the
  chains the manifest already produced.
- **Why.** Several probe APKs and library-shaped apps declare no theme at all, and the priority-order
  work will need to diff a single style directly. Without it the diagnostic is blind on exactly the
  fixtures used to pin the dump format.
- **Cost if wrong.** A root that repeats a manifest chain is skipped, so the output never shows the
  same style twice; a root that is not in the table is reported as not established, like any other.

## 12. Attribute priority order: five documented steps, walked in the shim

- **Alternatives.** (a) Resolve attributes in the Rust inflater, where the view tree is built today.
  (b) Put the order in the Java shim and give it raw lookups. (c) Write the order twice, once per
  side.
- **Chosen.** (b), following entry 1. The table exposes four primitives (`style_parent`,
  `style_value_type`, `style_value_data`, `style_string`) and one chain walker (`style_chain`); the
  order itself lives in `Resources.Theme.obtainStyledAttributes` in the shim, and the tests that pin
  it run through the interpreter with a fixture table. (c) is ruled out: two copies of a priority
  order drift, and the drift would be invisible until a screen draws wrong.
- **Why.** The order is app-visible policy, which is what the shim owns. The five steps, in the
  order the Android documentation gives for `Theme.obtainStyledAttributes(set, attrs, defStyleAttr,
  defStyleRes)`: the attribute set's own value, then the style named by the set's `style` attribute,
  then the style named by `defStyleAttr`, then the `defStyleRes` style, then the theme's own value.
  A style's parents are searched before moving to the next step, nearest style first.
- **There is no oracle for this order.** aapt2 resolves resources, not priorities, and Robolectric
  source stays unread (entry 6). The tests are written from the documentation and say so in the test
  file, as the lifecycle tests do.
- **Known gap, not a deviation.** Steps 3 and 4 point at framework styles (`Widget.Button` and
  friends) through framework attribute ids (`buttonStyle`, `textViewStyle`). Those ids and styles
  are not in the app's table and are not in the signature jar either, so a real Button's default
  appearance cannot be established from what we hold. The resolver reports such a step as not
  established instead of falling through to the next one, which would silently pick a lower-priority
  value and look like a resolution. Supplying the framework resource table is a licence decision for
  Ayman, and nothing here depends on it yet.

## 13. Where framework resources come from, and what is ours

- **Alternatives.** (a) Vendor AOSP-derived resource data into the repo so the framework styles and
  attribute ids exist locally. (b) Resolve only against the app's table and report every framework
  link as not established, for ever. (c) Keep resolution against the app's table, but give it an
  optional framework-table provider supplied at run time by whoever runs the tool.
- **Chosen.** (c), by main, 2026-12-06. Resolution takes an optional framework-table provider. With
  one present, steps 3 and 4 of the priority order resolve against it like any other table; with
  none, they are reported as not established, which is what the theme diagnostic already prints.
  The loader is not written yet; `--framework-res <path>` on top of the seam is the intended shape.
- **Why.** It keeps the repo free of AOSP-derived data while leaving the door open, the same way the
  tool needs a real Windows to test the window layer. (a) is a licence decision, which is Ayman's to
  make, so it is named here as the route not taken rather than quietly avoided. (b) would mean never
  resolving a Button's real default.
- **What is ours, and must look ours.** Where we cannot establish a framework default we fall back
  to a value of our own: text size 14sp, text colour `#ff000000`, and the Button's colour. Those are
  AnyAndroid defaults standing in for a framework default we could not establish, and any output
  that shows one must say so. A plausible-looking value that a reader cannot tell apart from
  Material's is the same failure as a silent stub.
- **One choice we could not measure.** When more than one style is applied to a single theme, the
  most recently applied style is searched first. The Android documentation does not state this order,
  so it is our reading of how the stack behaves, not something measured against a device. It would be
  falsified by a device where an earlier-applied style wins for the same attribute; nothing in the M4
  fixture or the editor's theme applies two styles to one theme, so nothing here depends on it yet.

## 14. The ?attr second pass: in the shim, with a guard that throws

- **Alternatives.** (a) Resolve `?attr` in Rust where the table is. (b) Resolve it in the shim, in the
  same place the priority order lives, and let it throw when there is nothing to resolve.
- **Chosen.** (b), item 4 of the themes chain. `Theme.dereference` follows a value of type
  `TYPE_ATTRIBUTE` back into the theme, repeating until it reaches a value that is not an attribute.
  A chain longer than eight steps throws, and so does a chain that comes back to an attribute it has
  already visited; both say `?attr chain ... stopped` and name the attribute. A target the theme does
  not set throws `?attr/0x... is not set in this theme` instead of leaving the reference in place.
- **Why.** The second pass needs the theme stack, which is the shim's, so it belongs beside the
  priority order rather than behind a native call per step. Throwing is the same rule as everywhere
  else: an `?attr` that cannot be resolved has no value, and handing a reference to a caller that
  asked for a value would look like a resolution. `resprio` pins both halves: `Indirect` sets
  `android:textSize` to `?attr/mySize` and the theme sets `mySize` to 61sp, so the test reads 61; two
  attributes that point at each other make the cycle case throw.
- **What is still not followed.** A resource reference (`@string/...`, `@color/...`) is left as a
  reference: turning one into a value needs the typed resource lookups (`getColor`, `getDimension`),
  which are still unimplemented members with their named messages and are listed in
  `compat/tracker.json`. The second pass here is about attributes, not resources.

## 15. The first widget chunk: data structures now, drawing later

- **Alternatives.** Build the widget layer only when the window layer can draw it; or build the
  classes that a real app constructs on its first screen now, with named messages where drawing or
  input is missing.
- **Chosen.** The second, scoped by main to five classes: `EditText`, `Menu`, `MenuItem`, `SubMenu`,
  `HostMenu` plus `MenuInflater`. `SearchView`, `ScrollView` and `HorizontalScrollView` are held back
  until the CI run shows where the editor actually stops, because they may never be constructed
  before the first screen and their scrolling needs Rust-side clipping.
- **Why.** The editor builds its UI in code and references `EditText` 24 times, so a missing class
  stops the run at the first constructor; menus are plain data and cost little. A class that exists
  with named messages turns a class-not-found into a statement of what is missing, which is the
  difference between a wall we can read and one we cannot.
- **What is data and what throws.** `HostMenu` keeps items, groups, visibility, enabled, checkable,
  titles, icon resource ids and intents in Java, with no host seam; `Menu#performIdentifierAction`
  throws because dispatching needs a window. `EditText` keeps the text in the host view tree as
  `TextView` does, and keeps hint, input type, ime options and the single-line flag as fields that
  nothing draws yet: those fields are recorded in the tracker as stored-but-not-shown rather than
  presented as working. Selection, watchers, filters, `setError` and `setSelectAllOnFocus` throw
  named messages. `MenuInflater#inflate` throws: reading a menu resource needs compiled XML.
- **Cost if wrong.** `EditText` looks more complete than it is until something draws the hint or
  moves a caret, which is why the fields are named in the tracker. When the window layer arrives, the
  hint and the caret become host work, not a rewrite of the class.

## 16. The app's resource table is installed on both run paths

- **Context.** CI run #22, row 2 (the window path, `--window`), got the editor past the no-window
  wall, set up its content, and stopped on `android.content.res.Resources$NotFoundException: String
  array resource ID #2130771968`, which is `0x7f010000`, the editor's `array/typefaces`. Nothing
  drew. Row 1 on the same commit and the same APK resolved its resources fine.
- **Cause.** `crates/cli/src/main.rs` installed the VM's resource bridge inside `if !window`, so the
  windowed path ran with `vm.res == None` and every `Resources` lookup on it threw, including
  lookups for resources the APK's own `resources.arsc` held.
- **Alternatives.** Keep two install sites and remember both; or install once in the CLI before the
  run path branches.
- **Chosen.** One public `apkres::install(vm, apk)` called from the single site where `--apk` is
  read, before the run path branches. No window condition anywhere in it.
- **Why.** The table is a property of the app being run, not of how it is drawn. A condition that
  depends on the drawing mode can only ever be wrong for one of the two modes, and the mode that is
  not exercised locally is the one that breaks.
- **What pins it.** Two tests, each for one half, and neither one is a run of the window path. `apkres::install_tests::installing_an_apk_supplies_its_table_to_the_vm`
  drives the bridge end to end: it installs the `respath` fixture APK, then resolves `0x7f010001`
  through `vm.res` and checks the fixture's real array, `["Mercury", @string/greeting, "مرحبا"]`,
  including the reference in the middle. `install_path_tests::the_resource_table_is_installed_on_both_paths`
  reads `main.rs` and fails if the window-only guard comes back; `install_path_tests::the_guarded_shape_is_recognised`
  feeds the old shape to the same predicate so the guard test cannot pass by matching nothing.
- **Not proven by these tests.** The call-site test is a source-shape assertion: it reads `main.rs`
  and fails on a guarded shape. It says the branch is gone, not that the install happens. What
  proves the install happens on the window path is the CI row, which prints the exit status, the
  last error, frames, blits and non-white pixels from the real run. Neither test runs the window
  path. That the editor now gets past `array/typefaces` on Windows is a claim for the next CI run,
  not for this bundle.
- **Cost if wrong.** If a future path needs a different table (a framework table, `--framework-res`),
  it belongs in `ApkResources::framework`, not in a second install site.

## 17. A view built in code is a node in the same tree

- **Context.** The widget chunk (entry 15) left `new EditText(context)` throwing `create views by
  inflating a layout`, and the widget test used a handle constructor to get an object at all. The
  editor builds its UI in code, so that throw is the next wall after the resource lookup.
- **Alternatives.** Keep the handle constructor as the only way to make a view; or give Java views a
  second, detached representation of their own.
- **Chosen.** `ViewHost.create(int kind)` (native, registered in `crates/vm/src/ui.rs`, implemented
  by `anyandroid_ui::bridge::Bridge::create`). `View(Context, int kind)` calls it and keeps the
  handle; `TextView(context)` asks for kind 2, `Button(context)` for 3, `EditText(context)` inherits
  TextView's, and `View(context)` asks for 0. The node is a real `View` in the tree's own type with
  its kind, and every later call (`setText`, `getText`, `getId`, `getParent`, the geometry reads)
  goes through that handle. `EditText(int handle)` is deleted: one way in, not two.
- **Handles.** A handle is an identity stored on the node, not a position: it is assigned once, and
  adding a child, removing one, or inflating a layout again does not move it. A node the app created
  gets a handle from `CREATED_BASE` (0x1000_0000) and up, above anything a pre-order walk of a
  layout can produce, so a created view and an inflated one can never be confused. An unknown kind
  is refused rather than quietly becoming a plain View.
- **What a created view cannot do yet.** It has no parent and is never drawn: adding a view to a
  container is not implemented, so `getWidth()` is 0 and no pixels come from it. `LinearLayout` has
  no `(Context)` constructor for the same reason: a container with no children to add is not worth
  pretending to have.
- **Why.** The editor's first screen is code-built views. A view whose text lived somewhere other
  than the host's tree would make `getText` wrong for the app, which is the failure this seam
  exists to prevent.
- **What pins it.** `crates/vm/tests/widget.rs` runs the Java fixture, which now builds two
  `EditText`s with `new EditText(context)`, and asserts against the host stub that each asked for a
  TextView node and each holds the text it was given. `crates/ui/tests/create.rs` drives the real
  `Bridge`: kind, no parent, zero bounds, text round-trip, distinct handles per view, an unknown
  kind refused, and a handle surviving a later `inflate`.
- **Cost if wrong.** A created view that is never drawn is a view the app cannot see, and the editor
  may reach for `addView` next; that is a separate piece of work (parenting and layout of code-built
  children) and it is not in this stage.

## 18. Containers take children; ScrollView is the wall the run found

- **Context.** CI run #23, row 2: `Resources$NotFoundException` gone, the editor inflated its own
  layout `0x7f060001`, and stopped on `view class not implemented in AnyAndroid: ScrollView`. No
  frame yet.
- **Chosen (Stage A).** `ViewGroup.addView(View)`, `addView(View, int)`, `addView(View, int, int)`,
  `addView(View, LayoutParams)`, `addView(View, int, LayoutParams)`, `removeView`, `removeViewAt`,
  `removeAllViews`, `getChildCount`, `getChildAt`, `indexOfChild`, `generateDefaultLayoutParams`,
  and a `LayoutParams` that keeps width and height only. `LinearLayout(Context)` and
  `ScrollView(Context)` are constructible. Four host natives carry it: `addChild(III)I`,
  `removeChild(II)Z`, `removeChildAt(II)Z`, `removeAllChildren(I)V`.
- **ScrollView.** A one-child `ViewGroup` with a scroll offset field. A second child throws
  `IllegalStateException("ScrollView can host only one direct child")`, which is the message the
  documentation gives. `scrollTo`, `scrollBy`, `smoothScrollTo`, `smoothScrollBy`, `fling`,
  `getMaxScrollAmount` and `setFillViewport` throw named messages and are in the tracker: applying
  an offset needs a clip and a frame loop, and neither is written.
- **What the host guarantees.** A child keeps the handle it already had, a view is taken out of
  wherever it was before it is inserted, so it is never in two places, and a view cannot be added
  inside itself or inside one of its own descendants. The host does not enforce the one-child rule:
  that is Android's rule for ScrollView, and it lives in ScrollView.
- **Not in this stage.** No layout maths and no drawing. A child of a container built in code keeps
  zero bounds and draws nothing, because no layout pass reaches a container that is not in the
  drawn tree. An inflated ScrollView is measured and laid out as a vertical container by the code
  that already existed, and its offset is never applied, so its content is drawn where it lies.
- **Identity.** `ViewHost.wrap` returns the object the app built for a created handle, from a map
  that `setContentView` does not clear, so `getChildAt(0) == child` holds as it does on Android.
  Without that the fixture read `group-first=false`: the wrapper was a second object for the same
  node.
- **What pins it.** `crates/vm/tests/widget.rs` builds a `LinearLayout` and a `ScrollView` in code
  and asserts child count, order, `indexOfChild`, removal, the second-child exception, the scroll
  getter and the throwing members. `crates/ui/tests/create.rs` drives the real tree: insert at an
  index, move a view between containers, refuse a cycle, remove, clear, and a ScrollView node's own
  kind.

## 19. api-usage counts references, not constructions

- **What went wrong.** I read `api-usage` as the order in which the editor uses widget classes and
  concluded it had no layouts and built its whole UI in code. CI run #23 disproved that: the editor
  inflates `0x7f060001`, and that layout contains a ScrollView. The count was of invoke references
  in `classes.dex`, and a class that only the inflater constructs from a layout tag never appears
  there. The measurement was a proxy, and I read it as the thing itself.
- **What api-usage is good for.** Ranking the classes the *code* mentions, which is still useful:
  `EditText` 24 times, `MenuItem` 13, `TextView` 8. It says nothing about what a layout resource
  contains, and nothing about construction order.
- **What would have answered it.** Reading the app's `resources.arsc` for `res/layout` entries and
  decompiling the compiled layout to see its tags, which is the same oracle (`aapt2`) already in the
  repo. For the editor the answer was one command away and I did not run it. It has now been run:
  `docs/EDITOR_LAYOUT.md` lists all seven layouts, their tag trees and what each tag needs, and it
  says the first screen has no class walls left while the app has exactly one (`SeekBar`).
- **Rule.** When a decision about what an app needs rests on a measurement, name what the
  measurement counts before using it, and check the claim against the artifact itself (the APK's
  resource table, a dump, a run) before it shapes a plan. A proxy that agrees with a plausible story
  is the easiest kind to over-read.
- **Fourth instance, 2026-12-06: a census is not an order.** Sizing the EditText wall I counted 16
  members the shim does not declare and reported them as the list to build. The run then walked the
  wall one member at a time and reached **five** of them before leaving EditText entirely, and the
  three classes that followed (`android.graphics.Typeface`, `java.util.concurrent.Executors`,
  `android.view.ScaleGestureDetector`) never appeared in that census at all, because the app reaches
  them from elsewhere in `onCreate`. A count tells you what is missing; it never tells you what is
  next, and it never tells you where the class boundaries fall. Measure the order by running.
- **Third instance, 2026-12-06: an inherited member is invisible to it.** Sizing the ActionBar wall,
  `anyandroid api-usage --filter getActionBar` answered "0 members match", while the run died on
  `getActionBar`. The invoke in the dex is owned by the app's own subclass
  (`Lorg/billthefarmer/editor/Editor;->getActionBar()Landroid/app/ActionBar;`); resolution walks up to
  `Activity` at runtime, but api-usage counts references whose owner is `android.*` or `java.*`, so a
  framework member the app inherits and calls through its own class does not appear. **An api-usage
  count is a floor, not a total, and it undercounts precisely the framework members an app gets by
  inheritance.** Any plan sized from that census is sized from a floor: worth knowing before M6 is
  scoped. The other two instances are the layout claim above and the signature audit's pairing by
  name and arity (entry 21's neighbour); all three are the same mistake, a number read as the thing.

## 20. The tracker lists throwing members from the source, not from a signature gap

- **What was wrong.** `unimplemented_stubs` was built by intersecting the throwing members the tracker
  found in our Java with the API members of that same class. `ScrollView#scrollTo` and `#scrollBy`
  exist on `android.view.View` in AOSP, so a throwing declaration in our `ScrollView` matched by name
  and arity and was dropped from the list. The tracker read as complete while two members that throw
  were invisible, which is worse than no list.
- **Chosen.** The list is now every member whose body throws
  `UnsupportedOperationException("... not implemented in AnyAndroid ...")`, read from
  `tests/java-lib/src`, plus every line of `compat/throwing-members.txt`. No intersection with the API
  signature list, and no filtering by class.
- **How a new throwing member gets declared.** Normally you do nothing: write the throw with that
  message and the next `scripts/api-tracker.py --update` lists it. Use `compat/throwing-members.txt`
  when the scanner cannot see it, which today means a member that throws another exception type
  (`IllegalStateException`, `IllegalArgumentException`) or one inside a nested class. Format:
  `Class#member/arity`, one per line, `#` starts a comment. A line naming a member the shim does not
  declare is a hard error, so the file cannot drift into fiction.
- **What else is now visible.** `unimplemented_stubs_not_in_this_class_api` lists the throwing members
  whose name and arity are not in that class's own API: inherited members like `ScrollView#scrollTo`
  and `EditText#setError`, and helpers only we declare like `HostMenu#performIdentifierAction`. They
  are listed rather than silently matched.
- **Cost if wrong.** `stubs_that_throw` is now larger (27 rather than 15) because it counts inherited
  members too. That is the honest number: they throw here.

## 21. The kind an internal mechanism needs must not reach the public surface

- **What happened.** Stage A carried the view kind from class to host with `View(Context, int kind)`,
  `TextView(Context, int kind)` and `ViewGroup(Context, int kind)`. CI run #24 went red on the
  signature audit before the editor step ran, naming all three: the framework has
  `(Context, AttributeSet)` at that arity, so an extra int-taking constructor reads as a deviation.
  It is the same mistake as `EditText(int handle)` one bundle earlier, moved one level up.
- **Chosen.** The public constructors are the framework's again. `View(Context)` calls a protected
  overridable `viewKind()` and passes the answer to `ViewHost.create`. Construction-time dispatch
  reaches the subclass override, which is exactly what is wanted and is commented in `View.java` so
  the next reader does not "fix" it into a field. `TextView` returns 2, `Button` 3, `LinearLayout` 1,
  `ScrollView` 4, `View` 0. `ViewGroup(Context)` is public because the framework has it.
- **The rule.** Nothing is added to the public surface of a framework class unless the framework has
  it, and the audit stays green because the surface is right, never because the baseline moved. A
  deviation is fixed in the signature, not in the baseline file.
- **The audit's model, which will catch this again.** It pairs members by name and arity and compares
  parameter and return types. An extra overload at an arity the framework already uses reads as a
  deviation even though it is an addition, so internal plumbing must never take the public
  constructor route. It offers a protected method, a package-private route or a helper declared in our
  own class, not a new public signature.
- **Still in the baseline, named rather than hidden, and decided.** The `(int handle)` constructors on
  `View`, `TextView`, `Button`, `LinearLayout` and `ScrollView` are the same species: public or
  protected surface the framework does not have, kept because `ViewHost.wrap` must build a wrapper
  for a node it did not create. Decision: they go, package-private where the caller is in the same
  package, which is invisible to an app and to the audit for the right reason rather than by being
  excused. Where the caller cannot share the package, no new public route is invented: the shape is
  proposed before any code. The test afterwards is that an app compiled against android.jar sees
  exactly the framework's constructors and the baseline carries no deviation that exists only to
  serve our own wrapper. Slot: after the inflater finishes the editor's layout and before Stage B,
  as its own bundle, so a red run cannot confuse it with inflater work.

## 22. HorizontalScrollView: the same shape as ScrollView, sideways

- **Context.** CI run #25, row 2: past ScrollView, stopped on
  `view class not implemented in AnyAndroid: HorizontalScrollView`. It is the second wall the run found
  rather than the one we predicted, which is the third time in a row that the run has chosen the order.
- **Chosen.** The same construct as entry 18, mirrored: `ViewKind::HorizontalScrollView { scroll_x }`,
  measured and laid out as a horizontal container, `kind()` 5, `ViewHost.create(5)`, the inflater tag
  `"HorizontalScrollView"`, and a Java class with one child, `getScrollX`, and `scrollTo`, `scrollBy`,
  `smoothScrollTo`, `smoothScrollBy`, `fling`, `getMaxScrollAmount`, `setFillViewport` throwing named
  messages. A second child throws `IllegalStateException("HorizontalScrollView can host only one direct
  child")`.
- **Not in this stage.** No layout maths and no drawing: the offset is a field nothing applies, and a
  child added to one built in code has zero bounds and draws nothing. An inflated one is laid out as a
  horizontal container by the code that already existed, and drawn unclipped where it lies.
- **What pins it.** The widget fixture builds one in code and asserts child count, `getScrollX` and a
  throwing member; `crates/ui/tests/create.rs` asserts kind 5 on a real node. The tracker lists all
  seven throwing members, which is what the fix in entry 20 was for.

## 23. `--frame-out`: the last frame kept as a PNG

- **Why.** A run that reports "0 non-white in frame" cannot be checked by anyone afterwards, and a
  frame described in prose is not evidence. The row needs to keep its pixels so a person can look at
  them.
- **Chosen.** `run-activity --frame-out PATH`. `UiState` records whether a frame was ever drawn
  (`drawn`), and `frame_png()` encodes the renderer's own surface, so the image is the pixels that
  were blitted, not a second drawing of the tree that could differ. The CLI writes the file after the
  window loop ends.
- **Additive by construction.** The flag changes nothing the row reports and nothing about when the
  app stops. If no frame was drawn, nothing is written and the run says
  `host: no frame was produced, so --frame-out wrote nothing` rather than leaving an empty or blank
  file behind that could later be read as a picture of nothing. Without a `render` build the flag
  writes nothing and says which build it needs.
- **What pins it.** `crates/ui/tests/create.rs::the_last_frame_can_be_kept_as_a_png`: nothing before a
  frame, a PNG signature and a plausible size after one, `None` on an unchanged tree, and the image
  still available after the window stops asking for frames.
- **Not verified here.** The window path does not exist on Linux, so the flag's own plumbing was
  checked by parsing and by the unit test, not by a windowed run. The first real use is the row that
  keeps the editor's frame.

## 24. Attributes are applied, and the ones that are not are reported

- **Why.** A dropped attribute is the same species as a silent stub: it makes a frame look wrong with
  no log line. The inflater used to read ten attributes and ignore the rest without a word.
- **Applied now.** `layout_margin` and the four per-side margins (measure and layout both account for
  them), `gravity` (vertical TOP/CENTER/BOTTOM and horizontal LEFT/CENTER/RIGHT, applied in the text
  draw), `fillViewport` (a single child smaller than the content box is stretched to fill it, which is
  what the attribute means for a scrolling container).
- **Recorded, reported, not applied.** `typeface`. The value is stored on the view, and the inflater
  prints `typeface=3 (recorded, not applied: no monospace font is bundled)`. Applying it needs two
  things that do not exist yet: a monospace font among the bundled OFL fonts, and a family parameter
  on `Renderer::draw_text`, which today takes size, colour and width only. Naming the shortfall is
  better than mapping monospace onto Roboto and calling it applied.
- **Reported, never thrown.** After inflating, the inflater prints one line per tag that carried
  anything it did not apply, with the attribute name from the compiled XML's own string pool:
  `inflater: did not apply EditText (line 27): typeface=3 (...), inputType`. It reports rather than
  throws because Android itself ignores attributes it does not know, and an app that inflates must not
  stop for one. Every attribute in the file is covered, including ids we have no name for, which are
  printed by id.
- **What pins it.** The widget and create tests keep passing with margins, gravity, fillViewport and a
  SeekBar node in the tree; `crates/ui/tests/create.rs` asserts kind 6. The report itself is exercised
  by the editor's own layout on the next run, which is the only place a `typeface` attribute appears.

## 25. SeekBar: a node, not a widget

- **Context.** `layout/seek_bar` is LinearLayout > SeekBar, the only missing class in the app after
  `docs/EDITOR_LAYOUT.md` was read.
- **Chosen.** `ViewKind::SeekBar { progress, max }`, kind 6, the inflater tag `"SeekBar"`, and a Java
  class with `getProgress`/`setProgress`/`getMax`/`setMax` as fields, the `OnSeekBarChangeListener`
  interface declared so an app that implements it links, and `setOnSeekBarChangeListener` throwing a
  named message. A SeekBar measures to zero and draws nothing.
- **Why.** The class existing turns "class not found" into "a bar that is not drawn yet", which is a
  wall we can read. A drag needs pointer input, a track and a thumb in the paint path, and none of
  that is written.

## 26. One table of view classes, and the tag list read from the app

- **Context.** Run #30, row 2 (the Windows window path, tip `7cf11e1`) went red:
  `uncaught java.lang.RuntimeException: inflating layout 0x7f060001: view class not implemented in
  AnyAndroid: EditText`, exit 1, `WM_PAINT 0`, no frames. `docs/EDITOR_LAYOUT.md` said the first
  screen had no class-level walls left, and `m5ab` had just made the inflater walk past what it could
  not apply. Both were true and both were irrelevant: the sentence comes from
  `crates/ui/src/inflate.rs`, `fn node`, whose catch-all arm is
  `other => Err(InflateError::UnknownView(...))`. It is Rust, and it is the inflater. There is no Java
  `LayoutInflater` in the repository.
- **The census, before any code.** Every XML file in the pinned APK was dumped with aapt2: 34 files,
  seven of them layouts. Distinct tags across all seven: `TextView`, `EditText`, `LinearLayout`,
  `Button`, `ScrollView`, `HorizontalScrollView`, `SeekBar`. The inflater had arms for all of them but
  `EditText`, which is in four of the seven layouts (`edit`, `open_file`, `save_path`, `wrap`). One
  missing tag was blocking four screens. The other 27 XML files are vector drawables, a colour
  selector, a menu, a shortcuts file and a file-paths file; none of them reaches the view inflater.
- **The real defect was five hand-kept lists.** Which class a tag or a kind means was written out by
  hand in: the inflater's tag match; `Bridge::create`'s kind-to-`ViewKind`; `Bridge::kind`'s
  `ViewKind`-to-kind; `ViewHost.wrap`'s kind-to-Java-class; and each widget's `viewKind()`. `EditText`
  inherited `viewKind()` = 2 from `TextView` and `ViewHost.register` keeps the object a view built in
  code registered, so a `new EditText(context)` came back as itself and the widget tests were green.
  The inflation path always goes through `wrap`, and kind 2 was `new android.widget.TextView(h)`.
- **Chosen.** One table, `crates/ui/src/view_kinds.rs`: kind number, XML tag, Java class, one row per
  class. The Rust inflater (`ViewKind::from_tag`), the bridge (`ViewKind::for_kind`,
  `ViewKind::kind_num`) read it. `scripts/gen-view-kinds.py` writes the Java half,
  `tests/java-lib/src/android/widget/WidgetKinds.java`, and `--check` is wired into
  `scripts/build-boot-dex.sh` and `scripts/java-lib-test.sh`, so a stale generated file fails the build
  instead of compiling. `EditText` gets kind 7 and a package-private `EditText(int handle)`; kind 2
  stays a `TextView` node, and a node of kind 7 is wrapped in `android.widget.EditText`.
- **Not just the tag arm.** Adding the tag alone would have made an inflated `EditText` come back from
  `findViewById` as a `TextView`, and the app holds `EditText` references (24 in the tracker), so the
  run would have died on a cast one wall later. A fix that produces the same bug in a new costume is
  worse than none: it costs a bundle to discover.
- **Tests that fail by name.** `crates/ui/tests/view_kinds.rs`: every kind has a row, every row a kind,
  every `ViewKind` both, and the failure prints the offending entry.
  `crates/ui/tests/editor_tags.rs`: every tag in `crates/ui/tests/fixtures/editor-layout-tags.txt`
  builds a kind. `crates/ui/tests/inflate_report.rs`: a hand-built
  ScrollView > HorizontalScrollView > EditText inflates to an `EditText` node, an unapplied attribute
  lands in the report, and an unknown tag still throws the exact sentence the CI log shows.
- **The tag list is extracted, never written.** `scripts/editor-layout-tags.sh` reads the layout files
  out of the APK's own resource table with aapt2 and writes the sorted tags with the APK sha256 in the
  header; `--check` fails when the checked-in list goes stale. A hand-written fixture layout only
  proves the tags somebody remembered to put in it.
- **A committed fixture of the app's layouts was declined.** The strongest test would inflate the
  app's seven compiled layouts from a checked-in hex fixture, the way `resfix.apk.hex` works. Those
  bytes are a GPL-3.0 app's data, so committing them is a licensing decision about what this
  repository distributes, and that is the user's to make, not a task agent's. Framework class names
  are not the app's data; a script that extracts them from a pinned APK is reproducible and auditable.
  Do not reopen this without the user.
- **Why local verification could not see it, and it is not a path divergence.** The local binary and
  the CI binary are the same code: `target/debug/anyandroid run-activity --apk <apk> ...` reproduced
  the CI sentence in 1.7 seconds, and `render-layout res/PG.xml` in under a second. The gap was that
  every test used a layout written here, which contains only the tags that were thought of, and no one
  ran either command on the editor's own layout. `scripts/editor-first-screen.sh` is that command, and
  it is what to run before any UI claim.
- **A second defect found while proving the first.** `Bridge::inflate_layout` built a `Context`, then
  inflated with a second, throwaway `Context`, then printed the first one's report: the report was
  always empty and `m5ab`'s "did not apply" lines could never appear. `render-layout` had the same
  shape and printed nothing at all. Both now use one context. The first time the line was ever seen is
  the real editor layout: `inflater: did not apply EditText (line 27): typeface, inputType,
  typeface=3 (recorded, not applied: no monospace font is bundled)`. A diagnostic that cannot run is
  the same species of failure as a silent stub.
- **What pins it.** `bash scripts/editor-first-screen.sh` on the pinned APK now gets past inflation:
  the first screen inflates and the run stops on the next wall,
  `unresolved method Lorg/billthefarmer/editor/Editor;->getActionBar()Landroid/app/ActionBar;`. That
  wall is ActionBar, and it is the next entry, not this one.
- **Cost if wrong.** The table is the only place a class is declared, so a wrong row is one row to fix
  and the two tests name it. What the tests cannot see is a tag no app layout uses: the tag list comes
  from this app, so a class missing from both the table and every layout in it stays invisible until
  another app asks for it.

## 27. The signature audit follows the surface, so its class list is derived

- **Context.** Entry 26 made `EditText` a class an inflated node can be wrapped in. The audit's class
  list was hand-kept and did not include it, so the class the shim had just started returning to app
  bytecode was the one class not compared against `android.jar`. That is the same defect as entry 26
  one level up: a list maintained by hand, next to a table maintained by hand, and no test that they
  agree.
- **Chosen.** `scripts/signature-audit.py` derives its view classes from
  `crates/ui/src/view_kinds.rs`: every row's Java class is audited. If the table cannot be read, parses
  to no rows, or parses to fewer rows than it declares, the audit exits 2 and says which, rather than
  auditing a subset and passing. The output line now reads
  `classes audited: 30 (8 from crates/ui/src/view_kinds.rs)`.
- **Why.** Coverage follows the surface: any class a node can be wrapped in is part of the ABI app
  bytecode sees. A class entering that surface unaudited is a hole, and a hand-kept list that falls
  behind is how the hole opened.
- **What it found, first run.** Four new deviations, all one shape: the package-private handle
  constructor, `(I)` here against the framework's `(Context)`.
  `android.widget.ScrollView#android.widget.ScrollView`, `...HorizontalScrollView#...`,
  `...SeekBar#...` and `...EditText#...`. Nothing else: those four classes have no other deviation
  from the framework, so there is no hidden wall behind them in the audit. They are recorded in the
  baseline under a comment that classifies them: the handle constructor is the internal seam a wrapper
  uses to take a node the host already made, it is package-private, and the framework has no such
  member, so no app can call it. That is a deliberate deviation, not a refreshed baseline.
- **Cost if wrong.** The audit now fails on any new deviation in eight view classes instead of four, so
  a deliberate change to one of those classes needs a baseline line with its reason. That is the
  intended cost.

## 29. The action bar is a strip in the window's tree

- **Context.** With entry 26 landed, the editor's first screen inflates and the run stops on
  `unresolved method Lorg/billthefarmer/editor/Editor;->getActionBar()Landroid/app/ActionBar;`. The
  whole wall is six members: `Activity.getActionBar()`, and `getCustomView()`, `setCustomView(int)`,
  `setSubtitle(CharSequence)`, `setDisplayHomeAsUpEnabled(boolean)`,
  `setDisplayShowCustomEnabled(boolean)` on `ActionBar`. No fields.
- **Does the theme have a bar? Measured, yes.** `Editor` declares no theme, so it inherits the
  application theme `style/AppDarkTheme` (`0x7f090003`), whose chain is `AppDarkBaseTheme`
  (`0x7f090002`) and then `android:style/Theme.Material` (`0x01030224`, the name resolved from
  `android.R$style` in `target/tools/android-34.jar`). Neither app style sets `windowActionBar`
  (`0x010102cd`), `windowNoTitle` (`0x01010056`) or `actionBarSize` (`0x010102eb`): `AppDarkTheme`'s
  13 items are app attributes (menu drawables) and `AppDarkBaseTheme`'s one framework item,
  `0x0101069a = true`, is a private attribute. So the three come from `Theme.Material`, which has a
  bar. If the theme had said no bar, `getActionBar()` would have to return null and the whole shape
  of the work would change; it does not.
- **What is measured and what is written from the documentation.** Measured: the style ids, the
  chain, the names, and that the three attributes are absent from the app's styles. Written from the
  documentation, and labelled wherever it appears: `windowActionBar = true`, `windowNoTitle = false`,
  `actionBarSize = 56dp`, and the bar's colour. Those live in framework-res, and this repository has
  no framework-res oracle: `target/tools/plat.zip` ships `android.jar`, which carries the `R`
  constants, not the resources. A framework-res APK pinned by sha256 is the fix, and it is approved
  as its own work after the frame, not before it.
- **Chosen.** A real strip, not an object holding five values. The window's tree is
  `ViewKind::WindowRoot` with the bar at child 0 and the activity's content at child 1; the content is
  measured into what the bar leaves and laid out from the bar's bottom edge, so it can never be drawn
  under the strip. The bar exists before any content, because the app asks for it in `onCreate` and
  sets its custom view before it inflates anything. `setCustomView(int)` inflates into the bar's
  content region and numbers those nodes in their own range (`BAR_BASE`, `0x2000_0000`), so putting a
  custom view in the bar cannot renumber a handle the app already holds.
- **Two host-only kinds, and why they are not in the table.** `WindowRoot` and `ActionBar` are nodes
  no layout names and no Java class wraps, so they have no row in `view_kinds.rs` and no class of
  their own. They report kind 1 (LinearLayout) to the shim, because `View.getParent()` casts its
  answer to `ViewGroup`: a plain kind would make the activity's own content root throw a
  `ClassCastException` on `getParent()`, and on Android the content's parent is a ViewGroup too.
- **Stored, not drawn, and named as such.** `setSubtitle`, `setDisplayHomeAsUpEnabled` and
  `setDisplayShowCustomEnabled` remember their argument and draw nothing. They are listed in
  `compat/tracker.json` under `stored_not_drawn`, which the tracker generates from a marker comment in
  each body, so the list cannot be written by hand and cannot drift. The subtitle is not drawn even
  when no custom view is set yet, because the app does set one and a custom view replaces the title
  and the subtitle (the documented behaviour of `setDisplayShowCustomEnabled`). Main's instruction was
  to draw the subtitle; the framework behaviour is the honest reading, it was raised before the code
  was written, and main agreed.
- **Omitted, and named.** The home-as-up indicator (needs a theme drawable this build does not have),
  the bar's elevation and ripple, and any title/subtitle text path. No decor view, no window insets, no
  status bar: the strip is a strip.
- **The frame, looked at.** Rendered headlessly (the window tree with the editor's real
  `layout/edit` as content and its real `layout/custom` in the bar, 720x1280 at density 2, no app and
  no window): a dark grey strip across the top 112 px and a white area below it, nothing else.
  80640 non-white pixels, which is exactly 720x112, so the strip is the only thing drawn. That is the
  expected first frame for this app: the EditText carries no text at `onCreate` and the custom view is
  a TextView with no text and no background, so the text area is white and the bar is uniform. It
  proves the tree, the measure, the layout and the draw of the strip; it does not prove the app paints
  on Windows, and nothing here should be read as if it did.
- **Audited.** `android.app.ActionBar` was added to `scripts/signature-audit.py`'s class list in the
  same bundle, because it is now part of the ABI app bytecode calls. No new deviations: its public
  members match the framework's descriptors exactly, and its two package-private test helpers appear
  as "only ours", which no app can call.
- **What pins it.** `crates/ui/tests/bar.rs`: the bar exists before any content; the content starts at
  the bar's bottom edge and reaches the window's bottom; a custom view from the fixture APK is
  measured into the bar's content box and laid out inside the bar; a handle the app holds still names
  its view after the whole tree is rebuilt at another density; and the three stored members add no
  node. `crates/ui/tests/click.rs` now reads the app's tree one level down (content is child 1).
- **Cost if wrong.** A strip that should not exist would cover the top of the app's own screen. The
  theme read says it should exist, and the content is measured below it rather than under it, so the
  failure mode is a visible wrong colour, not a hidden one.

## 30. `render-layout --window`: the paint path proved on Windows without the app

- **Context.** After entry 29 the app stops on `EditText.setRawInputType`, which is inside `onCreate`,
  so no Windows run will produce a frame from the app for as long as the text wall lasts (entry 31).
  The milestone needs an artifact on the real platform before then, and the Windows draw path should be
  shown to agree with the Linux one before more framework surface is hung on it.
- **Chosen.** `render-layout --window`: the window tree (the action bar, then the named layout as the
  activity's content) is presented through the same `run_window`, blit and device-context readback the
  app uses, with `--verify-paint`, and the PNG is written from the renderer's own surface (the pixels
  that were blitted, not a second drawing). The layout is the target app's real `res/PG.xml`, from the
  pinned APK, fetched and verified by sha256 and never committed.
- **The smallest honest change.** `UiState::inflate_path` inflates a layout by its entry path instead
  of its id, because `render-layout` names layouts the way a person does and the app names them by id;
  the path is remembered so a density change rebuilds the content the same way (`layout_id` and
  `layout_path` are mutually exclusive, and `set_density` rebuilds from whichever is set). Plus a
  `WindowHost` with no VM in it: `on_created` and `tick` are idle, `on_dpi` sets the density,
  `frame` asks the tree for a frame. No new renderer, no new platform code.
- **What it proves, in two sentences that are kept apart on purpose.** It proves the layout, theme,
  inflate, measure, layout and draw pipeline on Windows using the app's own resources. It does **not**
  prove the app's own `onCreate` runs, and it is **not** the app drawing its own first screen.
- **On Linux it refuses.** `--window` returns `windows are only implemented on Windows`, exit 1, and
  writes no file (checked, not assumed): a mode that cannot run must not leave an artifact behind that
  looks like one.
- **What pins it.** `crates/ui/tests/bar.rs`: inflating by path builds the same tree as inflating by
  id, down to the content handle and every node's kind and bounds; and a layout inflated by path is
  rebuilt at a new density from the path, since there is no id in this mode.
- **In CI.** A step in the Windows job (`editor_render`) that fetches and verifies the pinned APK,
  renders `res/PG.xml` in a window with `--verify-paint`, and requires three lines in its own log: the
  readback summary, the frame written, and the tree being the bar plus that layout. It is a progress
  meter today (`continue-on-error`), and it becomes blocking once it has passed once, the same ratchet
  as entry 4. The PNG and the log are uploaded with the other Windows evidence.
- **Cost if wrong.** A green step says the platform can present the app's own layout. It says nothing
  about the app's code, and the step's own comment, this entry and the report all say so, because this
  is the claim most likely to be repeated without its second half.

## 31. The measured size of "the editor's first screen"

- **What the app references.** 267 distinct `android.*` members across 74 classes, and 259 `java.*`
  members across 62 classes, from `anyandroid api-usage` on the app's own `classes.dex`. The shim today
  has 20 classes with any member.
- **What that means for the milestone.** "First screen" is framework breadth, not a handful of bundles.
  The ordered walk reached eight walls before stopping at the agreed bound, six of them classes that do
  not exist here (`android.graphics.Typeface`, `java.util.concurrent.Executors` and the package around
  it, `android.view.ScaleGestureDetector`, `android.text.style.BackgroundColorSpan`). The first paint is
  gated on a text model (`Editable` over the host's text node), a concurrency decision, a gesture
  detector and a span, with an unknown number of walls behind them.
- **Why it is recorded.** The target is the user's to review, and this is the number he will be looking
  at when he does: the editor's first screen is not a small target, and the cost of it should be
  visible before more of it is spent rather than after.

## 32. The frame travels in the step's log

- **Context.** The `editor_render` step passed on 178b08f and nobody could look at the file it
  produced: the token has no Actions read, the artifact download redirect is cross-origin, and a
  download on the browser host cannot be read back. A frame exists and is unreachable, which is a
  check whose result nobody can inspect.
- **Chosen.** The step prints the PNG as base64 into its own log, between two marker lines, with the
  byte size and sha256 on either side of it, and the step is blocking from now on: it has passed
  once, and the run after the first pass is when a probe becomes a gate (entry 4).
- **Rebuild.** `sed -n '/editor-render-png: base64 begin/,/editor-render-png: base64 end/p' log |
  grep -v 'editor-render-png:' | tr -d '\n' | base64 -d > editor-layout.png`, then check both
  checksums against the two pairs in the log. The recipe is in the step as a comment too.
- **Why the log and not an artifact.** An artifact needs a route the reader actually has, and there
  is none today. The log is the one surface both sides already read, and the PNG is the only part of
  that step a person has to see.
- **Bounded on purpose.** One image, a few kilobytes, printed once. This is a way to look at the
  frame, not a channel for anything else; a second image or a blob that grows would be a different
  decision and a different entry.
- **Cost if wrong.** If the frame ever grows to tens of kilobytes the log becomes hard to read, and
  the fix is to drop the base64 and keep the artifact only. Until then the alternative is a green
  step whose evidence nobody can open.

## 33. The text wall: an Editable over the host's node, Typeface as a value

- **Context.** After entry 30 the run stopped on `unresolved method Landroid/widget/EditText;->
  setRawInputType(I)V`, inside `onCreate`, on the local render build and on the Windows row of CI
  for the first time at the same member. What the app actually calls is not what a census said: the
  census counted 16 missing EditText members, the run reached five of them, and `anyandroid
  api-usage` on the app's own dex names the real set: `setRawInputType(I)`, `setTextIsSelectable(Z)`,
  `setTextSize(F)`, `setText(I)`, `setText(CharSequence)`, `setTypeface(Typeface)`,
  `getText():Editable`, `getEditableText():Editable`, `Typeface.DEFAULT/MONOSPACE/SERIF` and
  `Typeface.create(String,int)`.
- **Chosen: the Editable is the node, not a copy.** `android.widget.HostEditable` (package-private)
  reads `ViewHost.getText` and writes `ViewHost.setText`; `replace`, `insert`, `delete`, `clear` and
  `append` are the framework's own methods over that node, `length`/`charAt`/`subSequence` come from
  `CharSequence`. A buffer of our own would drift from the text the view draws the moment either
  side changed, and there is no IME to keep them in step. Spans are not implemented: the app also
  calls `Editable.setSpan/getSpans/removeSpan` and those stay walls, named in the tracker.
- **`EditText.getText()` is narrowed to `Editable`, and that is a resolution fact, not a style
  choice.** The app's bytecode carries `Landroid/widget/EditText;->getText()Landroid/text/Editable;`,
  and the dex resolves by exact descriptor: inheriting `TextView`'s `CharSequence`-returning method
  would leave that invoke unresolved, and the failure would read as "the app calls a method that does
  not exist" while every gate stayed green. The signature audit cannot see it, because it compares
  the members a class declares and this one is inherited. Its scope is what app bytecode can reach,
  public and protected members of the classes in its list, and an inherited member is outside that
  scope by construction. What pins the descriptor instead is the widget fixture: its line compiles to
  that descriptor, so the VM test stops resolving if the override goes away.
- **Typeface is a value: a family name and a style.** The three named families are singletons,
  `create(String,int)` hands a known family's own object back so an identity comparison answers what
  a device answers, and an unknown name is kept rather than mapped onto another family. Nothing draws
  with the family: the paint path takes a size, a colour and a width and has no family parameter
  (entry 24).
- **Stored, not drawn, and each one says so.** `setTextSize`, `setTextIsSelectable`,
  `setRawInputType` and `setTypeface` keep their value on the view; the paint path reads none of
  them, so each carries the marker comment and the tracker lists all four. `getTextSize()` is
  deliberately not declared: it returns pixels, the sp-to-px conversion needs display metrics the
  view does not hold, and a wrong number under a right name is worse than a missing method.
  `setText(int)` resolves through `Resources.getString`, which answers from the app's own table
  through the host; a styled string would lose its spans, because `Resources.getText` still throws.
- **The audit's visibility, corrected.** It compared private and package-private members too, and
  flagged `Typeface`'s private `(String,int)` constructor as a new deviation. No app can reach a
  private member of another class, so that was a deviation nobody could hit, and the fix belongs in
  the audit rather than in a baseline line: it now compares public and protected members only, a new
  case in `scripts/signature-audit-test.py` compiles a probe with one member of each visibility and
  asserts the private one is skipped, and the baseline **shrank** by two entries that only existed
  because of package-private members (`PreferenceManager`'s constructor and `EditText`'s handle
  constructor). A baseline that shrinks is the tell that the entries described nothing.
- **What is still a wall on this path.** `TextView.setTextAppearance(Context,int)`, which the app
  calls, and the three span members above. Named here so the next run's sentence is expected rather
  than new.
- **What pins it.** `crates/vm/tests/widget.rs` (the fixture's `getText()` line resolves the narrowed
  descriptor, and the Editable writes land on the host node: the first EditText's text is `done`
  because the fixture rewrote it through the Editable), the tracker's four `stored_not_drawn` lines,
  and the audit's deviation count, which is 9 and unchanged.
- **Cost if wrong.** The text model is real and the span model is not, so an app that sets a
  `BackgroundColorSpan` fails at the span and not here. That is the next class on the measured list,
  not a surprise this entry hides.

## 34. A check that ran a configuration nobody meant it to run

- **The shape.** A check is only evidence about the thing it claims when it runs the same
  configuration the claim is made in. When it does not, its failure is a fact about the pipeline that
  reads exactly like a fact about the app, and the wrong reading is the natural one.
- **First instance (entry 26).** `Bridge::inflate_layout` built a `Context`, inflated with a second,
  throwaway one, then printed the first one's report: the report was always empty and the "did not
  apply" lines could never appear.
- **Second instance, 2026-12-06: the Linux `Editor first screen` step.** It ran the editor-first-screen
  script against a binary built with `cargo build -p anyandroid-cli`, without `--features render`. The
  host only gives an activity a view tree in a build with that feature (`crates/cli/src/main.rs` sets
  `vm.ui` under `#[cfg(feature = "render")]` when `--apk` is given), so the app stopped at
  `setContentView` with `no window is attached` after one line of output. Verified, not assumed: same
  script, same APK, two binaries. The plain build printed one line and that sentence; the render build
  printed the two inflater reports and stopped on `setRawInputType`, which is where the local run
  stops. The sentence is about the build, and for a whole run it was read as the app.
- **The rule.** A check has to pin its own configuration. Here the Linux job now builds the binary it
  runs, with the feature, and passes it as `ANYANDROID_BIN`; the script names the configuration cause
  when it sees that sentence, so the next time it appears it says "this binary has no view tree"
  instead of looking like a wall in the app. And a wall is evidence about the repository only when a
  CI step reproduced it: a local run is a fast signal, and the two are reported as different things.
- **Cost if wrong.** A configuration failure that is labelled as an app wall sends the next bundle at
  the wrong code. That is the most expensive kind of wrong this project has, because the bundle is
  built, reviewed and shipped before anyone finds out.

## 35. `Executors.newSingleThreadExecutor` runs the task on the calling thread (2026-12-06)

The editor's launch path calls `Executors.newSingleThreadExecutor()` and hands it a task. AnyAndroid
has one UI thread, so there is no worker to hand it to.

- **What Android does.** The executor runs the task on its own worker thread. `execute()` returns
  before the task starts.
- **What ours does.** `InlineExecutorService.execute()` runs the task before it returns, on the
  caller's thread. Nothing is queued. `shutdownNow()` returns an empty list.
- **What pins it.** `tests/concurrency/ConcurrencyTest.java` is the only thing asserting this, and it
  is written from the docs. There is no device oracle. The fixture pins our choice. It does not
  measure Android's behaviour.
- **Tracker label.** `compat/tracker.json` (`java_library.deviations`): "runs on the calling thread,
  not a worker".
- **Declared surface.** `Executor.execute`, `ExecutorService.shutdown/shutdownNow/isShutdown/
  isTerminated`, `Executors.newSingleThreadExecutor`, `RejectedExecutionException`. `submit`,
  `invokeAll`, `invokeAny` and `awaitTermination` are not declared: the editor references no Future,
  Callable or TimeUnit.
- **Cost if wrong.** An app that relies on its task running after `execute()` returns (for example
  taking a lock it holds) will behave differently. That needs a real scheduler and a second thread,
  which the single-UI-thread rule excludes for now.

**Addendum to entry 35 (boot DEX size).** The boot DEX that shipped with entry 35 is 130,248 bytes, 131
classes, sha256 `a36a5f9b08d78d8ea20ba3c270adfd0346a64e40a64644f9319c62af77d8994f`. An earlier local
build of the same change, made before a sandbox reset and before the files were rewritten, measured
130,292 bytes. That copy was discarded, not reconciled: a string constant in the rewritten sources
differs. The tree and `bash scripts/build-boot-dex.sh --check` are the authority for the size.

## 36. The check's configuration was never pinned (2026-12-06)

Entry 34 says the Linux `Editor first screen` step ran a binary "built without `--features render`"
and that the missing feature was the cause of `no window is attached`. That cause was not measured.
It was read out of the sentence, and the script then printed it as a fact. Entry 34's account of the
cause is withdrawn. Its observation stands: the sentence is raised when the host has no view tree, and
the script did not know why there was none.

- **What was actually wrong.** The check ran a configuration nobody meant, and then named a cause it
  had not measured. The root is that the configuration was never pinned. The two editor steps ran
  `target/debug/anyandroid`, a path that `cargo run -p anyandroid-cli -- api-usage` (an earlier step in
  the same job, no feature) rebuilds without `render`. A check that shares a mutable artifact path with
  unrelated steps is not pinned to a configuration. Same root as entry 26 (a report from the wrong
  object), the signature-audit scope change, and the bundle path check.
- **Reproduced locally, not yet in a CI log.** Build with `--features render`: the script stops at the
  app's own wall. Run the plain `api-usage` command: the same path now holds a binary with a different
  hash, and the script prints `no window is attached`. A CI log showing the step order is what makes
  this evidence about the repository; until then it is a local result.
- **The fix.** A step builds the binary the editor checks run into its own `CARGO_TARGET_DIR`
  (`target/editor-render`) and exports `ANYANDROID_BIN` and `ANYANDROID_BUILD`. It knows the feature set
  because it set it. `scripts/editor-first-screen.sh` no longer matches any sentence to a cause: it
  prints the binary, the build the caller states (and says "not stated" when none is), the exit status
  and the last error line. Both editor steps now use that binary, so "row 1" is a render build run
  without `--window`; earlier Linux CI rows for it ran whichever binary the previous step left.
- **No probe.** A probe that read the `--window` refusal message would be a cause read out of a string
  again. Building the binary in the step makes the configuration a fact the step established.
- **What Linux can and cannot establish.** Linux can establish that the app runs with no window,
  through the inflater and into `onCreate`, as far as the next unresolved class. No window, no paint:
  those stay on Windows, where `--window` is the only path (`run_window` is `cfg(windows)`; elsewhere it
  returns `Unsupported`; a reading of the code, not a run). An `editor_render` pass on Windows proves
  the layout, theme, inflate, measure, layout and draw pipeline with the app's own resources. It does
  not prove the app's `onCreate` runs.
- **Cost.** One more `cargo build` with Skia in CI. A local incremental build took 47 s; a clean CI build
  has not been measured. Both editor steps keep `continue-on-error`.
- **Was the Windows job's row 2 affected? No, by a reading of the workflow, not by a run.** The Windows
  job never ran the editor from `target/debug`. `Build, no renderer` and `Build, with Skia` each run
  `cargo build --release ... --target x86_64-pc-windows-msvc` and, in the same step, `cp` the result to
  its own directory (`target/win-plain`, `target/win-skia`). The job's shell is bash, which GitHub runs
  with `-e`, so the `cp` happens only if that build succeeded. Row 1 runs `target/win-plain` (no
  render, by construction) and row 2 runs `target/win-skia` (`--features render`, by construction).
  Later steps (`cargo test --all`, which builds into `target/` too) cannot replace those copies, and
  row 2 refuses to run if `target/win-skia/anyandroid.exe` is missing. So the Windows binary was pinned
  by copy-after-build: right by construction, not by agreeing with the local run. What it did not do
  was print the build it ran; the row headings now say it.
- **What this does to earlier wall positions.** The Windows row 2 positions (`setRawInputType`, then
  `Executors.newSingleThreadExecutor`) stand on their own evidence, as readings of that workflow. The
  `editor_render` pass (#34) uses `target/win-skia` too. Anything recorded from a Linux CI row before
  this entry was a binary of unstated configuration, and counts only where Windows row 2 or a local run
  with the render build also showed it. My earlier sentence that "row 1 ran whichever binary the
  previous step left" is true of Linux only. Windows row 1 is the plain binary by name, which is what
  the old Linux row was meant to be and was not.
- **Stated gap.** The Linux CI wall positions recorded before this entry have not been compiled into a
  list. Doing that needs the run logs, and nothing here reconstructs them from memory or from a
  transcript. Until someone does, "recorded from Linux CI before entry 36" means unchecked, not fine.

## 37. Bundle C: the gesture, span, layout and tree-observer references (2026-12-06)

The wall after bundle B was `unresolved class Landroid/view/ScaleGestureDetector;` (a local run of
`scripts/editor-first-screen.sh` on the render build, not a CI run). C adds what the app references of
that group, and no more:

- `ScaleGestureDetector` (constructor, `getScaleFactor`, `onTouchEvent`) with `OnScaleGestureListener`
  and `SimpleOnScaleGestureListener`. `getScaleFactor` returns 1.0, the documented value before a
  gesture. `onTouchEvent` throws "not implemented in AnyAndroid": a scale gesture needs two pointers and
  `MotionEvent` carries one. It is listed in the tracker.
- `BackgroundColorSpan(int)` and `getBackgroundColor`. It keeps its colour; nothing draws a span.
- `Layout` with the six members the app calls. `getLineStart` is abstract as in the framework, the other
  five throw. `TextView.getLayout` throws. The host lays text out inside its own tree and does not hand
  Java a line table.
- `ViewTreeObserver` (`addOnGlobalLayoutListener`, `addOnScrollChangedListener` and their two listener
  types) and `View.getViewTreeObserver`. The listeners are stored and never called ("stored, not drawn"
  in the tracker). One observer per view here; the framework shares one per window.

The expected lines in `tests/widget/WidgetTest.java` are written from the docs. There is no device
oracle for any of it. The signature audit reports no new deviation and its baseline is unchanged.

**What the run does next, and what it does not answer.** (Measured with a render binary built into its own
target directory. An unpinned `target/debug` binary left over from the experiment below printed a different wall
in the same session, which is entry 36 happening again.) After C the local run stops at
`EditText.addTextChangedListener`, a throwing stub that was already in the tracker, not at a missing
class. The executor is therefore not reached yet, and whether the app's task posts its result back to
the UI thread is not measured. A throwaway local experiment (stubs turned into no-ops, reverted, not
shipped) moved the wall to `unresolved method EditText.setOnFocusChangeListener` and no further:
turning walls into no-ops to get to the executor is not a measurement of the app, so it was stopped.

Tracker after C: 182 implemented members in 25 classes (175 in 21 at B), 42 throwing stubs (35), 9
"stored, not drawn" (7). The first draft of `Layout` threw through a helper method, which the tracker
does not recognise (a stub is a body that throws the named message), so its five stubs were counted as
implemented. The throws are now inline, and the count above is the corrected one.

## 38. Bundle D: watchers that fire, a deferred `post`, and two stored listeners (2026-12-06)

D is the next step toward the question "does the app's task post its result back to the UI thread, and
does that path work". The approved scope was three parts, plus one shape.

1. **`addTextChangedListener` is real.** `HostEditable` owns the text, so it calls the watchers: every
   `beforeTextChanged`, then the write, then every `onTextChanged`, then every `afterTextChanged`, for any
   change made through `getText()` and through `setText`. `setText` reaches it through a package-private
   hook (`TextView.writeText`, overridden in `EditText`), so no public member was added. A watcher that
   never fires would leave the app believing its text was unchanged, which is why this one is not a
   stored pointer. Re-entrancy is tested: a watcher that appends from `afterTextChanged` runs the nested
   round to completion inside the outer one (`BOABOA`, text `hi!`). The guard that stops a loop is the
   app's own, as on Android; the fixture's watcher has one. `removeTextChangedListener` still throws and
   is in the tracker. The expected order and arguments are written from the docs, with no device oracle.
   Changes the host would make by itself (typing) do not reach watchers: nothing reports them to Java.
2. **`View.post` and `postDelayed` defer.** They queue on the main looper's `MessageQueue`. Nothing runs
   until the host pumps (`Looper.dispatchDue`, called by `ActivityHost::pump`), so a `post` made inside
   our inline executor (entry 35) runs after the caller returns, as on Android. The fixture asserts it:
   the runnable has not run when `post` returns, runs at the next pump, and a 60 s delay stays pending.
   Deviation: the framework holds a `post` made before the view is attached until it is attached; here
   the queue takes it at once.
3. **Stored listeners.** The pre-approved shape: a method whose only effect is to keep a listener
   reference that nothing calls. `View.setOnFocusChangeListener` and `View.setOnLongClickListener` (the
   latter added when it became the next wall), plus the two `ViewTreeObserver` registrations from C. Each
   carries the marker comment `stored, not called`, and the tracker lists it under `stored_not_drawn`.

`scripts/api-tracker.py` recognised only the marker `stored, not drawn`. It now also recognises
`stored, not called`. That is still a string match in a body, the same weakness as entry 36 and as the
`Layout` helper catch in entry 37: a stub thrown from a helper counted as implemented because the tracker
matches the message in the body. A structural marker (an annotation the tracker reads) should replace
both. Not done here.

**What the counts in this entry do not say.** The `implemented` and stub counts in `compat/tracker.json` are
keyed to the declaring class: a member reached through a subclass does not move the number. D implemented
`View.post`, `View.postDelayed` and a real `EditText.addTextChangedListener`, and `implemented` stayed at
182. The figure undercounts, and it undercounts without saying so, so 182 is not the whole truth. It is
the same blind spot as the `getActionBar` census (a call on a subclass resolved to a member it does not
declare). Fixing the counter is a later item with its own entry; it is not part of E.

## 39. `Build.VERSION.SDK_INT` is 34 (2026-12-06)

The wall after D was `unresolved field Landroid/os/Build$VERSION;->SDK_INT:I` (a local run of
`scripts/editor-first-screen.sh` on a render binary in its own target directory).

- **The value, and why.** 34 is the API level of the `android-34.jar` that the signature audit checks every
  signature against. The number states the surface this repository defines itself against, which is a fact
  about the repo and not a guess about the app. Any other number would be a guess.
- **Our choice, not a measurement.** Nobody has measured what the editor does on a device at any API
  level, and this project does not. Same status as the executor semantics (entry 35).
- **One place.** `android.os.Build.VERSION.SDK_INT`, in `tests/java-lib/src/android/os/Build.java`.
  Changing it is one line. It is a real static field initialised at run time (`level()`), not a
  compile-time constant, so a caller's read is a field read the VM resolves. The class declares
  `SDK_INT` and nothing else: no `RELEASE`, `CODENAME` or device fields until something references them.
- **The rule that matters.** If the app branches on `SDK_INT` into something we do not implement, that is
  a wall to report. The number is not changed to route around it. Changing it to dodge a wall would leave
  the branch that a modern device takes untested and the record wrong about what ran. If the number
  itself looks wrong, that is a question with evidence, not a fix.
- **Test.** `sdk-int=34` in the widget fixture, written from the docs (no device oracle).

**What the run did next.** The very next wall is `unresolved method Landroid/os/Environment;->
isExternalStorageManager()Z`. The app references two `Environment` members (`getExternalStorageDirectory`
and `isExternalStorageManager`), and `java.io.File` is not in the shim at all (the app calls many
`File` members, the `Context` getters return it). That is a new class and a member that has to answer
something, not a stored pointer, so it stopped there. Whether this call is the branch on `SDK_INT` is
not measured: the log shows the wall, not the branch.

## 40. `java.io.File` over a sandbox, and the two Environment answers (2026-12-06)

The wall after E was `unresolved method Landroid/os/Environment;->isExternalStorageManager()Z`
(a local run on a render binary in its own target directory). The app also reaches `Environment.
getExternalStorageDirectory()`, and `java.io.File` did not exist. This bundle adds all three. The
instructions below are the user's side of the decision, stated in one place.

- **`isExternalStorageManager()` is `true`.** On a desktop host the process already has whatever file
  access the user has, so there is no permission boundary to model. `false` would send the app into a
  request-permission flow (an `Intent` and `startActivity`) that cannot complete on this platform: a
  dialog we cannot show and an answer that never comes. `true` is the honest answer to the question the
  member asks. It is our choice, not measured. It buys one property: from here on a file failure is a
  real file failure and not a permission wall.
- **`getExternalStorageDirectory()` is `File("/storage/emulated/0")`**, and that path is the mount of
  the sandbox (below).
- **Identity versus IO, one rule.** A `File`'s identity is the Android-style POSIX path it was built with:
  separator `/`, root `/`, `/`-separated everywhere, no host path ever shows. IO operations translate
  that identity to a host path under the sandbox root. So `getAbsolutePath` returns an Android path and
  no Windows path reaches the app.
- **POSIX path logic, written out.** `java.io.File` here is explicit POSIX text handling, not
  `java.nio.file.Path` or `std::path::Path` (those are host-native: backslashes and drive letters on the
  Windows runner, so the same code would behave differently in CI and locally).
- **The oracle.** `tests/java-lib/FileTest.java` runs on a real JVM and on our interpreter and the
  outputs must match: 115 lines covering the constructors, `getName`, `getPath`, `getParent`,
  `getParentFile`, `getAbsolutePath`, `getCanonicalPath`, `getCanonicalFile`, `isAbsolute`, `equals`,
  `hashCode` and the normalisation of `.`, `..` and repeated separators. It is the first real oracle in
  this project. `scripts/java-lib-test.sh` runs the JVM with `-Duser.dir=/` (our working directory) and
  skips the test with a printed reason on a JVM whose `file.separator` is not `/`, because a Windows JVM
  would answer with Windows semantics. cargo replays it from `crates/vm/tests/fixtures/lib/FileTest.*`
  without a JDK.
  **Where the oracle and ours disagree, left out of the test and stated here:** (1) `..` above the root.
  A JVM keeps `/../b` for `/a/../../b` but gives `/` for `/..`; ours is POSIX realpath, which stays at
  the root. Either way such a path is outside the mount, so it is refused. (2) A trailing separator made
  by `File(parent, "/")`: the JVM's canonical form keeps the slash, ours drops it. Neither is claimed to
  be Android's behaviour (Android's File is not the JDK's), only the JDK's.
- **The sandbox root.** `crates/cli/src/main.rs` (`Sandbox`) is the one place it is chosen:
  `ANYANDROID_SANDBOX=<dir>` names a directory (created if missing, never deleted), otherwise the run
  creates `<temp>/anyandroid-sandbox-<pid>` and removes it when it ends. It reaches the interpreter as
  `Vm::file_root`; with none, every file is an empty place. An empty sandbox means `exists()` is false,
  which is a true answer and not a stub.
- **What it will not do.** Only paths under `/storage/emulated/0` reach the disk (`crates/vm/src/files.rs`).
  A path outside it is refused: it never touches the host and the operation answers as if nothing were
  there. That covers `..` that climbs out, a host absolute path, a drive letter, a UNC path with either
  slash, `/storage/emulated/1`, `/sdcard`, a relative path. Inside the mount a segment is refused when
  it holds `\ : * ? " < > |` or a control character, is a Windows device name (CON, NUL, COM1, LPT9 ...),
  or ends in a dot or space, on every host, so the answer does not depend on the OS. A symbolic link or
  junction whose real location is outside the sandbox root is refused. The sandbox root itself is never
  deleted (`delete()` on the mount answers false). The Rust test (`crates/vm/tests/files.rs`) checks 32
  refused strings against `host_path` directly, a symlink escape (unix), and, after the Java fixture's
  escape attempts, that a sentinel file next to the root and a file behind a link are untouched and that
  nothing was created beside the root. A real file deleted on someone's machine is the failure that
  matters here, which is why it has its own assertions.
- **Declared surface.** The 19 members the editor references, plus `getParent`, `equals`, `hashCode` and
  `toString`. The last three are overrides of `Object`; without them a `File` used as a map key or in a
  string would be wrong, which is a wrong answer and not a missing feature. `listFiles()` sorts by name.
  Nothing else (no streams, `createNewFile`, `renameTo`, `toURI`, `compareTo`).
- **Not checked.** The IO half has no device oracle; it is written from the docs. Nothing here ran on
  Windows, where path refusal of `:` and device names matters most.

**What the run did next.** The wall after this bundle is `unresolved method Landroid/content/Intent;->
getData()Landroid/net/Uri;`: a new class (`android.net.Uri`). Not the stored-listener shape, so it stops
there.

## 41. `android.net.Uri`, `Intent.getData`/`setData` (2026-12-06)

The wall after F was `unresolved method Landroid/content/Intent;->getData()Landroid/net/Uri;` (a local
run, pinned render binary).

- **Scope.** `Uri` with the members the app references that this wall reaches: `parse`, `fromFile`,
  `encode(String)`, `encode(String,String)`, `decode`, `getScheme`, `getAuthority`, `getPath`,
  `getEncodedPath`, `getLastPathSegment`, `getPathSegments`, plus `toString`, `equals`, `hashCode`
  (Object overrides). `Intent` gets `getData` and `setData`, which store the Uri as plain data.
  **Not added:** `Uri.Builder` (a separate class the app also references), `Uri.EMPTY` (nothing
  references it), `Intent.setDataAndType` and the `Intent(String, Uri)` constructors, `ContentResolver`,
  `ContentUris`, `DocumentsContract`, `MediaStore`, `FileProvider`. No authority registry, no
  `content://` resolution.
- **A Uri is a value over the string it was parsed from.** `parse` accepts any string without
  validating it; the getters read what the string says. `fromFile(File)` is `"file://"` plus the File's
  Android absolute path, percent-encoded as UTF-8 with upper-case hex, `/` kept. `getPath` decodes.
  A malformed `%` escape is kept as written.
- **No oracle.** `java.net.URI` is close but a different class with different rules, so nothing here is
  checked against a JVM. `tests/java-lib/UriTest.java` is "written from the docs": hand-written
  assertions that print `ok` or `FAIL`. It also runs on a JVM, but that only shows the interpreter agrees
  with the JVM on this Java code, not that the Uri rules match Android. It checks the encoding round
  trip (what `fromFile` encodes, `getPath` decodes back to the same path) for space, `%`, `#`, `?`,
  `+&=`, `:`, accents, the euro sign, an emoji (4-byte) and Arabic.
- **Do not fabricate intent data.** The harness launches with no intent, so `Intent.getData()` returns
  null, truthfully, because that is the truth. No Uri is invented so the app has something to open: that
  would put the app on a code path it never takes on a device and send us chasing a problem we made. If
  the app then throws a NullPointerException on it, that is a finding about the app and comes back as
  one. The question that follows is a harness question (whether the run launches with ACTION_MAIN
  rather than ACTION_VIEW), not a Uri question.

**What the run did next (local, pinned render binary).** Past `Intent.getData()` the run stops with
`uncaught java.lang.NullPointerException`, no frames, after two "did not apply" inflater lines. The VM
prints no stack for an uncaught exception, so where it is thrown is not known. Not read as a Uri or
getData problem: the harness's Intent (`crates/vm/src/host.rs`) has no action either, so `getAction()`
is also null.

## 42. Testing hardening: the Java tests on Windows, the probe, the sandbox (2026-12-06)

Found by reading F's diff and the CI job's step list: the platform we ship on was not the platform the
Java tests ran on, and nothing in the workflow said so.

- **The windows job ran no Java library test.** `scripts/java-lib-test.sh` never executed on Windows, so
  the Java shim (FileTest, UriTest and the other seven) was tested on Linux only, and the skip guard for
  a non-POSIX separator was unreachable. The windows job now has a "Java library tests" step (JDK 11 via
  setup-java, against the plain Windows build, `continue-on-error` with its outcome in the summary and in
  the job's final gate, so it cannot hide and cannot hide the later probes). **Expected there:** FileTest
  and UriTest print a skip with the reason (a Windows JVM gives Windows paths from `java.io.File`, so it
  is no oracle for POSIX behaviour and UriTest builds its Uris from File paths); the other seven run. If
  one fails on Windows that is a finding about the Java shim on the platform we ship. The step has not
  run yet: the class path separator and path form (`;`, `cygpath -w`) are written untested for Windows.
- **The separator probe.** `scripts/java-lib-test.sh` could skip FileTest because a failed `sed`
  left the JVM's separator empty, which looks like the expected Windows skip. Now an empty answer fails
  the step; a POSIX host (Linux, macOS) whose JVM does not report `/` fails; FileTest not running on a
  POSIX host fails. Only a determined non-`/` separator on a non-POSIX host skips, with the reason.
- **The sandbox that could not be made.** `Sandbox::create` used to print a warning and run with
  no sandbox, so every file looked empty and a green run could hide it. It is now an error and the run
  exits 1, everywhere, local and CI. Tested by `crates/cli/tests/sandbox.rs`. (The library-level
  "no sandbox" test in `crates/vm/tests/files.rs` stays: it tests the VM's answer, not the CLI.)
- **Windows refusal test.** The refusal set in `crates/vm/tests/files.rs` (32 strings, including drive
  letter, UNC, backslash, device names, and the sandbox's own real host path) and the Java-side IO test
  (`tests/file/FileIoTest.java`, run by that file with a sentinel beside the root and a secret outside
  it) are not unix-gated and have no early return: only the symlink creation is `cfg(unix)`. The CI
  windows job already runs `cargo test --all`, so they run there with no change. Nothing here is a
  Windows result until a green windows job on the F commit or later has run them. Two lines of the IO
  test are vacuous on Windows: `link-escape` and `link-dir` get no link there (none is created), so they
  show "nothing there" for the wrong reason. A junction or symlink escape on Windows is not tested.

## 43. An uncaught exception names its Java frames (2026-12-06)

An uncaught `NullPointerException` with no frames turned the wall after Uri into a guess (the harness
Intent has no action, so `getAction()` was a suspect as well as `getData()`). The VM held the exception
and nothing that said where it came from.

- **What is kept.** `Vm::run` is the one place an exception leaves a frame. When no handler in the frame
  takes it, the frame is appended to the exception's unwind record as `<method signature> +0x<pc>`, the
  code-unit address in that method where it was raised or where it passed through a call. A frame that
  catches clears the record. The record is keyed by the Throwable's handle, so a new exception never
  inherits the frames of an old one (tested: a second run shows one frame, not the three left from the
  first). When the exception leaves the VM as `VmError::Uncaught`, the frames are kept for
  `Vm::uncaught_frames()`, innermost first. `VmError::Uncaught` itself did not change.
- **Always printed, no flag.** The CLI prints `    at <frame>` lines to stderr, and the `vm error:`
  line stays last, so the scripts and CI rows that read `tail -1` of the matching lines still get it.
  `editor-first-screen.sh` and the three CI editor rows add a `thrown at (innermost first):` line.
- **Output line counts change, deliberately.** A failing run now has one more line per frame, so
  "output lines" on a failing row is larger than before by the number of frames (3 became 5 on the
  Editor wall: two frames and nothing else). A passing run prints no frames and is unchanged. Compare
  line counts only between runs of the same build.
- **Native frames are not listed.** A native that raises is attributed to the Java frame that called it,
  at that call's address. Only Java methods appear.
- **A null receiver names the call**, in Android's wording: `Attempt to invoke virtual method 'int
  java.lang.String.hashCode()' on a null object reference` (`interface method` for an interface call).
  Before, the message was empty. Other null dereferences (field, array, a native) still have no message.
- **Tested** in `crates/vm/tests/frames.rs` on a DEX built there: expected method names and addresses are
  written out, not read back. Not covered by a test: the CLI's printing (seen in a real run).

**What it showed (local, pinned render binary).** The Editor wall past `Intent.getData()` is
`Lorg/billthefarmer/editor/Editor;->onCreate(Landroid/os/Bundle;)V +0x1c0`, called from
`Landroid/app/Activity;->performCreate(Landroid/os/Bundle;)V +0x8`: `String.hashCode()` on null. Reading
Editor.onCreate in the pinned APK's own DEX (a script that decodes it, not run by the VM), the calls
just before 0x1c0 are `getIntent()`, `getData()` (answered null, correctly), `getAction()`, then
`hashCode()` on its result: a string switch on the intent's action. So it is `getAction()` returning
null, because the harness Intent has no action. It is not the Uri. Whether the harness should launch with
ACTION_MAIN is the open harness question, not decided here.

## 44. The harness launches like a launcher (2026-12-06)

Entry 43 showed the Editor wall past `Intent.getData()` was `getAction()` returning null: the app
switches on the intent's action and the harness Intent had none. The harness now launches with what a
launcher sends: `ACTION_MAIN` (`android.intent.action.MAIN`), `CATEGORY_LAUNCHER`
(`android.intent.category.LAUNCHER`), and no data.

**Why this is not a dodge.** The NPE went away because the harness changed, and that needs saying.
A launcher starts an app with ACTION_MAIN, CATEGORY_LAUNCHER and no data. That is the launch this app is
built for and the only one it meets in the field. Our harness launched it with no action at all, a state
no launcher produces. The app branches on the action because it handles ACTION_VIEW and its siblings; a
null action is not a case it can ever be in. So the harness measured a launch that does not exist, and
the fix belongs in the harness.

**The line that must not move.** Inventing a Uri so the app has something to open would have been
fabricating data: putting the app on a path it would never take with a value that is not real. Launching
with ACTION_MAIN is the opposite: it removes a state the app cannot meet and supplies the one it always
meets. One invents an input; the other stops supplying an impossible one. A non-null action fixes this
one call site and nothing else: the frames of entry 43 stay, so the next NPE is seen.

- **The log states the launch.** `ActivityHost::launch` prints `launch: action=... categories=[...]
  data=...` on stderr before onCreate, read from the Intent object itself (a package-private
  `Intent.describeLaunch`, not framework API), not from a comment. `editor-first-screen.sh` and the CI
  editor rows print a `launch:` line from it, in the spirit of "build (stated by the caller)". It is
  printed on a failing launch too. The line is one more line in every activity run's log, so "output
  lines" counts grow by one on a failing row and the passing-run count is unchanged only for runs that
  print nothing else to stderr; compare counts within the same build.
- **Shim:** `Intent.setAction` and `Intent.addCategory` (both referenced by the app; both store a value
  and return this). Categories are kept in insertion order without duplicates, as a set would. No
  `getCategories`, no constants, no flags, no extras.
- **Not added:** ACTION_VIEW handling or a way to launch with a data Uri. That is a real capability on the
  path to the app drawing its own screen with a file open, queued, and it decides what the app is asked
  to draw, so it goes to the user first.
- **Tested** by `tests/activity/IntentActivity.java`: the app sees `action=android.intent.action.MAIN
  data=null`. The category is checked by the `launch:` line only (the app cannot read categories; no
  getter exists here). "Written from the docs": no Android oracle for what a launcher sends beyond the
  documented ACTION_MAIN/CATEGORY_LAUNCHER pair.

## 45. The Java library test step can be read from its own tail (2026-12-06)

Runs #41 onward went red on the Windows "Java library tests" step, on BoxingTest, with every line of the
diff removed and added unchanged: the expected file came from the Windows JVM (CRLF) and the actual from
our VM (LF). Every run from H on was red for a line ending, and nobody could see why because the diff was
the whole log.

- **Line endings are normalised on both sides before comparing**, in `scripts/java-lib-test.sh`
  (`norm`): CRLF and a lone CR become LF, nothing else. This is stated in the script and here so it does
  not look like a difference was swallowed: a difference that is only the line ending is not a difference
  in what the program printed. The stored `.expected` fixtures are the normalised text. Tested by hand by
  feeding the VM's output back as CRLF (still passes) and by replacing the VM with one that prints wrong
  lines (fails). That test is not in the suite.
- **A failing test shows a capped diff**: the first 20 lines (`DIFF_LINES`) and a count of the rest.
  The full diff is kept in the work directory and copied to `KEEP_DIFFS=<dir>` when set. Capped, not
  removed.
- **A summary block ends the step**: one line per test, `ok`, `FAIL` or `skip` with the reason inline,
  then `result: PASS|FAIL (n ok, n FAIL, n skip)`. The tail of the log carries everything. A javac, JVM
  or d8 failure is a FAIL line in that block, not an early exit that skips it.
- **Why.** A step whose output cannot be read is a step nobody reads. The log is part of the product.

## 46. `Activity.setTitle(CharSequence)`: stored, not drawn (2026-12-06)

The wall after the launch change (entry 44) was `unresolved method Lorg/billthefarmer/editor/Editor;->setTitle(Ljava/lang/CharSequence;)V`
(a local run, pinned render binary).

- **What it does.** `setTitle(CharSequence)` stores the title on the Activity. It is a real store and
  nothing draws it: the window bar draws no text yet, so the member carries the `stored, not drawn`
  marker and is listed in the tracker as such. Android also calls `onTitleChanged`; that is not
  implemented here and is not claimed.
- **No `getTitle`.** The app does not call `Activity.getTitle` (api-usage lists only MenuItem's). The
  stored value is read through a package-private `storedTitle()` and `ActivityHost::stored_title`, the
  harness's own accessor, not framework API.
- **No `setTitle(int)`.** The app has no `setTitle(I)` on the Activity (only on AlertDialog.Builder,
  a different class). If one is added it must store the resolved string, or throw a message naming the
  resource id, never the int.
- **Where the title comes from (a reading of the pinned APK's DEX, not a run).** `Editor.newFile(String)`,
  `readFile(Uri)`, `defaultFile`, `lastFile` and `onRestoreInstanceState` call `setTitle` with a string
  the app built: `Uri.getLastPathSegment()` of a file's Uri, or `FileUtils.getDisplayName(...)`. Not a
  string resource. So drawing the title depends on the bar's text run, not on the string-resource
  system.
- **Tested** by `tests/activity/TitleActivity.java` (it calls `setTitle("notes" + ".txt")`; the host
  reads `notes.txt`) and an Activity that never calls it, which has stored nothing. Written from the
  docs.

**What the run did next (local, pinned render binary).** `editor-first-screen.sh` exits 0: create, start
and resume returned (corrected in entry 48: first written as "the lifecycle ran to completion", which it did not). That run has no window and `frames: none`, so it says nothing about a frame being
drawn. It is the first time the script is green, and it is a lifecycle result, not a drawing result.

## 47. The windowed path reports the frames too, and an empty frame list is never printed (2026-12-06)

Run #44 printed four frames on the no-window row and `thrown at (innermost first):` with nothing after it
on the windowed row, for the same NullPointerException. The label asserts the exception had no frames; it
had four. A confident wrong answer, and worse than no label.

- **Cause.** Entry 43 printed the frames only in the headless `run-activity` path. The windowed host
  turns a VM error into a string (`map_err(|e| e.to_string())`) on four routes (launch, pump, touch,
  close) and never printed them. The VM record was fine; nothing on the window path read it. An earlier
  "windowed run showed two frames" was a headless run: `--window` runs only on Windows, and I should have
  said I could not run that path here.
- **Fix.** One helper, `vm_error_text`, prints the frames and returns the text; all four windowed routes
  and the headless path go through it. `frame_lines` is its pure core: for an uncaught exception it
  returns its frames, or one line `at <no Java frames recorded for this exception>` when the record is
  not there, so the label can never be followed by silence. For an error that is not an exception (an
  unresolved method) it returns nothing, and that is true.
- **The rule: never print a label whose body is empty.** An empty list under a heading claims the list
  is empty, and twice it was false: #44 row 2 (an exception with four frames) and #45 (an unresolved
  method, which is not an exception at all, so the empty body was true for the wrong reason and still
  unexplained). `editor-first-screen.sh` and the three CI rows now print either the frames, or
  `no frames recorded (not an exception)`, or `no frames recorded (record unavailable: an uncaught
  exception with no frame lines in the log)`, chosen by whether the last error line says `uncaught`.
- **Lost, or read from the wrong place?** Never read. The only reader of `Vm::uncaught_frames` was the
  headless `run-activity` branch of `main`; the four windowed routes never called it, so the record was
  not cleared early and not lost on the way out of the frame, it was not looked at. That is a reading
  of the code and of the #44 rows (same VM, same run, frames on the headless row), not a Windows run.
  Other readers of the record are unaffected: there are none besides `vm_error_text`.
- **Tested** by `frame_lines_tests` in `crates/cli/src/main.rs`: the frames of a real unwind, the
  record-missing line, and no lines for a non-exception. **Not tested:** the windowed routes themselves.
  They cannot run on Linux; they call the same helper, which is checked, and the evidence for the
  windowed path is a windows CI run that fails inside the VM. If no exception is thrown there the fix
  is not exercised, which does not make it moot: it is what keeps the next exception from being hidden.

## 48. Per-side padding, and what the editor's action bar actually shows

The inflater printed `did not apply TextView (line 12): 0x01010034, 0x010100b3, 0x010100d6, 0x010100d8`
on every editor run. Resolved against the framework resource table with aapt2 (not from memory) they are
`textAppearance`, `layout_gravity`, `paddingLeft` and `paddingRight`, all on one TextView: the only
element of `layout/custom` (`res/bn.xml` in the pinned APK, id `id/count`). Everything below this line
about the app is a reading of the APK's DEX and resources, not a run.

- **The bar shows the custom view, not the title.** `Editor.onCreate` calls `setCustomView(0x7f060000)`
  (`layout/custom`) and `setDisplayShowCustomEnabled` with a `true` argument. A custom view replaces the
  title and the subtitle, so `Activity.title` (stored, entry 46) is not what a device shows in this bar,
  and the bar draws no title. Drawing it would be content nobody chose, presented as the app's screen.
- **The only text in the bar is the count.** The layout has no `android:text`. `Editor.wordCountText()`
  formats `"%d\n%d"` and sets it on that TextView, so with an empty document it is two lines, `0` and `0`.
- **The white content region is the empty EditText, not a rendering gap.** `layout/edit` has no text
  either. Text drawing already exists (`Renderer::measure_text` and `draw_text` with RTL and emoji
  fallback; TextView, EditText and Button draw through them), so a white region under the bar is what an
  empty EditText on a white background looks like. A frame cannot tell a drawn empty EditText from a
  region that was never drawn; do not read the white as either.
- **This bundle (N) applies `paddingLeft`, `paddingTop`, `paddingRight`, `paddingBottom`** into the
  existing padding array, after `padding`, so a named side wins over the all-sides value. Left and right
  are physical sides; `paddingStart` and `paddingEnd` are not read. `layout_gravity` (bundle O) and
  `textAppearance` (bundle P) are still reported as not applied, on purpose: each changes the frame and
  each ships alone so a change to it can be attributed.
- **Tested** by `crates/ui/tests/padding.rs` on a new fixture `respad` built by aapt2. The dp values are
  read from aapt2's dump of the compiled layout, not typed in; the arithmetic (named side wins, each side
  rounded at the density) is written from the documentation, no Android oracle. **Limit:** the helper that
  computes the expectation uses the same dp-to-px rule as the inflater, so the helper alone proves that
  aapt2's values reach the padding array and that a named side wins over `padding`; it does not prove the
  formula. The formula is pinned only by the hand-written literals (16dp is 16, 24 and 32 at density 1,
  1.5 and 2; at 1.5 child 2 gives `[2,3,5,6]`, where 1.5px and 4.5px round half up, and truncation would
  give `[1,3,4,6]`). Checked by mutation: with the per-side code removed the test fails with `[0,0,0,0]`
  against `[16,0,16,0]`; with `round()` replaced by truncation it fails at density 1.5.
- **Before and after.** `render-layout` of `layout/custom` is all white before and after (one colour,
  80640 pixels, byte-identical PNGs): the TextView has no text, so there is nothing to draw, and padding
  moves only the box. That is a layout render, not the app's activity drawing and not Windows.

- **Correction: exit 0 on the Linux path was not "the lifecycle ran to completion".** The headless
  `run-activity` path launches the activity (`performCreate`, `performStart`, `performResume`) and then
  pumps the queue until it is idle. Nothing finishes or closes the activity, so `performPause`,
  `performStop` and `performDestroy` never run there. Entry 46's text and the script's and CI's "ran to
  completion" wording said more than that; they now say what ran. The three printed lines are the launch
  line and two inflater lines, which is what three lines of a run that stops after `onResume` looks like.
  The Windows window path ends with the window's auto-close, which does run pause, stop and destroy, and
  that is where it reached `removeCallbacks`. **Measured, not read:** a throwaway build (not shipped) that
  also called `request_close` after the launch, with the boot DEX of bundle N, printed
  `close -> Err("unresolved method Landroid/widget/EditText;->removeCallbacks(Ljava/lang/Runnable;)Z")`
  and exited 1 on Linux. The same call with the boot DEX of this bundle returned Ok and exited 0. So the
  two platforms run the same VM and the same app code, there is no cfg difference, and the Linux 0 was
  hollow only in what it was said to prove. Row 1 on Windows differs for a different reason: it is the
  binary built without `--features render`, which refuses `setContentView`.

## 49. `View.removeCallbacks`, and the activity's own presented frame gets a file (bundle Q)

Windows run #47 row 2 stopped at `EditText.removeCallbacks(Runnable)`. It is `View.removeCallbacks`,
reached from `Editor.onPause` (and `saveFile`, `afterTextChanged`, `checkHighlight`) when the window's
auto-close runs pause. Found by reading the pinned APK's DEX (a decoder script), then by the measurement
in entry 48's correction: the same wall on Linux when the activity is closed.

- **`removeCallbacks` removes every pending execution of the runnable from the UI queue, and returns
  true.** The documented return value is "true if this view could ask the Handler to remove the
  runnable", and the documentation adds that the runnable may or may not have been in the queue. It was
  asked for as "whether the runnable was actually there". Those differ, and this follows the
  documentation: an app that branched on a stricter value would behave differently from a device. The
  return value is therefore constant here, and that is the documented contract, not the entry-36
  pattern (a confident answer nobody computed): what the call did is observable, and the test reads it
  from which runnable runs afterwards. A null action is not described by the documentation I read; it
  is treated as nothing to remove. The wording of the Javadoc was read from a mirror of it (Microsoft's
  Android.Views.View reference), because the developer.android.com page did not return that member.
- **Tested** in `tests/widget/WidgetTest.java` (replayed by `crates/vm/tests/widget.rs`): two posts of
  one runnable and one of another, remove the first, post the second again, dispatch: the removed one
  ran 0 times and the other once (`remove-ran=0,1`); returns `true` for a queued and a never-queued
  runnable. Written from the docs, no oracle. Tracker: no new stored-only member; `scripts/api-tracker.py --update` leaves the
  count at 200, so it does not count `View#removeCallbacks/1` as a new member and I did not find out why.
  Stated here rather than explained.
- **The activity row writes its frame.** Row 2 of "Editor launch progress" now passes
  `--frame-out target/editor-activity-frame.png`; the host already wrote that file after the window loop
  (`run_activity_windowed`), and nothing asked for it. The step prints the path, byte size and sha256
  under `editor-activity-frame:` and the bytes as base64 between `editor-activity-png:` markers (the
  scheme `editor_render` uses), appends a row to the step summary, and the artifact lists the file. If no
  frame was written it prints `editor-activity-frame: NO FRAME WAS WRITTEN` with the host's own line. The
  name cannot be confused with `editor-layout.png`, the render step's layout-only frame. Pixel-neutral:
  nothing is drawn differently. **Not run:** the Windows window path; this is a workflow and CLI-flag
  change that only CI on Windows exercises. On Linux the flag itself was exercised by the existing
  `--frame-out` code path, not by this workflow step.

## 50. An empty string measured -3.4e38 wide (bundle O0)

Found while writing the test for `layout_gravity` (bundle O): the editor's count TextView, which has
paddingLeft and paddingRight of 16dp, measured 0 wide in the bar, not 32. Printing the pieces showed
`measure_text("")` returning a width of -3.4028235e38.

- **Cause.** Skia's `Paragraph::longest_line()` is the most negative float for an empty paragraph.
  `SkiaRenderer::measure_text` passed it through; a wrap_content TextView computed
  `ceil(width) as i32 + padding`, which saturates to `i32::MIN + padding`, and `resolve_size` then
  returned a width of 0 or less whatever the padding was. Every empty wrap_content text view had this,
  not only the count: it was found there because that is where a number could be checked.
- **Fix.** `measure_text` clamps the width to at least 0 (`longest_line().max(0.0)`). Nothing else.
- **Tested** by `crates/ui/tests/text_empty.rs`: an empty string is exactly 0 wide with and without a
  max width, and keeps a positive height; a one-character string keeps a positive width. The first test
  fails on the unfixed code with `-3.4028235e38`. Written from the meaning of a width, no oracle.
- **What it does to frames (local Linux render, not the Windows editor_render sha).** `render-layout`
  of `res/PG.xml` and `res/bn.xml` at 360x800, density 2: the two images are all white before and after
  and their sha256 did not change (see the report for the values). That is expected: both layouts are
  empty text, and the empty EditText stretches to the viewport (fillViewport) whatever its measured width
  was. The change is pixel-neutral in every frame we can render; it is not shown to be neutral in the
  activity frame, which only Windows produces.
- **Why its own bundle.** Bundle O changes where the bar puts its child. If that bundle also carried this
  measurement fix, a change in the bar could not be told apart from a change in a width.
- **A sentinel is not a measurement.** This one is a different species from the defects around it, which
  all produced a visible failure. Skia uses the most negative float to mean "no ink box". We took the
  number and did arithmetic on it, and `f32` carried it silently into a layout: `ceil()` then `as i32`
  saturated it, and `resolve_size` reported a width of 0. A picture drawn from that would have looked
  right and been wrong, and all of us would have read it as a layout we had not finished. The rule: when
  a library returns a value for a degenerate input, ask what it means before using it, and clamp at the
  boundary where you learned it, which is `measure_text` here, so nothing downstream has to know.

## 51. `layout_gravity` on the action bar's custom view (bundle O)

The editor's custom view (`layout/custom`, one TextView) has `layout_gravity` 0x5 (RIGHT; aapt2 prints
`0x00000005`). It was one of the four attributes the inflater recorded and did not apply (entry 48), and
the bar forced every child to the size of its whole content box, so a wrap_content child could not sit
anywhere but the left. Everything about the app here is a reading of the APK, not a run.

- **Shape of the change.** `View.layout_gravity` (new field) is read from `android:layout_gravity`. The
  bar now measures each child by what it asked for inside the content box (`child_spec` on the child's
  own width and height) instead of forcing EXACTLY, and lays it out by the horizontal bits of its
  gravity: RIGHT (5) flush right in the content box, CENTER_HORIZONTAL (1) centred, anything else at the
  left, as before. A match_parent child still gets the whole box, so the existing bar tests, which put a
  match_parent layout in the bar, pass unchanged.
- **Not done, on purpose.** Vertical placement: the child still sits at the top of the content box (the
  framework centres a custom view vertically by default; that is a second behaviour and comes back as
  its own question). START and END are read as LEFT and RIGHT (their low three bits), with no layout
  direction. Child margins are not applied in the bar. The vertical bits of `layout_gravity` are stored
  and unused.
- **A child that asked for wrap_content is now wrap_content in the bar.** That is a behaviour change for
  every such child, which is why this is its own bundle. It depends on entry 50: with the empty-string
  width bug, an empty wrap_content view measured 0 wide and gravity had nothing to place.
- **Tested** by `crates/ui/tests/bar_gravity.rs` on the aapt2-built `respad` fixture (`bar_right` has the
  editor's own attributes: wrap_content, paddingLeft and paddingRight 16dp, layout_gravity right;
  `bar_center`, `bar_left`). Layout ids come from aapt2's dump of the resource table and the 0x5 from its
  dump of the compiled layout. The positions are worked out from the documented meaning of RIGHT and
  CENTER_HORIZONTAL in a 360px bar at density 1: right is (328, 360), centre is (164, 196), none is
  (0, 32). No Android oracle for where Android puts the view. Checked by mutation: with the RIGHT arm
  reduced to the left edge the right test fails with (0, 32) against (328, 360).
- **What it did to the frame (local Linux, a throwaway probe test that was not shipped, not the Windows
  editor_render sha).** The probe builds the window tree of the pinned editor APK (bar, `res/PG.xml`
  content, 360x800, density 1) with and without the real custom view (`0x7f060000`) in the bar and
  writes the frame. Before this bundle the custom view was laid out at (0, 0, 360, 56); after it is at
  (328, 0, 360, 16): 32 by 16, flush right. The four frames (with and without the custom view, before and
  after) are byte-identical, sha256 `16de303e6a4b014d...`. They are identical because the count text is
  empty until the app sets it, so there is nothing to draw in that box either way. The bar background and
  the white content are the same. So this bundle moves a box and not a pixel; it should not move
  `editor-layout.png` (a bar with no custom view and `PG.xml`), and if the Windows sha differs from
  #47's the cause is not this bundle's layout code.
- **First text.** With an empty document, `wordCountText` makes `"0\n0"`. The box that text will be drawn
  in is now the right box, 32px wide plus the text's own width, at the right end of the bar. The size is
  still the 14px default, not `textAppearanceSmall` (bundle P).
- **Correction (entry 52).** The parenthesis above, that the framework centres a custom view vertically
  by default, was read from `DEFAULT_CUSTOM_GRAVITY` and does not cover a view that declares
  `layout_gravity` itself. The editor's 0x5 carries no vertical bits, and the framework leaves such a
  view at the top of the bar. Entry 52 has the source and the numbers.

## 52. Vertical `layout_gravity` in the action bar (bundle O2)

The vertical half of `layout_gravity` was stored and never read (entry 51). This bundle reads it. The
rule is `ActionBarView.onLayout`'s, read from AOSP `frameworks/base`
(`core/java/com/android/internal/widget/ActionBarView.java`, `refs/heads/main`, read 2026-12-06 and
logged in NOTICE): take `gravity & 0x70` (the vertical mask); if the gravity is exactly `NO_GRAVITY`
(0), treat it as `CENTER_VERTICAL`; `CENTER_VERTICAL` (0x10) centres the child in the content box,
`TOP` (0x30) and `BOTTOM` (0x50) are what they say, and anything else (a gravity that carries only
horizontal bits, such as the editor's 0x5, and `FILL_VERTICAL` 0x70) matches no arm and is placed at
y = 0.

- **The claim this replaces.** The report for bundle O said the framework centres a custom view
  vertically. That came from `DEFAULT_CUSTOM_GRAVITY = Gravity.START | Gravity.CENTER_VERTICAL` and
  `generateDefaultLayoutParams`, and it holds only for a custom view that brings no layout params of
  its own. The editor's view brings one: `WindowDecorActionBar.setCustomView(int)` inflates the layout
  into the action bar's own view group, so the view's params are `ActionBar.LayoutParams` carrying the
  XML's `layout_gravity` = 0x5. `onLayout` masks 0x5 with 0x70, gets 0, matches no arm and leaves
  `ypos` at 0.
- **What that means for the editor.** The framework puts the count view at the TOP of the bar, not the
  middle: two lines of 14px text are 32px in a 56px bar, at y = 0. Bundle O already did that
  (y = pad[1] = 0), so this bundle does not move the editor's view. Centring it would be a deliberate
  deviation from the framework, not a fidelity fix, and that is a separate decision.
- **The framework's arithmetic, kept as it is.** The centred arm computes
  `((paddedBottom - paddedTop) - childHeight) / 2` and does not add `paddedTop` back, so a padded bar
  would centre slightly high. This bar carries no padding. The arithmetic is copied rather than
  corrected because a correction here would be indistinguishable from a bug of ours later.
- **Tested** by `crates/ui/tests/bar_vertical.rs` on four new `respad` layouts: `bar_vcenter`
  (`layout_gravity` center_vertical; the test reads 0x10 from aapt2's dump of the compiled layout),
  `bar_bottom`, `bar_nogravity` (no attribute at all), and `bar_right_two_lines` (the editor's own
  attributes plus `android:text="0&#10;0"`, the two-line text `Editor.wordCountText` formats for an
  empty document, so the box has a height worth placing). At density 1 in a 56px bar: centred empty
  text, 16px tall, is at (20, 36); the editor's two-line case is at (0, 32); bottom is at (40, 56);
  no gravity is at (20, 36), which is the `NO_GRAVITY` arm. `TOP` is not asserted separately: it lands
  where a horizontal-only gravity lands, so no test could tell the two apart. Mutation: with the
  `CENTER_VERTICAL` arm reduced to 0, the centred and the no-gravity tests fail with (0, 16) against
  (20, 36). There is no Android oracle for the positions; they follow from the source named above.
- **What it does to frames.** Nothing for the editor: its child's box is (328, 0, 360, 16) before and
  after (empty text, 16px tall, gravity 0x5 so at the top). Entry 51's four frames therefore stand,
  and the probe was not re-run for this bundle; the pinned test is the evidence that the box did not
  move. The first two-line text still has to come from the app setting it (bundle P gives it a size;
  `wordCountText` gives it the text).
- **What the Windows run found (run #53, this bundle).** `cargo test --all` failed on the Windows job:
  three tests in `crates/ui/tests/bar_vertical.rs` read one pixel off, because one line of 14px text
  measures 16px tall on Linux and 17px on Windows. `center_vertical_centers_the_view_in_the_bar` (:124)
  and `the_editors_own_gravity_leaves_two_lines_at_the_top` (:110) report `left: 17.0, right: 16.0`;
  `bottom_gravity_reaches_the_bottom_and_no_gravity_centers` gets 56 - 17 = 39 where it asserts 40.
  Simulated on Linux by patching `measure_text` to return `height + 1.0`: the same 1 passed, 3 failed,
  the same numbers. So the three failures carry no information beyond "the line is one pixel taller",
  and the third name was found by reproducing the shape rather than by reading a log.
- **The literal was a platform, not a rule.** `text_height()` returns `ceil(p.height())`; the probe
  printed 16.0 and 16.0 was pinned as if it were the definition of a line. It is an observation of one
  platform's Skia wearing a rule's clothes. Neither 16 nor 17 establishes a device's line height.
- **What the font probe showed (local Linux, `crates/ui/tests/font_probe.rs`).** The renderer registers
  the three bundled files with an asset font manager on a `FontCollection::new()`. At 14px, one and two
  lines: "Roboto" (ours), "sans-serif" (not ours) and "NoSuchFamilyAnyAndroidProbe" all measure
  w=8 h=16 and h=32, with `unresolved_glyphs` 0. So a name nothing can match is served silently by
  something, and on this platform the family name selects nothing: the name is inert, and the
  16-versus-17 difference is not a family-name substitution here. The bundled files do carry the
  expected names ("Roboto", "Noto Sans Arabic", "Noto Emoji"), and the platform manager's own list on
  Linux begins with Latin Modern Mono, which is not what the framework asks for. What is not measured:
  the face a paragraph actually resolved to, because skia-safe 0.158 exposes no resolved typeface from
  a `Paragraph`. The same test prints on Windows, and those numbers decide whether the same face is
  measured differently there or a different face is served.
- **Nothing was loosened to make it pass.** No tolerance, and no rewrite to assert only relationships
  while the cause is unknown: a layout that differs per platform would make every future frame
  comparison meaningless, so the red test is worth more than a green one that hides it.
- **Not done, on purpose.** Child margins in the bar (unchanged from entry 51: `topMargin` and
  `bottomMargin` are part of the framework's TOP and BOTTOM arms and are not applied here) and
  `FILL_VERTICAL`. A child taller than the bar gets a negative y rather than being clamped, as the
  framework does; nothing in the editor draws one.


## 53. The host reports a layout pass to `ViewTreeObserver` (bundle V)

The editor's count never arrived: zero `set_text` calls through create, start and resume, on both the
headless and the `--realtime` path. This bundle makes the host report a finished layout pass, which is
the event a device sends, and records what that proved and what it did not.

- **Why `OnGlobalLayoutListener` and not a delayed post.** `crates/cli/src/main.rs`'s `run_activity`
  already advances the virtual clock: on `Pump::WaitUntil(t)` it sets `vm.uptime_ms = t` and pumps
  again, and the realtime branch sleeps to `t` and pumps again. A `postDelayed` Runnable is therefore
  delivered on both paths, and it would have called `set_text`. It never did, so the count is not
  waiting for a clock. The APK's own references (`anyandroid api-usage --filter`, pinned APK sha256
  `343d17e1...`) name exactly two registration paths: `EditText.addTextChangedListener(TextWatcher)`
  and `EditText.postDelayed(Runnable, long)`, plus `EditText.getViewTreeObserver()` and
  `ViewTreeObserver.addOnGlobalLayoutListener(OnGlobalLayoutListener)`. `TextWatcher` has three
  methods and `postDelayed` is dead by the paragraph above, which leaves the single-method
  `OnGlobalLayoutListener` as the only registration a lambda can implement. **What would falsify it:**
  a listener that runs and a count that does not change.
- **What was built.** One observer per view tree: `View.getViewTreeObserver()` walks the handle chain
  to the root and returns that root's observer from a static map, so two views in one tree share a
  list. `ViewTreeObserver.dispatchOnGlobalLayout()` runs the listeners over a copy (so a listener may
  remove itself mid-dispatch) and returns how many ran; `dispatchAll()` does that for every tree. The
  host reports a pass by comparing a new `UiBridge::layout_generation` counter, bumped by
  `UiState::relayout`, with the value it last saw, before and after each pump, at most four passes per
  pump; a run that hits the bound says so instead of spinning. Each report prints the pass number, how
  many listeners ran, the count view's text before and after, and whether it changed.
- **Tested** by `tests/widget/WidgetTest.java` (expected text in `crates/vm/tests/widget.rs`, written
  from the documented contract): two listeners in one tree are dispatched, a listener that removes
  itself during dispatch is tolerated and does not run on the next pass (`dispatch-1=2 ran=a`,
  `dispatch-2=1 ran=a`), and `getViewTreeObserver()` returns the same observer for the same tree.
- **What the editor run showed, and it is the falsification.** On the pinned APK, local Linux: the run
  reaches `global layout: pass=2 listeners=1 count_text=Some("") -> Some("") changed=no`, and the
  listener's class, printed once by a throwaway line since removed, was
  `org.billthefarmer.editor.Editor$$ExternalSyntheticLambda13`. So the app does register a global
  layout listener and the host now runs it, and the count still does not appear: that listener is not
  the count path, or it returns before setting text. The canary expectation for this bundle (non-white
  above 20160, the two frame hashes diverging) is therefore NOT met, and the next step is the DEX
  decoder reading `Editor.onCreate` around the lambda, not another hypothesis.
- **One member added that the app does not call.** `removeOnGlobalLayoutListener` is part of the
  dispatch contract this bundle implements (a listener must be able to remove itself, which the
  framework allows), and it is exercised by the widget test; the app never calls it. It is listed in
  `compat/tracker.json` like any other implemented member, so the coverage figure moves by one for a
  reason recorded here rather than quietly.


## 54. What sets the editor's count, read from the DEX (bundle W)

`scripts/dev/dex-calls.py` (new, a development tool, not runtime code) parses a DEX and prints, for a
method, the methods its instruction array invokes, and with `--callers` every method that invokes a
given signature. It walks each method's own instruction array from its `code_item`, so the scan cannot
run past that method, and it validates every index it reports against `method_ids_size`; it does not
follow virtual dispatch. Everything below is a reading of the pinned APK, not a run.

- **The mapping.** `Editor.onCreate` creates `Editor$$ExternalSyntheticLambda32` and passes it to
  `EditText.postDelayed(Runnable, long)`. That class's `run()` calls `lambda$onCreate$0`, whose body
  calls `Editor.wordCountText()` and nothing else, and `wordCountText()` is one of the two methods in
  `Editor` that call `TextView.setText(CharSequence)`. So the count is set by a **delayed post**, not
  by the global layout listener.
- **What the listener we now fire actually is.** `Editor$$ExternalSyntheticLambda13`, the one listener
  bundle V ran, is a different lambda; it is not in the `lambda$onCreate` family and it does not reach
  `wordCountText`. That is why bundle V's dispatch ran one listener and changed no text.
- **The wall this exposes.** A throwaway print in `View.postDelayed` and in
  `MessageQueue.pollDue` (both since removed, boot DEX back to sha256 `98f2e8eb...`) showed the whole
  editor run makes **no** `postDelayed` call at all, and `pollDue` runs once, at `now=0`, against an
  empty queue. So `onCreate` does not reach the post on our path: the call sits behind a branch we do
  not take, or an earlier call in `onCreate` returns a value that changes the path. The next reading is
  `onCreate`'s control flow around that instruction, which needs a decoder that follows branches, not
  this one.


## 55. `--trace`: what the run actually calls, and the divergence it found (bundle X)

`run-activity --trace` prints one line per call the app makes, with the value we returned, up to a
stated bound. It is a development instrument, off by default, and it changes nothing about the run. The
line is `trace: <callee signature> -> <returned value or void>`; the bound is 50,000 calls, announced
once when it is reached, and only calls made from the app's own dex are traced - a call the boot dex
makes is the framework's own work and would spend the budget before `onCreate`.

- **Why it exists.** The static read (`scripts/dev/dex-calls.py`, entry 54) says which branches exist.
  It cannot say which one the run took. Diffing the run's call sequence against `onCreate`'s static
  sequence makes the divergence visible, and the value returned on the line before it is the finding.
- **The divergence.** The editor run's trace matches `onCreate`'s static sequence up to `setListeners`
  and `getIntent`, then diverges at the intent's action switch: `getData()` returns 0 (null), two
  `String.hashCode` calls return `3121519614` - which is `-1173447682` read unsigned, the correct
  hashCode of `android.intent.action.MAIN` - and `String.equals` returns 1, so the app takes the arm
  that opens the default file (`getExternalStorageDirectory`, `getDefaultFile`, `Uri.fromFile`,
  `getPath`, `File.exists` -> 0, `getLastPathSegment`, `setTitle`, `setSubtitle`, `defaultFile`).
  `EditText.postDelayed` never appears in the run at all.
- **What that means, and what it does not.** The delayed post that calls `wordCountText` is in a
  different arm of that switch from the one a launcher's ACTION_MAIN intent takes. So the count may not
  be set on a device at launch either, and the expectation that the bar shows `"0\n0"` on the first
  screen is now open rather than established: entry 48 recorded what `wordCountText` formats, not that
  it runs on a plain launch. The next reading is which arm holds the post, and whether a device would
  take it, before any further drawing work.
- **Not established.** The trace does not name the caller (the interpreter reports the callee and the
  value, not the calling frame), so the sequence is read by position against the static list rather
  than by call graph.


## 56. On a launcher launch the editor's count is never set (bundle Y)

Two witnesses, read not run: the pinned APK's bytecode (entries 54 and 55) and the app's published
source. Both are readings; neither is a device.

- **The arm.** `Editor.onCreate` switches on `intent.getAction()`. `ACTION_MAIN` does one thing: if
  `savedInstanceState` is null it calls `lastFile()` or `defaultFile()` and breaks. It posts nothing.
  The word count is posted from `afterTextChanged` inside the `TextWatcher` that `setListeners`
  installs: `textView.removeCallbacks(updateWordCount); textView.postDelayed(updateWordCount,
  UPDATE_DELAY)`. `updateWordCount` is `() -> wordCountText()`, which is the lambda the bytecode names
  `lambda$onCreate$0` and wraps as `Editor$$ExternalSyntheticLambda32`.
- **So the count is set only after a text change**, never on a plain launch. Our run's empty count is
  what a device shows with an empty document and no edit: entry 48 recorded what `wordCountText`
  formats and never established that it runs on launch. It does not.
- **What this means for the milestone witness.** "The app draws its own screen" cannot be witnessed by
  the count appearing at launch, because on a device it does not appear. The witness has to be an
  input the app answers: either a delivered text change (the app then computes and sets the count and
  draws the typed character in the content region) or a launch through the app's own VIEW or EDIT
  intent with a file (the app reads the file, then draws its text and a real count). Both are inputs a
  user would produce; neither invents app state.
- **Provenance.** The published source was read at
  `raw.githubusercontent.com/billthefarmer/editor/master/src/main/java/org/billthefarmer/editor/Editor.java`
  (GPL-3.0), recorded in NOTICE. Its `build.gradle` says `versionName "1.98"`, `versionCode 198`, the
  same version as the pinned APK, so the two witnesses are of the same build; where they ever
  disagree the bytecode wins. On this question they agree: the trace shows the MAIN arm taking the
  `defaultFile()` path and no `postDelayed` call, which is exactly what the source says that arm does.
- **One thing the source settles that the bytecode left open.** The static call list's `postDelayed`
  in `onCreate` is the `OPEN_NEW` arm's (`newFile()` then `postDelayed(() -> editClicked(null), ...)`),
  not the count's, which is why it is unreachable for a launcher intent.


## 57. The font probe printed nothing anyone could read (bundle Z)

`crates/ui/tests/font_probe.rs` exists to answer a platform question by printing: which family each
bundled file carries, which families the platform's font manager offers, and what four different family
requests measure. It asserts only that a height is positive, so it passes on both platforms by design.
`cargo test` captures a passing test's stdout and shows it only for a failing test, so runs #55 and #56
went green on that row and the block never appeared in either job log: the probe's evidence existed in
the process and not in the record, and the Windows answer we were waiting for did not exist.

- **Fix.** Both jobs now run the probe a second time with its output uncaptured:
  `cargo test -p anyandroid-ui --test font_probe -- --nocapture`, and on the Windows job the same with
  `--target x86_64-pc-windows-msvc`. A reader of either run page sees a step named "Font probe (output
  uncaptured, it is the evidence)" whose log carries the whole block: three bundled files with the
  family name each says it carries, the platform font manager's first twelve families, and eight
  measurement lines (four family requests x one and two lines) with width, height and unresolved
  glyphs. The step is blocking, so a probe that stops measuring fails the job rather than passing
  quietly.
- **Why this is the same defect as entry 36's family.** A check ran, in a configuration whose result
  nobody could see, and was then read as if it had reported. The rule is in
  `docs/WORKING_RULES.md` as its fifth instance: a probe whose output is captured has produced no
  evidence, and the run being green makes it look as though it did.


## 58. Two checks that could not report (bundle AA1)

Two tools in this repository were unable to say what happened, and both were shipped that way.

- **`scripts/java-lib-test.sh` reported a crashed interpreter as a missing file.** The comparison ran
  inside `if [ $vm_status = 0 ] && diff ... >"$work/$name/diff"`, so when the VM exited non-zero the
  diff file was never written; the next line read it anyway and the script died with
  `line 93: .../diff: No such file or directory`. A Java-library test that stopped the interpreter was
  therefore reported as a missing file, and nothing in the log named the test or the error. Fix: the
  diff is computed first (`diff ... || true`) and the exit status is read after it; a non-zero VM exit
  prints `FAIL <name> (the VM run exited N; what it printed is below)` followed by the VM's own stderr
  and its partial output, and the summary records the same sentence. Verified by running it: a
  deliberately broken test that formats with `%f` (the JVM runs it, this project's formatter throws)
  produced that message and the VM's own error line, and the test was then deleted.
- **`scripts/dev/dex-calls.py`, shipped in bundle Y, could not run at all.** The `strings_in()` branch
  went in with the wrong indentation, so the module died with `IndentationError` at line 173 on every
  invocation, and line 126 read `self.string(i + 1 and units[i + 1])`. Both are fixed, and the literals
  are reachable as their own mode, `--strings <Lpkg/Class;>`, listed in the docstring. Verified by
  running all three modes against the pinned APK: `--callers 'String;->format'` names the two call
  sites, `--strings Lorg/billthefarmer/editor/Editor;` prints 287 lines, and the plain mode lists a
  class's methods.
- **Why this is one bundle.** Same defect in two files: a check whose own output does not say what
  happened. It is the family entries 36 and 57 record, fixed here at the source rather than written up.
  It goes first because `java-lib-test.sh` is the evidence path for every Java-library test in every
  bundle after it, and a harness that cannot report a failure makes that evidence unverifiable.

## 60. A key event through the app's own dispatch path (bundle AA)

What was added: `android.view.KeyEvent` (an action, a key code and one character);
`View.dispatchKeyEvent`, `onKeyDown`, `onKeyUp`, `isFocused`, `requestFocus`; `EditText.onKeyDown`,
which appends the character to its own Editable so the app's own TextWatcher fires;
`ViewHost.focus`/`dispatchKey`/`isFocused`/`requestFocus`; the UI trait's `first_of_kind`;
`ActivityHost::type_character`; a printed line in the pump when a delivered message changes the count
view's text; and `--key CODE` on both the headless and the windowed run.

- **One level lower than a device, and said so.** The event goes to the root view's
  `dispatchKeyEvent`, not through a window or a ViewRootImpl, because this host has no window-level
  dispatcher; the host also sets focus itself, because there is no window to do it. There is no key
  queue and no IME: this is one synthesised character, and it proves nothing about a real keyboard or
  a soft keyboard.
- **The wait.** The app's own `UPDATE_DELAY` is 128 ms (published source line 383). The headless pump
  does not sleep: it jumps the virtual clock to the post's due time, so the post the app schedules
  while typing is delivered in the same run. The windowed run's clock advances with the platform loop.
- **What the run shows, on Linux.** `run-activity --key 65` on the pinned APK, exit 0:
  `key: typed 65 into handle 4 consumed=true count_text=Some("") -> Some("")`, then
  `count: a delivered post set the count text Some("") -> Some("1\n1")`, then a layout pass whose
  count text is `Some("1\n1")`. With `--trace` the order is the app's own: the TextWatcher
  (`lambda$setListeners$6`) calls `EditText.removeCallbacks` then `postDelayed(Runnable, J)`; the pump
  delivers it; the calls are `getText`, `Pattern.matcher`, `Matcher.find` twice, `Locale.getDefault`,
  `Integer.valueOf` twice, `EditText.length()I -> 1`, `String.format(Locale, String, Object[])`,
  `TextView.setText`, then `wordCountText()V` and `lambda$onCreate$0`. Nothing in the host writes into
  the Editable: the only write is the key path, and the count text is the app's own output.
- **The negative control.** The same binary without `--key`: exit 0, one layout pass, count text
  `Some("") -> Some("")`, and the trace has no `postDelayed`, no `wordCountText` and no count line. The
  text is therefore attributable to the key.
- **Frames: pending a run.** `run-activity --window` refuses on Linux ("windows are only implemented on
  Windows"), so no frame, non-white count or hash was measured here. The CI step named "Editor key
  delivery (frames: Windows only)" runs the same command twice, with and without `--key`, prints both
  hashes, both non-white counts and both count texts whether or not they differ, and is blocking on
  both jobs; only the Windows job's rows measure a frame. The harness asserts nothing about the string
  it expects: the pass condition is the app's own count text being non-empty, and the canary is that
  the two frames differ.
- **Not earned.** The milestone sentence is not written here. What is established is that the app's own
  text reaches its own editor in answer to a key, on Linux. The frame is pending a run, and the
  sentence is written when a run shows it.
- **Entry 48's premise** ("0\n0" in the bar on launch) was a premise, not an observation; entry 56
  records the correction and why a launcher intent can never reach the count.
- **No widget fixture for this seam.** The editor run itself exercises it end to end, and a widget
  fixture would duplicate that through a stub host; if the seam later needs a narrower test, it should
  be written then, with the fixture regenerated in the same bundle.

## 61. The frame run #63 measured, and the sentence it does not earn (bundle AB)

**Correction: the attribution in this entry is wrong.** The 45 pixels are below the bar, not inside it.
Entry 63 records what run #64 measured and why this entry's arithmetic was applied to the wrong frame.
The rest of this entry stands as it was taken, including the sentence it declines to earn.

The approved sentence for what the Windows runner now shows, verbatim:

> On Windows, the app's own count text, computed by its own code from its own editor's contents, is
> drawn in the app's own bar in answer to a delivered key; the app's own editor has not yet drawn a
> character of its own.

**The numbers, from run #63 (`1a36ee6`).** Keyed row: exit 0, `key: typed 65 into handle 4
consumed=true count_text=Some("") -> Some("")`, then `count: a delivered post set the count text
Some("") -> Some("1\n1")`, then a later layout pass whose count text is `Some("1\n1")` and
`changed=no`; frame 360x749, 20205 of 269640 pixels not white, 3077 bytes, sha256 `5488e8cd…`,
WM_PAINT 2, blits 2. Control row (same binary, no `--key`): exit 0, no key line, no count line,
count text `Some("") -> Some("")`; 20160 non-white, 2733 bytes, sha256 `5689d91c…`, WM_PAINT 1,
blits 1. The step's canary reports the two frames differ, PASS on both jobs. The lifecycle canary
frames (`editor-activity-frame.png`, `editor-layout.png`) are untouched on #61, #62 and #63, so the
change lives only in the keyed run inside the new step. The Linux job prints the same key and count
lines headless, so the text path is not a Windows accident; only the frame is Windows.

**Where the 45 extra pixels are, and what that is worth.** 20160 is exactly 360 x 56, the window's
56px bar strip, and the control frame's 20160 is unchanged from the launch frame, so the keyed row's
45 extra pixels are app-chosen text inside the bar. That attribution is arithmetic from the two
whole-frame counts, not a band measurement, and the arithmetic alone cannot rule out a few pixels
below the bar being offset by a few fewer in it.

**The band split, which is what this bundle adds.** `scripts/dev/frame-bands.py` decodes the frame
PNG the run wrote (standard library only, because the CI runner has no Pillow), and prints the
non-white count per band with the boundaries named: `bar rows 0..55 (y < 56)`, `content rows 56..748
(y >= 56)`, and `total bar + content`, so the three can be checked against the run's own whole-frame
number without opening the image. When the content band is non-empty it also prints that band's
bounding box, which is how one glyph in the top-left of the editor would be recognised as one glyph.
`scripts/editor-key-delivery.sh --window` now prints those lines for both rows and a closing line
naming the keyed row's content-band count against the control's. The counter is measured before it is
believed: `--self-test` builds a synthetic 40x20 frame with 3 bar pixels and 2 content pixels through
five different PNG row filters and requires 3 + 2 = 5 and a content box of x 2..3, y 7..7, and the
same frame written by a different encoder (Pillow) decodes to the same split. The numbers the bands
print for the real frames are not in this entry: they are printed by the first run that carries this
bundle, and they are recorded when that run is read. Until then this entry claims only the arithmetic
above.

**The face.** The two digits are not our bundled Roboto. Run #60 measured all four family requests
resolving to the same width and height as an impossible family name, on both platforms, so the family
list selects nothing and the paragraph draws with the platform's default face. The 45 pixels are
therefore app-chosen text in a face we did not choose.

**The input path.** One synthesised `KeyEvent` through the app's own `dispatchKeyEvent`, delivered by
the host's own pump; there is no key queue, no window-level dispatcher and no IME. Nothing here says
anything about a real keyboard or a soft keyboard.

**Not earned.** The milestone sentence does not move, and it is the word "editor" that keeps it where
it is: the glyphs this run added are in the bar. What the run establishes is real and is the sentence
at the top of this entry. What would move the sentence is a frame whose content band is non-zero in
the shape of the typed character, which is the measurement this bundle adds.

**Entry 60's "Frames: pending a run"** is answered by run #63 and this entry; it is left as written
rather than edited, because a decision entry records what was known when it was taken.

## 62. The API tracker's count was wrong twice, for two different reasons (bundle AC)

What was added: the class hierarchy is read from the signature list instead of thrown away, and a member
now resolves through it; `scripts/api-tracker-test.py` pins every header and member shape found so far;
`compat/api-resolution.txt` is generated by `--update` so the count can be reviewed rather than trusted;
one linux CI step runs the fixtures.

**The rule, and it is upward only.** A member counts as covered when the API declares it on the class our
shim declares it on, or on an ancestor of that class in the signature list, following the signature
list's own `extends` and `implements`. The resolution never runs downward: our shim declaring a member on
a class does not cover an API member the SDK declares on a descendant of that class, because a call on
the descendant is a different implementation and our declaration is not it. A member in that position is
counted nowhere and named in its own category.

**Defect one: annotated class headers, with no fixture (210 -> 289).** The header regex allowed only
modifiers before `class`, and current.txt writes annotated headers as `@UiContext public class Activity
extends ...`, so every annotated class's members were charged to whichever class had matched last
(`invalidateOptionsMenu` came out under `android.app.ActionBar.OnMenuVisibilityListener`, and
`TextView.length/0`, which is what `EditText#length` resolves to, under `android.widget.TextSwitcher`:
both checked by running the old and new header regexes over the same signature list). The regex was written against plain headers; the signature list has annotated ones, and
neither the tool nor any fixture covered that shape, so it was wrong for as long as the file has carried
annotations.

**Defect two: a matching rule that ignored the hierarchy (289 -> 321).** I chased `EditText#length/0`
and `EditText#onKeyDown/2` reading "not in api" and told main it was probably a third header shape. It
was not. `android.widget.EditText` declares neither member: `length()` is `TextView`'s and `onKeyDown()`
is `View`'s, while our shim declares both on `EditText`, which is where the editor's calls land. The
tool was matching by exact class and the parser was discarding `extends`/`implements`, so a member our
shim declares on a subclass could never match. That mis-diagnosis is recorded here because the next
person will otherwise read the first explanation in the log and believe it.

**The negative case found a real member, and it works at run time.** With the rule in place, exactly one
member falls in the descendant category: `android.content.Context#getMenuInflater/0`, which the API
declares on `android.app.Activity`, a descendant of `Context`. "Counted nowhere" is true of the API's
shape and false of the shim's behaviour, so the category has three states rather than one, and the state
is established from the source rather than reasoned from Android's semantics:
`crates/vm/src/vm.rs`'s `resolve_named` walks the receiver's class and its superclasses (up to 64 links)
and then their interfaces, and our own chain is `Activity extends ContextThemeWrapper extends
ContextWrapper extends Context`, so a call on an `Activity` receiver finds our `Context` declaration.
That member is named "reachable by dispatch, declared on an ancestor of the API's declaring class" and
kept out of the 321 either way. The other two states are named too: "dispatch not established" when our
hierarchy does not contain the API's declaring class, and "declared on a descendant and not reachable by
dispatch", which is the one that would be a real gap. The count has no member in either of those today,
and the fixtures pin all three states.

**The fixtures.** `scripts/api-tracker-test.py` drives the parsers with a synthetic signature list and a
synthetic shim tree, and the test prints how many it ran: `api-tracker-test: 24 cases passed`, which is
the number quoted here and not a number typed here. The cases are: plain, annotated,
annotated-with-arguments, enum and interface
headers (each pinning that a member below a header is charged to that header and not to the one before
it), enum constants as fields, arity with commas inside generics and arrays, the shim-side reading of
implemented, throwing and `stored, not called` members, and the matching axis: a member on the class, on
an ancestor through `extends`, on an ancestor through `implements`, the reported chain for each, the
negative case, and the category name. The two inheritance cases and the category case failed before the
rule landed, which is what makes them tests. The upward-only guard passes trivially before the rule
lands and is meaningful only after it, which the case itself says.
The fixtures are synthetic rather than excerpts of current.txt on purpose: a fixture that tracks the
real file stops exercising a shape as soon as the file changes, and these exist to pin shapes.

**The listing.** `compat/api-resolution.txt`, written by `--update`, prints every resolved member, the
forty that resolved through an ancestor with the path between our class and the declaring class (Bundle
to BaseBundle, EditText to TextView and View, ScrollView and HorizontalScrollView to FrameLayout,
ViewGroup and View, SeekBar to ProgressBar, Activity to ContextWrapper, ViewGroup to View), a count
grouped by the class that declares the API member, the descendant category, and the throwing stubs that
resolve nowhere. The forty are all superclass-to-subclass paths within the same family; nothing resolved
to an unrelated class.

**The numbers, and what they are worth.** The figure was wrong at three of the four numbers it has worn,
for two distinct causes. 200 as shipped and 210 as the figure this fix started from both carried the
annotated-header defect; what moved the figure from 200 to 210 is not recorded anywhere I could find, so
it is not claimed here. 289 is the hierarchy defect, in a tool whose header parser was by then correct. 321 is the first figure that has
been through both fixes: 321 implemented members of 49780, across 37 classes with any implemented member
of 3275, at 0.645%. Every one of those numbers was quoted somewhere. Any coverage number quoted before
this entry is a floor of unknown depth, not a measurement, and each wrong one looked as plausible as the
right one does now.

**What this does not prove.** That the real signature list has no further shape. The fixtures pin what
has been found; the only check on the real file is running the tool against it, and the four numbers in
sequence are the evidence that it can still surprise us. And the fixtures are exercised on linux only:
the CI step runs on the linux job and there is no windows copy, on purpose, because the tool is
standard-library Python and a windows step would mostly test whether `python3` resolves on that runner.
So the tracker's path handling on Windows is untested, and nothing today would catch a difference there:
neither job runs the tracker itself, only the fixtures, on linux. A path that broke on Windows would be
found by whoever next ran the tool there, not by CI, and would show up as a crash rather than as a wrong
number.

## 63. Entry 61's attribution was wrong: the 45 pixels are below the bar (bundle AD)

**What entry 61 claimed.** That the 45 extra non-white pixels in the keyed frame are the two glyphs of the
app's count text inside the 56px bar, and that the content band measured zero. The reasoning was
arithmetic: 20160 is exactly 360 x 56, so the bar strip accounts for the control frame's pixels and the
keyed frame's 45 extra must be inside it.

**What run #64 measured (`a9d0dc5`, the windows job, the band lines added by bundle AB).** Keyed row: bar
rows 0..55 = 20160 non-white, content rows 56..748 = 45 non-white, total 20205, content bounding box
x 0..8, y 59..68 (9x10). Control row: bar 20160, content 0, "content bounding box: none, the content band
is pure white". So every pixel that changed is below row 56, in a 9x10 box at the top left of the content
region, and the bar band is identical in both rows.

**Why the arithmetic was wrong.** 20160 = 360 x 56 describes the control frame's own pixels: it says the
bar strip is fully non-white and the content region fully white there. It says nothing about where the
keyed frame's extra 45 pixels were, and I read it as if it did. The error is mine, not the tool's: the
tool printed whole-frame counts, the band split was added by the same bundle, and it reversed the
attribution on its first run. Two figures in this chain were produced by hand where a tool could have
printed them, and both were wrong while looking plausible: the case count in entry 62, written as
"twenty cases" when `scripts/api-tracker-test.py` printed 24, and the attribution in entry 61 corrected
here. The rule from here on: any number or ordinal in an entry is either printed by a tool or countable
by the reader from what the entry names.

**What run #64 does not establish, stated as a claim to test rather than a fact.** First, that the 9x10
box is the typed character. Its shape argues for a glyph and against a caret, which would be a vertical
line, but shape is not a measurement. Second, whether the app's count text is drawn in the bar at all.
The bar band is saturated at 20160 in both rows, so a light-on-dark glyph in the bar would *reduce* that
count and it does not; and by the same reading, a non-white count over a saturated band can never say
whether a glyph is there, because the band has no white pixels to lose. Neither point is asserted here.

**The instrument this bundle adds, and what each part can show.** `scripts/dev/frame-diff.py` compares two
frames and censuses colours; `scripts/editor-frame-bands.sh` runs three windowed rows of the same binary
and APK, `--key 65`, `--key 66` and the control, and prints for each row the non-white count per band, the
content bounding box and a colour census of the bar band, then the pixel difference between rows inside
each band. Two keys in one run cannot be delivered - the CLI carries a single `--key` - so the second
character is the discriminator: if the content box moves or changes shape between the two keyed rows, the
box is the character.
What each measurement can show, said in the script's own output so a reader meets it before the numbers:
the per-band non-white count says where non-white pixels are, not what colour they are, and a band with no
white pixels cannot register a glyph of any colour; the pixel difference between two rows says whether
those two frames differ in that band, and a zero in the bar band means the two rows drew the same pixels
there; the colour census says which colours are present and how many pixels each covers, so a flat band
and a band with a mark are distinguishable, and it does not say which colour is text; the bounding box
says where and how big, and whether it is the typed character is argued from the two keyed rows differing
from each other, not from the box alone.
Both tools have a `--self-test` that builds frames with a known answer and checks the measurement, because
a measurement whose failure mode is "prints something plausible" has to be measured itself first.

**The keyed frames are now retrievable, which they were not before.** Until this bundle,
`scripts/editor-key-delivery.sh` wrote `target/editor/frame-key.png` and `frame-nokey.png`, printed their
path, size, sha256 and band lines, and left the bytes on the runner. So every pixel claim about the keyed
frame was a claim about numbers printed by a step, not about an image anyone could look at, and a question
about the glyph cost a fresh run to answer. The script now prints each frame as a base64 block in the step
log, with the row named above the block and the file's sha256 beside it, and checks the round trip itself
by decoding what it printed and hashing it: a block that decodes to anything other than the file's own
hash is reported as a failed round trip and must not be read as a frame. Both frames are also added to the
`windows-evidence` artifact, together with the three frames the band rows write.
The artifact is kept for 90 days by the repository setting and no step can extend that, so it is a
convenience and this entry is the record. For that reason the two frame hashes are here: the keyed frame
printed sha256 `5488e8cda4fb2541e029342b4f2c2e59710f027e4671b44bafefd1032dab97d2` (3077 bytes) and the
control `5689d91c559e7325c097571ba833fca01f9af053fbcf3152c6bf8140e7b37921` (2733 bytes) on run #63, and
run #64 printed the same numbers, so a later reader can tell whether a re-run frame is the same image
without an artifact that will be gone.

**A measurement step took the evidence with it.** In run #66 this step sat ahead of the evidence steps and
its instrument's self-test tried to create `/tmp/frame-bands-self-test.png`; Windows has no `/tmp`, the step
failed, and the steps behind it - the editor's own layout in a window, window creation and lifecycle,
synthetic mouse messages, the click reaching a Java listener, the frame readback, the screenshot - never
ran, so the cost of the defect was the evidence rather than the measurement. That is the same shape as the
rest of this chain: a check whose failure mode removes other evidence. The step is now last in the job,
after the artifact upload, and both self-tests create and remove a temporary directory instead of assuming
a path. Entry 62 named "the tracker's path handling on Windows is untested" as a gap, and the next script
to trip over that gap was a different one in the same job, which is what a named gap is worth when nobody
acts on it.

**Three states for the milestone sentence.** Measured, on Windows: the app's own code computes its count
text from its own editor's contents in answer to a delivered key, and the keyed frame differs from the
control's only below the bar, in a 9x10 box at the top left of the editor's region. Not measured: that the
box is the typed character rather than a caret or a mark; whether the count text is drawn in the bar at
all; whether a real input path (an IME, a keyboard queue) works; and whether the glyph is our bundled
Roboto or a platform face. What would settle each: the second character row for the box; the bar-band
difference and colour census for the bar's text; the font instrument for the face; and a delivered text
change from something other than a synthesised key for the input path. The milestone sentence does not
move in this entry.

## 64. The milestone sentence, earned by two characters (bundle AF)

The sentence, approved and recorded verbatim:

> On Windows, the app's own launcher activity draws its own window and its own action bar, the app's own
> count text is drawn in that bar, and the app's own editor draws the character typed into it, and the
> activity completes its full lifecycle. What a device shows that we do not yet: the count text in the
> theme's light colour rather than black; a caret after the character; and the app's own bundled face
> rather than the platform default.

**The measurement that earned it, from run #67 (`b69684b`).** Three windowed rows of the same binary and
APK, and the pixel differences between them, split by band:

- keyA (`--key 65`) against the control: bar 50 pixels differ, bounding box x 337..340, y 3..29 (4x27);
  content 45 differ, box x 0..8, y 59..68 (9x10).
- keyB (`--key 66`) against the control: bar 50 differ, same box; content 50 differ, box x 1..7, y 59..68
  (7x10).
- keyA against keyB: bar 0 pixels differ; content 64 differ, box x 0..8, y 59..68.

**Why that is the character and not a caret or a mark.** Two different characters put different ink in the
same place - a 9x10 box for A, a 7x10 box for B - and differ from each other by 64 pixels. A caret would be
a vertical line in the same place for both, and a fixed mark would not change with the key. The bar is
identical between the two keyed rows (0 pixels differ) because the count text is "1\n1" in both, which is
what a count of one word on one line would be; it differs from the control by 50 pixels in a 4x27 box at
the right end, inside the 16dp right padding, which is two lines of one digit.

**What the sentence's three "not yet" items mean, and one caveat recorded here rather than in it.** The
count text's colour: our inflater hands the paint a literal black and nothing resolves `textAppearance`
(entry 65). The caret: nothing in our view code draws one - `crates/ui/src/view.rs` says the hint, the input
type and the caret are fields the shim keeps and nothing draws yet. Whether a device would show a caret
after the character depends on whether the app's `EditText` has focus, which this run does not establish:
the host sets focus itself before delivering a key, and that is the host's choice, not the app's. The face:
the family list selects nothing on either platform, so the glyph is drawn with the platform's default face
and not the app's bundled Roboto (entry 61's font finding).

**What this entry does not claim.** That a user can type: the input path is one synthesised `KeyEvent`
through the app's own dispatch, with no IME and no key queue. That the first screen is complete: the editor
shows the character and nothing else the app would draw around it.

## 65. The count text is black because our inflater says so (bundle AF)

**The numbers, and where they came from.** The keyed frame of run #66, decoded from the base64 block that
step printed (sha256 `5488e8cda4fb2541e029342b4f2c2e59710f027e4671b44bafefd1032dab97d2`, 3077 bytes,
matching the hash printed beside the block): the bar band is filled with (33,33,33) on 20110 pixels, and the
remaining 50 are (0,0,0) x20, (27,27,27) x18 and (30,30,30) x2 - the app's own count text, drawn in black
with near-black antialiasing, on a dark bar, with no white pixel anywhere in the band. The content band has
45 pixels in x 0..8, y 59..68: (0,0,0) x10 and grey antialiasing. The control frame (2733 bytes) has the
same bar fill on all 20160 pixels and an empty content band.
Those numbers did not come from the step's own census, because the step threw its per-row output away: the
row function echoed its report to stdout and the caller captured it in `$(...)`, so bands, boxes and census
were discarded and only the difference section reached the log. The fix is the convention the sibling script
already used - report to stderr, exit status alone to stdout - and with it each row prints its band counts,
its bounding box and a colour census for both bands before any difference is computed.

**Why the text is black, established from the source.** `crates/ui/src/inflate.rs` lines 139-142: the
inflater reads `android:textColor` from the layout and otherwise uses the literal `0xFF000000`. The count
TextView in the app's layout declares `textAppearance`, `layout_gravity`, `paddingLeft` and `paddingRight`,
and no `textColor`, so it takes the literal. Nothing in the tree resolves `textAppearance`: a
case-insensitive search over `crates/` and `tests/java-lib/` finds that word only in this file. So the
value a device would use never enters our code at all, and this is not a case of resolving it wrongly.

**Why the light value cannot be measured from this APK.** `anyandroid theme` on the pinned APK prints the
app's chain as `AppDarkTheme -> AppDarkBaseTheme`, and `AppDarkBaseTheme` declares one attribute and has
parent `0x01030224`, which the tool reports as "not in this APK (a framework style)". The attributes that
carry the text colour - the framework's `TextAppearance.Small` style and the `textColorPrimary` /
`textColorSecondary` it points at - therefore live in framework-res, which this repository does not have.
So the colour a device shows cannot be read out of the app's resources, and it is not asserted here: what is
established is that a device's action bar supplies its custom view with a light text appearance through the
bar's own themed context, and that our shim has no such chain.

**What would settle it, and the decision it needs.** Either a pinned framework-res oracle for the same tag
the signature list comes from, which makes the value a measurement and serves every later framework default,
or a documented value named in the code and here with its source and labelled documented-not-measured. The
choice between the dark theme's primary and secondary text colour is visible in the pixels and is not
settleable from the sources in this repository, so it is not made here. The census above is the instrument
that proves the change either way: same rows, same bands, colours before and after.

**The rule this entry keeps.** The non-white count could never have answered this question, and two readings
of it were wrong before the census existed: entry 61's attribution, and the reading that a saturated dark bar
meant the text was not drawn at all. A glyph that is not white changes no non-white count, in either
direction. A colour question needs a colour measurement.

**Forward pointer.** The paragraph above, that nothing in the tree resolves `textAppearance`, describes the
tree as this entry found it. Bundle AF resolves it: entry 66 is the change, and the sentence is left as it
was written rather than rewritten after the fact.

## 66. The count text's colour, resolved through the theme (bundle AF)

**What changed.** `crates/ui/src/inflate.rs` now resolves `android:textAppearance` on a text view: the
attribute names a style, the style's `textColor` item is read, and a `?attr` in either place is followed
through the activity's theme. The order is the device's: the view's own `android:textColor` wins, then the
style's colour, then the literal `0xFF000000` the inflater already used. Nothing else in the frame moves;
the resolved colour is the only pixel difference this bundle should make.

**Where the theme comes from.** `app_theme_id` in `crates/cli/src/theme.rs` reads the manifest and
answers the activity's own `android:theme` when it declares one, the application's otherwise. The
windowed run passes the launched activity's name, converted from the dex descriptor the command line
takes (`Lorg/billthefarmer/editor/Editor;` becomes `org.billthefarmer.editor.Editor`, the form the
manifest uses), so an activity that declares its own theme is drawn with it; `render-layout` passes no
name, because that path names a layout and not a class, and there the application's theme is the only
one that applies. This app declares no theme on its launcher activity, so both readings give
`AppDarkTheme`. The window's state carries that id, and the inflater builds the chain with `ResTable::style_chain`, the walk `anyandroid theme` already
prints, then reads one item with `ResTable::style_item`. The `?attr` hops follow the rule
`Resources.Theme.dereference` already follows on the Java side of the bridge: eight hops at most, and a chain
that loops answers nothing. The chain walk and the item lookup are existing primitives. The hop loop is the
one thing written twice, in Rust, because the inflater runs on the Rust side of the bridge and the VM's
`Theme` object is not reachable from there. That duplication is deliberate and is named here rather than
hidden.

**The chain the source actually gives, and one correction.** `android.R.style.Theme_Material` (0x01030224,
the parent of `AppDarkBaseTheme`, read from the android-14 signature list) gives `textAppearanceSmall` the
style `TextAppearance.Material.Small`, and that style's `textColor` item names `textColorTertiary`, not
`textColorSecondary`:

    <item name="textColor">?attr/textColorTertiary</item>

`TextAppearance.Small` in `values/styles.xml`, the Holo-era style, is the one that names `?textColorSecondary`,
and `Theme.Material` does not use it: its own `textAppearanceSmall` item points at the Material style. So the
answer for this app is tertiary, and it comes from the source rather than from either of our guesses.
`Theme.Material` then gives `textColorTertiary` the colour `@color/secondary_text_material_dark`, whose
enabled state is `@color/secondary_text_default_material_dark`, defined as `#b3ffffff`: 70% white, with no
alpha multiplication on the enabled branch.

**Where the value lives.** One place, `crates/ui/src/theme.rs`: the attribute ids, the style id and the
colour as constants, two functions with one entry per hop, and one source string per entry. The inflater
prints those strings, so a frame's colour can be traced to the file it was read from, and every line says
"documented, not measured".

**The oracle, as its own named item.** A pinned framework-res APK for android-14, installed as a second
resource table beside the app's (the shape entry 13 already names as `--framework-res`), turns every
documented value into a measured one and settles the whole chain past 0x01030224 at once: this colour, the
bar's `colorPrimary`, `actionBarSize`, and any other framework default the shim writes down. Until that
table exists the label stays, and this entry is the reason it is a label rather than a measurement.

**What is not applied, and says so.** Taking the colour out of a style is not applying the style.
`TextAppearance.Material.Small` also sets `textSize` to 14sp, which is the inflater's own default, so the ink
box does not move; the report names that item as not applied instead of leaving `textAppearance` looking
fully honoured. The style sets nothing else.

**What the tests prove.** `crates/ui/tests/text_appearance.rs`, written from the docs: an `?attr` on the
view, a style the theme names, an `?attr` inside it, and the documented colour at the end; the view's own
colour winning when it has one; an appearance this repository has not written down reporting that it
resolved nothing; and the literal surviving when there is no appearance at all. They do not prove a device
draws that colour. The Windows run's census is the only measurement of that.

**A local reading, not a run.** On Linux, `anyandroid render-layout target/editor-198.apk res/bn.xml` prints
the whole chain and ends at 0xb3ffffff, and the editor's own layout `res/PG.xml` prints no appearance line at
all, because its EditText declares no `textAppearance`. So the editor's black-on-white glyph does not change
in this bundle, and a device would show it black for the same reason.

## 67. The count text is drawn in the theme's colour (bundle AG, run #68)

**Before, from #67 (bundle AE).** The bar band held (33,33,33) on 20110 pixels and 50 more: (0,0,0) x20,
(27,27,27) x18 and (30,30,30) x2. Those 50 differ from the control frame in a 4x27 box at x 337..340,
y 3..29: the app's own count text, black on a dark bar. The keyed frame is 3077 bytes, sha256
`5488e8cda4fb2541e029342b4f2c2e59710f027e4671b44bafefd1032dab97d2`; the control frame is 2733 bytes,
sha256 `5689d91c559e7325c097571ba833fca01f9af053fbcf3152c6bf8140e7b37921`.

**After, from #68 (bundle AF1).** The same band now holds (33,33,33) on 20110 pixels, (188,188,188) x20,
(116,116,116) x18, and twelve pixels spread over six two-pixel antialiasing tones: nine distinct colours
where there were four. The same 20-pixel core and the same 18-pixel ring, in the same box, and still 50
pixels differing from the control in x 337..340, y 3..29. The keyed frame is 3087 bytes, sha256
`79fd259ca9e0c6f0b1d21af863e68dd80ee2a0c8bc77797e08af9d133cbe36af`; the control frame is 2733 bytes,
sha256 `5689d91c...`, byte-identical to #67's. So the two runs differ in the count text's colour and agree
in its geometry, and nothing outside that box moved at all.

**Why that is the chain running rather than a pasted grey.** 0xB3 is 179 of 255, so the documented colour
is white at 0.70196 alpha. Over the bar's 33: 0.70196 x 255 + 0.29804 x 33 = 188.8, and the core pixels
are 188. A hand-picked composite would have landed on whatever number someone typed; this one is the
documented value put through the alpha blend, and the ring at 116 is the same edge at partial coverage.

**Provenance of each side.** #67's numbers were decoded from that run's printed base64 blocks and checked
against the hashes printed beside them. #68's are from the frames that run printed, which the repository
agent attached, and both hashes were checked again here.

**What this does not settle.** The colour is documented, not measured (entry 66). This frame is evidence
that the chain ran and that the value reached the pixels; it is not evidence that #b3ffffff is the value a
device uses. If a pinned framework-res oracle later says otherwise, the frame changes again and entry 68's
sentence changes with it.

## 68. The milestone sentence moves: the colour clause is satisfied (bundle AG)

Entry 64's sentence listed three things a device shows that we did not. The first was the count text in the
theme's light colour rather than black, and run #68 draws it at (188,188,188) on the (33,33,33) bar
(entry 67). The clause leaves the sentence rather than being deleted quietly, and entry 64 keeps the old
sentence exactly as it was approved, because what was true at #67 is worth more than a tidy file.

The sentence now reads, verbatim:

> On Windows, the app's own launcher activity draws its own window and its own action bar, the app's own
> count text is drawn in that bar, and the app's own editor draws the character typed into it, and the
> activity completes its full lifecycle. What a device shows that we do not yet: a caret after the
> character; and the app's editor text in the monospace face the app asks for, which we draw in Roboto.

**The third clause was corrected in this same bundle, and why.** As first written here it said "the app's
own bundled face rather than the platform default", carried over from entry 64. Entry 69 landed in the same
bundle and contradicts it: the face the renderer draws is the Roboto this project bundles, chosen by the
family list, not the platform's default. A sentence and an entry in one bundle may not disagree, so the
clause was settled from the APK rather than from memory, and the APK says this:

- It ships no font at all: `unzip -l` on the pinned APK lists no `.ttf`, `.otf` or `.ttc`, and no
  `assets/` entry of any kind. There is no app-bundled face to draw.
- It loads no face from anywhere: its dex references `android.graphics.Typeface` four times, and none of
  them is `createFromAsset`. The members it does use are `DEFAULT`, `MONOSPACE`, `SERIF`,
  `create(String, int)` and `EditText.setTypeface(Typeface)`, so every face it asks for is the platform's,
  named by family: the dex carries the literals "monospace" and "serif".
- Its own editor layout asks for monospace: `res/PG.xml` line 27 carries `android:typeface` (0x01010096) =
  3, which is `Typeface.MONOSPACE`, and no `fontFamily`. Our inflater records that attribute and does not
  apply it ("recorded, not applied: no monospace font is bundled"), so the editor's character is drawn in
  Roboto.

So the device half of the clause is the editor's text, not the count text: for the count text a device draws
the platform's default sans, which on Android is Roboto, and we draw Roboto too, from our own file - the
family matches and only the build of the file differs. The gap a person would see is the editor asking for
monospace and getting Roboto.

**The caveat that travels with the move.** The colour is documented, not measured: #b3ffffff read from
AOSP's android-14.0.0_r1 resource files (entry 66). If a pinned framework-res oracle later shows a
different value, this clause comes back with the corrected colour rather than the old black one.

## 69. The three red rows are a metrics table, not a face (bundle AG)

The three `bar_vertical` rows that are red on Windows only: line height 17.0 against 16.0 twice, and
(39.0,56.0) against (40.0,56.0). The hypothesis was that the family list selects nothing, so the platform's
default face is measured instead. The hypothesis is false, and this bundle changes no product code.

**The family list selects a face.** Measured on Linux through the same `FontCollection` the renderer builds,
in the shipped configuration (asset font manager only), at 14px, one line:

- family ["Roboto"]: width 8, height 16
- family ["Noto Sans Arabic"]: width 9, height 30
- family ["Noto Emoji"]: width 18, height 16
- family ["NoSuchFamilyAnyAndroidProbe"]: width 8, height 16

A different requested family gives a different measurement, so selection works. Entry 52's identical numbers
were not "nothing was selected": every request ends at Roboto's metrics, and an impossible name falls back
to Roboto, which is the first family, so it measures like Roboto by construction rather than by accident.

**The cause, from the font file.** `assets/fonts/Roboto.ttf` is a variable font (it carries `fvar`, `gvar`,
`avar` and `HVAR`; `scripts/fetch-fonts.sh` downloads `Roboto[wdth,wght].ttf`), unitsPerEm 2048, and its
two metric tables disagree at 14px:

- hhea ascent 1900, descent -500, lineGap 0: (1900 + 500) / 2048 x 14 = 16.4062
- OS/2 usWinAscent 1946, usWinDescent 512: (1946 + 512) / 2048 x 14 = 16.8027
- OS/2 typo metrics: 14.6973, and `fsSelection` is 0x0040, so `USE_TYPO_METRICS` is not set

A line height comes from the face's metrics, and which table a backend reports is the backend's choice:
FreeType reports hhea and DirectWrite reports the OS/2 Windows metrics unless the font asks for the typo
ones. 16.4062 rounds to 16, the Linux measurement; 16.8027 rounds to 17, the Windows one. The same file,
measured through two backends.

**The number that ties it, and what it is not.** Entry 52's Windows probe measured 17 for the impossible
family name as well as for Roboto. Our own file's Windows metrics give 16.8027, and a platform default face
need not be 17 at 14px, so the reading consistent with both numbers is that both requests landed on our
Roboto and the metric table is the Windows one. That is an inference from two measurements and one table,
not a measurement of which face the paragraph resolved to: skia-safe 0.158 exposes no resolved typeface
from a `Paragraph`, which entry 52 already recorded.

**What would make the two agree, and why it is not in this bundle.** Either pin the metric source in the
renderer (compute the line height from hhea and set it explicitly, so no backend's choice reaches a
layout), or ship a static Roboto whose tables agree. Both change how text is measured, which is a product
decision and not a test fix. The expectation of 16.0 is not wrong on its own terms: it asserts a rounding
of a table the platform picks. It is left failing for a decision rather than turned green.

## 70. The line height comes from the face's own `hhea` table, pinned in the renderer (bundle AH)

Entry 69 left two routes to make Linux and Windows agree on the line height. The decision was the first
one: compute the line height from the face's `hhea` metrics and set it explicitly, so no backend's choice of
table reaches a layout. This bundle does that. The other route, shipping a static Roboto whose tables agree,
is not taken.

**Why the pinning is the right route.** The number then comes from one table we name, in the font file we
ship, on every platform by construction. It also keeps the tests right for the reason they were written: the
expectation of 16.0 at 14px is the number the documented chain points at, FreeType's `hhea` rule applied
to this font, rather than a value the test chose, so 16.0 becomes correct because the behaviour changed,
and no expectation was touched.

**Where the hhea reading comes from, in a source that can be read.** FreeType decides a face's vertical
metrics in `src/sfnt/sfobjs.c`, under the comment "Computing the ascender/descender/height is tricky"
(freetype master, commit f5e0fe1e18c4 of 2026-12-02, file fetched 2026-12-06, md5
21abdb8a31eefe490cf3ed5b99738583). Its own summary of the rule: if the `OS/2` table exists and `fsSelection`
bit 7 (`USE_TYPO_METRICS`) is set, trust the font and use the `sTypo*` metrics; otherwise use the `hhea`
table's metrics. The test it applies is `face->os2.version != 0xFFFFU && face->os2.fsSelection & 128`, and
the bundled Roboto's `fsSelection` is 0x0040, so bit 7 is clear and the `hhea` branch is the one taken.
Android's text stack reaches that code: the AOSP copy of Skia carries `src/ports/SkFontHost_FreeType.cpp`
(fetched 2026-12-06), the FreeType port.

What that chain does not include is a trace of Skia's own paragraph code down to the field it reads. The
claim "a device measures `hhea` for this font" is therefore documented and consistent, not measured against
an Android device. The measurement that does exist is our own Linux run, and it tells the two tables apart:
at 20px `hhea` gives 23.4375, which rounds to 23, and the `OS/2` win metrics 24.0039, which rounds to 24,
and the renderer measured 23; at 30px `hhea` gives 35.1562 and the win metrics 36.0059, and it measured 35.
So this build's text path reports `hhea`, which is the table the pin now names.

**What the change is.** `crates/ui/src/skia.rs` reads `head` and `hhea` from each bundled font's own bytes
when it loads it, keeps `ascent`, `descent` and `lineGap` in em units per family, and for a paragraph whose
every non-whitespace character the requested face covers sets an explicit height through Skia's
`heightOverride`: `round((ascent + descent + lineGap) x size)` divided by the size. For Roboto at 14px that
is `round(16.4062) = 16`, and the same table gives the number at every other size.

**Only a single-face paragraph is pinned, and the measurement is why.** With two faces on the line the
pinned height does not hold: Skia scales each run's ascent and descent to the pinned height by that run's
own metrics, so the line takes the largest ascent plus the largest descent, not the pinned sum. Measured at
14px through the renderer, with one pinned height of 30 for both runs, `"Hello مرحبا"` came out 34, against
30 from the stack's own metrics before the change. A rule that pinned every paragraph would have grown every
mixed-script line that way, so the pin applies only when the requested face covers every character, and a
line that carries a fallback face keeps the text stack's metrics. For the bundled Noto Sans Arabic the two
tables agree at 14px in any case (29.5680 from `hhea`, 30.366 from the win metrics, both rounding to 30), so
the case left unsettled is not where the Linux and Windows numbers differ.

**What the pin does to the numbers on Linux, measured.** Heights are unchanged at every size tried, which is
the point: 13px 15, 14px 16, 16px 19, 20px 23, 30px 35 for one line, before and after. Two lines at 14px
stay 32. The baseline inside the line box moves, because Skia scales ascent and descent to the pinned
height: at 13px it was 12.060547 and is now 11.875, at 14px 12.988281 to 12.666667, at 16px 14.84375 to
15.041666, at 20px 18.554688 to 18.208332, at 30px 27.832031 to 27.708334. The glyph raster does not move
with it: `"12 characters"` at 14px drew 451 ink pixels in the box (5,6,88,16) before the change and 451 in
the same box after, so the count text in the bar is the same pixels it was.

**The test.** `crates/ui/tests/line_height.rs` reads `assets/fonts/Roboto.ttf` itself, works out both the
`hhea` line height and the `OS/2` win one, asserts the two disagree at 14px and at 20px before it asserts
anything, and then asserts the measurement is the `hhea` one. Its expected numbers are written from the
tables, not from a device. Mutation-checked by making the renderer read the win metrics instead: 14px then
measures 17 and two of the three rows fail. The third row asserts that a paragraph carrying a fallback face
is not pinned to Roboto's height.

**What this does not settle.** A paragraph with a fallback face on the line still takes whatever metrics the
text stack reports, so it can still differ between Linux and Windows: the pin covers the faces we name, not
the platform's. And whether a device measures `hhea` here is documented, not measured on a device.

## 71. One number on both platforms, and the bar moved by one row (bundle AI)

Run #70 (4f83d13 on 1ba8851) is the first run in which both jobs are green. All eleven Windows rows pass,
including `cargo test --all`, which had been the only red row for three runs, and the re-raise step behind
it passes too. The three `bar_vertical` rows that entry 69 left red now measure 16.0 twice and (40,56),
because the line height is read from the face's `hhea` table instead of being whatever table the backend
reports (entry 70).

**The frames, counted on the decoded PNGs.** The keyed frame is 3087 bytes, sha256
21108bbe2d35a46e1869059e2cef9651911ba9938520243ecbc08ecb07af03c6. The control is 2733 bytes, sha256
5689d91c559e7325c097571ba833fca01f9af053fbcf3152c6bf8140e7b37921, byte-identical to the copies runs #68 and
#69 produced, so the change reached nothing that frame draws.

The bar band holds (33,33,33) at 20110 pixels, (188,188,188) at 20 and (116,116,116) at 18, the rest in
antialiasing tones across nine distinct colours: the count text is still light, and its core and ring are
the same 20 and 18 pixels run #68 counted. The content band holds 45 non-white pixels in x 0..8, y 59..68,
identical to #68, and the two keyed rows still differ by 64 pixels there and by none in the bar. The keyed
frame differs from the control in 50 pixels, in x 337..340, y 3..28.

**The one thing that moved, and why.** The bar's ink now occupies rows 3..12 and 19..28; in #68 it occupied
rows 3..12 and 20..29. The first line of the count text did not move at all, and the second line moved up
exactly one row, because the distance between the two lines went from 17 to 16. That is the pinned height
arriving on Windows, where the line box had been 17. Nothing else in either band changed: the same colours,
the same pixel counts, the same content box, and the same 64 between the two keys.

**What the change did to behaviour.** The line height is the same number on both platforms by construction,
because it is read from the font file's own `hhea` table and handed to the layout rather than taken from
whichever table the backend reports. The height on Linux is unchanged at every size tried, 13px 15, 14px 16,
16px 19, 20px 23, 30px 35, because Linux was already reading `hhea`. The bar's line box is one pixel shorter
on Windows, from 17 to 16, and that pixel is the whole of the frame difference above.

**Entry 70's outstanding measurement, closed.** Entry 70 said the frames were expected to be unchanged on
Linux and to move by a pixel or two inside the bar on Windows, with the content band and the count text's
colour required to stay put. Run #70 shows exactly that, and it is the measurement entry 70 named as
outstanding.

**What is still open**, and only as the milestone sentence already puts it: a caret after the character, and
the editor's text in the monospace face the app asks for, which we draw in Roboto. Neither is this
milestone's subject, and M6 is not approved.

## 72. The editor has focus, so it draws a caret (bundle AJ)

The milestone sentence's second gap: a device shows a caret after the character and we drew none. The
first thing to establish was the one entry 61 left open, whether the editor has focus in our run at all,
because focus is what decides whether a device would draw a caret there.

**The editor has focus.** The host focuses the editor before it delivers a key
(`crates/vm/src/host.rs`, `type_character`: it calls `Landroid/view/ViewHost;focus` with the EditText's
handle before `dispatchKey`, and says in a comment that a window gives the editor focus first). The host's
view tree now records that focus as well, and every keyed run prints it: `focus: handle N focused=true`.
So a device would draw a caret after the character, and the gap was ours.

**Where a device puts it, from the framework.** AOSP `android-14.0.0_r1` `core/java/android/widget/Editor.java`,
`updateCursorPosition()`: the caret's line is `layout.getLineForOffset(offset)`, its top and bottom are
`getLineTop(line)` and `getLineBottom(line, false)`, its x is `layout.getPrimaryHorizontal(offset)`, and its
width is the cursor drawable's intrinsic width. `core/res/res/values/themes_material.xml` gives Theme.Material
`textCursorDrawable` as `@drawable/text_cursor_material`, and that drawable is a 2dp rectangle inside a 2dp
inset. It blinks: `BLINK` is 500 and the cursor is shown while `showCursorDelta % (2 * BLINK) < BLINK`, so
500ms on and 500ms off.

**What we draw.** In the EditText's draw path, when the view is focused: a 2dp-wide bar, inset 2dp from the
line's box on every side, starting at the pen position after the text, in the view's own text colour. The pen
position is new on the renderer seam: `caret_offset` answers the advance after the text from the paragraph's
own boxes (`RectWidthStyle::Max`), which is Android's `getPrimaryHorizontal` and not the ink width
`measure_text` reports.

**What a still frame does not show.** A device's caret blinks and ours does not: we draw it on in every
frame, because the host has no clock that a draw depends on and a frame is a still. The entry says so rather
than implying a frame settles it. Also not modelled: a selection (there is one caret and it sits at the end
of the text), `setCursorVisible(false)`, and a caret in a focused TextView, which this shim only draws for
EditText.

**Measured, on the draw path.** The editor as the app inflates it (EditText, monospace, 14px) with the
character "A": unfocused, 52 ink pixels in the box (0,3)-(7,13); focused, 94 ink pixels, and the extra 42
are a solid bar in x 10..12, y 2..15. Those numbers follow from the geometry above: the advance of "A" in
the monospace face is 8.4px, so the bar starts at 10.4 and covers columns 10 to 12, and the line is 18px
tall, so with a 2dp inset it runs from row 2 to row 15. `crates/ui/tests/caret.rs` asserts the bar's edges
against the pen position and the line box, and that the ink it adds is exactly its own rectangle. Mutation
checked by setting the inset to 0: the geometry row fails and the unfocused row still passes.

**The control frame, settled by measurement.** Entry 71 left open why the control frame was byte-identical
across runs #68, #69 and #70 while the keyed frame moved. It draws no count text at all: counted on the
decoded PNG, its bar band, y 0..55 across the full 360px width, is 20160 pixels of (33,33,33) and not one
pixel of any other colour, and
the only non-bar rows in the top 60 are 56..59, the content background. The keyed frame's bar ink is only in
x 337..340 and only on rows 3..12 and 19..28, its two count lines 10 rows each with tops at 3 and 19, 16
apart (at #68 the second line's top was 20). So the control had nothing for an inter-line change to move.

**What is still open.** The frame measurement of the caret, keyed against control, is the CI run's: the box
and the pixel count it adds, and nothing else in either frame moving. This entry records the local
measurement and the geometry it comes from.

## 73. The editor draws in a monospace face we bundle (bundle AJ)

The milestone sentence's third gap: the app asks for a monospace face and we drew Roboto. This closes it
for the value the app actually sets.

**What the app asks for.** `res/PG.xml` line 27 carries `android:typeface(0x01010096)=3` on the editor,
which is `Typeface.MONOSPACE`. Our inflater recorded it and reported it as not applied, because no
monospace face was bundled (entry 24). It is applied now: `face_for_typeface(3)` answers the monospace face,
1 and 2 stay recorded only, and the inflater's report for the editor's EditText reads
`did not apply EditText (line 27): inputType` with typeface no longer in it (printed by a run of the CLI on
the pinned APK).

**What a device resolves that to, documented.** AOSP `android-14.0.0_r1` `data/fonts/fonts.xml` lines
241-243: the family `monospace` is `DroidSansMono.ttf`, weight 400, normal style. We do not ship that file
and this entry does not claim we match it.

**What we draw.** Roboto Mono, from google/fonts at the commit `scripts/fetch-fonts.sh` already pins,
sha256 66a80e79d17e4c7cabd162e2916578a4cc08fd19eef6e2a643305eae9c567b2b, its provenance and the licence
strings from its own name table in NOTICE, its licence text in `assets/fonts/OFL-RobotoMono.txt`. It is
registered as the family `Roboto Mono` and put first in the monospace family list, with the existing three
faces behind it as fallbacks. Its `hhea` is 2146/-555/0 per 2048 units, so the pinned line height at 14px is
`round(18.4639) = 18`.

**Measured, through the renderer.** The same string in the editor before and after:

- the advance of `"A"` at 14px: 9.13 in the default face, 8.40 in the monospace face
- its ink width: 10 against 9; its line height: 16 against 18
- `"iiii"` against `"WWWW"` at 14px: 13.62 and 49.68 in the default face, 33.61 and 33.61 in the
  monospace one, which is what makes it a monospace face rather than a different font

`crates/ui/tests/monospace.rs` asserts the typeface mapping, that an impossible family name falls back to
Roboto's 16 while the monospace face gives 18 (so 18 is our own file answering and not a fallback), and the
equal-advance property. Mutation checked by pointing the monospace list at Roboto: the height row and the
advance row fail and the mapping row still passes. The ink box in the content band is the CI frame's
measurement, not this one: the local evidence is the renderer's numbers above.

**What this does not settle.** `TextView.setTypeface` still stores the typeface without drawing it, so the
app's own typeface menu would not change the face it draws; only the layout attribute is applied. A device
draws Droid Sans Mono and we draw Roboto Mono, so the glyphs and the advance differ from a device's even
though both are monospaced. Sans and serif have no bundled face.

## 74. Entry 71's numbers are what the tests assert, not what a log printed (bundle AJ)

A correction to the record, in the shape entry 69 corrected entry 52's reasoning. Entry 71 said the three
`bar_vertical` rows "now measure 16.0 twice and (40,56)". Run #71 (ce33662 on 4f83d13) printed no measured
value for them: its tests step lists four test names with ok and no numbers, the Summary step's only related
row is "cargo test --all success", and a grep of that step's whole log for 16.0, 17.0, 39.0 and 40.0 returns
nothing. libtest captures a passing test's output, and those tests print nothing when they pass.

So that sentence states the values the three tests assert and now pass, not a number a log printed. The
equality between the measurement and the assertion is what the green row establishes, and that is the whole
of it. The next stage makes the measurement printed, so a later entry can quote it from a log rather than
from an assertion.

What run #71 does prove, and it is worth having: it carried entry 71 (commit ce33662 on 4f83d13) and both
frames came back byte-identical to run #70's, printed with "round trip ok" against their own hashes. A
docs-only bundle moved nothing, which is what a change of record with no product change should do.

## 75. The boot DEX was stale, so the editor was never focused and no line said so (bundle AJ2)

Run #72 (2b32f02 on ce33662) was red on both jobs. The Linux failure and the missing caret in the
keyed frame are one defect with one cause.

**What failed.** Linux step 13, `bash scripts/build-boot-dex.sh --check`: "boot dex is STALE: run
scripts/build-boot-dex.sh (rebuilt copy saved to target/boot-dex-rebuilt.hex; rebuilt 146148 bytes,
checked-in 146100 bytes)". AJ added `tests/java-lib/src/android/view/ViewHost.java`, and the boot DEX
ships inside the binary as `anyandroid_vm::BUILTIN_BOOT_DEX`, so the binary run #72 built carried the
Java from before AJ. The list of checks kept for the bundle did not include this one; every row that
was run came back green.

**What the stale DEX did.** The pre-AJ `ViewHost` has no `focus(I)I`. `crates/vm/src/host.rs`,
`type_character`, called `vm.run_static("Landroid/view/ViewHost;", "focus", "(I)I", ...)` and threw the
result away with `let _ =`. The call returned an error, nothing was focused, the print in
`crates/ui/src/bridge.rs` `set_focused` (`focus: handle N focused=true`) never ran, and the keyed frame
drew no caret. Findings 3 and 4 of that run are this one cause.

**Entry 72's claim is withdrawn, and entry 72 stays as written.** It says the host "now records that
focus as well, and every keyed run prints it: `focus: handle N focused=true`". The print existed; the
call never reached it. A statement that a run prints something is a statement about a log, and the log
is what settles it.

**Fixed.** The DEX is rebuilt and checked in: 146148 bytes, 150 classes, sha256
`bb8ca3a6e1f71780dfd0c4f32eba158fbb3f542c495a8aac47e7ad5d95033568`; `--check` now prints "boot dex is
up to date (146148 bytes, sha256 bb8ca3a6...)". The discarded result is printed instead: a call that
works prints a line naming the handle, the focus call and the value it returned, and one that fails prints the
error and says
the editor is not focused, so a focus that does not happen cannot pass for a quiet run again.

**Printed, from the headless keyed row** (`bash scripts/editor-key-delivery.sh`, Linux):

    focus: handle 4 focused=true
    focus: ViewHost.focus(4) returned Some(1)
    key: typed 65 into handle 4 consumed=true count_text=Some("") -> Some("")

The control row, same binary and same APK with no `--key`, prints no focus line at all.

**The gate is a script now.** `scripts/gate.sh` runs the blocking Linux rows in CI's order, the boot
DEX check among them, and README and docs/WORKING_RULES.md say so. A check that lives only in CI is a
check the person cutting the bundle forgets.

**What this does not show.** The caret in the real keyed frame. The frame rows are Windows only
(`--window` refuses elsewhere), so the local keyed row is headless: it shows focus reached the tree, and
`crates/ui/tests/caret.rs` shows the draw path puts a caret on a focused editor, but the keyed frame's
content band is the CI run's measurement.

**The general lesson.** The caret test drives the mock `UiHost` in `crates/vm/tests/widget.rs`, not the
Java path, so it could not have caught this: a test on the mock says nothing about the Java path.

## 76. The glyph's row inside the line comes from our own table (bundle AJ2)

The second run #72 failure: `crates/ui/tests/caret.rs:96`, "the glyph's ink box before the caret is
added: right edge, top, bottom", left (7,4,13) on Windows against right (7,3,13) on Linux. Entry 70
pinned the line's height and left the glyph's place inside that line to the platform.

**Cause.** SkParagraph places the baseline inside a height-overridden line by half-leading around the
ascent and descent its font backend reports, and that backend reads a different table per platform:
FreeType takes `hhea`, the Windows stack takes the `OS/2` win metrics. Roboto Mono's `hhea` is
2146/-555/0 per 2048 units, so at 14px ascent is 14.671, descent 3.795, their sum 18.466, and the
pinned line is round(18.466) = 18. The same half-leading rule gives (18 - 18.466)/2 + 14.671 = 14.438
for the baseline; a backend reading the larger win metrics puts it about a pixel lower, which is the row
the ink box gained on Windows. One number was pinned and the other was left to the platform.

**Fix.** `FaceMetrics::baseline_px` computes that baseline from the face's own `hhea` numbers, and
`paragraph()` returns the shift that moves the drawn baseline onto it. `draw_text`, `draw_text_face`
and the baseline `measure_text` and `measure_text_face` report all add the shift. The expected number in
the test did not move: on Linux the baseline was 14.301371 before and 14.437988 after, and the ink box
is the same (7, 3, 13). What changed is where the number comes from.

**Printed, before it is asserted** (`cargo test -p anyandroid-ui --test caret -- --nocapture`):

    caret: advance=8.4 line_height=18 baseline=14.437988 glyph_ink=52 px box=(7, 3, 13) focused_ink=94 px box=(12, 2, 15)

The test prints that line before its assertions now, so a later entry can quote a log instead of an
assertion, which is the shape entry 74 corrected.

**What this does not settle.** The Windows number is the CI run's to print: the cause here is read from
the two metrics tables and the fix is in the code, and the run is what confirms both platforms now draw
the same row. `crates/ui/tests/monospace.rs` never ran on Windows either, because the suite stopped at
the caret binary; the next run is the first that says whether its rows pass there.

## 77. The caret is in the app's own frame; the glyph's coverage is the scaler's (bundle AJ3)

Run #73 (1fe1d40 on 2b32f02) is red on Windows only. Linux is green, the boot DEX check included, so
finding 1 of run #72 is closed and the stale DEX was the single cause of the rest.

**What the run settles, from the frames.** The keyed frame is 3091 bytes, sha256
`7c4878c93bfb900faccb53455d96f31bfc1c69a61d1f67c92161224d97d21005`, and its content band is 84
non-white pixels in box x 0..12, y 58..71: x 0..7 is the glyph, 42 pixels, and x 10..12 is a solid
three-column bar 14 rows tall, 42 pixels. The control is byte-identical to #70, #71 and #72 (2733
bytes, sha256 `5689d91c559e7325c097571ba833fca01f9af053fbcf3152c6bf8140e7b37921`) and its content band
is empty. The bar band census is identical to #72's: (33,33,33) 20110, (188,188,188) 20, (116,116,116)
18, nine distinct colours, so the count text did not move. The caret is in the app's own frame now,
which is the part of the milestone sentence that entry 72 set out to earn.

**Entry 76 corrected forward.** 76 predicted that pinning the baseline from the face's own `hhea`
would make both platforms draw the glyph on the same row. What the run measured: the baseline is
identical to six decimals (14.437988 on both), the caret's box is identical ((12,2,15) on both), and
the caret adds exactly 42 pixels on both (94 - 52 on Linux, 84 - 42 on Windows). The glyph's rasterized
ink is not identical: 52 pixels in box (0,3,7,13) on Linux against 42 in box (0,4,7,13) on Windows.
76 got the cause of the placement difference right and the prediction about the row wrong.

**Why the layout can agree while the coverage does not.** The layout numbers are ours; the coverage
belongs to the font scaler. The typeface is made from our own bytes (`FontMgr::new_from_data` on the
file `scripts/fetch-fonts.sh` pinned), but the scaler is the font manager the Skia build provides:
FreeType on Linux, the platform's own on Windows. Printed by `crates/ui/tests/caret.rs` on Linux:
`typeface=Roboto Mono hinting=Slight edging=AntiAlias subpixel=true linear_metrics=false
freetype_in_build=true`. On Windows `freetype_in_build` is expected to print false, and that is what
makes identical coverage impossible from this repository's code: the paragraph API exposes no hinting
or edging setter (skia-safe's `TextStyle` has none, and the `Font` a paragraph built is read-only), and
skia-safe's own `FontMgr::custom_empty` documents that it answers `None` on platforms where Skia is not
built with FreeType. Making the rasterizer the same means changing how Skia is built for Windows, and
that build is a pinned prebuilt binary in CI, not something this tree controls.

**What the test asserts now, and it is stronger than what it replaced.** The line height (18), the
advance of "A" (8.4), the baseline (14.437988), the glyph's right edge (7) and its bottom (the row
above the baseline, 13), the caret's box against the pen position and the line box (12,2,15), and the
caret adding exactly its own rectangle, 3 columns by 14 rows = 42 pixels, which holds on both
platforms. The glyph's top row and its ink count are printed and named in the test as the scaler's, not
asserted.

**Not the same defect as entry 71's.** Entry 71 stated a behaviour and printed nothing, so a reader
could not tell an assertion from a measurement, and the fix was to make the number printed. Here the
geometry is asserted on both platforms and only the rasterizer's coverage is left to print, and the
print says which numbers those are.

**The focus line, third time.** Run #73's step 17 printed the key line, the count line, the last count
text, the last error and the log path, so a line saying the handle was focused sat in
`target/editor/key.log` and no reader of the CI log saw it. `scripts/editor-key-delivery.sh` now echoes
every focus line and fails the key row when there is none; the local gate prints "focus lines: 2" and
then both lines. Linux step 24 runs the same script, so from this bundle its log carries them too.
docs/WORKING_RULES.md gains the rule: a line an entry quotes is echoed by the script that writes the
log.

**`crates/ui/tests/monospace.rs` did not run on Windows in #73.** `cargo test` stops at the first
failing test binary, which was measured here by making `caret.rs` fail on purpose: the run ended at
that binary and the next one never started. `caret` sorts before `monospace`, so the monospace rows
have still never run on Windows.

**The gate gained the editor rows**, and it earned them immediately: a binary rebuilt without the
render feature makes the keyed row die in `onCreate` at `setContentView` with "no window is attached",
which reads like a wall in the repository and is a build configuration (docs/WORKING_RULES.md, "A build
configuration is part of the measurement").

**What is still open.** Whether the Windows print says `freetype_in_build=false` and what hinting and
edging it reports; that line is in the next run's log. Whether a build of Skia for Windows with
FreeType is worth having is a decision about the project's CI, not a fix inside this bundle.

## 78. The fallback paragraph is pinned too, from the face that answers (bundle AJ4)

Run #74 (54c7810 on 1fe1d40) failed on Windows at `crates/ui/tests/monospace.rs:45`, "an impossible
family falls back to Roboto, so 18 is our own file answering": left 17.0 against right 16.0. Both
frames came back byte-identical to #73's, the caret binary passed on Windows, and two of the three
monospace rows were green there for the first time.

**Cause.** `pinned_face` took the family the paragraph asked for and returned `None` when it was not one
we bundle, so a paragraph naming a family we do not have was never pinned, and its line height came
from the platform's table after all: FreeType's `hhea` on Linux, the `OS/2` win metrics on Windows, 16
against 17. That is entry 70's defect surviving inside the one path the pin excluded by construction,
and it was not a test problem.

**Fix.** Resolve the face that answers instead of assuming the requested one: the first requested
family when we bundle it, otherwise the first bundled family, which is what the stack falls back to and
what entry 69 measured (an impossible name gives Roboto's numbers). The coverage test is unchanged, so
a line that falls through to a second face is still left to the text stack, and
`crates/ui/tests/line_height.rs` still covers that case. The expected 16 does not move; what changed is
that it is now true on Windows because the behaviour changed.

**Printed, before the assertion** (`cargo test -p anyandroid-ui --test monospace -- --nocapture`):

    monospace: line heights at 14px, bundled=18 default=16 impossible_name=16

**Mutation checked.** With `FaceMetrics::line_height_px` perturbed by +1 the same line prints
`bundled=19 default=17 impossible_name=17`, so the impossible-name paragraph moves with the pin now,
which it could not do before this change.

## 79. The numbers the entries quote are printed by the run (bundle AJ4)

Entry 77 said the Windows typeface line would be in the next run's log. Run #74 showed it was not: the
caret test passed on Windows, libtest captured its output, and the log carried no `caret: typeface=`
line at all. That is the fourth time a claim about a printed line has not been carried by the log
(entry 71's three values, entry 72's focus line, entry 77's expectation, this one), and entry 77 is not
edited: this entry records that its expectation failed and why.

**Fix, the same shape as the font probe's.** Both jobs gain a step that repeats two test targets with
their output uncaptured, after the font probe and before any frame row:

    cargo test -p anyandroid-ui --test caret --test monospace -- --nocapture

(Windows adds `--target x86_64-pc-windows-msvc`.) It runs the same assertions a second time, so a
failure in it is a real failure and not a formatting one, and it prints what the entries quote:

    caret: advance=8.4 line_height=18 baseline=14.437988 glyph_ink=52 px box=(0, 3, 7, 13) focused_ink=94 px box=(0, 2, 12, 15)
    caret: not asserted, they are the scaler's: the glyph's top row and its ink count. Asserted: advance, line height, baseline, the glyph's right edge and bottom, the caret's box, and the caret adding exactly its own rectangle.
    caret: typeface=Roboto Mono hinting=Slight edging=AntiAlias subpixel=true linear_metrics=false freetype_in_build=true
    monospace: line heights at 14px, bundled=18 default=16 impossible_name=16
    monospace: advances, monospace iiii=33.61 WWWW=33.61, default iiii=13.62 WWWW=49.68

Those are the Linux lines from this tree. The Windows lines are the run's, and the one that answers
entry 77's open question is the third: whether `freetype_in_build` prints false there, and what hinting
and edging its stack reports.

**The gate runs the same row**, so the printed numbers are checked before a bundle is cut rather than
only in CI.

## 80. The %fs spike: a measurement of one instruction set, not the start of 6a (bundle AK)

PLAN-M6.md makes this spike the gate before 6a: can a guest that addresses its thread-local storage
through %fs run inside our Windows x64 process, where the host's own thread-local storage goes through
%gs, without either disturbing the other. This entry is the measurement only. No loader, no shim, no
product path: `spike/fsgsbase` is a standalone crate with its own workspace, nothing under `crates/`
reads it, and deleting that directory and `.github/workflows/tls-spike.yml` removes the spike in one
commit.

**Why a child process.** RDFSBASE and WRFSBASE fault with #UD when CR4.FSGSBASE is clear even if the
CPUID bit is set, and user mode cannot read CR4. So the instructions run in a child process, and a fault
arrives as that child's exit code instead of as a run with no output.

**What it prints.** The CPU brand string from CPUID leaves 0x80000002 to 0x80000004; CPUID leaf 7
subleaf 0 EBX with the FSGSBASE bit (bit 0) and the AVX512F bit (bit 16) beside it; then, from the child,
the host's own thread-local value, the %fs base before, the value stored and read back through %fs:[0]
and %fs:[8] after one WRFSBASE, the host's thread-local value during that window on Windows, the base
after the restore, and whether the host's value is unchanged. On Windows it then measures the documented
fallback on a second thread that is suspended for the write: GetThreadContext with CONTEXT_SEGMENTS,
SetThreadContext with SegFs set to 0x1234, GetThreadContext again, each with its return value and last
error.

**A correction to the brief, and it matters.** The instruction said CPUID leaf 7 EBX bit 16 is FSGSBASE.
Bit 16 of EBX is AVX512F; FSGSBASE is bit 0, and bit 16 is the FSGSBASE bit of CR4. Read from the Intel
SDM's page for the instructions, which give the #UD conditions as "if CR4.FSGSBASE[bit 16] = 0" and "if
CPUID.07H.0H:EBX.FSGSBASE[bit 0] = 0" (provenance in NOTICE). The probe prints both bits with their
names, so the log cannot be misread the way the brief was, and the CPUID line is the one to check
against the machine that answers.

**Measured here, Linux, this sandbox** (not the runner, and the entry does not borrow it for Windows):

    cpu: Intel(R) Xeon(R) 6975P-C
    cpuid leaf 7 subleaf 0 ebx=0xf1bf27eb fsgsbase (ebx bit 0)=1 avx512f (ebx bit 16)=1
    child: fs base before: 0x00007fb5cdf42bc0
    child: value read back through fs:[0]: 0x1122334455667788
    child: value read back through fs:[8]: 0x99aabbccddeeff00
    child: fs base after restore: 0x00007fb5cdf42bc0
    child: host tls unchanged: true
    child exit code 0 (0x00000000)

So on this Linux machine the mechanism works end to end, and the host's own storage survives it: on
Linux that storage is %fs itself, and the base is restored before anything reads it again.

**What the entry does not settle, and it is most of the question for a guest.**

- The Windows numbers are the run's. If the runner's CPU or OS does not offer FSGSBASE, the child stops
  at its first RDFSBASE and the parent prints the exit code (0xc000001d for #UD) with the CPUID line
  beside it; that is an answer, not a failure, and this entry is where it gets written down.
- One thread, one instruction window. Whether Windows keeps a thread's %fs base across a context
  switch, an APC, a signal or an exception, and whether a guest base survives the kernel touching the
  thread, is not measured here and is what 6a would have to establish.
- The host's storage is read during the window only on Windows, where it is %gs. On Linux it cannot be
  read inside the window at all, because it is %fs, and that asymmetry is the reason the spike exists.
- Nothing here says how a guest's own threads would each get their own base, or what a syscall that
  reads the TEB does while a guest base is installed.
- The runner is one machine. A green answer says what one Windows build on one CPU does.

## 81. The %fs gate: the instructions execute on the runner, and the documented fallback changes nothing (bundle AL)

The spike from entry 80 ran on the Windows runner, and tls-spike #1 is green on both platforms. These
are the values the run printed. I have no direct access to the CI logs; they are the printed block as
the coordinating agent relayed it, and the entries above say the same about every run's numbers.

- the CPU, from the brand string: AMD EPYC 7763, and `fsgsbase (ebx bit 0)=1`
- the thread's %fs base before the write: 0
- after WRFSBASE to the guest buffer, the object read back `0x1122334455667788` through fs:[0] and
  `0x99aabbccddeeff00` through fs:[8]
- the host's own thread-local, which on Windows is %gs: `0x5a5a5a5a5a5a5a5a` before, during and after
  the window, unchanged
- the %fs base after the restore: 0
- the child exited 0 (0x00000000)

**What that says.** A Windows thread's %fs base is 0 and has nothing there to preserve, so a guest that
takes %fs takes nothing from the host. WRFSBASE executed, the loaded object's own code read and wrote
through %fs, the host's %gs storage was untouched while the guest base was installed, and the base went
back to 0. The question the gate asked is answered yes on this runner: the guest gets %fs, the host
keeps %gs, and neither touches the other.

**The documented fallback is a dead end that looks alive.** GetThreadContext with CONTEXT_SEGMENTS
reports SegFs=0x0053; SetThreadContext with SegFs=0x1234 returns 1, which is success; reading it back
gives 0x0053 again, unchanged. A call that reports success and changes nothing is exactly the shape that
costs a week later, and it is the most useful negative in the block.

**What a fault would have meant.** Had the child stopped at its first RDFSBASE with 0xc000001d, the
answer would have been that 6a cannot give a guest %fs on that Windows build, and 6a's thread-local
design would have to change: a base installed by a route we do not have, or a guest that never uses
%fs. It did not happen, and that is what makes the direction PLAN-M6 already describes the one to take.

**What this does not settle**, and it is what entry 80 listed: one machine and one Windows build; the
runner's CPU is not a user's; CR4.FSGSBASE is the operating system's to set and another Windows version
may set it differently; and whether a thread's %fs base survives a context switch, an APC, an exception
or a syscall is not measured here. ci #76 was green with both frames byte-identical to #75's, so nothing
in the product moved.

## 82. The first increment of 6a: an ELF object loads, runs, and reaches its own thread-local (bundle AL)

`crates/native` is a new workspace member with no dependencies: no Skia, no VM, no product code, and
nothing in the product path calls it. It does four things to an x86_64 ELF shared object — read the
header and the program headers, map the `PT_LOAD` segments, find an exported symbol, and call it — plus
the thread-local block that the call needs. Deleting `crates/native`, `scripts/native-fixture.sh` and
`.github/workflows/native-loader.yml` removes the increment in one commit.

**The object is built, never committed.** `scripts/native-fixture.sh` compiles
`crates/native/tests/fixture/tls_fixture.c` with `cc -shared -fPIC -nostdlib -O2
-ftls-model=initial-exec -Wl,--hash-style=sysv`. The initial-exec model matters: the general-dynamic
model would call `__tls_get_addr`, which is Bionic's business and not this loader's, and the object must
need only the relocations the loader handles. `readelf` on the built object: four `PT_LOAD` segments,
`PT_TLS` at vaddr 0x3f00 with filesz 8 and memsz 8, one relocation, `R_X86_64_TPOFF64` at 0x3ff8
against `tls_slot`, and no PLT and no undefined symbol. The Windows job does not build it — an ELF
object needs a compiler that emits ELF — so the Linux job builds it and hands it over as an artifact.

**Printed by the probe, on Linux, from this tree:**

    native loader probe (docs/DECISIONS.md entry 82)
    host: linux x86_64
    object: target/native-fixture/libtlsfixture.so, 13936 bytes
    elf: class 64, machine x86_64, type 3 (read from the header by the loader)
    load base: 0x7fb58827c000, span 20480 bytes (5 pages)
    pt_load[0]: vaddr 0x0 offset 0x0 filesz 904 memsz 904 prot r-- mapped at 0x7fb58827c000
    pt_load[1]: vaddr 0x1000 offset 0x1000 filesz 51 memsz 51 prot r-x mapped at 0x7fb58827d000
    pt_load[2]: vaddr 0x2000 offset 0x2000 filesz 156 memsz 156 prot r-- mapped at 0x7fb58827e000
    pt_load[3]: vaddr 0x3f00 offset 0x2f00 filesz 280 memsz 280 prot rw- mapped at 0x7fb58827ff00
    pt_tls: vaddr 0x3f00 filesz 8 memsz 8 align 8
    tls block: 0x7fb5882c5008, thread pointer: 0x7fb5882c5010
    relocations: 1 applied (type 18 x1)
    symbol answer: 0x7fb58827d000
    symbol tls_read: 0x7fb58827d010
    symbol tls_write: 0x7fb58827d020
    answer() returned 42
    tls_read() before the write: 0x1111222233334444
    tls_write() returned 0x2222333344445555
    tls_read() after the write: 0x2222333344445555
    host thread-local before: 0x5a5a5a5a5a5a5a5a
    host thread-local after: 0x5a5a5a5a5a5a5a5a
    host thread-local unchanged: true
    fs base restored: 0x7fb588253bc0 -> 0x7fb588253bc0

`0x1111222233334444` is the object's own initial value for `tls_slot`, read by the object's own compiled
code through %fs, which is the point: the TLS half is a compiled access inside a loaded image and not a
hand-written store. The Windows numbers are the run's; this entry does not borrow the Linux ones for
them.

**The defect the increment found, and it is exactly the kind this increment is for.** The first run read
`0x0` from the slot. The relocation had computed the offset as `st_value - align_up(memsz, p_align)`,
which is -8, while the loader had aligned the thread pointer to 16 and so placed the block's data 16
bytes below it: the code read a different slot than the one the loader filled. Fixed by deriving the
block's start from the thread pointer (`data_start = tp - tls_size`, with `tp` 16-byte aligned and
`tls_size` the same number the relocation used), and the printed `tls block: ...5008` with `thread
pointer: ...5010` is that fix.

**The refusals, which are as much of the contract as the successes.** Any relocation other than
`R_X86_64_RELATIVE` and `R_X86_64_TPOFF64` is an error naming its type and offset — so a `GLOB_DAT`,
a `JUMP_SLOT` or anything ARM stops the load rather than being skipped. A non-ELF, a 32-bit object, a
big-endian object, an `ET_REL` file, a machine that is not x86_64, program headers that run past the
file, and a `DT_RELAENT` smaller than 24 bytes are each refused by name; `crates/native/tests/refusals.rs`
covers seven of them. An object with no `DT_HASH` is refused as unsupported: there is no GNU-hash reader.

**What it does not do, and none of it is hidden behind a success.** No imported symbols, so no libc, no
JNI, no Bionic; no PLT, no lazy binding, no `DT_GNU_HASH`; no `init_array` or destructors; one module
only, with no dependency loading; no unmapping, so the mapping lives until the process exits; no
per-thread blocks for a second module; and no `AT_PHDR`-style process setup a real guest would expect.
It maps and calls, which is what this increment was for.

**What the Windows run has to settle.** That the same object maps with `VirtualAlloc`/`VirtualProtect`,
that its TLS block and `WRFSBASE` behave as the spike measured, and that the host's %gs storage is
untouched while the guest base is installed. The probe prints the host thread-local inside the window on
Windows, which is the half Linux cannot print.

## 83. The call carries its argument in the object's convention, not the host's (bundle AM)

The Windows run of the probe printed `tls_write() returned 0x1f8b6ff820`, and `tls_read()` after the
write printed the same number, where the Linux job printed `0x2222333344445555` twice. The thread-local
half was never the defect: both hosts read the object's own initial value `0x1111222233334444` through
%fs, and on both hosts the second read returned the value that had been stored. The defect is the one
call that carries an argument.

**The object's code, from `objdump -d` on the object `scripts/native-fixture.sh` builds in this tree:**

    0000000000001020 <tls_write>:
        1020:   f3 0f 1e fa             endbr64
        1024:   48 8b 15 cd 2f 00 00    mov    0x2fcd(%rip),%rdx        # 3ff8 <tls_slot+0x3ff8>
        102b:   48 89 f8                mov    %rdi,%rax
        102e:   64 48 89 3a             mov    %rdi,%fs:(%rdx)
        1032:   c3                      ret

The argument is read from `%rdi` and the result returned in `%rax`: the x86_64 System V ABI, which is
what a Linux compiler emits and what an Android x86_64 object will use. A Windows host's own convention
(`extern "C"` there) passes the first integer argument in `%rcx`. The probe's pointer was typed
`extern "C" fn(i64) -> i64` on both hosts, so on Windows the caller put `0x2222333344445555` in `%rcx`,
the object read `%rdi`, stored what it found there and returned it. The printed `0x1f8b6ff820` is
whatever the caller happened to leave in `%rdi`: not a base, not a block, nothing the loader computed,
and not stable from run to run. The object is the same on both jobs, and the symbol offsets say so —
`answer`, `tls_read` and `tls_write` land at `+0x1000`, `+0x1010` and `+0x1020` in the Linux block and
in the Windows one.

**Fixed in the crate, not in the probe.** `Image::entry0` and `Image::entry1` return
`unsafe extern "sysv64" fn()` and `unsafe extern "sysv64" fn(i64) -> i64` — the object's convention
under the name Rust gives it on every x86_64 host — and the probe calls only through them. On Linux
`sysv64` is the convention `extern "C"` already names, so the Linux values cannot move, and they did
not: the block below is this bundle's gate run, and every value in it that is not an address is the
one the previous run printed — the same segment sizes, the same `PT_TLS`, the same one relocation of
type 18, the same symbol offsets, the constant 42, `0x1111222233334444` before the write and
`0x2222333344445555` after it, and the host's own thread-local unchanged. On Windows the compiler
marshals. The same call shape compiled for
`x86_64-pc-windows-msvc` with rustc 1.100.1 in isolation
(`rustc --crate-type=lib --target x86_64-pc-windows-msvc --emit=asm`) prints this, with the SEH
directives removed and the repeated `movaps` lines elided where marked:

    call_sysv:
        pushq   %rsi
        pushq   %rdi
        subq    $168, %rsp
        movaps  %xmm15, 144(%rsp)
        ...                       ; xmm14 down to xmm7 saved the same way, 16 bytes apart
        movaps  %xmm6, (%rsp)
        movq    %rdx, %rdi
        callq   *%rcx
        movaps  (%rsp), %xmm6
        ...                       ; xmm7 up to xmm14 restored the same way
        movaps  144(%rsp), %xmm15
        addq    $168, %rsp
        popq    %rdi
        popq    %rsi
        retq

`%rdx` to `%rdi` is the argument crossing. The saves are the other half of the same boundary, and the
half that would have been invisible: `%rdi`, `%rsi` and `%xmm6`-`%xmm15` are non-volatile to a Windows
caller and volatile to a System V callee, so a call that moved only the argument would corrupt the
caller's registers in a way no printed value explains. The same file with the call typed `extern "C"`
prints `movq %rcx, %rax; movq %rdx, %rcx; jmpq *%rax`: the argument in `%rcx`, which is the defect in
three instructions.

**Printed by the probe on Linux, from this bundle's gate run:**

    native loader probe (docs/DECISIONS.md entry 82)
    host: linux x86_64
    object: target/native-fixture/libtlsfixture.so, 13936 bytes
    elf: class 64, machine x86_64, type 3 (read from the header by the loader)
    load base: 0x7fd9adf70000, span 20480 bytes (5 pages)
    pt_load[0]: vaddr 0x0 offset 0x0 filesz 904 memsz 904 prot r-- mapped at 0x7fd9adf70000
    pt_load[1]: vaddr 0x1000 offset 0x1000 filesz 51 memsz 51 prot r-x mapped at 0x7fd9adf71000
    pt_load[2]: vaddr 0x2000 offset 0x2000 filesz 156 memsz 156 prot r-- mapped at 0x7fd9adf72000
    pt_load[3]: vaddr 0x3f00 offset 0x2f00 filesz 280 memsz 280 prot rw- mapped at 0x7fd9adf73f00
    pt_tls: vaddr 0x3f00 filesz 8 memsz 8 align 8
    tls block: 0x7fd9adfb9008, thread pointer: 0x7fd9adfb9010
    relocations: 1 applied (type 18 x1)
    symbol answer: 0x7fd9adf71000
    symbol tls_read: 0x7fd9adf71010
    symbol tls_write: 0x7fd9adf71020
    answer() returned 42
    tls_read() before the write: 0x1111222233334444
    tls_write() returned 0x2222333344445555
    tls_read() after the write: 0x2222333344445555
    host thread-local before: 0x5a5a5a5a5a5a5a5a
    host thread-local after: 0x5a5a5a5a5a5a5a5a
    host thread-local unchanged: true
    fs base: before 0x7fd9adf47bc0, in the window 0x7fd9adfb9010, after restore 0x7fd9adf47bc0
    fs base installed: true, restored: true
    check: answer() returned the object's constant: ok
    check: tls_read() before the write is the object's initial value: ok
    check: tls_write() returned the value it was given: ok
    check: tls_read() after the write is that value: ok
    check: the host thread-local before the window is its initial value: ok
    check: the host thread-local after the window is unchanged: ok
    check: the %fs base in the window is the loader's thread pointer: ok
    check: the %fs base after the restore is the value before the window: ok
    checks: 8 of 8 passed

**The `fs base` line is three values now, because two could not answer.** It printed
`fs base restored: 0x0 -> 0x0` on Windows, which is true and says nothing: a Windows thread's %fs base
is 0 before the window (entry 81) and the restore puts it back to 0, so a before-and-after pair cannot
show that anything happened. The probe reads the base a third time inside the window, after installing
it and before restoring it, and prints a check for each end: the middle value in the block above is the
`thread pointer:` line printed above it, so the install is a measurement and not a claim, and the
`restored:` value is compared with the base the host started with. On Windows the outer two values are
0 and the middle is the thread pointer.

**Which lines each platform prints, and why.** One line is Windows-only: `host thread-local during the
window`. The host's own thread-local is %gs on Windows and %fs on Linux, and on Linux the register the
guest holds is the one the host's own thread-local lives through, so reading it inside the window would
read the guest's block. That is what the window is for, and it is why the probe reads the host value
before and after on Linux instead; on Windows the host's storage is a different register, it can be read
in the window, and the run checks it against the value from before the window. Every other line is
printed by both hosts in the same order: header and host, the object's size, the four `PT_LOAD` rows,
`PT_TLS`, the TLS block and thread pointer, the relocations by type, the three symbol addresses, the
constant, the thread-local read before the write, the write, the read after it, the host thread-local
before and after, the `fs base` values, and the checks. The Windows-only line sits between
`tls_read() after the write` and `host thread-local before`.

**Every value is checked by the run, not read off it.** The probe ends with one `check:` line per value
and a `checks: N of N passed` line, and exits 1 when any check fails, so a host that calls the object
the wrong way fails its own job instead of printing a number a reader has to notice. The two rows the
pre-fix Windows run would have failed are `tls_write() returned the value it was given` and
`tls_read() after the write is that value`; the block above shows both ok on Linux. That is also why the
probe prints no line calling the object the host's own way to show the old defect next to the fix: the
compiler is free to leave the argument in `%rdi` for other reasons, and a line that reads as a pass when
the convention is wrong is worse than no line.

**What the next Windows run must show**, and this entry does not invent its numbers: the write and the read inside
the window both returning `0x2222333344445555`, the Windows-only host
thread-local line equal to `0x5a5a5a5a5a5a5a5a`, the `fs base` line with 0 before and after the window
and the `thread pointer:` value in it, and `checks: 9 of 9 passed` — nine on Windows and eight on Linux,
the ninth being the read inside the window.

**What it does not do.** One integer argument, in the first register. A second argument, a
floating-point argument, a struct argument or a varargs call would each need its own type and the same
reasoning, and the crate has none of them because the object has none. `entry0` and `entry1` also refuse
a symbol whose `st_info` type is not `STT_FUNC`. None of this is a claim about calling a real Android
object: no JNI, no `__tls_get_addr`, no Bionic, no `init_array`, and the call still happens on the
caller's stack with the object mapped where the loader put it.

## 84. Which compiler built the object a block quotes (bundle AN)

Entries 82 and 83 quote a probe block whose object is 13936 bytes, whose span is 20480 bytes over 5
pages, and whose `PT_TLS` sits at vaddr 0x3f00. Both CI runs print an object of 13904 bytes, a span of
16384 bytes over 4 pages, and `PT_TLS` at 0x3ee8. Neither number appears in the other's log, and neither
entry said why: the block is what the local gate printed, the other is what the CI job printed, and they
are the same source with the same flags compiled by different compilers.

- The local gate's compiler, from the fixture row of the run this bundle's block comes from:
  `/usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0`, and its object is
  `target/native-fixture/libtlsfixture.so 13936 bytes sha256
  0a39fe0f65b205d460cb64a645d34c805facde389aad0f8d0617088b98ad456c`.
- CI's compiler is `ubuntu-latest`'s default `cc`. Its version is in no log this repository has kept, so
  this entry does not name it; the fixture row prints it from this bundle onward.

The two objects differ where a compiler chooses: section layout and the padding it emits, which moves
`PT_TLS` and changes the span. They do not differ in what the probe measures: the symbol offsets are
+0x1000, +0x1010 and +0x1020 in both blocks, the relocation is one of type 18 in both, the object's
initial thread-local value is the same, and the answer is 42 in both.

**Fixed in the tool, not in the wording.** `scripts/native-fixture.sh` prints the compiler's path and
version line, then each object's path, byte size and sha256, and the gate echoes all of it:

    native-fixture: compiler /usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0
    native-fixture: target/native-fixture/libtlsfixture.so 13936 bytes sha256 0a39fe0f65b205d460cb64a645d34c805facde389aad0f8d0617088b98ad456c
    native-fixture: target/native-fixture/libundef.so 14408 bytes sha256 397dd4ac0a3bcc46aa6dc53a5409be3cae509b84733a1709899177f311dd1816

The objects carry no build id and no timestamp, so those lines are the same on every run of the same
compiler: this bundle's gate built them twice and printed the same sha256 both times. A block from now
on is attributable to the compiler named above it, and a reader comparing an entry to a CI log sees the
compiler difference instead of a different object with no explanation.

## 85. Undefined symbols: the object calls the host, and a missing name fails the load (bundle AN)

The loader so far loaded an object that defined everything it called. A real Android object does not: it
calls into Bionic and reaches its thread-locals through `__tls_get_addr`. This bundle is the resolution
path, and a second object that needs it.

**What the object asks for, from `readelf -rW` on `target/native-fixture/libundef.so`:**

    Relocation section '.rela.dyn' at offset 0x468 contains 2 entries:
        Offset             Info             Type               Symbol's Value  Symbol's Name + Addend
    0000000000003ff0  0000000200000010 R_X86_64_DTPMOD64      0000000000000000 gd_slot + 0
    0000000000003ff8  0000000200000011 R_X86_64_DTPOFF64      0000000000000000 gd_slot + 0

    Relocation section '.rela.plt' at offset 0x498 contains 4 entries:
        Offset             Info             Type               Symbol's Value  Symbol's Name + Addend
    0000000000004018  0000000100000007 R_X86_64_JUMP_SLOT     0000000000000000 __tls_get_addr + 0
    0000000000004020  0000000400000007 R_X86_64_JUMP_SLOT     0000000000000000 host_sum + 0
    0000000000004028  0000000800000007 R_X86_64_JUMP_SLOT     0000000000000000 host_buffer + 0
    0000000000004030  0000000a00000007 R_X86_64_JUMP_SLOT     0000000000000000 missing_on_purpose + 0

Four relocation types the loader did not handle, in two tables: `DT_RELA` for the object's own slots and
`DT_JMPREL` for the slots behind its PLT.

**What the loader does with them.** `R_X86_64_JUMP_SLOT` and `R_X86_64_GLOB_DAT` both mean "the address
of this symbol goes here", so both take one path: the symbol's name out of `DT_STRTAB`, a lookup in the
host's table, the address written into the slot. `R_X86_64_DTPMOD64` gets the module id this load
registered and `R_X86_64_DTPOFF64` gets the symbol's offset inside the block, which is what the
general-dynamic model's `tls_index` is made of. All three thread-local types refuse a symbol that is not
`STT_TLS`, and refuse an object with no `PT_TLS`.

**The host's table is the whole resolution policy.** `Host::add(name, address)` and nothing else: no
search order, no default, no lazy binding. `Image::load` is now `load_with` and an empty table, so an
object that calls anything outside itself fails. The one name the loader answers itself is
`__tls_get_addr`, because the thread-local block is the loader's to know about: it is
`unsafe extern "sysv64"` (the object calls it with the System V ABI) and it answers from a registry of
the modules that have loaded, one entry per successful load, keyed by the id written into `DTPMOD64`. An
id nobody registered aborts with a line naming it: returning a null or a guess would be the defect this
function exists to avoid.

**The object.** `crates/native/tests/fixture/undef_fixture.c`, built by the same script with the same
flags as the first, except `-ftls-model=global-dynamic` instead of `initial-exec`: initial-exec bakes the
offset in at link time and leaves nothing to resolve. It calls `host_sum(a, b)` and checks the sum
itself, calls `host_buffer()` and reads three bytes through the pointer it gets back, reads and writes
its thread-local through `__tls_get_addr`, and calls `missing_on_purpose(v)`.

**Printed by the probe, from this bundle's gate run:**

    undefined-symbol probe (docs/DECISIONS.md entry 85)
    host: linux x86_64
    object: target/native-fixture/libundef.so, 14408 bytes
    host table, first attempt: ["host_sum", "host_buffer"] plus __tls_get_addr from the loader
    load refused: symbol: missing_on_purpose is undefined in the object and the host does not provide it
    host table, second attempt: ["host_sum", "host_buffer", "missing_on_purpose"] plus __tls_get_addr from the loader
    load base: 0x7fb28161a000, span 20480 bytes (5 pages)
    pt_load[0]: vaddr 0x0 offset 0x0 filesz 1272 memsz 1272 prot r-- mapped at 0x7fb28161a000
    pt_load[1]: vaddr 0x1000 offset 0x1000 filesz 329 memsz 329 prot r-x mapped at 0x7fb28161b000
    pt_load[2]: vaddr 0x2000 offset 0x2000 filesz 324 memsz 324 prot r-- mapped at 0x7fb28161c000
    pt_load[3]: vaddr 0x3ec8 offset 0x2ec8 filesz 368 memsz 368 prot rw- mapped at 0x7fb28161dec8
    pt_tls: vaddr 0x3ec8 filesz 8 memsz 8 align 8
    tls block: 0x7fb281619008, thread pointer: 0x7fb281619010, module id: 1
    relocations: 6 applied (type 16 x1, type 17 x1, type 7 x4)
    symbol check_sum: 0x7fb28161b090 (st_info type 2)
    symbol check_buffer: 0x7fb28161b0c0 (st_info type 2)
    symbol gd_read: 0x7fb28161b0f0 (st_info type 2)
    symbol gd_write: 0x7fb28161b110 (st_info type 2)
    symbol call_missing: 0x7fb28161b140 (st_info type 2)
    symbol gd_slot: 0x7fb281619008
    the object's own check of host_sum(20, 22): 1
    the object's own check of host_sum(20, 21), with the host answering one too many: 0
    the host's first three bytes, read through the pointer the object was given: 0x332211
    gd_read() through __tls_get_addr, before the write: 0xb0dc0de12345678
    gd_write() returned 0xbadf00ddeadbeef
    gd_read() through __tls_get_addr, after the write: 0xbadf00ddeadbeef
    the loader's own read of the same slot: 0xbadf00ddeadbeef
    missing_on_purpose(7) through the object: 22
    check: the first load attempt was refused: ok
    check: the refusal names the missing symbol: ok
    check: the object's own check of the sum is 1 when the sum is right: ok
    check: the object's own check of the sum is 0 when the host answers wrongly: ok
    check: the bytes the object read through the host's pointer are the host's buffer: ok
    check: gd_read() before the write is the object's initial value: ok
    check: gd_write() returned the value it was given: ok
    check: gd_read() after the write is that value: ok
    check: the loader's own read of the slot agrees with the object's: ok
    check: the host function behind the missing symbol was called: ok
    checks: 10 of 10 passed

The line after the first host table is the refusal: the probe loads the object once with a table that has
`host_sum` and `host_buffer` and not `missing_on_purpose`, and the load fails naming the symbol. The
second attempt provides it and everything else. `module id: 1` is the id written into `DTPMOD64` and the
id `__tls_get_addr` answered for. The object's read of its thread-local before the write is its own
initial value `0xb0dc0de12345678`; after the write the object and the loader's own read of the block both
say `0xbadf00ddeadbeef`, so the two paths reach one slot and not two.

**The negative control that makes the sum check mean something.** `host_sum` adds its arguments unless
`HOST_LIE` is set, and the probe sets it for one call: the object's own comparison then says 0. Without
that row the check would be a constant and would pass against a host function that ignored its
arguments.

**Widened call types, and the ABI note still holds.** `SysV2` (two integer arguments), `SysVPtr0` (no
argument, a pointer back) and `SysVTlsGetAddr` join `SysV0` and `SysV1`, and `Image::entry2` is the
caller's side of `SysV2`. The host functions the probe provides are `extern "sysv64"` for the reason
entry 83 gives: the object calls them with the System V ABI, and a Windows host's own convention would
put the arguments in registers the object never reads.

**What a real Android .so would still hit, and none of it is in this stage.**

- Bionic itself: `malloc`, `pthread_*`, `__errno`, `dlopen`/`dlsym` and the rest of libc, none of which
  this host table has; and the real `__tls_get_addr`, which has a dynamic thread vector, allocates a
  block per thread, handles a module id for modules loaded in any order, and runs TLS destructors. Ours
  is one block allocated once, one module, no per-thread copies and no destructors.
- JNI: `JavaVM`/`JNIEnv`, `JNI_OnLoad`, `RegisterNatives`, and `dlsym` against a real libart.
- The ARM path, which is 6b and a separate decision.
- Smaller things a real object carries: `DT_GNU_HASH`, versioned symbols, symbol scope and interposition
  order, lazy binding through `PLT0` and a resolver, `RELRO`, `init_array`/`fini_array`, `IFUNC`, `COPY`
  relocations, and a process with `AT_PHDR` and `/proc/self/maps`.

**What this bundle does not change.** The first fixture's rows and the editor frames are what they were:
the gate ran every row, and the two probes printed 8 of 8 and 10 of 10. Nothing in the product path
calls the loader.

## 86. CI's compiler, named, and the two objects side by side (bundle AO)

Entry 84 recorded that CI's compiler was in no log this repository kept, and left it unnamed rather than
guess. The next run printed it, so this entry names it and puts the two builds side by side. Entry 84
stands as written: it said what was visible then, and this is what became visible after it.

**What the CI job printed**, from the native-loader run that followed bundle AN
(https://github.com/foolup47/anyandroid/actions/runs/47729847495, the job that builds the objects):

    native-fixture: compiler /usr/bin/cc cc (Ubuntu 15.2.0-16ubuntu1) 15.2.0
    native-fixture: target/native-fixture/libtlsfixture.so 13904 bytes sha256 673d91c863fb8dcd75eb50e0a61b31596656a3ccf98e68371f7d63872318a8e9
    native-fixture: target/native-fixture/libundef.so 14376 bytes sha256 8387cb64905b161cb66b80e0083b42b97f21d85c846d9fbc86a62faaeedb2222

**What this bundle's gate printed**, the same script on the machine that cuts the bundle:

    native-fixture: compiler /usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0
    native-fixture: target/native-fixture/libtlsfixture.so 13936 bytes sha256 0a39fe0f65b205d460cb64a645d34c805facde389aad0f8d0617088b98ad456c
    native-fixture: target/native-fixture/libundef.so 14408 bytes sha256 397dd4ac0a3bcc46aa6dc53a5409be3cae509b84733a1709899177f311dd1816
    native-fixture: target/native-fixture/libdep.so 13488 bytes sha256 5d5599ab3e012253a2bbdfd29efd8c7e6a0937098e158649a67bd1dda739d32f
    native-fixture: target/native-fixture/stub/libdep.so 13912 bytes sha256 d44eb7f3eb624317a77458d444e1d4911c2ddc58a164316be4926e97b0eca1c0
    native-fixture: target/native-fixture/libreal.so 14432 bytes sha256 e95a276aa00d3c386f0ee344cefa91dc6c7ed9e837130c45463cd356454fd074

**The two compilers, on the two objects both of them build:**

| object | cc 15.2.0, the CI runner | cc 11.4.0, the gate |
| --- | --- | --- |
| libtlsfixture.so | 13904 bytes | 13936 bytes |
| libundef.so | 14376 bytes | 14408 bytes |

Both objects are 32 bytes larger under the gate's compiler, and every sha256 differs. That is the whole
of what a reader has to account for: the same source, the same flags, the same absence of build id and
timestamp, and two compilers. Entry 84 sets out where the extra bytes go for the first object (its span
and its `PT_TLS` address); nothing either probe measures moves, which is why both blocks are true of both
objects and why neither entry had to be rewritten to say so.

The block entries 82 and 83 quote is the gate's object, 13936 bytes. The CI job's object is 13904 bytes.
From this bundle the job that builds prints its own compiler, size and sha256 before any probe runs, so a
later block is attributable without this entry. The three objects new in this bundle have only been built
by this gate so far: the CI runner will print its own sizes and sha256s for them in the run that follows,
and they will not be these ones. That is the point of the line, not an agreement between the two.

## 87. The hash table, the versions and the dependency: the shape a real .so has (bundle AO)

Three things a real NDK-built object has that this loader did not read: the GNU hash table as its only
symbol table, symbol versions on what it imports and on what it exports, and a `DT_NEEDED` name that has
to be a registered module before a single symbol resolves. This bundle adds all three, and it refuses in
the two places a resolver can be wrong: a version the host does not offer, and a module that is not
registered.

**The three new objects**, all built by `scripts/native-fixture.sh` with `-Wl,--hash-style=gnu`:

- `crates/native/tests/fixture/real_fixture.c` is the object with the shape a real one has. It names
  `libdep.so` in `DT_NEEDED` and calls into it, imports three versioned symbols (the default version of
  `host_ver`, the non-default `host_ver@HOST_1`, and `host_gone@HOST_9`), and defines its own symbols
  under `real_fixture.map`, so the file carries a version-definition section as well as a version-need.
- `crates/native/tests/fixture/dep_fixture.c` is the dependency: one unversioned export, `dep_answer`,
  soname `libdep.so`.
- `crates/native/tests/fixture/host_stub.c` with `host_stub.map` is never loaded. The linker is the only
  thing that can write a version into a reference, so the versions have to exist in a file at link time
  even though the addresses come from the host's table at run time. It carries the dependency's soname on
  purpose, so the fixture's `DT_NEEDED` names the object that will really answer.

**What `readelf` says about the object.** These blocks describe the gate-built `libreal.so`, 14432 bytes,
sha256 `e95a276aa00d3c386f0ee344cefa91dc6c7ed9e837130c45463cd356454fd074`, compiled by
`/usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0` — the object and compiler the fixture row in
this bundle's gate run prints:

    $ readelf -dW target/native-fixture/libreal.so
     0x0000000000000001 (NEEDED)             Shared library: [libdep.so]
     0x000000000000000e (SONAME)             Library soname: [libreal.so]
     0x000000006ffffef5 (GNU_HASH)           0x270
     0x000000006ffffffc (VERDEF)             0x450
     0x000000006ffffffd (VERDEFNUM)          3
     0x000000006ffffffe (VERNEED)            0x4b0
     0x000000006fffffff (VERNEEDNUM)         1
     0x000000006ffffff0 (VERSYM)             0x438

    $ readelf -VW target/native-fixture/libreal.so
    Version symbols section '.gnu.version' contains 11 entries:
     Addr: 0x0000000000000438  Offset: 0x000438  Link: 2 (.dynsym)
      000:   0 (*local*)       1 (*global*)      4 (HOST_9)        5 (HOST_2)
      004:   6 (HOST_1)        3 (REAL_2)        3 (REAL_2)        2 (REAL_1)
      008:   2 (REAL_1)        2 (REAL_1)        3 (REAL_2)

    Version definition section '.gnu.version_d' contains 3 entries:
     Addr: 0x0000000000000450  Offset: 0x000450  Link: 3 (.dynstr)
      000000: Rev: 1  Flags: BASE  Index: 1  Cnt: 1  Name: libreal.so
      0x001c: Rev: 1  Flags: none  Index: 2  Cnt: 1  Name: REAL_1
      0x0038: Rev: 1  Flags: none  Index: 3  Cnt: 2  Name: REAL_2
      0x0054: Parent 1: REAL_1

    Version needs section '.gnu.version_r' contains 1 entry:
     Addr: 0x00000000000004b0  Offset: 0x4b0  Link: 3 (.dynstr)
      000000: Version: 1  File: libdep.so  Cnt: 3
      0x0010:   Name: HOST_1  Flags: none  Version: 6
      0x0020:   Name: HOST_2  Flags: none  Version: 5
      0x0030:   Name: HOST_9  Flags: none  Version: 4

    $ readelf -rW target/native-fixture/libreal.so
    Relocation section '.rela.plt' at offset 0x4f0 contains 4 entries:
        Offset             Info             Type               Symbol's Value  Symbol's Name + Addend
    0000000000004018  0000000100000007 R_X86_64_JUMP_SLOT     0000000000000000 dep_answer + 0
    0000000000004020  0000000200000007 R_X86_64_JUMP_SLOT     0000000000000000 host_gone@HOST_9 + 0
    0000000000004028  0000000300000007 R_X86_64_JUMP_SLOT     0000000000000000 host_ver@HOST_2 + 0
    0000000000004030  0000000400000007 R_X86_64_JUMP_SLOT     0000000000000000 host_ver@HOST_1 + 0

    $ readelf -sW --dyn-syms target/native-fixture/libreal.so
       Num:    Value          Size Type    Bind   Vis      Ndx Name
         0: 0000000000000000     0 NOTYPE  LOCAL  DEFAULT  UND
         1: 0000000000000000     0 NOTYPE  GLOBAL DEFAULT  UND dep_answer
         2: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND host_gone@HOST_9 (4)
         3: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND host_ver@HOST_2 (5)
         4: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND host_ver@HOST_1 (6)
         5: 00000000000010b0     9 FUNC    GLOBAL DEFAULT   10 real_old@@REAL_2
         6: 00000000000010c0     9 FUNC    GLOBAL DEFAULT   10 real_gone@@REAL_2
         7: 0000000000000000     0 OBJECT  GLOBAL DEFAULT  ABS REAL_1
         8: 0000000000001090     9 FUNC    GLOBAL DEFAULT   10 real_dep@@REAL_1
         9: 00000000000010a0     9 FUNC    GLOBAL DEFAULT   10 real_default@@REAL_1
        10: 0000000000000000     0 OBJECT  GLOBAL DEFAULT  ABS REAL_2

Read off those: there is no `DT_HASH` line at all, so the GNU table is the only way into the symbol table;
there is no `.rela.dyn`, so all four relocations are the slots behind the object's own PLT; and every
undefined symbol in the table is versioned. The `.gnu.version` entries are values and not symbol indexes:
entry 4 holds the value 6, and `VERNEED` maps 6 to `HOST_1`, which is why the loader reads a version out
of those two tables by value and never by position.

**How the loader reads them.** `crates/native/src/syms.rs` is the whole of it, and the loader and the
resolver use the same one description of a module:

- `Hash` is `Sysv { nchain }` or `Gnu { at, nbuckets, symoffset, bloom, shift }`. `DT_GNU_HASH` is read
  when it is there and `DT_HASH` when it is not; an object with neither is refused, because a symbol table
  nothing can look up in is not a symbol table. The two older fixtures are built `--hash-style=sysv` and
  still load through the SysV chain, so that path is exercised by the rows that already existed.
- A GNU lookup walks the bloom word, the bucket, and the chain until the chain's low bit says stop, and
  `symoffset` is where the hashed symbols begin. A SysV lookup walks the whole chain array. Both return
  `dynsym` indexes, so everything above them is one code path.
- `Found` carries the symbol's value, its type, the version it is defined at (from `VERDEF`, by the
  `.gnu.version` value) and whether it is the default version (the high bit of that value clear).
  `find(name)` answers the unversioned definition or the default one; `find_for(name, version)` answers an
  exact version for a versioned reference, and an unversioned or default definition for an unversioned
  one. That is the rule a dynamic linker uses, and it is the rule the third attempt below depends on.
- `resolve` looks in three places in this order: the modules the object names in `DT_NEEDED`, the host's
  table, and then nothing. A miss is a failed load whose message carries the name and the version, and
  says so when the name is known at another version — a name-only resolver would accept that load.
- Every name in `DT_NEEDED` is checked against the registry before a single relocation is applied, and a
  miss is `LoadError::Needed`, whose message names the module.
- One registry answers both questions. The module id a `DTPMOD64` relocation writes and `__tls_get_addr`
  answers from is the same number the registry keys a module by, and the name another object's
  `DT_NEEDED` has to match is that entry's soname. There is no second table, which is what
  `registered_modules()` exists to show.

**Printed by the probe, from this bundle's gate run** (`cargo run -p anyandroid-native --example real --
target/native-fixture/libreal.so target/native-fixture/libdep.so`):

    real-object probe (docs/DECISIONS.md entry 87)
    host: linux x86_64
    object: target/native-fixture/libreal.so, 14432 bytes
    dependency: target/native-fixture/libdep.so, 13488 bytes
    host table: ["host_ver@HOST_2", "host_ver@HOST_1"]
    modules registered: []
    load refused: the object needs libdep.so and no module by that name is registered
    dependency: soname libdep.so, module id 1, load base 0x7fc3c7423000, hash table DT_GNU_HASH (gnu), 2 buckets, symoffset 1, 1 bloom words, shift 6
    modules registered: [(1, "libdep.so")]
    host table: ["host_ver@HOST_2", "host_ver@HOST_1", "host_gone@HOST_8"]
    load refused: symbol: host_gone@HOST_9 is undefined in the object and neither libdep.so nor the host's table provides it (the name is known, but not at version HOST_9)
    host table: ["host_ver@HOST_2", "host_ver@HOST_1", "host_gone@HOST_8", "host_gone@HOST_9"]
    object: soname libreal.so, module id 2, load base 0x7fc3c73f4000, span 20480 bytes (5 pages)
    object hash table: DT_GNU_HASH (gnu), 3 buckets, symoffset 5, 1 bloom words, shift 6
    needed: ["libdep.so"]
    pt_load[0]: vaddr 0x0 offset 0x0 filesz 1360 memsz 1360 prot r-- mapped at 0x7fc3c73f4000
    pt_load[1]: vaddr 0x1000 offset 0x1000 filesz 201 memsz 201 prot r-x mapped at 0x7fc3c73f5000
    pt_load[2]: vaddr 0x2000 offset 0x2000 filesz 260 memsz 260 prot r-- mapped at 0x7fc3c73f6000
    pt_load[3]: vaddr 0x3ea0 offset 0x2ea0 filesz 408 memsz 408 prot rw- mapped at 0x7fc3c73f7ea0
    relocations: 4 applied (type 7 x4)
    symbol real_dep: 0x7fc3c73f5090 (st_info type 2, version REAL_1, default true, through the gnu hash)
    symbol real_default: 0x7fc3c73f50a0 (st_info type 2, version REAL_1, default true, through the gnu hash)
    symbol real_old: 0x7fc3c73f50b0 (st_info type 2, version REAL_2, default true, through the gnu hash)
    symbol real_gone: 0x7fc3c73f50c0 (st_info type 2, version REAL_2, default true, through the gnu hash)
    resolved: dep_answer <- module libdep.so through its gnu hash
    resolved: host_gone@HOST_9 <- the host table
    resolved: host_ver@HOST_2 <- the host table
    resolved: host_ver@HOST_1 <- the host table
    modules registered: [(1, "libdep.so"), (2, "libreal.so")]
    real_dep() returned 0xd3b
    real_default(5) through the default version returned 205
    real_old(5) through the non-default version returned 105
    real_gone(5) through the version the first attempt lacked returned 905
    check: the load is refused while the module DT_NEEDED names is not registered: ok
    check: the name that matched is the soname in DT_NEEDED, not a path: ok
    check: a name offered at the wrong version is refused, and the refusal carries name and version: ok
    check: the object's own symbol table is the GNU hash table: ok
    check: the dependency was resolved through its own hash table: ok
    check: one registry: the dependency is module 1 and the object is module 2: ok
    check: real_dep() returned the dependency's constant: ok
    check: the unversioned reference ran the default version, HOST_2: ok
    check: the explicit reference ran HOST_1, not the default: ok
    check: the reference the host first lacked ran HOST_9: ok
    checks: 10 of 10 passed

**What the three numbers mean.** 205, 105 and 905 are three host definitions of two names, each adding a
different constant, and the host's table answers a versioned reference only with the entry carrying that
same version. So the value a call returns names the definition that ran: `real_default` asked for the
unversioned `host_ver` and got the default version `HOST_2` (205), `real_old` asked for `host_ver@HOST_1`
and got the non-default one (105), and `real_gone` asked for `host_gone@HOST_9` and got it once the table
offered that version (905). The second refusal is the counterfactual the probe carries: the table offered
`host_gone` at `HOST_8` while the object asked for `HOST_9`, and the load was refused with both names in
the message instead of binding the wrong one. A resolver that compared names and ignored versions would
have printed the defect line the probe has for it and failed its own run.

**A defect this wiring found, in the build script.** The third object would not link when the dependency
came before the source on the compiler's command line:

    /usr/bin/ld: target/native-fixture/libreal.so: no symbol version section for versioned symbol `host_gone@HOST_9'
    /usr/bin/ld: final link failed

`scripts/native-fixture.sh` passed its extra flags before the source file, so `-ldep` was read while
nothing was undefined yet and the version definitions in the stub were never consulted. The script now
passes the source first. The two older objects are byte-identical to what entry 84 printed for them
(sha256 `0a39fe0f…` and `397dd4ac…` in the fixture row above), so the reordering changed nothing for
them; the failure was a property of the new link, not of the old ones.

**What a real Android `.so` still hits, after hash style, versions and dependencies exist.** This is the
honest list, and it is why 6a is not finished:

- **Bionic.** No linker namespace, no `libc.so` stub to resolve against, no `__android_log_print`,
  `__errno`, `__system_property_get` or any of the other names an NDK object imports, no ifuncs, no
  `DT_NEEDED` tree (this loader resolves one level, against modules the process already loaded, and has
  no search path), no per-thread block for a module loaded after the thread started.
- **JNI.** No `JavaVM` or `JNIEnv`, no `JNI_OnLoad` call, no `RegisterNatives`, no class or thread
  attachment. Nothing here has been asked to run a JNI entry point.
- **ARM.** x86_64 only, and the checks refuse any other machine. An aarch64 object has its own relocation
  set, its own ABI and, on Android, 16 KiB page assumptions.
- **The rest of the dynamic linker.** No `RELRO` and no `BIND_NOW` (the PLT slots are all bound eagerly,
  before the segments get their final protection), no `init_array` or `preinit`, no lazy binding through
  `PLT0`, no symbol interposition or global scope order, no weak or unique symbols, no `RTLD_*` flags, no
  `dlclose`, no `COPY` relocations, no `R_X86_64_64`, `PC32`, `PLT32`, `TLS_DESC` or `IRELATIVE`.
- **Versions.** Exact match only: no `VER_FLG_WEAK` fallback, no version inheritance between modules, and
  the hidden bit is read for the definitions a module exports, not for anything else.

**What this bundle does not change.** The two older fixtures and all their rows are what they were: the
gate ran every row, the first probe printed 8 of 8 and the second 10 of 10, and the editor block is
byte-identical to the previous bundle's gate run (a diff of the two gate logs shows the new probe row and
build timings, and not one line of the editor block). The gate gained one row, the real-object probe, in
the order CI will run it. Nothing in the product path calls the loader.

## 88. The object's own code, and the page the GOT lives in (bundle AP)

A real object runs code of its own before anything calls into it, and the page its GOT lives in is
read-only by the time that code runs. Neither was true here: the loader mapped, relocated and handed the
caller an entry point, and the data segment stayed writable for the life of the process. This bundle adds
the start-up and shutdown entries, the `PT_GNU_RELRO` protection, and the two flag words that say what an
object needs — with a refusal for every flag this loader does not honour.

**The fixture.** `crates/native/tests/fixture/init_fixture.c`, built `-z relro -z now -init,init_call
-fini,fini_call`, and a second copy of it built with `-z nodelete` as well. Three things are arranged so a
value proves what ran: `init_order` is a sequence every start-up function appends its own number to, so
the order is visible and not just the fact; `ctor_slot` is written by one constructor and by nothing else,
so a call that returns it proves the constructor ran before the first call; `dtor_slot` is written by one
destructor, so it stays 0 until the object is unloaded.

**What the file says about itself.** These blocks describe `target/native-fixture/libinit.so`, 14344 bytes,
sha256 `ac97fe1d80dae8e0b2f3707d0d7fe79472d154ba7c67a3d2cf93ed4a3bb02358`, compiled by
`/usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0` — the object and compiler the fixture row in this
bundle's gate run prints:

    $ readelf -dW target/native-fixture/libinit.so
     0x000000000000000e (SONAME)             Library soname: [libinit.so]
     0x000000000000000c (INIT)               0x10e0
     0x000000000000000d (FINI)               0x1110
     0x0000000000000019 (INIT_ARRAY)         0x3e38
     0x000000000000001b (INIT_ARRAYSZ)       16 (bytes)
     0x000000000000001a (FINI_ARRAY)         0x3e48
     0x000000000000001c (FINI_ARRAYSZ)       16 (bytes)
     0x000000006ffffef5 (GNU_HASH)           0x270
     0x000000000000001e (FLAGS)              BIND_NOW
     0x000000006ffffffb (FLAGS_1)            Flags: NOW

    $ readelf -lW target/native-fixture/libinit.so
      LOAD           0x002e38 0x0000000000003e38 0x0000000000003e38 0x0001c8 0x000228 RW  0x1000
      GNU_RELRO      0x002e38 0x0000000000003e38 0x0000000000003e38 0x0001c8 0x0001c8 R   0x1

    $ readelf -x .init_array target/native-fixture/libinit.so
      0x00003e38 70100000 00000000 b0100000 00000000

    $ readelf -x .fini_array target/native-fixture/libinit.so
      0x00003e48 00100000 00000000 40100000 00000000

    $ readelf -sW target/native-fixture/libinit.so | grep -E 'ctor_a|ctor_b|dtor_a|dtor_b'
         2: 0000000000001070    58 FUNC    LOCAL  DEFAULT    5 ctor_a
         3: 00000000000010b0    43 FUNC    LOCAL  DEFAULT    5 ctor_b
         4: 0000000000001000    58 FUNC    LOCAL  DEFAULT    5 dtor_a
         5: 0000000000001040    43 FUNC    LOCAL  DEFAULT    5 dtor_b

Read off those: `DT_INIT` is `init_call` and `DT_FINI` is `fini_call`, which only the linker's `-init` and
`-fini` produce; `.init_array` holds `ctor_a` then `ctor_b` in ascending order, and `.fini_array` holds
`dtor_a` then `dtor_b`, so a loader that runs the second array backwards runs `dtor_b` before `dtor_a`.
`PT_GNU_RELRO` starts where the data segment starts and is 0x1c8 bytes long, which ends exactly on the next
page: the writable data the constructors use (`init_order`, `ctor_slot`, `dtor_slot`, at 0x4000 and up)
begins on the page after it, so the page-aligned range can be protected without touching them.

**What the loader does, in the order a dynamic linker does it.** Relocations, then the segment protection
the program headers ask for, then `PT_GNU_RELRO` made read-only, then `DT_INIT`, then `DT_INIT_ARRAY` in
ascending order. The range is page-aligned inward, which is what glibc does and why the linker keeps
writable data off the protected page; a segment with no whole page in it is left alone and the note says
so instead of claiming a protection that was never applied. `Image::unload` runs `DT_FINI_ARRAY` in
descending order and then `DT_FINI`, keeps the mapping, and is idempotent.

**The flags.** `DT_FLAGS` and `DT_FLAGS_1` are read before anything is mapped or protected, and every bit
the object sets gets a verdict. `DF_TEXTREL`, `DF_BIND_NOW`, `DF_STATIC_TLS` and `DF_1_NOW` are honoured,
each with the reason printed (`DF_TEXTREL`: the segments are committed writable before the relocations are
written; `DF_BIND_NOW` and `DF_1_NOW`: every slot is bound before the object is callable, so there is no
lazy binding to turn off; `DF_STATIC_TLS`: the thread-local block is allocated at load). Every other bit
in either word is a refusal that names the flag, and so is a bit neither table knows:
`LoadError::Unsupported` rather than a silent pass, because a flag is a statement about what the object
needs and a loader that ignores one is answering a different question than the one it was asked.
`DT_PREINIT_ARRAY` in a shared object is refused for the same reason: it is an executable's array.

**Two defects this increment found, both caught by rows that already existed.**

The first: adding a global variable to a fixture exposed that the resolver had no path for a symbol the
object defines itself. `libinit.so` reads its own `init_order` through the GOT, which is a relocation
against a symbol that is defined in the object and in nothing else, and the load failed with

    load failed: symbol: init_order is undefined in the object and the host does not provide it

A shared object that is not preempted resolves its own references to its own symbols, so the resolver now
looks in the object's own table first, before the modules it names and before the host.

The second is the same fix's other half, and it is the one worth recording. Looking a symbol up in the
object's own table means a definition lookup has to skip the entries that are only references: a symbol
whose `st_shndx` is 0 is undefined in this object, and answering it from here resolves it to the object's
own base. With the `st_shndx` check missing from the SysV hash path — the check was written into the GNU
path and the SysV one silently kept its old form — the loader resolved `missing_on_purpose` to the load
base, and the undefined-symbol row printed the line it exists to print:

    load accepted an object with a symbol nobody provides: that is the defect

and then died with a segmentation fault on the first call, because the address it had bound was the
object's own load base. Both hash paths now skip undefined entries, and the row passes again. The gate
found this, which is what the row is for: the defect line is in the probe because a resolver that
accepts a name nobody provides is the failure this whole increment is built to refuse.

**Printed by the probe, from this bundle's gate run** (`cargo run -p anyandroid-native --example init --
target/native-fixture/libinit.so target/native-fixture/libinitnodelete.so`):

    start-up probe (docs/DECISIONS.md entry 88)
    host: linux x86_64
    object with a refused flag: target/native-fixture/libinitnodelete.so, 14344 bytes
    load refused: unsupported: the object's DT_FLAGS_1 sets DF_1_NODELETE (0x8), which this loader does not honour
    object: target/native-fixture/libinit.so, 14344 bytes
    load base: 0x7f547719d000, span 20480 bytes (5 pages)
    flag: DF_BIND_NOW (0x8): honoured, every slot is bound before the object is callable, so there is no lazy binding to turn off
    flag: DF_1_NOW (0x1): honoured, every slot is bound before the object is callable, which is what this asks for
    dynamic: DT_INIT 0x10e0, DT_INIT_ARRAY 2 entries, DT_FINI_ARRAY 2 entries, DT_FINI 0x1110
    pt_gnu_relro: vaddr 0x3e38 size 456
    relro: [0x7f54771a0000..0x7f54771a1000) made read-only
    protection at 0x7f54771a0000 (relro 0x7f54771a0000..0x7f54771a1000): r-- (/proc/self/maps: 7f547719f000-7f54771a1000 r--p 00000000 00:00 0 )
    protection at 0x7f54771a1020 (the object's data): rw- (/proc/self/maps: 7f54771a1000-7f54771a2000 rw-p 00000000 00:00 0 )
    start-up order after the load, before any call: [1, 2, 3]
    ctor_slot before any call: 0xc0de1234
    dtor_slot before unload: 0x0
    ctor_value() returned 0xc0de1234
    order_len_value() returned 3
    order_at() read back through the object: [1, 2, 3]
    unload: ran 2 .fini_array entries in reverse, then DT_FINI
    start-up and shutdown order after unload: [1, 2, 3, 4, 5, 6]
    dtor_slot after unload: 0xf1f1f1f1
    dtor_value() returned 0xf1f1f1f1
    check: an object that sets DF_1_NODELETE is refused, and the refusal names it: ok
    check: the object sets DF_BIND_NOW and the loader honours it: ok
    check: the object sets DF_1_NOW and the loader honours it: ok
    check: the PT_GNU_RELRO range was made read-only, a whole number of pages of it: ok
    check: the platform reports the relro page as readable, not writable, not executable: ok
    check: the platform reports the object's data page outside the relro range as writable: ok
    check: DT_INIT ran before DT_INIT_ARRAY, and the array in ascending order: ok
    check: the constructor's value is there before the first call into the object: ok
    check: the destructor's value is not there before the unload: ok
    check: the array ran in reverse and DT_FINI last, after the unload: ok
    checks: 10 of 10 passed

**The protection is the platform's answer, not the loader's claim.** The two `protection` lines are
`/proc/self/maps` read back after the load: the page the relro range covers reports `r--p`, the page the
object's own data is on reports `rw-p`, and the mapping the kernel lists for the first one starts a page
earlier because the read-only segment next to it has the same permissions and the kernel merges them. A
line saying "the loader made the GOT read-only" would prove nothing; this is the memory manager's record
of what the loader asked for. On Windows the same function asks `VirtualQuery` and prints its answer
(`base`, `size`, `state`, `protect`); when a platform will not answer, the line says that instead of a
value. The Windows path is written and has never been run: the row in the Windows job is what will say
whether it works, and this entry does not claim it does.

**What the older rows say.** The first two probes print the same blocks as before, line for line once the
addresses are masked, and both editor frames are byte-identical to the previous bundle's run. All seven
objects carry `PT_GNU_RELRO`, so all seven now get the read-only page, and the rows are what say the
protection did not break them. The runner's objects read as two compilers again: run #4 built
`libreal.so` at 14400 and `libdep.so` at 13600 where this gate builds 14432 and 13488, and the four older
objects are unmoved under the masked comparison. The two objects new in this bundle have only been built
here; the runner will print its own sizes and sha256s for them, and they will not be these.

**What a real NDK object's constructor would do that ours cannot yet.** This is the gap list, and the first
entry is the next thing:

- **It calls into Bionic before any of its exports are reachable.** A real constructor calls
  `__cxa_atexit` to register its destructors with the C library, takes mutexes, allocates, and on Android
  logs. None of that exists here: the host's table is what the probe hands it, there is no `libc.so` to
  resolve against, no `__cxa_atexit` list, no `__cxa_finalize` ordering, no `__cxa_guard_acquire` for a
  function-local static, no `__stack_chk_fail` for a stack protector, no `__errno`, no `malloc`, no
  `pthread_*` and no `__android_log_print`. A C++ object's destructors would never run, because they are
  registered with the C runtime at construction and this loader has no such list: `unload` runs
  `.fini_array` and `DT_FINI` only.
- **It is initialised after its dependencies, not before.** A real loader initialises a module's
  `DT_NEEDED` tree first, then the module. This loader has one level and no tree, so a constructor in an
  object with a dependency would run before the dependency's, and a `DT_FINI` would run in the wrong order
  relative to it.
- **It runs on the thread that loads it, with its thread-local block already installed.** The block is one
  allocation per process and the probe installs the thread pointer itself; a constructor that touches a
  `__thread` variable in another thread would read whatever that thread's `%fs` pointed at.
- **It may rely on `DF_1_INITFIRST`, `DF_1_GLOBAL`, `DF_1_GROUP`, `DF_1_NODELETE` and the rest.** Those
  are refused by name, which is honest but is not support.
- **The rest of the dynamic linker is still missing**: no `RELRO` split between the GOT a loader protects
  and the `.got.plt` it leaves writable under lazy binding (page granularity, and every slot is bound
  eagerly anyway), no `IFUNC`, no `COPY` relocations, no `R_X86_64_64`, `PC32`, `PLT32` or `TLS_DESC`, no
  symbol interposition or global scope order, no `RTLD_*` flags, no `dlclose` (the mapping is kept and the
  registry entry stays), no second load returning the same handle, no `DT_NEEDED` search path, and no
  Bionic, JNI or ARM anything.

**What this bundle does not change.** The three older fixtures and every row they print are what they
were, and the gate gained one row, the start-up probe, in the order CI will run it. Nothing in the product
path calls the loader.

## 89. The shim's first slice, and the gap measured instead of guessed (bundle AQ)

Entry 88 ended with a gap list that was a guess: a real object's constructor calls into Bionic before any
of its exports are reachable, and nothing here answered one of those calls. This bundle answers ten of them
from the host's own C runtime, checks them from an object's own code, and then measures the gap on a real
x86_64 Android object instead of describing it. The two lists are not the same list. The guess named
families; the measurement is 338 names across 45 headers, and the ten in the slice are what this object
gets from us today.

**The slice.** `crates/native/src/shim.rs` holds `memcpy`, `memmove`, `memset`, `memcmp`, `strlen`,
`strcmp`, `malloc`, `free`, `realloc` and `abort`. Each is a `sysv64` trampoline that forwards to the
host's C runtime. Nothing is reimplemented, and the split is not decoration: the object calls with the
System V convention because that is what an x86_64 object does, and the host's `memcpy` has to be reached
with the host's own convention. On Linux those are the same convention and the trampoline is a jump. On
Windows they are not, and a pointer straight at the CRT's `memcpy` would hand it the first argument in a
register it never reads (entry 83, in the other direction).

The table is one place, `entries()`, with `count()` and `table()` on top of it, so what the shim offers is
a list the probe prints rather than a claim it makes. `table()` registers every name twice, unversioned and
at `LIBC`: a real Android object carries the version on its libc imports (311 of this object's 348, printed
below) and an object built without versions carries none. `DEFERRED` holds the two names this slice does
not offer, and the probe prints each reason with its name:

    not in this slice: __cxa_atexit: the C++ ABI's atexit machinery needs a registration list whose ordering, dso handle and thread safety are the loader's to own; glibc exports it and the MSVC CRT exports neither name, so 'from the host's own C runtime' is not available the same way on both hosts
    not in this slice: __cxa_finalize: the other half of the same list: it walks the registrations a destructor-time call left behind

`__cxa_atexit` and `__cxa_finalize` are the C++ ABI's registration list for destructors, and that list
belongs to whoever owns the object's shutdown. glibc exports both names. The MSVC CRT exports neither, so
on one of the two hosts "from the host's own C runtime" has nothing to forward to, and a slice that answers
on one host and refuses on the other is not a slice. When this list exists here it will be the loader's,
next to `DT_FINI_ARRAY` and `DT_FINI`, which is where an object's shutdown already runs (entry 88). That is
the next increment's work. Until then an object that imports either name is refused by name, which is what
the measurement below shows happening to a real one.

**The fixture.** `crates/native/tests/fixture/shim_fixture.c`, built `-fno-builtin -fno-stack-protector`.
`-fno-builtin` is what keeps the imports: at `-O2` the compiler folds a constant `memcpy` or a constant
`strlen` into inline code, the import disappears, and a fixture whose imports vanished measures nothing.
`-fno-stack-protector` keeps `__stack_chk_fail` out of the object, because a name outside the slice would
be the name in every refusal. The object imports the ten names in the slice plus `strcpy`, and every one of
them is called: `memcpy` on 32 bytes compared byte for byte with the returned pointer checked as well,
`memmove` on an overlapping range, `memset` filling 64 bytes and returning the destination, `strlen` of a
known string, `strcmp` and `memcmp` for the sign on a lower, an equal and a higher pair, `malloc` written
and freed, `realloc` grown from 8 bytes to 256 with the first bytes kept, and `abort` imported and called
only on a branch nothing takes. `strcpy` is imported on purpose and is not in the slice: the first load,
with the table as it is, has to be refused, and the second load, with `strcpy` added, has to run. That pair
is what makes the slice a list and not a blanket allow.

**Printed by the probe, from this bundle's gate run.** The object is `target/native-fixture/libshimfixture.so`,
14824 bytes, sha256 `98f07354d717cd2f270c2427d814cdb5eccaf368715aa6198c32838b218abf3f`, built by
`/usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0` (the fixture row prints the compiler and each
object's size and sha256, entry 84). `cargo run -p anyandroid-native --example shim --
target/native-fixture/libshimfixture.so`:

    shim probe (docs/DECISIONS.md entry 89)
    host: linux x86_64
    object: target/native-fixture/libshimfixture.so, 14824 bytes
    shim table: 10 names: ["memcpy", "memmove", "memset", "memcmp", "strlen", "strcmp", "malloc", "free", "realloc", "abort"]
    not in this slice: __cxa_atexit: the C++ ABI's atexit machinery needs a registration list whose ordering, dso handle and thread safety are the loader's to own; glibc exports it and the MSVC CRT exports neither name, so 'from the host's own C runtime' is not available the same way on both hosts
    not in this slice: __cxa_finalize: the other half of the same list: it walks the registrations a destructor-time call left behind
    load refused: symbol: strcpy is undefined in the object and the host does not provide it
    load accepted with strcpy added: 20480 bytes mapped
    resolved: strcpy <- the host table
    resolved: memmove <- the host table
    resolved: memcpy <- the host table
    resolved: malloc <- the host table
    resolved: abort <- the host table
    resolved: realloc <- the host table
    resolved: memcmp <- the host table
    resolved: memset <- the host table
    resolved: strcmp <- the host table
    resolved: strlen <- the host table
    resolved: free <- the host table
    memcpy_roundtrip() returned 1
    memmove_overlap() returned 1
    memset_check() returned 1
    strlen_value() returned 11
    strcmp_sign() returned 1
    memcmp_sign() returned 1
    malloc_roundtrip() returned 1
    realloc_grow() returned 1
    strcpy_through() returned 1
    abort_unless(41) returned 42
    check: the table offers ten names: ok
    check: the load is refused, and the refusal names the import outside the slice: ok
    check: memcpy copied the bytes and returned the destination: ok
    check: memmove moved an overlapping range correctly: ok
    check: memset filled every byte and returned the destination: ok
    check: strlen returned the string's length: ok
    check: strcmp returned the right sign for lower, equal and higher: ok
    check: memcmp returned the right sign for lower, equal and higher: ok
    check: malloc gave writable memory that read back and freed: ok
    check: realloc grew the block and kept the first bytes: ok
    check: strcpy through the second load copied the string: ok
    check: every import resolved through the host's table, not through the object's own code: ok
    checks: 12 of 12 passed

The `resolved:` lines are the evidence that the calls went to the host's table and not to the object's own
code: each is the resolver's line, not a comment's claim. The values are the object's own.
`memcpy_roundtrip() returned 1` means its 32 bytes came back byte for byte; `strlen_value() returned 11` is
the length of the string it was handed; `abort_unless(41) returned 42` is the call that returns, next to an
`abort` that was imported and never taken. A shim that forwarded the wrong convention would not return a
wrong number, it would corrupt the stack or die, which is why this row is a set of calls and not a read of
the table.

**The measurement.** `scripts/android-object.sh` fetches one published APK at run time from a pinned URL
(F-Droid's repository, and F-Droid's archive as the second location, because an older version moves there),
checks the pinned sha256 of the APK and the pinned sha256 of the object inside it, and fails if the bytes
are not the pinned bytes. A row that quietly measured nothing is worse than a red row, so a failed fetch is
a failed row. Nothing third-party is committed, and the script names what it fetched: Dolphin Emulator
(`org.dolphinemu.dolphinemu`), versionCode 42460, F-Droid's build of it, `GPL-2.0-or-later`. The licence is
why the object is only counted here: never committed, never linked, never shipped. Adoption is Ayman's
decision and this bundle proposes none.

    android-object: Dolphin Emulator (org.dolphinemu.dolphinemu) versionCode 42460, F-Droid, GPL-2.0-or-later
    android-object: pinned apk sha256 5279425e01c552ba6cde1adc7f08f1c1f5b8f9271c2418a4ad849ee4106ee719
    android-object: using the copy already at target/android-object/org.dolphinemu.dolphinemu_42460.apk
    android-object: apk 20588646 bytes sha256 5279425e01c552ba6cde1adc7f08f1c1f5b8f9271c2418a4ad849ee4106ee719
    android-object: 6 objects in the apk
    android-object:   lib/arm64-v8a/libfile_redirect_hook.so 4120 bytes
    android-object:   lib/arm64-v8a/libgsl_alloc_hook.so 4448 bytes
    android-object:   lib/arm64-v8a/libhook_impl.so 271552 bytes
    android-object:   lib/arm64-v8a/libmain.so 13543248 bytes
    android-object:   lib/arm64-v8a/libmain_hook.so 4352 bytes
    android-object:   lib/x86_64/libmain.so 15285456 bytes
    android-object: object target/android-object/libmain.so 15285456 bytes sha256 3c9999b9aedf6af505ff7b3fd28ad2f86b80d6a0c958608b1399e8e56b151c81
    android-object: pinned object sha256 3c9999b9aedf6af505ff7b3fd28ad2f86b80d6a0c958608b1399e8e56b151c81

This run printed `using the copy already at` because the pinned APK was in `target/android-object`
from an earlier run of the same script; that line is the script saying it checked the bytes on disk
instead of fetching them, and the two sha256 lines under it are the check. In CI it fetches from the
pinned URL, and a fetch that returns other bytes fails the row.

**What the file says about itself, and what the shim answers.**
`cargo run -p anyandroid-native --example android -- target/android-object/libmain.so
crates/native/tests/fixture/bionic-headers.txt`:

    real-object probe (docs/DECISIONS.md entry 89)
    host: linux x86_64
    object: target/android-object/libmain.so, 15285456 bytes
    soname: libmain.so
    needed: ["libandroid.so", "liblog.so", "libOpenSLES.so", "libEGL.so", "libm.so", "libdl.so", "libc.so"]
    hash table: DT_GNU_HASH (gnu), 771 buckets, symoffset 349, 1024 bloom words, shift 26; the file also carries DT_HASH (sysv), 3433 symbols
    imports: 348
    first imports: ["__cxa_finalize@LIBC", "__cxa_atexit@LIBC", "__stack_chk_fail@LIBC", "memcpy@LIBC", "memmove@LIBC", "free@LIBC", "malloc@LIBC", "strlen@LIBC"]
    relocations: 49929, by type: [(1, 3728), (6, 230), (7, 944), (8, 45027)]
    imports carrying a version: 311 of 348
    imports the shim satisfies: 10 of 348: ["memcpy@LIBC", "memmove@LIBC", "free@LIBC", "malloc@LIBC", "strlen@LIBC", "memcmp@LIBC", "memset@LIBC", "abort@LIBC", "strcmp@LIBC", "realloc@LIBC"]
    imports the shim does not satisfy: 338 (first eight: ["__cxa_finalize@LIBC", "__cxa_atexit@LIBC", "__stack_chk_fail@LIBC", "__errno@LIBC", "strtoll@LIBC", "fread@LIBC", "lround@LIBC", "__android_log_write"])
    modules the process stands in for: ["libandroid.so", "liblog.so", "libOpenSLES.so", "libEGL.so", "libm.so", "libdl.so", "libc.so"]
    load refused: symbol: fread@LIBC is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it
    header table: crates/native/tests/fixture/bionic-headers.txt, 348 names in 45 groups
    the gap, by Bionic header (45 groups, 338 imports, 0 unmapped):
    [the 45 gap lines are the last section of this entry, quoted there in full]
    the gap adds up: 338 grouped + 0 unmapped = 338 missing; 10 satisfied + 338 missing = 348 imports
    check: the file names itself and at least one module it needs: ok
    check: the object imports more than a hundred names, so this is a real object and not an empty one: ok
    check: the counts add up: satisfied plus missing is the total: ok
    check: the file carries relocations, and the mix adds up to the total: ok
    check: the shim satisfies at least one of its imports: ok
    check: some imports carry a version, which is what an Android object does: ok
    check: the file carries both hash tables, and the loader reads the GNU one: ok
    check: the process stands in for exactly the modules the file names: ok
    check: the load is refused: ok
    check: the refusal names a name the object imports and the shim does not satisfy: ok
    check: every import the shim does not satisfy has a Bionic header, and the group counts are the gap: ok
    checks: 11 of 11 passed

**Why it does not load, and why that is the measurement.** The refusal names `fread@LIBC`. That is the
first import, in the order the file lists its relocations, that the shim does not satisfy.
`__cxa_finalize@LIBC` is first in `dynsym` order, which is why the import list and the refusal do not
agree, and the difference is the loader reading the relocation table rather than the symbol table. The
process stands in for all seven names in `DT_NEEDED` before the load, so the refusal is about an import and
not about a module that is not there, and the line says so by naming all seven. Two things this settles
that the guess in entry 88 could not: the file's relocations are exactly the four types this loader
handles, `R_X86_64_64` 3728, `R_X86_64_GLOB_DAT` 230, `R_X86_64_JUMP_SLOT` 944 and `R_X86_64_RELATIVE`
45027, so the load does not stop at a relocation type; and the relocations are written before the
`PT_GNU_RELRO` page is made read-only, in the order entry 88 established, so the relative relocations that
land in `.data.rel.ro` are not what stops it. It stops at a name.

`R_X86_64_64` is new in this bundle. The loader did not handle type 1, the real object carries 3728 of
them, and without it the refusal would have been "relocation type 1 at ... is not one this loader handles",
which measures the loader rather than the gap. It is implemented as `S + A` through the same resolver every
other type goes through, so a reference it cannot resolve is still refused by name.

**What the older rows say.** The four older fixture rows print the same blocks as the previous bundle's
run, line for line once the addresses are masked, and the start-up row differs only in the
`/proc/self/maps` addresses it reads back. Both editor frames are byte-identical to the previous bundle's
run. The gate gained two rows, in the order CI will run them: the shim probe after the start-up probe, and
then the fetch and the measurement. The workflow gained the shim row in both jobs, so the `sysv64` path is
exercised on Windows as well as on Linux, and the measurement in the Linux job only: it needs a 20 MB
fetch, and the numbers it prints are properties of the file rather than of the host. The Windows shim row
has never been run. This entry does not claim it passes there, and the run after this push is what will
say.

**What this bundle does not change.** Nothing in the product path calls the loader, the crate still has no
dependencies, and the licence and adoption questions the measured object raises stay with Ayman.

**The gap list, measured on this object, grouped by the Bionic header each name comes from.** The header
table is `crates/native/tests/fixture/bionic-headers.txt`, 348 names in 45 groups, and the row fails if an
import the shim does not satisfy is missing from it. The names are the object's own imports, with their
versions, because the version is part of what has to be answered:

    the gap, by Bionic header (45 groups, 338 imports, 0 unmapped):
    gap: math.h: 35 imports: ["lround@LIBC", "modf@LIBC", "sincosf@LIBC", "asinf@LIBC", "atan2f@LIBC", "tanf@LIBC", "llround@LIBC", "lroundf@LIBC", "powf@LIBC", "acosf@LIBC", "pow@LIBC", "cosf@LIBC", "log10f@LIBC", "fmod@LIBC", "fma@LIBC", "log2f@LIBC", "sin@LIBC", "cos@LIBC", "sincos@LIBC", "atan2@LIBC", "tan@LIBC", "asin@LIBC", "acos@LIBC", "atan@LIBC", "ldexp@LIBC", "exp@LIBC", "exp2f@LIBC", "expm1@LIBC", "fmodf@LIBC", "log10@LIBC", "log@LIBC", "logf@LIBC", "log2@LIBC", "frexp@LIBC", "exp2@LIBC"]
    gap: stdio.h: 34 imports: ["fread@LIBC", "fwrite@LIBC", "ftello@LIBC", "fseeko@LIBC", "fdopen@LIBC", "setbuf@LIBC", "fseek@LIBC", "fclose@LIBC", "fopen@LIBC", "fflush@LIBC", "fileno@LIBC", "__sF@LIBC", "vsnprintf@LIBC", "vasprintf@LIBC", "__vsnprintf_chk@LIBC", "printf@LIBC", "fputc@LIBC", "__vsprintf_chk@LIBC", "ferror@LIBC", "feof@LIBC", "sscanf@LIBC", "setvbuf@LIBC", "fgets@LIBC", "clearerr@LIBC", "fprintf@LIBC", "ftell@LIBC", "rename@LIBC", "puts@LIBC", "fputs@LIBC", "vsprintf@LIBC", "snprintf@LIBC", "vfprintf@LIBC", "vsscanf@LIBC", "remove@LIBC"]
    gap: pthread.h: 29 imports: ["pthread_create@LIBC", "pthread_setspecific@LIBC", "pthread_self@LIBC", "pthread_setname_np@LIBC", "pthread_getattr_np@LIBC", "pthread_attr_getstack@LIBC", "pthread_attr_destroy@LIBC", "pthread_mutex_init@LIBC", "pthread_mutex_destroy@LIBC", "pthread_mutex_lock@LIBC", "pthread_mutex_unlock@LIBC", "pthread_mutexattr_init@LIBC", "pthread_mutexattr_settype@LIBC", "pthread_mutexattr_destroy@LIBC", "pthread_detach@LIBC", "pthread_join@LIBC", "pthread_cond_wait@LIBC", "pthread_cond_broadcast@LIBC", "pthread_cond_destroy@LIBC", "pthread_cond_signal@LIBC", "pthread_cond_timedwait@LIBC", "pthread_getspecific@LIBC", "pthread_mutex_trylock@LIBC", "pthread_key_create@LIBC", "pthread_once@LIBC", "pthread_key_delete@LIBC", "pthread_rwlock_wrlock@LIBC", "pthread_rwlock_unlock@LIBC", "pthread_rwlock_rdlock@LIBC"]
    gap: unistd.h: 26 imports: ["fsync@LIBC", "close@LIBC", "readlink@LIBC", "ftruncate@LIBC", "usleep@LIBC", "sched_yield@LIBC", "getpid@LIBC", "sysconf@LIBC", "dup@LIBC", "pread@LIBC", "pwrite@LIBC", "unlink@LIBC", "write@LIBC", "read@LIBC", "geteuid@LIBC", "__read_chk@LIBC", "fork@LIBC", "execvp@LIBC", "syscall@LIBC", "symlink@LIBC", "link@LIBC", "pathconf@LIBC", "getcwd@LIBC", "chdir@LIBC", "unlinkat@LIBC", "truncate@LIBC"]
    gap: string.h: 24 imports: ["memchr@LIBC", "strcasecmp@LIBC", "strncasecmp@LIBC", "strdup@LIBC", "strerror_r@LIBC", "strerror@LIBC", "__strncpy_chk2@LIBC", "strncmp@LIBC", "__strchr_chk@LIBC", "__memcpy_chk@LIBC", "strncpy@LIBC", "strnlen@LIBC", "strchr@LIBC", "__strcpy_chk@LIBC", "__strlen_chk@LIBC", "__memmove_chk@LIBC", "__memset_chk@LIBC", "strstr@LIBC", "strcpy@LIBC", "__strcat_chk@LIBC", "strrchr@LIBC", "strcspn@LIBC", "memrchr@LIBC", "strspn@LIBC"]
    gap: stdlib.h: 22 imports: ["strtoll@LIBC", "strtoull@LIBC", "getenv@LIBC", "strtod@LIBC", "posix_memalign@LIBC", "exit@LIBC", "srand@LIBC", "rand@LIBC", "atoi@LIBC", "calloc@LIBC", "strtoul@LIBC", "realpath@LIBC", "strtol@LIBC", "bsearch@LIBC", "qsort@LIBC", "atof@LIBC", "__ctype_get_mb_cur_max@LIBC", "strtof@LIBC", "strtold@LIBC", "strtoll_l@LIBC", "strtoull_l@LIBC", "strtold_l@LIBC"]
    gap: wchar.h: 22 imports: ["wmemchr@LIBC", "wcslen@LIBC", "mbrtowc@LIBC", "wcrtomb@LIBC", "wmemcmp@LIBC", "wcstol@LIBC", "wcstoul@LIBC", "wcstoll@LIBC", "wcstoull@LIBC", "wcstof@LIBC", "wcstod@LIBC", "wcstold@LIBC", "swprintf@LIBC", "mbsrtowcs@LIBC", "wcscoll_l@LIBC", "wcsxfrm_l@LIBC", "btowc@LIBC", "wctob@LIBC", "wcsnrtombs@LIBC", "mbsnrtowcs@LIBC", "mbtowc@LIBC", "mbrlen@LIBC"]
    gap: EGL/egl.h: 20 imports: ["eglBindAPI", "eglGetCurrentSurface", "eglMakeCurrent", "eglDestroySurface", "eglGetCurrentContext", "eglDestroyContext", "eglTerminate", "eglSwapBuffers", "eglSwapInterval", "eglGetProcAddress", "eglChooseConfig", "eglGetConfigAttrib", "eglGetDisplay", "eglInitialize", "eglQueryString", "eglCreateContext", "eglGetError", "eglCreateWindowSurface", "eglQuerySurface", "eglCreatePbufferSurface"]
    gap: sys/socket.h: 14 imports: ["setsockopt@LIBC", "listen@LIBC", "accept@LIBC", "bind@LIBC", "connect@LIBC", "getsockopt@LIBC", "recvfrom@LIBC", "sendto@LIBC", "socket@LIBC", "getpeername@LIBC", "getsockname@LIBC", "shutdown@LIBC", "sendmsg@LIBC", "accept4@LIBC"]
    gap: wctype.h: 12 imports: ["iswlower_l@LIBC", "iswspace_l@LIBC", "iswprint_l@LIBC", "iswblank_l@LIBC", "iswcntrl_l@LIBC", "iswupper_l@LIBC", "iswalpha_l@LIBC", "iswdigit_l@LIBC", "iswpunct_l@LIBC", "iswxdigit_l@LIBC", "towupper_l@LIBC", "towlower_l@LIBC"]
    gap: time.h: 11 imports: ["time@LIBC", "gmtime_r@LIBC", "localtime_r@LIBC", "localtime@LIBC", "gmtime@LIBC", "mktime@LIBC", "clock_gettime@LIBC", "strftime@LIBC", "timegm@LIBC", "nanosleep@LIBC", "strftime_l@LIBC"]
    gap: locale.h: 7 imports: ["localeconv@LIBC", "setlocale@LIBC", "newlocale@LIBC", "uselocale@LIBC", "freelocale@LIBC", "strcoll_l@LIBC", "strxfrm_l@LIBC"]
    gap: sys/stat.h: 7 imports: ["fstat@LIBC", "stat@LIBC", "lstat@LIBC", "mkdir@LIBC", "fchmod@LIBC", "utimensat@LIBC", "fchmodat@LIBC"]
    gap: android/native_window.h: 5 imports: ["ANativeWindow_fromSurface", "ANativeWindow_release", "ANativeWindow_getWidth", "ANativeWindow_setBuffersGeometry", "ANativeWindow_getHeight"]
    gap: SLES/OpenSLES.h: 4 imports: ["slCreateEngine", "SL_IID_ENGINE", "SL_IID_VOLUME", "SL_IID_PLAY"]
    gap: arpa/inet.h: 4 imports: ["inet_addr@LIBC", "inet_ntoa@LIBC", "inet_pton@LIBC", "inet_ntop@LIBC"]
    gap: dirent.h: 4 imports: ["opendir@LIBC", "readdir@LIBC", "closedir@LIBC", "fdopendir@LIBC"]
    gap: dlfcn.h: 4 imports: ["dlopen@LIBC", "dlsym@LIBC", "dlclose@LIBC", "dlerror@LIBC"]
    gap: fcntl.h: 4 imports: ["__open_2@LIBC", "open@LIBC", "fcntl@LIBC", "openat@LIBC"]
    gap: signal.h: 4 imports: ["sigaltstack@LIBC", "sigemptyset@LIBC", "sigaction@LIBC", "raise@LIBC"]
    gap: the compiler's own runtime (the compiler emits the call, no public header declares it): 4 imports: ["__cxa_finalize@LIBC", "__cxa_atexit@LIBC", "__stack_chk_fail@LIBC", "__cxa_thread_atexit_impl"]
    gap: zstd.h (the application's own static dependency, not Bionic): 4 imports: ["ZSTD_trace_compress_begin", "ZSTD_trace_compress_end", "ZSTD_trace_decompress_end", "ZSTD_trace_decompress_begin"]
    gap: netdb.h: 3 imports: ["gethostbyname@LIBC", "getaddrinfo@LIBC", "freeaddrinfo@LIBC"]
    gap: sys/epoll.h: 3 imports: ["epoll_wait@LIBC", "epoll_create@LIBC", "epoll_ctl@LIBC"]
    gap: sys/eventfd.h: 3 imports: ["eventfd@LIBC", "eventfd_read@LIBC", "eventfd_write@LIBC"]
    gap: sys/mman.h: 3 imports: ["mmap@LIBC", "munmap@LIBC", "mprotect@LIBC"]
    gap: sys/select.h: 3 imports: ["__FD_SET_chk@LIBC", "select@LIBC", "__FD_ISSET_chk@LIBC"]
    gap: syslog.h: 3 imports: ["openlog@LIBC", "syslog@LIBC", "closelog@LIBC"]
    gap: android/log.h: 2 imports: ["__android_log_write", "__android_log_print"]
    gap: libgen.h: 2 imports: ["dirname@LIBC", "basename@LIBC"]
    gap: sys/inotify.h: 2 imports: ["inotify_init1@LIBC", "inotify_add_watch@LIBC"]
    gap: SLES/OpenSLES_Android.h: 1 imports: ["SL_IID_BUFFERQUEUE"]
    gap: android/set_abort_message.h: 1 imports: ["android_set_abort_message@LIBC"]
    gap: assert.h: 1 imports: ["__assert2@LIBC"]
    gap: errno.h: 1 imports: ["__errno@LIBC"]
    gap: link.h: 1 imports: ["dl_iterate_phdr@LIBC"]
    gap: net/if.h: 1 imports: ["if_nametoindex@LIBC"]
    gap: poll.h: 1 imports: ["poll@LIBC"]
    gap: pwd.h: 1 imports: ["getpwuid_r@LIBC"]
    gap: sys/ioctl.h: 1 imports: ["ioctl@LIBC"]
    gap: sys/sendfile.h: 1 imports: ["sendfile@LIBC"]
    gap: sys/statvfs.h: 1 imports: ["statvfs@LIBC"]
    gap: sys/sysinfo.h: 1 imports: ["sysinfo@LIBC"]
    gap: sys/time.h: 1 imports: ["gettimeofday@LIBC"]
    gap: sys/wait.h: 1 imports: ["waitpid@LIBC"]
    the gap adds up: 338 grouped + 0 unmapped = 338 missing; 10 satisfied + 338 missing = 348 imports

## 90. The table widened to what the types allow, and every refusal with a reason (bundle AR)

The shim answered ten names. This bundle widens it to 212 on this host, one decision per name, and puts
the other 140 in a table of refusals with a reason each, so the loader's answer to a real object's import
is either a name it provides or a name it refuses and can explain. The measurement from entry 89 is re-run
by the same step and now reads 208 of 348 imports satisfied, 140 missing, 30 header groups, nothing
unmapped and nothing undecided: every import the loader does not provide is a name in the refusal table.

**The rule the table is built on.** A name may be provided when its signature is scalars, pointers, or
buffers the caller owns, or an opaque handle whose layout neither side inspects. A name may not be provided
when the object owns memory whose layout the two sides would have to agree on and do not, or when the
host's type is a different size or shape. The second list is the important one, and it is a list with a
reason per group rather than a silence.

**What the table gained.** 212 names, in twelve classes, printed per name with the class and the sentence
that makes it safe:

    shim table: 212 names on this host
    table by class: {"adapter": 2, "buffers": 13, "caller's struct": 6, "checked buffers": 9, "double": 19, "float": 11, "opaque FILE *": 16, "opaque handle": 13, "opaque locale_t": 7, "scalars": 36, "strings": 48, "wide characters": 32}
    host widths: pointer 8, size_t 8, long 8, wchar_t 4, time_t 8

The families, and why each is in the first category: the math functions take and return `double` or `float`,
the same width and the same IEEE format on both sides; the string and memory family take pointers to
buffers the caller owns and a count of bytes; the `strtol` and `strtod` family parse a string the caller
owns into a scalar, and the 64-bit ones are the ones that do not depend on the host's `long`; stdio is
behind an opaque `FILE *` the caller only passes back; the locale family is the opaque `locale_t` handle;
`qsort` and `bsearch` are adapters, because the comparator is the object's own code and the host's sorter
would call it with the host's convention; the fortify variants are the shim's own checks, a comparison and
then the call the object would have made anyway; `clock_gettime` and `gettimeofday` write a struct the
caller owns in the layout the object expects; `__errno` and `__stack_chk_fail` are the two entries the host
does not export the same way on both platforms; `__android_log_write` writes to this process's standard
error, so the call is observable.

**What the table refuses.** 140 names in twelve groups, each printed with its reason:

    refuses: a variable argument list: 13 names: the host's function is variadic, and a fixed-signature trampoline cannot forward an argument list it cannot see: the two conventions disagree about where those arguments are, and open, openat, fcntl and ioctl are variadic in the host's headers because their last argument is optional. openlog and closelog are not variadic, and they are here because the one call that makes them useful, syslog, is
    refuses: a va_list: 8 names: the call takes a va_list, which is an array of register-save state on this host and a pointer on the other, and there is no way to build one from a trampoline
    refuses: a struct the caller allocates and then reads: 33 names: the object allocates the struct and reads its fields, so the two sides have to agree on its layout byte for byte, and they do not: this host's struct tm carries tm_gmtoff and tm_zone where Bionic's has its own set, struct stat, struct dirent, struct passwd, struct addrinfo, struct pollfd, sigset_t and fd_set all differ in size or in field order, and a call that filled in the host's layout would hand the object a struct it would read as garbage
    refuses: the host's socket subsystem: 14 names: a socket call needs the host's socket layer initialised and its handle type, which is a file descriptor on one host and a SOCKET on the other, and the address structs it reads and writes are the host's
    refuses: a pthread type the object allocates: 29 names: pthread_mutex_t, pthread_cond_t, pthread_rwlock_t and their attributes are structs the object allocates and the C library owns; the size is the same and the internals are not, and the MSVC runtime has no pthreads at all. A mutex the loader owns is its own stage, not a name in this table
    refuses: the C++ ABI's atexit list: 3 names: the registration list belongs to whoever owns the object's shutdown: glibc exports __cxa_atexit and __cxa_finalize, the MSVC CRT exports neither, and the ordering, the dso handle and the thread safety of that list are the loader's to own before a name can be answered from the host
    refuses: the process's own exit: 1 names: exit ends the process and runs the C library's atexit handlers, and the loader has no such list yet: a call to it from inside a loaded object would end the probe rather than the object, so it is refused until the shutdown list is the loader's
    refuses: Bionic's own data symbol: 1 names: __sF is not a function: it is Bionic's array of FILE objects, and its layout is Bionic's
    refuses: the application's own dependency: 4 names: the ZSTD tracing hooks are the application's statically linked zstd, not the C runtime; they belong to the app, not to this shim
    refuses: the platform's graphics and audio stacks: 30 names: ANativeWindow, EGL and OpenSLES are the platform's window, graphics and audio stacks, not the C runtime: they need the platform's own libraries and they are their own stage
    refuses: Bionic's abort-message API: 1 names: android_set_abort_message sets the message a crash report shows; there is no such report on this host, and a call that stored the message nowhere would be a lie about what happened
    refuses: long double: 3 names: the object's long double is the x87 80-bit format in 16 bytes and this host's is 8 bytes in the MSVC C runtime, so a value parsed here would come back in a format the object would read as garbage
    refused names: 140 in 12 groups

The widths those refusals turn on are printed by the same row rather than asserted, and they are what move a
family from one table to the other per host: `long` is 8 bytes here and 4 in the MSVC C runtime, so
`strtol`, `strtoul`, `labs`, `lround`, `lroundf`, `fseek` and `ftell` are provided here and refused there;
`wchar_t` is 4 bytes here, which is what Bionic's is, and 2 there, so the 32 wide-character names are
provided here and refused there. The Windows row prints its own two tables, and this entry does not claim
what they say beyond the arithmetic: 212 names here, minus the 116 in the Linux-only module, plus the two
clocks the shim answers itself on Windows, is 98 there. That number is a prediction, labelled as one.

**The fixture.** `crates/native/tests/fixture/shim_wide_fixture.c`, 15640 bytes,
sha256 `a3c950506f12c871b7b34b037eb58e0f95cb16bbf30f68e8cf9d5ba37d1e5b0d`, built by `/usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0`. It imports
twenty names, one call into each family: `memchr`, `strchr`, `strstr`, `strncmp`, `strncpy`, `strtoll`,
`strtod`, `atoi`, `atof`, `qsort`, `bsearch`, `getenv`, `__errno`, `__memcpy_chk`, `clock_gettime`,
`gettimeofday`, `pow`, `fmod`, `__android_log_write` and `snprintf`.

`snprintf` is the one name in that list the table does not offer, and it is there on purpose. It is
variadic, and a fixed-signature trampoline cannot forward an argument list it cannot see, so the first load
of this object has to be refused, and the refusal has to name `snprintf`. The probe then adds a formatter of
its own for that one call site, which is not a printf and is not in the table, and the object's
`snprintf(buf, sizeof buf, "%d-%s", 42, "ok")` has to produce `42-ok` byte for byte. That pair is what keeps
the table a decision per name: the name is refused by the loader and the object's call still has to be
right when something supplies it.

**Printed by the widened probe, from this bundle's gate run** (`cargo run -p anyandroid-native --example
shimwide -- target/native-fixture/libshimwide.so`):

    widened shim probe (docs/DECISIONS.md entry 90)
    host: linux x86_64
    object: target/native-fixture/libshimwide.so, 15640 bytes
    shim table: 212 names on this host
    load refused: symbol: snprintf is undefined in the object and the host does not provide it
    load accepted with the probe's formatter added: 20480 bytes mapped
    resolved through the host's table: memchr true, qsort true, clock_gettime true, gettimeofday true, __errno true
    android log [4] shimwide: the widened shim wrote this line
    memchr_offset() returned 10
    strchr_offset() returned 10
    strstr_offset() returned 6
    strncmp_sign() returned 1
    strncpy_bytes() returned 1
    strtoll_value() returned 1
    strtod_value() returned 1
    atoi_value() returned 42
    atof_exact() returned 1
    qsort_sorts() returned 1
    bsearch_finds() returned 1
    getenv_known() returned 1
    errno_roundtrip() returned 1
    memcpy_chk_bytes() returned 1
    clock_gettime_reads() returned 1
    gettimeofday_reads() returned 1
    pow_exact() returned 1
    fmod_exact() returned 1
    snprintf_bytes() returned 1
    log_write_returns() returned 59
    check: the load is refused, and the refusal names snprintf, a name the table does not offer: ok
    check: memchr found the byte at offset 10 and nothing past the end: ok
    check: strchr found the byte at offset 10: ok
    check: strstr found the substring at offset 6: ok
    check: strncmp returned the right sign for equal, lower and higher: ok
    check: strncpy copied five bytes and padded the rest, byte for byte: ok
    check: strtoll parsed a negative 64-bit value and stopped at the end: ok
    check: strtod parsed an exponent and stopped at the end: ok
    check: atoi returned 42: ok
    check: atof returned 0.25 exactly: ok
    check: qsort sorted the object's own array through the object's comparator: ok
    check: bsearch found the key at index 4 and returned null for a key not there: ok
    check: getenv returned the PATH this process was given: ok
    check: __errno returned one stable pointer and the value read back: ok
    check: __memcpy_chk copied 16 bytes into a buffer of 32 and returned it: ok
    check: clock_gettime wrote a time after 2020 with nanoseconds in range: ok
    check: gettimeofday wrote a time after 2020: ok
    check: pow(2, 10) is 1024 exactly: ok
    check: fmod(7.5, 2) is 1.5 exactly: ok
    check: snprintf through the probe's formatter produced "42-ok" byte for byte: ok
    check: __android_log_write wrote a line to standard error: ok
    check: every call above resolved through the host's table, not through the object's own code: ok
    check: the table offers more than a hundred names on this host: ok
    checks: 23 of 23 passed

**The first-slice fixture, unchanged in what it checks.** It imports the ten names of entry 89 plus
`strcpy`, all of which the table now provides, so its first load is accepted where it used to be refused:

    load accepted with the table as it is: 20480 bytes mapped
    check: the table holds the ten names of the first slice: ok
    check: the object loads with the table as it is, every name it imports now provided: ok
    check: memcpy copied the bytes and returned the destination: ok
    check: memmove moved an overlapping range correctly: ok
    check: memset filled every byte and returned the destination: ok
    check: strlen returned the string's length: ok
    check: strcmp returned the right sign for lower, equal and higher: ok
    check: memcmp returned the right sign for lower, equal and higher: ok
    check: malloc gave writable memory that read back and freed: ok
    check: realloc grew the block and kept the first bytes: ok
    check: strcpy through the second load copied the string: ok
    check: every import resolved through the host's table, not through the object's own code: ok
    checks: 12 of 12 passed

**The measurement, re-run by the same step as before.** Same object, same pins, same counts added up:

    real-object probe (docs/DECISIONS.md entry 89)
    host: linux x86_64
    object: target/android-object/libmain.so, 15285456 bytes
    soname: libmain.so
    needed: ["libandroid.so", "liblog.so", "libOpenSLES.so", "libEGL.so", "libm.so", "libdl.so", "libc.so"]
    hash table: DT_GNU_HASH (gnu), 771 buckets, symoffset 349, 1024 bloom words, shift 26; the file also carries DT_HASH (sysv), 3433 symbols
    imports: 348
    first imports: ["__cxa_finalize@LIBC", "__cxa_atexit@LIBC", "__stack_chk_fail@LIBC", "memcpy@LIBC", "memmove@LIBC", "free@LIBC", "malloc@LIBC", "strlen@LIBC"]
    relocations: 49929, by type: [(1, 3728), (6, 230), (7, 944), (8, 45027)]
    imports carrying a version: 311 of 348
    imports the shim does not satisfy: 140 (first eight: ["__cxa_finalize@LIBC", "__cxa_atexit@LIBC", "pthread_create@LIBC", "eglBindAPI", "ANativeWindow_fromSurface", "__android_log_print", "ANativeWindow_release", "pthread_setspecific@LIBC"])
    modules the process stands in for: ["libandroid.so", "liblog.so", "libOpenSLES.so", "libEGL.so", "libm.so", "libdl.so", "libc.so"]
    load refused: symbol: __sF@LIBC is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it
    header table: crates/native/tests/fixture/bionic-headers.txt, 348 names in 45 groups
    the gap, by Bionic header (30 groups, 140 imports, 0 unmapped):
    [the 30 gap lines and the 208 satisfied names are elided here: the gap is printed in full in the run, and the counts are the two lines above and below]
    the gap adds up: 140 grouped + 0 unmapped = 140 missing; 208 satisfied + 140 missing = 348 imports
    refuses: a variable argument list: 13 names: the host's function is variadic, and a fixed-signature trampoline cannot forward an argument list it cannot see: the two conventions disagree about where those arguments are, and open, openat, fcntl and ioctl are variadic in the host's headers because their last argument is optional. openlog and closelog are not variadic, and they are here because the one call that makes them useful, syslog, is
    refuses: a va_list: 8 names: the call takes a va_list, which is an array of register-save state on this host and a pointer on the other, and there is no way to build one from a trampoline
    refuses: a struct the caller allocates and then reads: 33 names: the object allocates the struct and reads its fields, so the two sides have to agree on its layout byte for byte, and they do not: this host's struct tm carries tm_gmtoff and tm_zone where Bionic's has its own set, struct stat, struct dirent, struct passwd, struct addrinfo, struct pollfd, sigset_t and fd_set all differ in size or in field order, and a call that filled in the host's layout would hand the object a struct it would read as garbage
    refuses: the host's socket subsystem: 14 names: a socket call needs the host's socket layer initialised and its handle type, which is a file descriptor on one host and a SOCKET on the other, and the address structs it reads and writes are the host's
    refuses: a pthread type the object allocates: 29 names: pthread_mutex_t, pthread_cond_t, pthread_rwlock_t and their attributes are structs the object allocates and the C library owns; the size is the same and the internals are not, and the MSVC runtime has no pthreads at all. A mutex the loader owns is its own stage, not a name in this table
    refuses: the C++ ABI's atexit list: 3 names: the registration list belongs to whoever owns the object's shutdown: glibc exports __cxa_atexit and __cxa_finalize, the MSVC CRT exports neither, and the ordering, the dso handle and the thread safety of that list are the loader's to own before a name can be answered from the host
    refuses: the process's own exit: 1 names: exit ends the process and runs the C library's atexit handlers, and the loader has no such list yet: a call to it from inside a loaded object would end the probe rather than the object, so it is refused until the shutdown list is the loader's
    refuses: Bionic's own data symbol: 1 names: __sF is not a function: it is Bionic's array of FILE objects, and its layout is Bionic's
    refuses: the application's own dependency: 4 names: the ZSTD tracing hooks are the application's statically linked zstd, not the C runtime; they belong to the app, not to this shim
    refuses: the platform's graphics and audio stacks: 30 names: ANativeWindow, EGL and OpenSLES are the platform's window, graphics and audio stacks, not the C runtime: they need the platform's own libraries and they are their own stage
    refuses: Bionic's abort-message API: 1 names: android_set_abort_message sets the message a crash report shows; there is no such report on this host, and a call that stored the message nowhere would be a lie about what happened
    refuses: long double: 3 names: the object's long double is the x87 80-bit format in 16 bytes and this host's is 8 bytes in the MSVC C runtime, so a value parsed here would come back in a format the object would read as garbage
    refused names: 140 in 12 groups
    imports the loader neither provides nor refuses: []
    check: the file names itself and at least one module it needs: ok
    check: the object imports more than a hundred names, so this is a real object and not an empty one: ok
    check: the counts add up: satisfied plus missing is the total: ok
    check: the file carries relocations, and the mix adds up to the total: ok
    check: the shim satisfies at least one of its imports: ok
    check: some imports carry a version, which is what an Android object does: ok
    check: the file carries both hash tables, and the loader reads the GNU one: ok
    check: the process stands in for exactly the modules the file names: ok
    check: the load is refused: ok
    check: the refusal names a name the object imports and the shim does not satisfy: ok
    check: every import the shim does not satisfy has a Bionic header, and the group counts are the gap: ok
    check: every import the shim does not satisfy is a name the loader refuses, with a reason: ok
    checks: 12 of 12 passed

**What the older rows say.** The first two probes print the same blocks as before, line for line once the
addresses are masked, and both editor frames are byte-identical to the previous bundle's run. All seven
objects carry `PT_GNU_RELRO`, so all seven now get the read-only page, and the rows are what say the
protection did not break them. The runner's objects read as two compilers again: run #4 built
`libreal.so` at 14400 and `libdep.so` at 13600 where this gate builds 14432 and 13488, and the four older
objects are unmoved under the masked comparison. The two objects new in this bundle have only been built
here; the runner will print its own sizes and sha256s for them, and they will not be these.

**What a real NDK object's constructor would do that ours cannot yet.** This is the gap list, and the first
entry is the next thing:

- **It calls into Bionic before any of its exports are reachable.** A real constructor calls
  `__cxa_atexit` to register its destructors with the C library, takes mutexes, allocates, and on Android
  logs. None of that exists here: the host's table is what the probe hands it, there is no `libc.so` to
  resolve against, no `__cxa_atexit` list, no `__cxa_finalize` ordering, no `__cxa_guard_acquire` for a
  function-local static, no `__stack_chk_fail` for a stack protector, no `__errno`, no `malloc`, no
  `pthread_*` and no `__android_log_print`. A C++ object's destructors would never run, because they are
  registered with the C runtime at construction and this loader has no such list: `unload` runs
  `.fini_array` and `DT_FINI` only.
- **It is initialised after its dependencies, not before.** A real loader initialises a module's
  `DT_NEEDED` tree first, then the module. This loader has one level and no tree, so a constructor in an
  object with a dependency would run before the dependency's, and a `DT_FINI` would run in the wrong order
  relative to it.
- **It runs on the thread that loads it, with its thread-local block already installed.** The block is one
  allocation per process and the probe installs the thread pointer itself; a constructor that touches a
  `__thread` variable in another thread would read whatever that thread's `%fs` pointed at.
- **It may rely on `DF_1_INITFIRST`, `DF_1_GLOBAL`, `DF_1_GROUP`, `DF_1_NODELETE` and the rest.** Those
  are refused by name, which is honest but is not support.
- **The rest of the dynamic linker is still missing**: no `RELRO` split between the GOT a loader protects
  and the `.got.plt` it leaves writable under lazy binding (page granularity, and every slot is bound
  eagerly anyway), no `IFUNC`, no `COPY` relocations, no `R_X86_64_64`, `PC32`, `PLT32` or `TLS_DESC`, no
  symbol interposition or global scope order, no `RTLD_*` flags, no `dlclose` (the mapping is kept and the
  registry entry stays), no second load returning the same handle, no `DT_NEEDED` search path, and no
  Bionic, JNI or ARM anything.

**What this bundle does not change.** The three older fixtures and every row they print are what they
were, and the gate gained one row, the start-up probe, in the order CI will run it. Nothing in the product
path calls the loader.

## 91. One floor for the table, and an object row that names its own object (bundle AS)

Bundle AR passed on Linux and failed on Windows, on one check, and the check was wrong rather than the
table. This bundle makes the floor a property of the design with one number, covers the predicate with a
test that runs on either host, and makes the widened probe name the object it measured by sha256 and by the
compiler that built it, so the number entry 90 quotes can be reproduced by the row that prints it.

**The red run.** `native-loader` run #7 (run 47735932635), probe job 146356135809, step "The widened shim
probe, on Windows", the line:

    check: the table offers more than a hundred names on this host: FAILED

22 of 23 checks passed there, and the row printed `shim table: 98 names on this host`. That 98 is the
number entry 90 predicted from the source, so the table's host logic was right on the host it had never
run on: the check compared the count against 100, which is a Linux count wearing a property's name, and a
Windows host that offers 98 names is a table that works and a check that cannot pass.

**What the check asserts now.** The property is that the table is a real slice of a C runtime and not a
token list, and a property of the design has to hold on every host the loader runs on, so the floor is one
number: `shim::MIN_TABLE_NAMES`, 90. This host offers 212 names and Windows offers 98, and both clear it.
The row prints the number it compares against instead of keeping it in the check's text:

    shim table: 212 names on this host
    shim table floor: 90 names, this host offers 212, at floor: true

and the check itself:

    check: the table clears the floor of 90 names, one floor on every host, so it is a real slice of a C runtime and not a token list: ok

**The predicate, and the test that covers both hosts.** The comparison is `shim::meets_floor(count)`, not
`count > 100` written into the probe, and `crates/native/src/shim.rs` tests it against both hosts' counts
as numbers, so the 98 path is checked by a suite that runs on Linux and a future edit cannot reintroduce a
host-specific constant:

    test shim::tests::the_floor_admits_both_hosts_counts_and_rejects_a_token_list ... ok

The test asserts that 212, 98 and the floor itself pass, that one below the floor fails, that a token list
of 10 fails, that an empty table fails, and that this host's own count clears the floor. That row runs in
`cargo test --all`, which is a row the gate and the Linux CI job already carry, so the coverage costs no new
step.

**Why the object's row had to change.** Entry 90 quotes the widened fixture as 15640 bytes, and that is the
local gate's build; CI's cc 15.2.0 builds the same source to 15600 bytes, sha256
`ab27c4cda51ba245012dafa024a3551f5a3e1676fa0a60e8272c07725fee391c`, with
`native-fixture: compiler /usr/bin/cc cc (Ubuntu 15.2.0-16ubuntu1) 15.2.0` printed one line above it. The
build step was attributable and the probe row was not: it printed a size and nothing else, so the number in
the entry could not be reproduced from the row that produced it. Same source, two compilers, two byte
counts:

    local gate, cc 11.4.0: 15640 bytes sha256 a3c950506f12c871b7b34b037eb58e0f95cb16bbf30f68e8cf9d5ba37d1e5b0d
    CI,        cc 15.2.0: 15600 bytes sha256 ab27c4cda51ba245012dafa024a3551f5a3e1676fa0a60e8272c07725fee391c

Entry 90's quoted 15640 is therefore the local build, stated as such here rather than corrected there: an
entry is appended, not edited. Nothing about the table, the refusals or the checks differs between the two
builds; only the object's bytes do.

**What the widened probe prints now**, from this bundle's gate run:

    object: target/native-fixture/libshimwide.so, 15640 bytes sha256 a3c950506f12c871b7b34b037eb58e0f95cb16bbf30f68e8cf9d5ba37d1e5b0d
    object built by: /usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0, read from compiler.txt beside the object

The compiler line is read from `compiler.txt` beside the object, which `scripts/native-fixture.sh` writes
from the same string it prints, so the build step and the probe row cannot drift apart. On Windows the file
arrives with the artifact and names the Linux compiler, which is the compiler that produced the object.
The sha256 is computed by the row itself, and the row checks its own hash against two published digests
before printing one, so the digest is evidence rather than a number this file could get wrong quietly:

    check: the sha256 this row prints reproduces the published digests of "abc" and of the empty input: ok
    check: the row names the compiler that built the object it measured: ok
    checks: 25 of 25 passed

The probe now carries 25 checks rather than 23: the floor check replaces the Linux-only one, and two rows
are new, the hash's own correctness and the compiler line's presence.

**What the local gate prints, on Linux.** 1153 lines, `gate: all rows passed`. The measurement row is
unchanged in what it counts and unchanged in its numbers: `imports the shim satisfies: 208 of 348`,
`imports the shim does not satisfy: 140`, `the gap, by Bionic header (30 groups, 140 imports, 0 unmapped)`,
`refused names: 140 in 12 groups`, `the gap adds up: 140 grouped + 0 unmapped = 140 missing; 208 satisfied
+ 140 missing = 348 imports`, `checks: 12 of 12 passed`, and the load still stops at `__sF@LIBC`. The
editor rows are byte-identical to the AR run (the whole section diffs empty), which is what a bundle that
touches no rendering path should show; the two frame hashes the Windows job prints are a CI reading and
this stage predicts they are unchanged, because nothing in this bundle is on that path.

**What this bundle does not change.** The table is still 212 names on this host and the refusals are still
140 in 12 groups, untouched; no Bionic-shaped object was invented to make a name bind; no third-party code
is committed and the measured APK is still fetched at run time only; and there is no position anywhere in
this entry on adopting anything, which stays Ayman's to decide.

## 92. Bionic's FILE, owned by the loader: `__sF` and the stdio family on top of it (bundle AT)

The measurement's first blocker was `__sF@LIBC`: the object takes the address of Bionic's array of three
FILE objects and indexes it, so no pointer to the host's `FILE` can be at that address, and the host's
stdio cannot answer the calls that follow. This bundle owns the layout: the shim exports `__sF`, keeps the
host side of each stream in a registry keyed by the FILE's address, and answers the family itself.

**The source, and the tag.** Bionic at `android-14.0.0_r1`, read, not remembered:

- `libc/include/bits/struct_file.h` lines 36-42: the struct a program built for an API below 24 sees, as
  `char __private[152]` on LP64, aligned to a pointer. That is the size the object's compiler computes.
- `libc/stdio/local.h` lines 52-59 for `struct __sbuf` (`size_t _size` on LP64, line 55) and lines 61-109
  for `struct __sFILE`, with `int _flags` and `int _file` on LP64 (lines 65-71), `_ext` (86), `_up` and
  `_ur` (88-89), `_ubuf[3]` and `_nbuf[1]` (92-93), `_lb` (96), `_blksize` (99) and the field at 101 that
  was `_offset` and is now `_unused_0`.
- `libc/include/stdio.h` lines 72-76: `extern FILE __sF[] __REMOVED_IN(23)` and `#define stdout
  (&__sF[1])`, which is why an object built against an old API imports the array rather than a symbol per
  stream.
- `libc/stdio/stdio.cpp` lines 72-101: the three streams' initial flags and `_file`, through
  `MAKE_STD_STREAM`, with `_cookie` set to `__sF + fd`.

None of that is vendored: `crates/native/src/shim/bionic.rs` is our own Rust type with the line that
justifies each field in a comment. Copying Bionic's headers or source into the tree is a licence decision,
and it is Ayman's, not this stage's.

**The layout, printed by the row** (`offset_of!`, not a number written down beside the type):

    _p               0     8      _cookie         48     8      _ubuf          116     3
    _r               8     4      _close          56     8      _nbuf          119     1
    _w              12     4      _read           64     8      _lb            120    16
    _flags          16     4      _seek           72     8      _blksize       136     4
    _file           20     4      _write          80     8      _unused_0      144     8
    _bf             24    16      _ext            88    16      total          152   152
    _lbfsize        40     4      _up            104     8
                                   _ur            112     4

152 bytes is also what `char __private[152]` declares, and the row prints both and fails if the printed
total is not the constant the code uses: `bionic FILE size the header declares: 152 bytes`, `total 152`.
The array is `3 objects of 152 bytes, 456 bytes in all, stride 152`.

**The layout proven from the object's side.** The fixture carries its own copy of the struct, with a
`_Static_assert(sizeof(struct __sFILE) == 152)` of its own, and reads `__sF`'s fields at the offsets it
would read them on Android. Those numbers are checks in the row: `struct_size 152`, `stride 152`,
`__sF[0]._file 0`, `__sF[1]._file 1`, `__sF[2]._file 2`, `__sF[0]._flags 4`, `__sF[1]._flags 9`,
`__sF[2]._flags 10`. If the shim's struct and the object's disagreed by one byte anywhere, those are the
fields that would read garbage.

**`__sF` is a data symbol, not a function.** It is one entry in the table with a shape of its own, `data
symbol`, and it answers with the address of the shim's static array; the loader's `R_X86_64_64` and
`R_X86_64_GLOB_DAT` handling writes that address, so `&__sF[1]` inside the object is the shim's second
element. Pointer identity is the contract: `__sF[1]` is the FILE the object writes to, and what it writes
there is written.

**What the host can honour, and where it lives.** Nothing about the host is stored in the Bionic struct
except where Bionic itself stores it:

- A registry keyed by the FILE's address holds the descriptor, the logical position, the buffer, the
  buffering mode and the EOF and error flags.
- `_file` carries the descriptor, which is what the field means in Bionic, and `fileno` answers from the
  registry. The row checks the two agree: `fileno_file 4` and `file_field 4`.
- `_unused_0`, which was `_offset`, mirrors the logical position, which is the meaning the field had.
- `_cookie` is the FILE's own address, as Bionic sets it to `__sF + fd`; `_flags` mirrors the mode, the
  buffering and the two flags.
- The fields that describe Bionic's own buffer (`_p`, `_r`, `_w`, `_bf`, `_lbfsize`, `_lb`, `_blksize`,
  `_ext`, `_up`, `_ur`, `_ubuf`, `_nbuf`) stay zero, because the buffer is not there: it is in the
  registry. Nothing the object does reads them, and if a real object ever turned out to, that is a finding
  to write down and not to patch quietly.

**Buffering.** stdin is buffered, stdout is line-buffered and stderr is unbuffered, and `_flags` says so.
Bionic would make stdout line-buffered only when its descriptor is a terminal, which is why its initial
`_flags` for stdout is `__SWR` alone; ours is fixed, so the row's numbers are the same in a pipe as at a
terminal, and this is a deliberate difference rather than an accident.

**`setvbuf` and `setbuf` are honoured, not accepted and ignored.** A caller's buffer becomes the stream's
buffer: the bytes go into the caller's memory, and the row checks that before the flush the caller's own
memory holds them (`setvbuf_in_caller 1`) and that after it the file holds them (`setvbuf_visible 10`). A
`null` buffer asks for the shim's own memory of that size, which is what Bionic allocates, and `_IONBF`
drops the buffer entirely.

**What the table says now.** 219 names on this host, in these classes: strings 50, scalars 36, wide
characters 32, Bionic FILE 20, double 19, buffers 13, opaque handle 13, float 11, checked buffers 9,
opaque locale_t 7, caller's struct 6, adapter 2, data symbol 1. `__sF` moved out of the refusal table and
into the provided one because the loader now owns the layout the object reads; nothing else left the
refusal table, and `remove` and `rename` moved from the FILE class to `strings` because they take paths,
which is what they always took. The variadic printf and scanf families are still refused by name, and the
refusals are 139 names in 11 groups.

**The fixture.** A new object, not an extension of the widened one, so the 25 checks entry 91 covers stay
attributable to the stage that added them: `crates/native/tests/fixture/stdio_fixture.c`, built by
`scripts/native-fixture.sh` as `libstdiofixture.so`, 16560 bytes, sha256
`908d3d390f431bf4ee69edae9af5a7f423896df3d2a22cbbedb29bcf87c68d81`, cc 11.4.0 locally. It imports
`__sF` and 16 calls, and the row prints 47 checks, each one printing the number it compared: the layout
above, `fread` returning 5 items of 5 and 0 at the end with EOF set, `fseek` returning 0 and clearing EOF,
`ftell` reporting 10 with the bytes still buffered and 10 after the flush while the file on disk holds 0
and then 10, `fflush` writing, `fileno` reporting the descriptor `_file` carries, `fclose` returning 0 and
a second `fclose` on the same FILE returning -1 without closing twice, `ferror` set after a read on a
write-only handle, `fgetc` at the end returning -1 and setting the flag, `puts` moving stdout's position
by its 20 bytes and the newline, a write through `__sF[1]` and `__sF[2]` reaching the host's stdout and
stderr, and `setvbuf` as above.

**The measurement, re-run by the same step.** The object is the same one, at the same pins: 348 imports,
311 carrying a version, `imports the shim satisfies: 209 of 348`, `imports the shim does not satisfy: 139`,
`the gap, by Bionic header (30 groups, 139 imports, 0 unmapped)`, `imports the loader neither provides nor
refuses: []`, `the gap adds up: 139 grouped + 0 unmapped = 139 missing; 209 satisfied + 139 missing = 348
imports`. The stdio.h group is 11 imports where entry 90 measured 12, because `__sF` is provided now. The
first blocker is no longer a C runtime name at all: `load refused: symbol: SL_IID_ENGINE is undefined in
the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor
the host's table provides it`, which is the platform's audio stack, refused with the graphics and audio
group.

**What this bundle does not change.** The pthread, struct and graphics refusals are untouched, the
variadic families are still refused, no Bionic header or source is vendored, no Bionic-shaped object was
invented to make a name bind, no third-party code is committed and the measured APK is still fetched at run
time only. The editor rows are byte-identical to the AR run, since nothing here is on a rendering path.
There is no position anywhere in this entry on adopting anything: that stays Ayman's to decide.

## 93. The platform stacks bound at load and refused at call: tolerance and a measurement, not support (bundle AU)

The load's first blocker after entry 92 was a platform name: the object imports EGL, ANativeWindow and
OpenSLES symbols, and while they were refusals the load stopped before the object ran at all, which says
nothing about what the object would do first. This bundle separates two things that were one wall: a load
that cannot proceed, and a call that is not implemented. A load now completes past the platform names, the
first platform call becomes a measurement, and the real object's load stops later, at a name quoted below
that is not a platform name at all.

**A new shape.** `platform stand-in` is a fourth class beside provided names, refusals and data symbols
(`crates/native/src/shim/platform.rs`). Its `why`, in the table itself: a name from the platform's own
window, graphics or audio stack, bound so the load can complete: the call records the name and the stack it
belongs to and fails through the shim's own abort path, which is tolerance at load and refusal at call, not
support. A stand-in binds at load like a provided name. When the object calls it, it prints one line naming
the call and the stack, then takes the shim's own abort path, so the failure is the shim's and not the
object's own undefined behaviour.

**Three counts, not two.** The measurement row in `crates/native/examples/android.rs` prints them separately
because they mean different things, and the row's own checks now include "the counts add up: implemented plus
stand-ins plus refused is the total" and "no name is counted both as implemented and as a stand-in". From the
local gate (`cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0`, Linux x86_64):

At the commit this entry was cut on, the row printed these lines, quoted whole:

- `imports the shim provides and implements: 209 of 348`
- `imports the shim binds as a platform stand-in: 30`
- `imports the shim refuses: 109`
- `the gap adds up: 109 grouped + 0 unmapped = 109 refused; 209 implemented + 30 stand-ins + 109 refused = 348 imports`
- `shim table: 249 names on this host`

They are prose and not a block because every one of them is a number that moved as the shim grew, and a
fenced line is a line the current run still prints (entry 140).

The three mean what they say. 209 names are answered by the host and implemented here. 30 bind and fail at
the call: that is not support, it is a load that finishes and a call that reports itself. 109 are still
refused at load, unchanged in reason, and the real object's load does stop at one of them, quoted below. The
table carries 249 names: 219 implemented plus 30 stand-ins.

**Where the wall is now.** The counts are not this stage's only product. With the platform names bound, the
real object's load still stops, and it stops at a different name. From the same row, verbatim:

```record
load refused: symbol: ZSTD_trace_compress_begin is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it
the load stops at ZSTD_trace_compress_begin: import 262 of 348 in the object's order
the first platform stand-in in the object's order: eglBindAPI: import 17 of 348
the wall's group: the application's own dependency: 4 names: the ZSTD tracing hooks are the application's statically linked zstd, not the C runtime; they belong to the app, not to this shim
```

What that means: the wall moved off the platform stack. No platform name stops the load any more, and the name
it does stop at is not a C runtime name either: it is the application's own statically linked zstd, the group
entry 90 already refuses as the app's dependency rather than the C runtime's. So the next wall after this stage
is that dependency, not graphics, and the stage after this one is a choice made knowing that.

The two positions are positions in the object's import list, and the load does not walk that list: it resolves
one relocation at a time, in relocation order (`Image::load_with` calls `resolve` per relocation), so the name
a load stops at is the first refused name in relocation order. That is why refused names sit earlier in the
import list than the wall does and the load still reaches the wall. The row pins the wall by name, `the load
stops at the application's own ZSTD tracing hook, the wall after the platform names`, so a later stage that
moves the wall fails the row instead of passing quietly, the same way the child's stderr line is pinned. The
measurement row is 14 checks and passes 14 of 14.

**The stand-ins, by stack.** The probe prints these, so the numbers come from the run:

```
stand-ins in the table: 30
stand-ins in the platform's window stack (android/native_window.h): 5: ["ANativeWindow_fromSurface", "ANativeWindow_release", "ANativeWindow_getWidth", "ANativeWindow_getHeight", "ANativeWindow_setBuffersGeometry"]
stand-ins in the platform's graphics stack (EGL): 20: ["eglBindAPI", "eglGetCurrentSurface", "eglMakeCurrent", "eglDestroySurface", "eglGetCurrentContext", "eglDestroyContext", "eglTerminate", "eglSwapBuffers", "eglSwapInterval", "eglGetProcAddress", "eglChooseConfig", "eglGetConfigAttrib", "eglGetDisplay", "eglInitialize", "eglQueryString", "eglCreateContext", "eglGetError", "eglCreateWindowSurface", "eglQuerySurface", "eglCreatePbufferSurface"]
stand-ins in the platform's audio stack (OpenSLES): 1: ["slCreateEngine"]
stand-ins that are data rather than a call: 4: ["SL_IID_ENGINE", "SL_IID_VOLUME", "SL_IID_PLAY", "SL_IID_BUFFERQUEUE"]
```

Each of the 26 function stand-ins is a stand-in rather than a refusal for the same stated reason: the name is
in the platform's own library, not the C runtime, and there is no host function to trampoline to. None of
them can be honoured exactly, because honouring one would mean implementing the stack, which is its own
stage. The four interface ids are data: a data name cannot fail at a call, so they hold the one value that
claims nothing, a null pointer. That is the one place this shape is weaker than a call, and it is written in
the module: an object that reads one gets a null pointer rather than the shim's line, and what happens next
is the object's own null dereference. No name in this bundle is both a stand-in and a refusal, and the row
checks it.

**Both halves, in a subprocess.** `crates/native/tests/fixture/platform_fixture.c` is two objects. The first
imports `eglGetDisplay` and `slCreateEngine`, takes both addresses and never calls them. The second is the
same source built with `-DPLATFORM_CALL`, whose `call_egl()` calls `eglGetDisplay(0)`. `scripts/gate.sh` runs
`cargo run -p anyandroid-native --example platform -- target/native-fixture/libplatform.so
target/native-fixture/libplatformcall.so`, and the probe re-executes itself as the child that calls, so the
abort happens in a process whose status and stderr the row can read. From the gate, with one line of it in prose because the runner prints a different one: the loader's span
is 16384 bytes over four pages there against 20480 bytes over five here, which is the object's own segment
layout and moves with the compiler that lays the object out (entry 83 records the same pair for another
fixture). Everything else in the block is the same on both hosts:

```
resolved: eglGetDisplay <- the host table
resolved: slCreateEngine <- the host table
checks: 6 of 6 passed
```

The child's wait status is prose because the kernel produces it: 6 on the host this entry was cut on and 134 on
the runner. Those are one ending and not two statuses. `134 & 0x7f` is 6, SIGABRT, and `134 & 0x80` is the
WCOREDUMP bit, which the runner's kernel sets because it wrote a core for the child and this host's did not, an
rlimit and `core_pattern` difference and not the tree's (entry 142). The child was killed by signal 6, SIGABRT,
which is the shim's own abort path and not a segfault, and its first stderr line is the one above, compared word
for word against a copy of the text written into the probe
rather than read from the shim, so a change to the shim's wording fails the row instead of agreeing with
itself. The two fixture objects are prose rather than a block, because both their size and the compiler that
built them are this host's: `/usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0` built
`target/native-fixture/libplatform.so` to 13856 bytes, sha256 `f4891880ffc8b06bce6845bb9207740a6e7b804f3e3c292443c4bbcb84f8e323`,
and `target/native-fixture/libplatformcall.so` to 13896 bytes, sha256
`57a7ac03251911916848e9af40a8be3ab153a6cfddc7a91f19120b5e9c026b42`. Those are this compiler's bytes. The runner's
`/usr/bin/cc cc (Ubuntu 15.2.0-16ubuntu1) 15.2.0` builds the same two sources to different sizes, as entry 92
already records for the stdio fixture (16528 bytes there against 16560 here), so any size quoted from this
entry carries the compiler beside it.

**What stayed refused.** The group that used to hold these names, "the platform's graphics and audio stacks"
(30 names), is gone from `crates/native/src/shim/refuse.rs`, because its names are now stand-ins. Everything
else is unchanged: 109 names in 10 groups, the same groups and the same reasons as entry 92's 139 in 11, with
only that one group removed. The variadic families, the `va_list` calls, the caller-allocated structs, the
socket layer, the pthread types, the C++ atexit list, `exit`, the ZSTD hooks, Bionic's abort-message API and
`long double` are all still refused at load, and the measurement's `imports the loader neither provides,
stands in for, nor refuses: []` says no name falls between the shapes.

**The boundary, stated plainly.** This is tolerance at load and refusal at call. It is not support. A real
app's graphics path will not work: no EGL call returns a display, a context or a surface, no ANativeWindow
call touches a window, and no OpenSLES call creates an engine. The first such call aborts the process with
the line above. What this stage buys is that the loader can now reach that call and name it instead of
stopping at the load, and that the next stage knows exactly which name comes first. Implementing any of the
three stacks is its own stage, and nothing here pre-empts how it should be done.

**What this bundle does not change.** No third-party code, no vendored headers, no Bionic-shaped object
invented to make a name bind, no adoption position: licence and adoption questions stay Ayman's. The editor
rows are byte-identical to the AR run, since nothing here is on a rendering path, and the older fixture rows
are unchanged once addresses are masked. Entries 89 through 92 are untouched; the AT bundle's stdio numbers
stand as written.

## 94. The application's own dependency bound as its own kind of stand-in, and the object's start-up code still cannot run (bundle AV)

**A correction to entry 93 first.** Entry 93's "Three counts, not two" block ends with the line `shim table:
249 names on this host` and presents it as part of the measurement row's output. The measurement row does not
print that line: `crates/native/examples/android.rs` prints no table-count line at all, and the line comes
from the stdio probe (`crates/native/examples/stdio.rs`, and the shim and shimwide probes print it too), which
runs in a different step of the same gate. The number was right and the attribution was wrong, which is the
defect: a quoted block that the row it is attributed to does not print. The rule this entry keeps visibly:
every quoted block comes from one row, and when a block needs a line from another row, the block says which
row printed it. Everything else in entry 93 stands, including the counts, the stand-in list and the wall as it
stood then.

**The application's own dependency, a stand-in kind of its own.** The four ZSTD tracing hooks are not the C
runtime's and not the platform's: the application links its own zstd statically, and that library defines
them. Entry 90 refused them as "the application's own dependency", and refusing them stopped the load, which
was the wall entry 93 pinned. This bundle gives them the stand-in treatment with their own class,
`application dependency stand-in`, and their own reason in the table
(`crates/native/src/shim/appdep.rs`): a name the application's own statically linked library defines, not the
C runtime and not the platform, bound so the load can complete: the call records the name and fails through
the shim's own abort path, and in a real run the application's own library is what provides it. So the
loader does not invent them as its own: the load completes, and a call reports that the name belongs to the
application's library. Nothing here compresses or decompresses anything, and the refusal group is gone from
`refuse.rs` because its four names now bind.

**The counts, each from the row that prints it.** From `cargo run -p anyandroid-native --example android` in
the local gate (`cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0`, Linux x86_64):

At the commit this entry was cut on, the row printed these lines, quoted whole:

- `imports the shim provides and implements: 209 of 348`
- `imports the shim binds as a platform stand-in: 30`
- `imports the shim binds as an application-dependency stand-in: 4: ["ZSTD_trace_compress_begin", "ZSTD_trace_compress_end", "ZSTD_trace_decompress_end", "ZSTD_trace_decompress_begin"]`
- `imports the shim refuses: 105`
- `the gap adds up: 105 grouped + 0 unmapped = 105 refused; 209 implemented + 30 platform stand-ins + 4 app-dependency stand-ins + 105 refused = 348 imports`
- `refused names: 105 in 9 groups`
- `imports the loader neither provides, stands in for, nor refuses: []`

They are prose and not a block because every one of them is a number that moved as the shim grew, and a
fenced line is a line the current run still prints (entry 140).

The four numbers now mean four things and the row's checks hold them apart: 209 implemented, 30 platform
stand-ins, 4 application-dependency stand-ins, 105 refused, and no name counted in two places at once. The
table is 253 names. That number is printed by the shim, stdio and shimwide probes, not by the measurement row:
`shim table: 253 names on this host` (`crates/native/examples/stdio.rs` in this run), and the platform probe
prints the split that makes it add up, `stand-ins in the table: 30`, `stand-ins of the other kind, the
application's own dependency: 4`, `implemented names in the table: 219`, so 219 + 30 + 4 = 253. Refusals went
from 109 in 10 groups to 105 in 9: the group removed is the application's own dependency, four names, and
every other group and reason is unchanged.

**The wall moved again.** Binding the four hooks did not let the load finish; it moved the name it stops at.
From the same row:

```record
load refused: symbol: __cxa_thread_atexit_impl is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it
the load stops at __cxa_thread_atexit_impl: import 342 of 348 in the object's order
the first platform stand-in in the object's order: eglBindAPI: import 17 of 348
the wall's group: the C++ ABI's atexit list: 3 names: the registration list belongs to whoever owns the object's shutdown: glibc exports __cxa_atexit and __cxa_finalize, the MSVC CRT exports neither, and the ordering, the dso handle and the thread safety of that list are the loader's to own before a name can be answered from the host
```

The wall is now the C++ ABI's thread atexit registration, refused for the reason entry 90 already gave: that
list has to be the loader's own before a name can be answered from the host. The row pins this name now
(`the load stops at the C++ ABI's thread atexit registration, the wall after the application's own
dependency`), so the next move is a failing check rather than a quiet change.

**The object's start-up code, run for the first time: it did not run.** `crates/native/examples/objectinit.rs`
is the new row. A load runs `DT_INIT` and then `DT_INIT_ARRAY`, so the load is the first time the object's own
code runs; the row runs that load in a child of itself with a hard 60 second timeout, kills the child if it is
still running, and prints the child's status, its stdout, its stderr and the last line it printed. It runs two
children, because one outcome is not a report: the measured object, and the start-up fixture whose
initializers entry 88 measured. From the gate, verbatim:

The row also prints how long each child took, which is a wall-clock measurement and therefore prose: 0.05
seconds on the host this entry was cut on, and a number the runner decides for itself (entry 142).

```record
---- child: object: target/android-object/libmain.so
child exit status: ExitStatus(unix_wait_status(0))
child exit code: Some(0), signal: None
child stdout, 1 lines:
  | load refused: symbol: __cxa_thread_atexit_impl is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it
child stderr, 0 lines:
the last line the child printed: "load refused: symbol: __cxa_thread_atexit_impl is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it"
---- child: fixture: target/native-fixture/libinit.so
child exit status: ExitStatus(unix_wait_status(0))
child exit code: Some(0), signal: None
child stdout, 5 lines:
  | DT_INIT: 0x10e0, DT_INIT_ARRAY: 2 entries
  |   DT_INIT_ARRAY[0] at 0x7f0a37895070
  |   DT_INIT_ARRAY[1] at 0x7f0a378950b0
  | load accepted: 20480 bytes mapped, 4 symbols resolved
  | started: true: DT_INIT and every DT_INIT_ARRAY entry returned
```

Two values in that quote are the machine's and not the tree's, and they are named here so the quote cannot be
read as a claim about the next run: the two `DT_INIT_ARRAY` addresses are the loader's choice under ASLR and
differ on every run of the same binary on the same machine, and the mapping span beside them is the host's, the
same span that moves between the two compilers in entry 93. The quote is a verbatim record of one run and says
so; entry 142 writes the rule that lets a `record` block hold a one-run value and why a `log` block may not.

The row then prints its four check lines and `checks: 4 of 4 passed`; they are left out of the block above so
that every line in it is a line a child wrote. That is the honest result of this stage: the object's own code still does not run. Its load refuses at
`__cxa_thread_atexit_impl` before a single initializer is reached, the child exits 0 because the refusal is
reported and not a crash, and the second child is what makes that readable as the object's outcome rather
than the row's: under the same table the fixture's `DT_INIT` and both `DT_INIT_ARRAY` entries ran and
returned, `started: true`, so the machinery runs start-up code and the measured object does not get that far.
The row's checks are the timeout on both children, the fixture's `started: true`, and an outcome from the
object's child; none of them asserts that the object starts, because it does not.

**The boundary.** The loader now binds the application's own dependency at load and refuses it at call, and
the object's own code still cannot run, because the load stops earlier, at the C++ ABI's thread atexit
registration. The next stage is that registration list: the loader has to own it before this object's
initializers can be reached at all. Nothing in this bundle implements zstd, and nothing here is a position on
whether the loader should ever carry it: in a real run the application's library provides those four names.

**What this bundle does not change.** No third-party code, no vendored headers, no Bionic-shaped object
invented to make a name bind, no adoption position: licence and adoption questions stay Ayman's. The measured
APK is fetched at run time only, with its pinned sha256 printed by `scripts/android-object.sh`. The editor
rows are byte-identical to the AR run, since nothing here is on a rendering path, and the older fixture rows
are unchanged once addresses are masked. Entries 89 through 93 are untouched apart from the correction
paragraph at the head of this entry.

## 95. The C++ ABI's atexit list owned by the loader: order, dso scoping, and the object's start-up code still blocked (bundle AW)

**What the specification says, and where.** The Itanium C++ ABI, section 3.3.6.3 ("Runtime API"), read
directly rather than from memory. Of the registration: `extern "C" int __cxa_atexit(void (*f)(void *),
void *p, void *d);` and "This registration ... is intended to cause the call f(p) when DSO d is unloaded,
before all such termination calls registered before this one. It returns zero if registration is
successful, nonzero on failure." Of the finalize: "When __cxa_finalize(d) is called, it should walk the
termination function list, calling each in turn if d matches __dso_handle for the termination function
entry. If d == NULL, it should call all of them." Of order and repetition: "the destructors must be called
by __cxa_finalize() in the opposite of the order in which they were enqueued by __cxa_atexit", and
"Multiple calls to __cxa_finalize shall not result in calling termination function entries multiple times;
the implementation may either remove entries or mark them finished." The same section has the linker define
a hidden `__dso_handle` and put `__cxa_finalize(&__dso_handle)` first in the FINI list, and requires that
"__cxa_atexit and __cxa_finalize must both manipulate the same termination function list, they must be
defined in the implementation's runtime library, rather than in the individual linked objects".

One correction to the brief: the third name is not in the ABI text at all. `__cxa_thread_atexit_impl` is
glibc's own entry point for the thread-local variant, and "the handler runs when the calling thread exits"
is glibc's semantics rather than the specification's. It is implemented here on glibc's semantics, and the
entry says where the specification stops.

**What the loader owns, and what it cannot do yet.** The registration list is this shim's own, in
`crates/native/src/shim/atexit.rs`, not the host's: forwarding would put the object's handlers on the host's
list, which runs at the host's exit with the host's dso handle, and the MSVC CRT exports neither name.
Owned here and measured: registration with a return of zero, the reverse order, the dso scoping, "not twice"
(entries are removed when they run), a null finalize running every remaining handler, and the loader's own
unload path. That last one is real rather than nominal: `Image::unload` reads the object's own `__dso_handle`
symbol, and runs that dso's handlers before `fini_array`, which is the order the specification's FINI-list
requirement implies. Not done: nothing runs a thread's thread-local handlers when that thread exits, because
a thread's exit is not something this loader is told about. The per-thread list exists and
`shim::atexit::run_thread_locals` is the entry point that runs it; the probe calls that entry point so the
order can be measured, and this paragraph is the limit rather than a handler that runs at the wrong time.

**The order and the scoping, proven.** The fixture (`crates/native/tests/fixture/atexit_fixture.c`) registers
three handlers on its own dso handle in the order one, two, three (tags 1, 2, 3), one handler on a second
handle (tag 4), and one for the calling thread (tag 5), and appends each tag to a log the probe reads out of
the object's own memory. From `cargo run -p anyandroid-native --example atexit` in the local gate, with the
object built by `cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0` (`libatexitfixture.so` 14848 bytes sha256
d541ed31c04696d8d8772677ee57dc0ce8c68a061e0c61439e29f2312809a550):

```
register_own returned 0 (0 means all three registered)
register_other returned 0 (0 means registered)
registrations waiting: 4
atexit: handler three
atexit: handler two
atexit: handler one
after finalize_own, registrations waiting: 1
the order the handlers ran in: [3, 2, 1]
atexit: handler of the other dso
after finalize_null, registrations waiting: 0
the order the handlers ran in: [3, 2, 1, 4]
register_thread_local returned 0 (0 means registered)
registrations waiting: 1
atexit: thread-local handler
after this thread's handlers ran, registrations waiting: 0
the order the handlers ran in: [3, 2, 1, 4, 5]
second image: register_own returned 0
second image: registrations waiting: 3
second image: the log before unload: []
atexit: handler three
atexit: handler two
atexit: handler one
second image: the log after unload: [3, 2, 1]
second image: registrations waiting: 0
```

The row's four checks pass, and each expected order is written into the probe from the fixture's source
rather than taken from a previous run: finalizing one dso runs its own handlers in reverse and only those
(`[3, 2, 1]`); a null finalize runs what was left and nothing twice (`[3, 2, 1, 4]`); the thread-local
handler runs only when that thread's list is run, and last (`[3, 2, 1, 4, 5]`); and unloading an image runs
that dso's handlers with no explicit finalize (`[3, 2, 1]`). On Windows the row runs too, and the thread-local
part is the same code path: it is glibc's name for the function, but the list is the shim's, so the host's
runtime has nothing to do with it. What Windows cannot do is the same thing Linux cannot: run the list at a
thread's exit.

**The counts, each from the row that prints it.** From the measurement row:

At the commit this entry was cut on, the row printed these lines, quoted whole:

- `imports the shim provides and implements: 212 of 348`
- `imports the shim binds as a platform stand-in: 30`
- `imports the shim binds as an application-dependency stand-in: 4`
- `imports the shim refuses: 102`
- `the gap adds up: 102 grouped + 0 unmapped = 102 refused; 212 implemented + 30 platform stand-ins + 4 app-dependency stand-ins + 102 refused = 348 imports`
- `refused names: 102 in 8 groups`

They are prose and not a block because every one of them is a number that moved as the shim grew, and a
fenced line is a line the current run still prints (entry 140).

Three names moved from refused to implemented: `__cxa_atexit`, `__cxa_finalize` and
`__cxa_thread_atexit_impl`. The table is 256 names, printed by the stdio probe as `shim table: 256 names on
this host` (not by the measurement row, which prints no table count), and the platform probe prints the split
that makes it add up: `implemented names in the table: 222`, 30 platform stand-ins, 4 application-dependency
stand-ins, so 222 + 30 + 4 = 256. Refusals went from 105 in 9 groups to 102 in 8; the group removed is the
C++ ABI's atexit list, and every other group and reason is unchanged.

**The wall moved again, and the object's start-up code still does not run.** From the start-up row:

The row also prints how long the child took, which is a wall-clock measurement and therefore prose: 0.05
seconds on the host this entry was cut on, and a number the runner decides for itself (entry 142).

```record
---- child: object: target/android-object/libmain.so
child exit status: ExitStatus(unix_wait_status(0))
child exit code: Some(0), signal: None
child stdout, 1 lines:
  | load refused: symbol: pthread_create@LIBC is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it
child stderr, 0 lines:
the last line the child printed: "load refused: symbol: pthread_create@LIBC is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it"
```

And the wall's identity and group from the measurement row:

The load stopped at `the load stops at pthread_create@LIBC: import 16 of 348 in the object's order`, and the first platform stand-in in the object's order is a line the row
still prints:

```
the first platform stand-in in the object's order: eglBindAPI: import 17 of 348
```

and the group it stopped in, quoted whole from the record at the commit
this entry was cut on:

```record
the wall's group: a pthread type the object allocates: 29 names: pthread_mutex_t, pthread_cond_t, pthread_rwlock_t and their attributes are structs the object allocates and the C library owns; the size is the same and the internals are not, and the MSVC runtime has no pthreads at all. A mutex the loader owns is its own stage, not a name in this table
```

So the third wall: the load now stops at `pthread_create@LIBC`, import 16, in the pthread group the refusal
table already describes, and the object's initializers are still never reached. This is a negative result and
it is recorded as one. The next stage is a mutex and thread the loader owns, not graphics, and the row pins
this name (`the load stops at a pthread call, the wall after the C++ ABI's atexit list`) so the next move is a
failing check rather than a quiet change.

**The boundary.** The loader now owns the C++ ABI's atexit list: registration, reverse order, dso scoping,
one-run-only, a null finalize, and the unload path that reads the object's own `__dso_handle`. It does not run
a thread's list at thread exit, and it does not answer a single pthread name, so the object's own code still
does not start. Nothing here implements threads, mutexes or zstd, and nothing here is a position on adopting
anything.

**What this bundle does not change.** No third-party code, no vendored headers, no Bionic-shaped object
invented to make a name bind, no adoption position: licence and adoption questions stay Ayman's. The measured
APK is fetched at run time only, with its pinned sha256 printed by `scripts/android-object.sh`. The editor
rows are byte-identical to the AR run, and the older fixture rows are unchanged once addresses are masked.
Entries 89 through 94 are untouched.

## 96. The pthread subset the object needs, in Bionic's layouts, and the wall moves to the log call (bundle AX)

**The layouts, cited and printed.** Bionic's `libc/include/bits/pthread_types.h` at `android-14.0.0_r1`, read
rather than recalled. The probe prints the table it implements:

```
the layouts, from Bionic's bits/pthread_types.h at android-14.0.0_r1:
  pthread_mutex_t       40 bytes  bits/pthread_types.h line 77: int32_t __private[10]
  pthread_cond_t        48 bytes  bits/pthread_types.h line 65: int32_t __private[12]
  pthread_rwlock_t      56 bytes  bits/pthread_types.h line 89: int32_t __private[14]
  pthread_attr_t        56 bytes  bits/pthread_types.h lines 38-45: flags, stack_base, stack_size, guard_size, sched_policy, sched_priority, __reserved[16]
  pthread_mutexattr_t    8 bytes  bits/pthread_types.h line 75: long
  pthread_condattr_t     8 bytes  bits/pthread_types.h line 71: long
  pthread_key_t          4 bytes  bits/pthread_types.h line 73: int
  pthread_t              8 bytes  bits/pthread_types.h line 107: long
```

One correction to the brief: a Bionic mutex is not an int. It is `int32_t __private[10]`, 40 bytes, the same
size as glibc's and with entirely different internals. The difference this stage is built on is the layout
and the initializer, not the width, and the record says so rather than repeating the smaller number.

The object owns that memory, so the shim writes only inside it: a mutex's first four bytes carry a magic
word, the next four the mutex's type, and the eight after them the id of the state this shim keeps for it.
The state itself, the blocking and the owner check, live in the shim. A mutex still holding zeros is one the
object declared with `PTHREAD_MUTEX_INITIALIZER` (pthread.h line 59, where the first word is the type and
`PTHREAD_MUTEX_NORMAL` is 0), and it is initialised on first use.

**The size contract proved from the object's side.** The fixture compiles with the host's headers, so its own
`pthread_mutex_t` would be glibc's and would prove nothing. It declares Bionic's shapes by hand, the way the
FILE fixture carried its own copy of the struct, and puts a canary immediately after the mutex. From the gate:

```
the fixture's own sizeof(bionic_mutex_t): 40
mutex_roundtrip: 0 (0 means init, lock, unlock and destroy all returned 0)
the canary after the mutex: 0x5151515151515151
thread_roundtrip: 0x5eee (the start routine returns its argument plus one, so 0x5eed becomes 0x5eee)
pthread_self, twice: 1 (zero if the two calls disagreed)
once_twice: 1 (the routine runs once however often it is asked)
key_roundtrip: 0xbeef (0xbeef is the value the thread set, written by its destructor)
```

Seven checks, all passing: the fixture and the shim agree that a Bionic mutex is 40 bytes; init, lock, unlock
and destroy return 0; the canary after those 40 bytes is untouched, which is what catches a shim that wrote
past the object's memory; a thread started through the shim returns its start routine's value through
`pthread_join`; `pthread_self` answers with the same handle twice; the once routine runs exactly once across
two calls; and a key's destructor runs when the thread that set the value finishes.

**Threads and TLS: who owns what.** The shim owns the thread handle, so `pthread_self` answers with a slot in
its own table rather than the host's thread id, and the value `pthread_create` writes is that same slot. The
shim owns the start routine's convention: it is called as the object's own `extern "sysv64"` function with the
object's argument, and its return value is stored so `pthread_join` can hand it back. The shim owns the key
destructors, which is the part the host cannot do for it: a thread's exit is not something this loader is told
about, so the wrapper the shim starts runs the destructors itself when the start routine returns, in POSIX's
four rounds. The host owns the threads, the blocking and the scheduling, which is the part it does better. On
Windows the same code path runs, because none of those four are the host's to own; the one thing Windows
cannot do is `pthread_exit`, and the shim says so instead of pretending: a start routine that calls it there
fails through the shim's abort path with that reason.

**What is implemented and what is still refused, and why.** 19 of the object's pthread imports are answered:
`pthread_create`, `pthread_join`, `pthread_detach`, `pthread_self`, `pthread_equal`, `pthread_exit`, the mutex
family (`init`, `destroy`, `lock`, `trylock`, `unlock`, and the attribute's `init`, `destroy`, `settype`),
`pthread_once`, the key family (`key_create`, `key_delete`, `getspecific`, `setspecific`), and the attribute's
`init`, `destroy`, `setstacksize`, `getstacksize`, plus `pthread_setname_np`. Ten of the object's pthread
imports are left refused, and the record names them rather than leaving a gap: the five condition variables
(`pthread_cond_wait`, `pthread_cond_broadcast`, `pthread_cond_signal`, `pthread_cond_destroy`,
`pthread_cond_timedwait`), the three rwlock calls (`pthread_rwlock_rdlock`, `pthread_rwlock_wrlock`,
`pthread_rwlock_unlock`), `pthread_getattr_np` and `pthread_attr_getstack`. Conditions and rwlocks did not fit
this stage honestly: a condition variable's wait has to release the mutex, block and reacquire it against the
shim's own mutex state, and an rwlock needs reader counting with writer preference; both are their own stage
with their own fixtures, and half-answering them would be worse than refusing them. `pthread_getattr_np` is
refused because it has to report a real stack, and the shim does not track the host's stack for a thread it
started.

**The counts, each from the row that prints it.** From the measurement row:

At the commit this entry was cut on, the row printed these lines, quoted whole:

- `imports the shim provides and implements: 231 of 348`
- `imports the shim binds as a platform stand-in: 30`
- `imports the shim binds as an application-dependency stand-in: 4`
- `imports the shim refuses: 83`
- `the gap adds up: 83 grouped + 0 unmapped = 83 refused; 231 implemented + 30 platform stand-ins + 4 app-dependency stand-ins + 83 refused = 348 imports`

They are prose and not a block because every one of them is a number that moved as the shim grew, and a
fenced line is a line the current run still prints (entry 140).

The table is 280 names, printed by the stdio probe as `shim table: 280 names on this host`, and the platform
probe prints the split: `implemented names in the table: 246`, 30 platform stand-ins, 4 application-dependency
stand-ins, so 246 + 30 + 4 = 280. Nineteen names moved from refused to implemented. The same row also prints
`refused names: 102 in 8 groups`, which is the table's refusals and not the object's: the object imports 83 of
them, and the two numbers are printed by the same row for that reason, so a reader does not mistake one for
the other.

**The wall moved again, and the object's start-up code still does not run.** From the start-up row:

The row also prints how long the child took, which is a wall-clock measurement and therefore prose: 0.05
seconds on the host this entry was cut on, and a number the runner decides for itself (entry 142).

```record
---- child: object: target/android-object/libmain.so
child exit status: ExitStatus(unix_wait_status(0))
child exit code: Some(0), signal: None
child stdout, 1 lines:
  | load refused: symbol: __android_log_print is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it
child stderr, 0 lines:
the last line the child printed: "load refused: symbol: __android_log_print is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it"
```

And from the measurement row:

The load stopped at `the load stops at __android_log_print: import 19 of 348 in the object's order`, in the group quoted whole from the record at the commit this entry was
cut on:

```record
the wall's group: a variable argument list: 13 names: the host's function is variadic, and a fixed-signature trampoline cannot forward an argument list it cannot see: ...
```

So the fourth wall is the log call, at import 19, in the variadic group the refusal table already describes,
and it stays refused. Forwarding a variadic call is a stage of its own: the shim would have to read the
object's argument list in the object's convention and re-issue it in the host's, and a fake formatter in its
place would be a lie about what the object's logging did. The row pins the name (`the load stops at the log
call, the wall after the pthread calls`), so the next move fails a check rather than passing quietly.

**The boundary.** The loader now answers the pthread subset the object needs to reach its initializers: the
mutex family, threads with join and the start routine's convention, the once flag, the keys with their
destructors at thread exit, and the attribute calls it uses. It does not answer conditions, rwlocks, a
thread's stack attributes, or any variadic call, and because the log call is refused, the object's own
initializers are still never reached. That is the honest state: four walls have moved and the fifth is a
formatter this loader does not have.

**What this bundle does not change.** No third-party code, no vendored headers, no Bionic-shaped object
invented to make a name bind, no adoption position: licence and adoption questions stay Ayman's. The measured
APK is fetched at run time only, with its pinned sha256 printed by `scripts/android-object.sh`. The editor
rows are byte-identical to the AR run, and the older fixture rows are unchanged once addresses are masked.
Entries 89 through 95 are untouched.

## 97. The variadic entries forwarded through the object's own register save area (bundle AY)
**Correction, added with this bundle.** Entries 89 and 90 each appeared twice from commit `1ddd1df` onward:
that commit appended 90 copy A, 89 copy 2 and 90 copy B in a single hunk, and the duplication was already in
the AR bundle rather than in how the bundle was applied. This commit removes the duplicate pair, the second
`## 89.` and the second `## 90.`, which are contiguous. Copy B was an earlier draft of entry 90 whose
measurement block is entry 87's probe: it opens "real-object probe (docs/DECISIONS.md entry 87)" and
describes `libreal.so` and `libdep.so` with 4 relocations and `checks: 10 of 10 passed`, and it carries no
android-object measurement and no object checks block at all. Copy A is the one that stays, because its
numbers are the AR run's own: 208 satisfied and 140 missing with the same first eight, `the gap adds up: 140
grouped + 0 unmapped = 140 missing; 208 satisfied + 140 missing = 348 imports`, `refused names: 140 in 12
groups`, `checks: 12 of 12 passed`. The removed text is recoverable at `1ddd1df`. Two other gaps in the
numbering are not losses: entry 59 is absent because `200f80f`'s AA0 entry was replaced in place by entry 60
three seconds later, so the AA0 text survives in history, and 28 was never used, because `2dc6d4a` jumped
from 27 to 29.


**Both conventions, cited.** The object's side is the System V AMD64 convention: integer arguments in `rdi`,
`rsi`, `rdx`, `rcx`, `r8`, `r9`, floating-point arguments in `xmm0`..`xmm7`, the rest on the stack above the
return address (System V Application Binary Interface, AMD64 Architecture Processor Supplement, section 3.2.3,
"Parameter Passing"), and a `va_list` there is `struct { unsigned gp_offset; unsigned fp_offset; void
*overflow_arg_area; void *reg_save_area; }` (section 3.5.7). The host's side is the same convention on Linux,
which is why the forward is a plain call to the host's own `vsnprintf`. On Windows it is not: the Microsoft
x64 convention passes the first four arguments in `rcx`, `rdx`, `r8`, `r9`, the rest in an eight-byte slot
array, and a `va_list` there is a pointer into that array with no register save area at all. Building one from
this save area means knowing every argument's type first, so that conversion is not in this stage and the
forward says so rather than printing something close.

**What the row prints about the save area.** Each variadic entry is an assembly stub
(`crates/native/src/shim/variadic.rs`) that saves the fourteen registers, builds the `va_list`, and calls the
Rust forward. From the gate:

```
the save area the stubs build: 176 bytes, 6 general registers at offsets 0..47, 8 vector registers at offsets 48..175
the va_list sits at rbp-48: gp_offset 24, fp_offset 48, then the overflow area and the save area
gp_offset per entry, as the fixture's call sites declare it and not as any row here measures it: snprintf 24 (three named), printf 8 (one), __android_log_print 24 (three)
```

The row prints this line today; it changed since the commit this entry was cut on, and the block quotes the
current wording whole (entry 140).

`fp_offset` starts at 48 for every entry, because none of the named arguments is floating-point; `gp_offset`
is eight times the entry's named integer arguments, which is why it is a property of the entry and each one
has its own stub. The overflow area is `rbp+16`, the first stack argument.

**The names answered, and the ones still refused.** Answered: `snprintf`, `printf`, `vsnprintf`, `vsprintf`
and `__android_log_print`. `printf` formats into a buffer that starts at 512 bytes and grows to one more than
the formatter reports until the text fits, so no line is cut and its return value is the length that reached
the stream; it then writes the stream out, because nothing here implements `exit` and a tail left in the
stream's buffer would be lost, where a device holds it until the buffer fills or `fflush` runs. `vsnprintf` and `vsprintf` need no stub: the object built the `va_list` itself and
on this host it is the same structure the host's function reads. Still refused, name by name and each for its
own reason, in the refusal table: `fprintf`, because reaching the host's stream means going through this
shim's Bionic FILE registry, which the formatting path cannot do without a second stage; `sscanf`, because
reading arguments is a different contract from writing them; `open`, `openat`, `fcntl`, `ioctl` and `syscall`,
because they are variadic in the host's headers with an optional last argument; `openlog`, `closelog` and
`syslog`, because the call that makes them useful is variadic and is not forwarded; and in the `va_list`
group, `vfprintf`, `__vsnprintf_chk`, `__vsprintf_chk`, `vsscanf` and `vfscanf`, which take a list the object
built or add a destination size this stage does not check.

**The fixture's cases, produced against expected.** The expected strings are literals in the fixture's source,
and what the shim produced is read back out of the object's own buffers:

```
nine integers: six registers and three on the stack: ints_case returned 17
  produced: "1 2 3 4 5 6 7 8 9"
  expected: "1 2 3 4 5 6 7 8 9"
nine doubles: eight vector registers and one on the stack: floats_case returned 53
  produced: "1.500 2.500 3.500 4.500 5.500 6.500 7.500 8.500 9.500"
  expected: "1.500 2.500 3.500 4.500 5.500 6.500 7.500 8.500 9.500"
a string, a width and a value, walked out of order: mixed_case returned 21
  produced: "name=shim width=7  42"
  expected: "name=shim width=7  42"
the literal case: literal_case returned 16
  produced: "literal: 0x2a 42"
  expected: "literal: 0x2a 42"
```

A sixth case is the one the growth and the copy exist for, and it is the only one that would fail if the
`va_list` descriptor were walked once and not restored. The row prints lengths and fingerprints rather than
the line itself, and those numbers are this host's C runtime formatting the fixture's own text, so they are
prose: the case returned 736, produced 736 bytes with sha256
`c30eb7e1414b0b8a00fe364a6ed107bebd87841eedad6a00084a24d3d545e91a`, and expected 736 bytes with the same
digest; the first 32 bytes were `1/a/1.50;2/b/2.50;3/c/3.50;4/d/4` and the last 32
`50;8/h/8.50;9/i/9.50;10/j/10.50;`, with the 672 bytes between them elided, the two digests being the
comparison. A host whose formatter disagrees about any spec the fixture uses moves both digests together, so
the row stays green while the numbers change; that is why they cannot be a block (entry 141).

736 bytes, with ints, strings and doubles, and the fixture's literal is the same eight groups of ten. The
check is that the two hashes are equal and the two lengths are equal, so a difference anywhere in the line
fails it, and the two 32-byte ends are printed so a reader can see the shape without a paste of 736 bytes
that would not be the whole line anyway. This is the case that distinguishes a forward that copies the
descriptor from one that does not: the first pass stops when 512 bytes are too few, and the second pass has
to read the same arguments again from the save area the stub filled. Seven checks pass. The nine-integer case puts three arguments in the overflow area; the
nine-double case puts the ninth there and uses all eight vector registers; the mixed case takes a width from
an argument; the literal case is compared with a string the fixture wrote out, not with a string the shim
produced; and the long case is the only one whose output does not fit the first buffer. The fixture
was built by `cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0` (`libvariadicfixture.so` 14776 bytes sha256
80a7a4ed2c333eb0c3e86fed1780ffcd1d198a0dcfcc54a52b2ea56f1a5e48c2).

**The log call, in the shape this project already prints.** `__android_log_print` formats through the same
path and writes the line where the shim's stderr goes, in the log shape the project already uses:

```
I(    4): shim: log: 7 ok 1.25
```

Its buffer and its return value are the device's, not this project's invention. liblog's
`__android_log_print` (`liblog/logger_write.cpp`, android-14.0.0_r1) formats with `vsnprintf(buf,
LOG_BUF_SIZE, fmt, ap)` into `#define LOG_BUF_SIZE 1024` and then `return 1;`, whatever the length. So this
entry keeps the same 1024 bytes and the same return, and the row prints both:

```
the log call formats into the device's own 1024 bytes (liblog's LOG_BUF_SIZE), so its text is cut at 1023 bytes and it returns 1, as liblog's __android_log_print returns 1
log_case returned 1, which is what liblog's __android_log_print returns for a line it wrote
```

The cut at 1023 bytes is the device's cut, which is why it is kept rather than grown away. What a device does
that this does not: it first asks `__android_log_is_loggable(prio, tag, ANDROID_LOG_VERBOSE)` and returns
`-EPERM` without writing when the tag is filtered out, and `logd` stamps the line with a timestamp, the
process id and the thread id, filters it by tag and priority, and keeps it in a ring buffer that `logcat`
reads. Here nothing is filtered, so the return is always 1, and the line goes to stderr with no timestamp, no
pid or tid, and nothing for a reader to attach to.

**Where Bionic's formatter and this host's disagree.** The object's text is now formatted by the host, so a
format spec the two implement differently is a divergence the fixture cannot see, because the fixture uses
only specs both agree on. Bionic's `vfprintf` (`libc/stdio/vfprintf.cpp`, android-14.0.0_r1) does four things
worth checking against this host, and the row measures all four rather than asserting them. Every one of
those measurements is this host's C runtime answering, so they are prose, and entry 141 records the one that
moved on the CI runner. Measured on the host this entry was cut on, whose C runtime is glibc 2.35
(`ldd --version`) and whose compiler is named above: `%b` with 42 returned 6 and printed `101010`; `%w8d` with
42 returned 4 and printed `%w8d`; `%'d` with 1234567 returned 7 and printed `1234567`; `%D` with 42 returned
2 and printed `%D`; `%m` returned 7 and printed `Success`; and `abc%n` with a pointer returned 3 and wrote 3
through the pointer.

What that settles: `%b` agrees, which I expected to be a divergence and is not, because this glibc prints
binary too; `%w8`..`%w64` (Bionic's own width modifiers) and the `%D`/`%O`/`%U` aliases diverge, and a real
object built against Bionic's headers could use either, so its text would come out literally here; the `'`
flag agrees in this process, which never sets a locale, and would diverge if an object called `setlocale`;
and `%n` diverges in the direction that matters, because a device kills the process with a fortify fatal and
this host writes through the pointer. None of these is fixed in this stage: the honest answer for these five
names is that a real object using `%wN`, `%D`, `%O`, `%U` or `%n` would get different bytes here than on a
device, and the entry says so rather than leaving it to be discovered. `%m`, `%C`/`%c`, `%S`/`%s`, `%a`,
`%e`, `%f`, `%g`, `%o`, `%p`, `%x` and the length modifiers other than `w` are answered the same way by both,
read from the same file.

**The wall moved again, and the object's start-up code still does not run.** From the start-up row:

The row also prints how long the child took, which is a wall-clock measurement and therefore prose: 0.05
seconds on the host this entry was cut on, and a number the runner decides for itself (entry 142).

```record
---- child: object: target/android-object/libmain.so
child exit status: ExitStatus(unix_wait_status(0))
child exit code: Some(0), signal: None
child stdout, 1 lines:
  | load refused: symbol: gmtime_r@LIBC is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it
child stderr, 0 lines:
the last line the child printed: "load refused: symbol: gmtime_r@LIBC is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it"
```

And the wall's identity from the measurement row:

The load stopped at `the load stops at gmtime_r@LIBC: import 46 of 348 in the object's order`, in the group quoted whole from the record at the commit this entry was
cut on:

```record
the wall's group: a struct the caller allocates and then reads: 33 names: the object allocates the struct and reads its fields, so the two sides have to agree on its layout byte for byte, and they do not: this host's struct tm carries tm_gmtoff and tm_zone where Bionic's has its own set, struct stat, struct dirent, struct passwd, struct addrinfo, struct pollfd, sigset_t and fd_set all differ in size or in field order, and a call that filled in the host's layout would hand the object a struct it would read as garbage
```

So the fifth wall is a time call, at import 46, in the struct group: Bionic's `struct tm` is not this host's,
and `gmtime_r` fills one in. The next stage is that struct, the way entry 92 was `struct __sFILE`. The row pins
the name (`the load stops at a time call, the wall after the log call`).

**The counts, each from the row that prints it.** From the measurement row:

At the commit this entry was cut on, the row printed these lines, quoted whole:

- `imports the shim provides and implements: 236 of 348 (first ten: ["__cxa_finalize@LIBC", "__cxa_atexit@LIBC", "__stack_chk_fail@LIBC", "memcpy@LIBC", "memmove@LIBC", "free@LIBC", "malloc@LIBC", "strlen@LIBC", "memcmp@LIBC", "__errno@LIBC"])`
- `imports the shim binds as a platform stand-in: 30 (first eight: ["eglBindAPI", "ANativeWindow_fromSurface", "ANativeWindow_release", "ANativeWindow_getWidth", "ANativeWindow_setBuffersGeometry", "ANativeWindow_getHeight", "eglGetCurrentSurface", "eglMakeCurrent"])`
- `imports the shim binds as an application-dependency stand-in: 4: ["ZSTD_trace_compress_begin", "ZSTD_trace_compress_end", "ZSTD_trace_decompress_end", "ZSTD_trace_decompress_begin"]`
- `imports the shim refuses: 78 (first eight: ["gmtime_r@LIBC", "vasprintf@LIBC", "localtime_r@LIBC", "localeconv@LIBC", "__vsnprintf_chk@LIBC", "pthread_getattr_np@LIBC", "pthread_attr_getstack@LIBC", "localtime@LIBC"])`
- `the gap adds up: 78 grouped + 0 unmapped = 78 refused; 236 implemented + 30 platform stand-ins + 4 app-dependency stand-ins + 78 refused = 348 imports`

They are prose and not a block because every one of them is a number that moved as the shim grew, and a
fenced line is a line the current run still prints (entry 140).

Five names moved from refused to implemented. The table is 285 names, printed by the stdio probe as `shim
table: 285 names on this host`, with the platform probe's split `implemented names in the table: 251` plus 30
plus 4. The same row prints `refused names: 97 in 8 groups`, which is the table's refusals; the object imports
78 of them.

**One row changed its premise, and it says so.** The widened shim row used `snprintf` as its example of a name
the table refuses, and supplied its own formatter to show the object loading once a formatter exists. That name
is answered now, so the row builds its "without" table explicitly, leaving out the entries whose shape is
variadic, and still refuses the object at that name: `load refused: symbol: snprintf is undefined in the object
and the host does not provide it`, and `snprintf_bytes() returned 1` once the probe's own formatter is added.
The row's meaning is unchanged and its premise is now stated rather than assumed.

**The boundary.** The loader now reads the object's variadic argument list under the object's own convention
and forwards it to the host's formatter, on this host where the two `va_list` structures are the same. It does
not do that on Windows, it does not forward `fprintf` or any of the scanning family, and because the load
still stops at `gmtime_r`, the object's own initializers are still never reached. On a host where the forward
is not implemented the row says so and runs none of the cases instead of failing, so the Windows job shows
the limit rather than a red step. `printf` also writes its stream out after formatting, which a device does
not do at that point, because `exit` is not implemented here and the loader would otherwise lose the tail of
every line shorter than the stream's buffer.

**What this bundle does not change.** No third-party code, no vendored headers, no Bionic-shaped object
invented to make a name bind, no adoption position: licence and adoption questions stay Ayman's. The measured
APK is fetched at run time only, with its pinned sha256 printed by `scripts/android-object.sh`. The editor rows
are byte-identical to the AR run, and the older fixture rows are unchanged once addresses are masked. Entries
89 through 96 are untouched.


## 98. The crate did not build on Windows, and the two checks that would have said so (bundle AZ)

**What happened.** Entry 97 shipped a crate that did not compile for `x86_64-pc-windows-msvc`, and `main` went
red at `12deda1`. `__shim_forward_printf` called `format_growing`, which was defined only under `#[cfg(unix)]`,
so the Windows build stopped with E0425, "cannot find function `format_growing` in this scope", at
`crates/native/src/shim/variadic.rs:143`, and the two E0277s that follow from the same line. Entry 97's
statement that the forward fails at call time on that host was false as shipped: the code never compiled
there, so no call was ever made, and the Windows variadic row that entry 97 describes never ran at all.

**Why nothing here saw it.** Two silences, and they are different in kind. The local gate is Linux-only: no row
in it compiled this crate for that target, so the first thing to notice was CI. And the block guard added with
entry 97 was the last row of `scripts/gate.sh`, which neither workflow invokes: the one mechanism meant to
catch an abridged block was enforced only when someone ran the gate by hand, while the entries quote CI's
output.

**The fix.** `format_growing` is now defined on every target. On a host whose `va_list` is a pointer into an
eight-byte slot array it calls the forward that already ends the process with the reason, so a call fails with
that reason at the call instead of the crate failing to build. The row also stops before it loads an object it
could not call into, and it prints the buffer lines only where the forward exists, because on that host the
buffer behaviour those lines describe is not the behaviour. The stubs and the save-area lines stay on every
target: the assembly is the object's convention and it exists wherever the object can be loaded, and what is
missing on that host is the forward behind it.

**The two checks, and what each one would have caught.** `scripts/windows-check.sh` is a row in the local gate.
It checks that the target is installed and fails with the one line that installs it rather than skipping,
because a check that quietly skips itself is the same silence that cost the red main; then it runs `cargo
check --workspace --all-targets --target x86_64-pc-windows-msvc`. On its first run here it caught a second
Windows-only build error that the bundle would otherwise have carried: a `#[cfg(unix)]` attribute on an
expression statement in the variadic example, which rustc does not apply to a statement, so the call was
compiled on Windows and named a function that was gated out. That is the class of error this row exists for,
and it found one before the bundle rather than after the push.

```
windows-build: rustup target list --installed has x86_64-pc-windows-msvc
```

The row prints this line today; it changed since the commit this entry was cut on, and the block quotes the
current wording whole (entry 140).

The guard is now in CI as well as in the local gate. The `fixture` job of `.github/workflows/native-loader.yml`
tees every row into one log file for the job (`scripts/ci-log.sh`, through `GATE_LOG`) and runs
`scripts/entry-blocks.py` against that file as its last step, so a block that does not appear in that run's own
log fails the job and the guard's line is printed in the run. The job also compiles the crate for the Windows
target now, which is where the line above comes from in CI. Every block entry 97 and entry 98 quote comes from
that job; the editor rows live in `ci.yml` and no entry quotes them as a fenced block, so the guard is not
checking a subset of what the entries quote.

**The Windows row's own output, which this run cannot print.** The row runs on a Windows host in the `probe`
job, and there is no Windows host here, so what it prints on that host is described rather than quoted: the
host line, the three save-area lines, then the sentence that the forward is not implemented on this host, the
reason, and none of the cases. The next run of that job is the evidence, and if it prints anything else this
entry is wrong about it. The guard checks the newest entry against the log of the job it runs in, which is the
Linux fixture job, so a block quoted from a Windows-only row would fail it by design; that is why the paragraph
above is prose.

**The boundary.** The crate builds for Windows and the row refuses there with the reason; it does not format
on that host, it does not forward `fprintf` or the scanning family anywhere, and because the load still stops
at `gmtime_r`, the object's own initializers are still never reached. Nothing here was adopted from anyone:
the patch the repo agent offered was a suggestion about the shape, and the shape taken is the one written
above. Entries 1 through 97 are untouched.

## 99. The row script did not parse, and nothing asked whether it did (bundle BA)

**What happened.** AZ is pushed as `233f812`, and native-loader #15 (run 47745921512) is red. The `fixture` job
died in 8 seconds at step 6, "The crate builds for Windows, checked here", before a single row ran. Bash
reported that the script's line 5 had reached the end of the file while still looking for a matching quote,
naming the file and the line, and the step exited 2. The message is described rather than quoted because it
contains a backtick, which makes a fenced block impossible and an inline code span read as if it were the
whole message when it is not. The `probe` job was skipped because the fixture job failed, so entry 98's Windows
row still has no evidence and entry 98 still says so.

**The cause.** `scripts/ci-log.sh` line 5 was `: "${GATE_LOG:?GATE_LOG must be set to the file this job's rows
are logged to}"`. Inside double quotes, bash parses the parameter expansion `${...}` and the apostrophe in
"job's" ends that parse, so the script is a syntax error before it runs a line, whether `GATE_LOG` is set or
not. It is a parse error, not a runtime one: `bash -n scripts/ci-log.sh` prints the same message, and running
the script prints it and exits 2 with nothing executed.

**The fix.** The message no longer has an apostrophe in it: "GATE_LOG must be set to the file this job logs its
rows to". Verified here: `bash -n scripts/ci-log.sh` passes; a row run through it has its output logged and
still exits with the row's own status; with `GATE_LOG` unset it prints that message and exits 1.

**The row that would have caught it.** `scripts/syntax-check.sh` runs `bash -n` over every shell script under
`scripts/` and parses every python script there without importing it and without writing a `__pycache__` into
the tree, because the tree is compared by tracked-file count and a stray cache directory would read as a dirty
tree. It walks the tree recursively, so a helper in `scripts/dev/` is covered as well as a top-level row:
`scripts/dev/dex-calls.py`, `frame-bands.py` and `frame-diff.py` are parsed by this row and by nothing else.
It prints one line per file, a failure prints the file and the parser's own message, and it prints the count it
walked. In this tree it printed 37 lines, exit 0, ending with the count, and its line for the script that broke
reads:

```
syntax: scripts/ci-log.sh: parses
```

At the commit this entry was cut on the row also counted 25 shell scripts and 11 python scripts; that count grows
with the tree, so it is prose and not a block, and the row prints the current one (entry 140).

That is 25 shell scripts and 11 python scripts as the row counted them, not as I counted them: the row counts
itself, and the python count includes the three under `scripts/dev/`. It is the first row of the local gate,
before the expensive ones, and in the `fixture` job it runs as a step that is not routed through `ci-log.sh`,
so a `ci-log.sh` that does not parse cannot kill it, but whose output is still tee'd into the same log the
guard reads. GitHub runs bash with `-eo pipefail`, so a row that fails still fails the step through that pipe.

**The third silence, and the workflow's trigger.** The workflow's `paths:` listed four scripts by name and
missed `scripts/windows-check.sh`, the row that exists for the Windows-only class entry 98 is about, so a
change to that row would not have run the job that runs it. Both triggers now use `scripts/**` and include
`docs/DECISIONS.md`: the rows are scripts, and a new row script that does not trigger the workflow is the same
silence a third time.

**About the block above.** It comes from the syntax row's own output, tee'd into the log of the `fixture` job
rather than routed through `ci-log.sh`: the row still runs as its own step, so a `ci-log.sh` that does not
parse cannot kill the check on the scripts, but its lines land in the same file the guard reads. The guard
found both lines in that log, in the order they are written above. A block quoting a local-gate row (fmt,
clippy, the tests, the java rows) would still fail the guard, because the guard reads only the log of the job
it runs in, so an entry that wants to quote one of those rows has to describe it instead or put it in a job
that logs it.

**What is still unproven.** Entry 98's Windows row has still not printed anything: it runs in the `probe` job,
which was skipped, and there is no Windows host here. The next green run of that job is its evidence, and until
then entry 98's description of what it prints is a description and not a measurement.

**The boundary.** This bundle fixes a quoting error, adds one row that checks every script under `scripts/` parses, recursively, widens
the workflow's triggers, and records the red. It does not touch the loader, the shim, the fixtures or the
entries before it, and it starts no new work: the `struct tm` wall that entry 97 named is stage BB and comes
after this goes green. Entries 1 through 98 are untouched.

## 100. The stub macro emitted ELF-only directives, and the row that was meant to catch it never assembled (bundle BB)

**The label moved.** Entry 99 ended by calling the `struct tm` work stage BB. The second red arrived before that
stage started and took the label: this entry is BB, and the `struct tm` wall that entry 97 named is BC.

**What happened.** ci #91 (run 47745921398) finished red. The Linux job was green in 2m58s; the Windows job
failed in 4m32s at step 11, "Tests (whole workspace, includes Skia rendering tests)", which runs `cargo test
--all --target x86_64-pc-windows-msvc`. Six errors, all from the inline assembly in
`crates/native/src/shim/variadic.rs`: `.type ... @function` gave "expected absolute expression" and `.size
... .-sym` gave "unknown directive", for each of the three stubs.

**The cause.** `.type` and `.size` are ELF assembler directives. The msvc target assembles into COFF, and its
assembler rejects both. The code is not wrong: the stubs are SysV entry points entered by the object, and the
instruction sequence between those two directives is host-agnostic. What was wrong is that the stub macro
emitted two ELF-only directives unconditionally. The rest of the crate was swept: `variadic.rs` holds the only
`global_asm!` in it, and the three `asm!` sites in `sys.rs` (syscall, rdfsbase, wrfsbase) assembled for that
target without complaint, because inline assembly inside a function goes through a different path than a
module-level `global_asm!` block.

**Why the row could not see it.** `scripts/windows-check.sh` ran `cargo check`, and a check never assembles. It
passed on a crate that a real build of that target cannot compile, which is the same shape as the two stages
before this one: a mechanism that could not see the failure it was built for.

**The fix.** The instruction sequence is now one macro, `stub_body!`, and there are two `stub!` definitions
chosen by target: the ELF one emits `.globl`, `.type` and `.size` around it, the Windows one emits `.globl` and
the body and nothing else. Not one instruction changed; only the two directives are conditional.

**The evidence, and which command produced it.** Target `x86_64-pc-windows-msvc`, on this host:
`cargo build -p anyandroid-native --lib --target x86_64-pc-windows-msvc`, which compiles and assembles the
`global_asm!` block into a COFF object. That build is what the red could not get past before the fix, and what
it gets past now. The resulting `libanyandroid_native.rlib` was then read with `llvm-nm --defined-only
--extern-only`, which printed `00000000 T __shim_variadic_snprintf`, `00000114 T __shim_variadic_printf` and
`0000008a T __shim_variadic_android_log_print`: the three stubs are defined external symbols in the COFF
object, not text that happened to assemble.

**The row, renamed because it now does something else.** `scripts/windows-check.sh` is now
`scripts/windows-build.sh`. It checks that the target is installed and fails with the one line that installs it
rather than skipping; it runs `cargo check --workspace --all-targets` for that target, which catches type
errors on every target and does not assemble; it runs `cargo build -p anyandroid-native --lib` for that target,
which does assemble; and it reads the three symbols out of the resulting library with `llvm-nm` where that
exists, or looks for the names in the object's bytes where it does not, saying which of the two it did. Its
line for the build reads:

```
windows-build: cargo build -p anyandroid-native --lib --target x86_64-pc-windows-msvc: this assembles the stub macro, and it cannot link on this host
```

What the row proves: the workspace type-checks for that target and the stubs assemble into a COFF object that
carries them. What it does not prove: that the workspace links for Windows, which needs a Windows linker and
cannot happen on this host; that the tests pass there, which is the Windows job's business; and that a
`global_asm!` in an example, a test or a binary assembles, because the only command in the row that reaches
codegen builds the library, and everything else is type-checked by the `cargo check --workspace --all-targets`
above it and never assembled. A stub macro in an example would still reach CI first. That cannot be fixed on
this host, because assembling those needs a link and there is no Windows linker here, which is why it is
written down here and in the row's own header rather than left to be assumed. Saying which of
the two it is doing is the point: entry 98's row said "builds" and only checked.

**The correction to entry 98.** Entry 98 says the crate builds for Windows. It does not: what was measured
there was a check, and a check does not assemble, so that sentence was not a measurement of what it claimed.
This entry is the correction, and entry 98 is left as it was written.

**The boundary.** The stubs assemble on both object formats with the same instructions, the row builds rather
than checks and says what it cannot prove, and nothing else changed. The `struct tm` wall is BC and is not
started here. Entries 1 through 99 are untouched.

## 101. Bionic's `struct tm`, and the wall behind it: the va_list call the shim cannot build (bundle BC)

**What the wall was.** Entry 100 left the object's load stopping at `gmtime_r@LIBC`, import 46 of 348, and the
gap it belonged to was `time.h`, eight names wide. Eight names is not a struct: the object imports
`gmtime_r`, `localtime_r`, `localtime`, `gmtime`, `mktime`, `timegm`, `strftime` and `strftime_l`, and six of
those only need Bionic's `struct tm` filled correctly. Those six are answered here. `strftime` and
`strftime_l` are not, and the reason is not the struct: it is a format language and a timezone database, which
is a different stage.

**Why the struct is declared rather than borrowed.** The object allocates the struct, the shim fills it, and
then the object reads the fields at the offsets its own header gives them. Handing the host's `struct tm`
straight to the object would work only if the two agreed byte for byte, and that is the thing this host's
headers cannot be trusted about: entry 90 refused the whole struct group on exactly that doubt. So
`crates/native/src/shim/time.rs` declares Bionic's struct from the header (nine `int`s, then `long int
tm_gmtoff`, then `const char* tm_zone`, at `bionic/libc/include/time.h`, android-14.0.0_r1) and the host's
answer is copied into it field by field from a struct of the host's own shape. Nothing is `memcpy`'d, so a host
whose layout differed could not put its bytes into the object's memory.

**What the six entries do.** `gmtime_r` and `localtime_r` fill the caller's struct; `gmtime` and `localtime`
answer with a static struct, which is Bionic's own contract for them and is not thread-safe on either side;
`timegm` and `mktime` take a copy of the caller's struct, ask the host, copy the normalized struct back and
return the seconds, so a host that writes more than the fields declared here still cannot reach the object's
memory. The functions carry no `#[no_mangle]`: the table holds their addresses and the host's functions are
linked under `host_*` names, which is entry 90's wrapper shape one layer down.

**The layout, printed field by field.** The row prints every field with the offset `offset_of!` computes for
the shim's declaration and the width that declaration gives it, and then the struct's size. The numbers are
therefore the declaration's, not the header's: the declaration is a transcription of the header, and the row
says so in its own first line rather than labelling its own arithmetic as the header's.

```
the layout as offset_of! computes it, for the declaration transcribed from bionic/libc/include/time.h at android-14.0.0_r1:
  tm_sec     offset   0  4 bytes
  tm_min     offset   4  4 bytes
  tm_hour    offset   8  4 bytes
  tm_mday    offset  12  4 bytes
  tm_mon     offset  16  4 bytes
  tm_year    offset  20  4 bytes
  tm_wday    offset  24  4 bytes
  tm_yday    offset  28  4 bytes
  tm_isdst   offset  32  4 bytes
  tm_gmtoff  offset  40  8 bytes
  tm_zone    offset  48  8 bytes
  sizeof(struct tm) 56
```

**The values for a fixed instant.** The fixture declares the same struct by hand, calls `gmtime_r` for
`time_t` 0, and reads the fields back out of its own memory at those offsets, so what follows is the object's
read and not the shim's account of what it wrote. The fixture also prints the host header's
`sizeof(struct tm)` from the same compilation, which is what makes "the fields are copied between structs of
one size" a measurement rather than an assumption.

```
the fixture's own sizeof(its struct tm): 56
the host header's sizeof(struct tm), from the same object: 56
gmtime_r at 0: returned non-null 1
the fields the object read back at those offsets:
  tm_sec     0
  tm_min     0
  tm_hour    0
  tm_mday    1
  tm_mon     0
  tm_year    70
  tm_wday    4
  tm_yday    0
  tm_isdst   0
  tm_gmtoff  0
```

The row prints one more field value, the pointer `tm_zone` holds. That number is this run's address, it moves
with the address-space layout, and it is not quoted here. What carries the meaning is the line after the
fields, and then the string that pointer points at:

```
the nine ints and tm_gmtoff against 1970-01-01T00:00:00Z: match
tm_zone points at "GMT"
```

**The other direction, and the two limits.** `timegm` takes a struct to seconds and `gmtime_r` brings it
back:

```
timegm for 2001-07-01T00:00:00Z: 993945600 seconds
the same instant back through gmtime_r: 2001-07-01T00:00:00Z
```

`localtime` and `mktime` go through this host's timezone data and this host's `TZ`. The row prints their
answers, and those numbers are this machine's: the `localtime` fields for the epoch read the host's offset and
name its zone, and `mktime` returns minus that offset, so both move with the machine and neither is quoted
here. What is quoted is what stays true on any host, the limits the row states and the checks it makes:

```
limits: strftime and strftime_l stay refused, so no format language is claimed here; localtime
and mktime go through this host's timezone data, which a device's answer depends on and this row
cannot measure.
ok   the fixture's struct and the shim's both say 56 bytes
ok   the host's struct tm is the same 56 bytes, so the fields are copied between structs of one size
ok   gmtime_r answers with the struct it was given
ok   the epoch reads 1970-01-01, a Thursday, day 0, no DST, no offset
ok   tm_zone points at a string the object can read, and it is GMT
ok   localtime_r answers with the struct it was given
ok   2001-07-01 goes out as 993945600 and comes back as the same date
time probe: 7 checks, 0 failed
```

**What the row proves, and what it does not.** It proves the offsets and widths the shim's declaration
produces, printed field by field; that the host's own `struct tm` is the same size, so the fields are copied
between structs of one size; that the object reads its values back out of its own memory at those offsets;
that the UTC fields for the epoch and for 2001-07-01 are the ones the standard defines; that `tm_zone` points
at a string the object can read; and that all six names bind. Agreement with the Bionic header rests on the
transcription the provenance paragraph below describes, and no row here can check that at run time, because
the header is not present when the row runs. It does not prove a device's answer for a non-UTC instant, which
needs the device's timezone data: a timezone behaviour that depends on a database a device carries and this
host does not is a limit here, not a match. It does not prove the layout on a 32-bit Android target, where
`long` is 4 bytes and the struct is smaller, because no such object is built or loaded here. And it does not
prove anything about `strftime`, which stays refused.

**The wall afterwards, measured.** The object's load now gets past all six time calls and stops at the next
name in its own import order, which is a `va_list` call the shim cannot build:

```
gap: time.h: 2 imports: ["strftime@LIBC", "strftime_l@LIBC"]
```

At the commit this entry was cut on the row printed `the gap adds up: 72 grouped + 0 unmapped = 72 refused; 242 implemented + 30 platform stand-ins + 4 app-dependency stand-ins + 72 refused = 348 imports`, and every number in it moves as the shim grows, so it is prose and not a block (entry 140).

```
the load stops at vasprintf@LIBC: import 50 of 348 in the object's order
```

So: implemented 236 to 242, refused 78 to 72, the total unchanged at 348, the table 251 to 257 names, and the
wall moved from import 46 to import 50 of 348. The probe's pinned name moved with it, from `gmtime_r` to
`vasprintf`, and the check's wording now says which call the wall is.

**The table's other change.** `struct tm` left the struct group, which went from 33 names to 25, and
`strftime` and `strftime_l` are a group of their own, "a formatting language and a timezone database", which
is why the refused names are 91 in 9 groups where entry 100's tree had 97 in 8. On a Windows host the six
time names stay refused, in a group of their own, because the MSVC runtime spells these functions differently
and with different signatures and no row here has measured that spelling; the time probe prints one line
there and does not pretend to check anything.

**The source this read, and what was not taken from it.** `bionic/libc/include/time.h` at
`android-14.0.0_r1` is what decided the struct's fields, their order and the `TM_ZONE` spelling. It was read,
not vendored, and nothing here is adopted from it or from any other project: the declaration is a restatement
of a layout the object's ABI already fixes, and every value the row prints came from this host's own runtime,
not from AOSP code.

**The boundary.** One entry, one bundle, one attributable change: the time surface in Bionic's layout, the
fixture and probe that print it, and the row that runs them in the gate and in the fixture job. Entries 1
through 100 are untouched. The next wall is a `va_list` call and is not started here.


## 102. The probe row that supplied a formatter it never reached, and the class behind it (bundle BD)

**What happened.** BB is `24d1cd4`. ci #93 (run 47747229952) is the first run in this repository with a green
Windows job: `cargo test --all --target x86_64-pc-windows-msvc` ran to the end in 5m41s and no assembler error
appeared anywhere, and native-loader #17's fixture job was green with the guard passing on entry 100's block.
Those two sentences are read off the run's own page, not from a row here: nothing in this tree runs on a
Windows host.

The `probe` job of that same workflow went red, and the failure is the subject of this entry. It passed steps
5 to 9 (the probe, the undefined-symbol probe, the real-object probe, the start-up probe and the shim probe),
then step 10, the widened shim probe, ended with exit code `0xc0000409`. The last line it printed was the
shim's own refusal: the variadic forward, saying this host's `va_list` is a pointer into an eight-byte slot
array. So a row called an entry that refuses on that host, the refusal ended the process, and the job stopped
there. The variadic row is step 11 and has still never run on that host.

**The cause, which is worse than a row that cannot survive a refusal.** The widened shim row loads its object
twice. The second load is meant to supply a formatter of the probe's own for the object's one `snprintf` call.
It built that table from `shim::table()` and then called `Host::add("snprintf", ...)`. `add` appends, and the
loader resolves a name to the first entry that matches, so the shim's own stub stayed first and the object's
call reached the stub. The probe's formatter was never in the path. On Linux the stub's forward formats the
same `%d-%s` into the same bytes, so the row's check on the produced bytes passed either way and could not
tell the difference; on Windows the same stub refuses, and the row died. The row has been reporting a
measurement of the shim's stub while saying it measured a supplied formatter, since it was written.

**The fix.** The second table is now the table the row already builds without the variadic entries, with the
probe's formatter added to that. The formatter counts its own calls, and a new check reads the count:

```
the probe's own formatter was reached 1 times by the object's call
log_write_returns() returned 59
check: the load is refused, and the refusal names snprintf, a name the table does not offer: ok
check: memchr found the byte at offset 10 and nothing past the end: ok
check: strchr found the byte at offset 10: ok
check: strstr found the substring at offset 6: ok
check: strncmp returned the right sign for equal, lower and higher: ok
check: strncpy copied five bytes and padded the rest, byte for byte: ok
check: strtoll parsed a negative 64-bit value and stopped at the end: ok
check: strtod parsed an exponent and stopped at the end: ok
check: atoi returned 42: ok
check: atof returned 0.25 exactly: ok
check: qsort sorted the object's own array through the object's comparator: ok
check: bsearch found the key at index 4 and returned null for a key not there: ok
check: getenv returned the PATH this process was given: ok
check: __errno returned one stable pointer and the value read back: ok
check: __memcpy_chk copied 16 bytes into a buffer of 32 and returned it: ok
check: clock_gettime wrote a time after 2020 with nanoseconds in range: ok
check: gettimeofday wrote a time after 2020: ok
check: pow(2, 10) is 1024 exactly: ok
check: fmod(7.5, 2) is 1.5 exactly: ok
check: snprintf through the probe's formatter produced "42-ok" byte for byte: ok
check: the object's snprintf resolved to the probe's formatter, which was reached once: ok
```

**The class, and the row that keeps it swept.** A refusal is one line and the end of the process, so any probe
row that calls such a name inline dies before it reports anything. Rather than sweep by hand, the shim now
answers the question as data: `shim::call_refusals()` lists every name whose call can end the process, with
the reason and the host it happens on, built from the stand-in lists the shim already keeps and the entries
whose forward or exit path refuses on one host or the other. A new row, `scripts/probe-refusals.sh`, reads the
probe job's steps out of `.github/workflows/native-loader.yml`, so a step added there is covered without
anyone remembering this row, and asks for each object which of its imports are on that list. Each one has to be
declared by the row that loads it: called in a child, imported and never called, or replaced in the row's own
table. The declarations are in the script, one line each with its reason. The row also prints the list itself,
name by name with the host and the reason, so a reader can audit a name instead of trusting the count.

The two counts above that check move as the workflow and the objects grow, so they are prose here: at the commit
this entry was cut on the row counted 12 steps and 15 objects, with 15 rows checked and 7 names met (entry 140).

```
check: every name whose call can end the process is declared by the row that loads its object: ok
```

The seven names met across the fifteen objects are the three the variadic fixture imports and never calls (its
row stops before it loads an object it cannot call into), the two the platform objects import (one called in a
child, one never called), the `snprintf` the widened shim row replaces in its own table, and that is all: no
other probe row's object imports a name that can end the process on either host. The row is a gate row and a
fixture-job step, so CI enforces it from now on.

**The child pattern, in one place.** The platform stand-in row has run its call in a child since entry 93. That
code is now `crates/native/examples/common/child.rs`, used by the platform row and available to any row that
needs it: it re-runs the binary with a marker and a tag, and returns the child's exit status, its first stderr
line and its stderr. The platform row's behaviour is unchanged and its checks still pass:

```
check: the child that calls a stand-in did not exit successfully: ok
check: the child's first stderr line names the call and the stack it belongs to, word for word: ok
```

**The variadic row, and a correction to entry 98.** Entry 98 says "The row also stops before it loads an
object it could not call into". That was not true of the code as shipped in BB: the row loaded the object and
then stopped. This bundle moves the check above the load, so the sentence is now true of the code, and entry 98
is left as it was written. What the row prints on a Windows host is therefore the host line, the object line,
the three save-area lines and the sentence that the forward is not implemented there with its reason, and no
cases. That is described from the code path, not quoted: there is no Windows host here, and a block quoted from
a Windows-only row would fail the guard, which checks the newest entry against the log of the job it runs in.

**The exit code, and what is not established here.** `0xc0000409` is `STATUS_STACK_BUFFER_OVERRUN`, and two
readings fit it. The shim's refusal path ends with `std::process::abort()`, and the Rust standard library
implements that on this target with a fast-fail that reports exactly this status. A genuine stack overrun would
report the same status. The printed line before the exit is the shim's refusal, which fits the first reading,
and the refusal is the last thing the row did, which fits it too, but neither is a measurement. What is
established is that the process ended at a call the shim refuses; what is not established here is that the
status is the abort rather than an overrun, and no row in this tree can settle it, because no row here runs on
that host. The fix removes the refusal from that call path, so the next run will not answer it either. It stays
open, and it is written down here rather than assumed.

**What this does not prove.** It does not prove that the probe job now reaches its end on a Windows host. That
needs the next run: the fix removes the one refusal the job actually met, and the new guard says no probe row's
object imports a name that can end the process on either host without a declaration, but nothing here executes
on Windows.

**The boundary.** One entry, one bundle, one change: the widened shim row's table and its count, the shared
child helper, the variadic row's check moved above its load, and the row that keeps the sweep. Entries 1
through 101 are untouched.

## 103. The first run with both jobs green, and two lines that said more than they measured (bundle BE)

**The remote, and the runs.** BC and BD are on the remote as one commit each, each carrying the tree its
bundle carried. ci #94, on BC's commit, and ci #95 (run 47749233820, on `ddfcccb`, BD's commit) are green on
both jobs: #95's linux job 146397994842 took 3m12s and its windows job 146397995125 took 4m13s. native-loader
#18 ran on BC's commit: its fixture job was green with the guard passing on entry 101, and its probe job was
red at step 10 in exactly the shape entry 102 describes. native-loader #19 (run 47749233882, on `ddfcccb`) is
the first run of that workflow with both jobs green: fixture job 146397994728 in 1m7s, probe job 146398417055
in 57s. Those numbers are the repo agent's report of those runs; nothing in this tree can query them.

**What the probe job did, for the first time.** The widened shim row, step 10, is the row that died at BB. It
ended `checks: 26 of 26 passed`, and among those checks it printed

```
check: the object's snprintf resolved to the probe's formatter, which was reached once: ok
checks: 26 of 26 passed
```

which is the check BD added, passing on the host where the row used to end the process. The variadic row ran
as step 15 and printed seven lines: the host line, the object line, the three save-area lines, the sentence
that the forward is not implemented on that host with its reason, and no cases. That is the shape entry 98
described and could not produce. Entry 98 said that if the row printed anything else, entry 98 was wrong about
it; it printed nothing else, so entry 98's description is now backed by output rather than by a code path. The
time probe ran as step 16 and printed its one line, which is entry 101's Windows behaviour observed instead of
predicted.

**The guard, and what it cannot see.** The guard runs in the fixture job, against the fixture job's own log,
and the Windows lines exist only in the probe job's log. So no block here quotes the variadic payload or the
time line: they are prose for that reason. The guard's own line for this entry cannot be quoted either, and for
a second reason worth stating: the line is written after the check runs, so a block that contained it could
never be found by the check that prints it. What this entry can quote from the fixture job is the row that
keeps the refusal sweep, which is the other half of what BD added:

The count above that check moves as the workflow and the objects grow, so it is prose here: at the commit this entry
was cut on the row counted 12 steps and 15 objects (entry 140).

```
check: every name whose call can end the process is declared by the row that loads its object: ok
```

In #19 the guard's line for entry 102 was `entry blocks checked in entry 102: 3, blocks with a line missing
from the log: 0`. Making the guard able to read the probe job's log is the next bundle, and it is written down
here because it is the reason this entry cannot quote the output it is about.

**The first line that said more than it measured.** The variadic row printed

`gp_offset per entry: snprintf 24 (three named), printf 8 (one), __android_log_print 24 (three)`

under a heading that reads like an observation, and nothing in that row computes it: the row never reads the
object's call sites, and on a host whose `va_list` differs it returns before it reads the object at all. It is
a transcription of the shapes the fixture's three call sites declare, wearing a reading's clothes, which is the
defect BC was re-cut for. It now reads `gp_offset per entry, as the fixture's call sites declare it and not as
any row here measures it: snprintf 24 (three named), printf 8 (one), __android_log_print 24 (three)`, with the
reason in a comment above it. The numbers did not change. Entry 97's block quotes the older wording and is
superseded by this one.

**The second line, which was a warning rather than a claim.** The Windows build of the crate emitted
`warning: anyandroid-native (example "time") generated 1 warning`: an unused import, because
`use anyandroid_native::{shim, Image};` sat at file scope in `examples/time.rs` while everything that uses it
is inside the `#[cfg(unix)]` arm. The import now lives in that arm, and
`cargo check -p anyandroid-native --example time --target x86_64-pc-windows-msvc` prints no warning. The row's
output is unchanged: every line of the unix run is byte-identical to the previous cut's except the two `tm_zone`
addresses, which are that run's addresses and move with the address-space layout.

**A process fact worth writing down, because it hides defects.** The repo agent made BD's commit twice locally
and pushed only the second: its first attempt silently missed `crates/native/examples/common/child.rs`, because
the clone had no such directory, the copy failed, and the file list was not checked before committing. Nothing
was pushed on that attempt and the remote tree matches the bundle file for file. The check that would have
caught it before the commit is the one the bundles already carry: extract the bundle, and compare its file
count and its file list with the tree being committed.

**The boundary.** Two example files and this entry: the variadic row's line says what it is, and the time
example's import is where it is used. Entries 1 through 102 are untouched.

## 104. A log for the probe job, and a guard that reads it (bundle BE2)

**The problem, stated once.** The guard runs in the fixture job against the fixture job's log. The probe job
runs on a Windows host and logged nothing to a file, so every line a Windows row printed could only ever be
prose in an entry: entry 98 described the variadic row's payload instead of quoting it, and entry 103 had to do
the same. A row whose output cannot be verified the way every other quote in this file is verified is the same
shape as every defect in this chain, a mechanism that cannot see the thing it exists for.

**The guard now has two kinds.** `scripts/entry-blocks.py` takes `--kind log|probe-log`, required and with no
default, so a job that forgets it fails instead of silently checking the other job's log. A fence written bare,
or with the info string `log`, is checked against the fixture job's log; a fence whose info string is
`probe-log` is checked against the probe job's log; any other tag is an error rather than a block nobody
checks. Only blocks of the requested kind are checked, and the line the guard prints names the kind and counts
the blocks of the other kind, so one job's line still shows the whole picture. Every fence written before this
entry is bare, so nothing already in this file changed meaning.

**The probe job has a log.** Every step in it now runs through `scripts/ci-log.sh` with `GATE_LOG` set for the
job, so it writes `native-loader-probe.log` the way the fixture job writes its own, and the log is uploaded as
an artifact with `if: always()`: a run whose later step failed is exactly when the earlier rows' lines are
worth having, and the guard needs a file either way. The path is relative because that job runs on Windows and
a path built from the workspace arrives in bash with backslashes.

**Why the guard for that log is a job of its own.** `probe-guard` needs `probe`, runs on the same image the
fixture job uses, downloads the artifact and runs the guard with `--kind probe-log`. A last step inside the
probe job would run on the Windows image, and nothing in this tree can show that image has a `python3` on PATH.
A guard that fails for want of an interpreter is the same silence it exists to end, this time in the mechanism
built to end it, so the interpreter is on an image this tree already uses and that is why.

**The payload, quoted.** The variadic row's seven lines on the Windows host, as a block of the kind the new
guard reads:

```probe-log
variadic probe (docs/DECISIONS.md entry 97)
host: windows x86_64
object: target/native-fixture/libvariadicfixture.so
the save area the stubs build: 176 bytes, 6 general registers at offsets 0..47, 8 vector registers at offsets 48..175
the va_list sits at rbp-48: gp_offset 24, fp_offset 48, then the overflow area and the save area
gp_offset per entry, as the fixture's call sites declare it and not as any row here measures it: snprintf 24 (three named), printf 8 (one), __android_log_print 24 (three)
the forward is not implemented on this host, so none of the cases are run here: this host's va_list is a pointer into an eight-byte slot array, not the register save area the object's convention describes, and building one from what the stub saved means knowing every argument's type first
```

Six of those seven lines are run #19's, as the repo agent reported them: the title line, the host line, the
object line, the save-area and `va_list` lines, which print constants identical on both hosts, and the
sentence. The host line is that run's as well, and it reads `windows` because the probe job runs on a Windows
host, which is exactly why no other job in this workflow could have printed it. The seventh line, `gp_offset
per entry`, is BE's wording and no run has printed it yet; it is here from this tree's source. The next run of that job checks all seven,
because that is what the new job is for: if its log differs by one character, `probe-guard` goes red and this
entry is wrong about it.

**The time probe's line, the same way.** Entry 101's Windows behaviour was described rather than quoted too;
it is one line, and it is now a block of the kind the probe job's log is checked with:

```probe-log
the time probe runs on a unix host: the shim's time entries are answered there (docs/DECISIONS.md entry 101)
```

**An erratum in this entry's own style, about entry 103.** Entry 103 said the variadic row printed seven lines
and then named six. The seventh is the row's title line, and the block above makes the count countable from
what the entry names: seven lines, the first of them the title. Entry 103 is not edited; this is the correction.

**The limit that remains.** The guard checks only the newest entry, so a block in an older entry can drift
from the log with nothing failing. That is true of every entry before this one and it is not fixed here. What
it would take is a log kept beside each entry, which is a different mechanism and a different bundle.

**`0xc0000409` stays open.** Entry 102's sentence stands unchanged. The fix there removed the refusal from the
call the probe job actually reached, so that status cannot be observed at all now, and nothing in this bundle
changes that.

**The boundary.** The guard's two kinds, the probe job's log and its artifact, the job that checks it, and this
entry. Entries 1 through 103 are untouched.

## 105. What a refused call does to the process: the refusal and a plain abort, side by side (bundle BE3)

**Entry 102's open question.** Entry 102 recorded the probe job dying at step 10 with `0xc0000409` and wrote
down why it could not answer it: the shim's refusal ends with `std::process::abort()`, the Rust standard
library implements that on this target with a fast-fail that reports exactly that status, and a genuine stack
overrun would report the same status, so the line printed before the exit fitted both readings and neither was
a measurement. The row that fixed the widened-shim defect then took the refusal off the path the probe job
reached, so the status could no longer be observed the way it was at BB. It can be observed on purpose, and
that is what this entry's row does.

**Runs #20 and #21, and the correction to entry 104.** Run #20 at BE (commit `deb1c3a`; ci #96, run
47750349873; native-loader #20, run 47750349832) printed BE's `gp_offset per entry` line in the probe job's
output, word for word. Entry 104 said of that line that no run had printed it yet and that it stood here from
this tree's source; that is no longer true, and entry 104 is not edited. This is the correction, in the same
shape as entry 103's. Entry 104's seven-line block is now entirely observed, and run #21 makes that mechanical
rather than a reading: native-loader #21 (run 47751053563, on `10df8d0`; ci #97, run 47751053592) had its
three jobs green, and `probe-guard` printed `entry blocks checked in entry 104: 2 (probe-log), blocks with a
line missing from the log: 0, blocks of the other kind: 0`. That is prose here because the guard's own line is
printed after the check and can never appear in the log the guard reads (entry 98). The fixture job's row is
the same check with `--kind log`, and for this file it prints what the local gate prints for it: `entry blocks
checked in entry 104: 0 (log), blocks with a line missing from the log: 0, blocks of the other kind: 2`, which
is the shape entry 104 described, the job that reads one kind naming the blocks it did not check.

**The row.** `crates/native/examples/refusal_status.rs` runs two children of itself through the helper entry
102 added. Child (a) loads the object and calls `call_egl`, which is `eglGetDisplay`, a platform stand-in.
Neither reason for choosing that call is that BB went through it, because BB did not: the stand-in's refusal
happens on every host, which is what lets the pair be measured on this one and quoted from the gate, and the
shim has a single way of refusing a call, `own::fail` at `crates/native/src/shim/own.rs:38`, which prints one
line and calls `std::process::abort()` on the next, and every refusal path in the shim reaches it: six call
sites, in `platform.rs`, `appdep.rs`, `posix.rs`, `variadic.rs` twice and `pthread.rs`. So a status read
through this refusal is the status the variadic forward's refusal ends with as well, and that is the refusal
BB recorded. The crate has one other `std::process::abort()`, at `crates/native/src/lib.rs:289`, which is the
loader's `tls_get_addr` aborting on a module id it never registered: not a refusal, and not a path this pair
touches. Child (b) calls `std::process::abort()` and nothing else, in the same binary, on the same host. Both
statuses are printed in the forms a reader can check against each other: what `Debug` prints, the exit code,
the signal where the host has one, and the raw value in hex and decimal. The row prints a comparison only if
child (a)'s first stderr line is the stand-in's refusal, and that line is written out in the row rather than
taken from the shim, so a change to the wording fails this row instead of agreeing with itself; a child that
died on its way to the call gets a line saying the two are not compared here and no number interpreted past
what it is. The row is a step in the probe job, last in that job so that no step number an entry already names
moves, and a row in the gate, which is where the unix half is measured.

**The sweep's declaration.** The row loads an object and calls a name whose call can end the process, so
`scripts/probe-refusals.sh` demands a declaration for it and gets `refusal_status:eglGetDisplay=child` with its
reason: the same shape as the platform row's, a call made in a child and read as a status. The sweep reads the
probe job's steps out of the workflow, so a step added there is covered without anyone adding it here, and with
the new step it reads:

```
check: every name whose call can end the process is declared by the row that loads its object: ok
```

**The pair on this host, quoted.** From the gate's own run of the row:

```
refusal status probe (docs/DECISIONS.md entry 105)
host: linux x86_64
object: target/native-fixture/libplatformcall.so
(a) the shim's refusal, through the object's eglGetDisplay call, in a child: signal 6, no exit code, child stderr, first line: "shim: platform call: eglGetDisplay is from the platform's graphics stack (EGL), which is not implemented: the name is bound at load as a stand-in, so the first platform call the object reaches is a measurement rather than a wall"
(b) std::process::abort(), in a child of this same binary: signal 6, no exit code, child stderr, first line: ""
the refusal child reached the call (its first stderr line is the stand-in's refusal): true
the two endings are the same: signal 6, no exit code
```

Both children ended with signal 6 and no exit code, and the row's last line is its own comparison of the two
raw values. On this host a refusal is not distinguishable, as an ending, from a plain abort: that is what the
pair measures, and it is what a refusal that ends in `std::process::abort()` has to look like.

**What the pair does not establish.** It says which ending the refusal produces on this host, and nothing
else. It says nothing about whether the shim's refusal is the right behaviour, nothing about the message it
prints, and nothing about the refusal's path beyond the one call child (a) makes. It does not settle the
overrun question in general: a stack overrun somewhere else would report its own ending, and the pair is what
makes the reading safe for this one call. And it says nothing yet about Windows, where one of the two numbers
entry 102 left open is already recorded, `0xc0000409` at BB, and the other has never been printed: no run of
this row has happened on that host, so this entry does not claim that status is the abort's, and there is no
`probe-log` block here that would say it.

**What closes it.** The next native-loader run's probe job prints both statuses into one log, and the entry
that quotes them is the one that answers entry 102. Until then entry 102's sentence stands as written.

**The boundary.** One row, its declaration, its step in the probe job, its row in the gate, and this entry. No
existing row's output changed: the bundle adds those and touches nothing else.

## 106. The gate's rows and the fixture job's rows were two lists nobody compared (bundle BE4)

**The red at `c890ef1`.** The fixture job failed at its guard. The guard printed `entry block line not in the
log: entry 105 of docs/DECISIONS.md, block at line 57, its line 1: refusal status probe (docs/DECISIONS.md
entry 105)` and `entry blocks checked in entry 105: 2 (log), blocks with a line missing from the log: 1`, and
exited 1. Both lines are prose here because they are that job's own output and the guard's line cannot appear
in the log it reads (entry 98). The block it names is entry 105's second fence, which opens at that entry's
line 57: the refusal-status row's unix lines.

**The cause.** Entry 105 fenced those lines bare, so the guard checks them against the log of the job the guard
runs in, which is the fixture job. The row runs in the probe job, on Windows, and in `scripts/gate.sh`, on this
machine. The fixture job runs neither: it never calls the gate, and it had no such row. So the block could not
be found there whatever host printed it, and the guard was right to say so.

**The mistake worth writing down.** The gate was green, and the guard's line from that gate was reported as
evidence that the block was checkable. It was evidence about this machine and nothing else. The gate's log and
the fixture job's log are two different files, each guard reads only its own, and a row that exists in one list
and not the other is invisible from the side that has it. A reviewer reading a green gate has seen the rows the
gate runs and no more.

**The invariant nobody checked.** `scripts/gate.sh`'s `step` lines and the fixture job's steps were meant to be
the same rows in the same order, because those rows are where the lines entries quote come from. Nothing
compared them, so the divergence could only ever appear as a red guard in CI, on the one block whose row was
missing, where it reads like a quoting error rather than a missing row.

**What was missing, and what was not.** The refusal-status row was missing from the fixture job and is now
there, in the position the gate gives it: between the platform stand-in row and the atexit row. The brief for
this bundle also had the `android` row down as one that had never run in CI, and that is not the case: it sits
inside the multi-line `run: |` block that also runs `scripts/android-object.sh`, wrapped in `ci-log.sh` like
every other row, and at `c890ef1` the job reached its guard, which is after that step, so that row ran and
passed there. Nothing was added for it. That is also why the new check reads block bodies: a check that looked
only at single-line `run:` commands would have reported the android row missing as well, which is the same
mistake in the other direction. Inserting these steps moves no step number an entry names: no entry in this
file cites a step number in the fixture job, and the ones it does cite are the probe job's (entry 102's step 10,
entry 103's 15 and 16) and `ci.yml`'s.

**The check.** `scripts/row-parity.py` reads the gate's `step` lines and the fixture job's `run:` commands out
of the workflow, keeps the commands that begin `cargo run -p anyandroid-native --example `, strips the
`bash scripts/ci-log.sh ` prefix the job wraps its commands in, and takes ci-log'd example commands out of
multi-line blocks as well, because those reach the same log and are quoted the same way; any other line of a
body is shell, not a row, and is not compared. It requires the same commands in the same order, names the first
difference and says which side has the row, and prints the count on both sides when it passes. Text parsing
only, no YAML library, so it runs anywhere the rest of the scripts do. It is a row in the gate and a step in the
fixture job, both of them before that job's guard, so a divergence is named before the guard reports it as a
quoting failure.

**The three runs.** As it stands, the row passes:

At the commit this entry was cut on the row printed `row parity: 15 example rows in scripts/gate.sh, 15 in the fixture job of .github/workflows/native-loader.yml, the same commands in the same order`; those counts move with every bundle, so they are prose and the row prints the current ones (entry 140).

A copy of the workflow with the pthread row deleted from the fixture job fails with `row parity: the gate runs a
row the fixture job does not, at gate position 11: cargo run -p anyandroid-native --example pthread --
target/native-fixture/libpthreadfixture.so`, and a copy with the atexit and pthread rows swapped fails with
`row parity: the same rows in a different order, first at position 10: the gate has cargo run -p
anyandroid-native --example atexit -- target/native-fixture/libatexitfixture.so, the fixture job has cargo run
-p anyandroid-native --example pthread -- target/native-fixture/libpthreadfixture.so`. Before the row was added
to the job, the same script on the files as they were printed `row parity: the gate runs a row the fixture job
does not, at gate position 9: cargo run -p anyandroid-native --example refusal_status --
target/native-fixture/libplatformcall.so`, which is this entry's subject named by the check that now exists for
it.

**What is still unmeasured.** The probe job was skipped behind the failed fixture job, so the two Windows
statuses have still never been printed, and entry 105's "what closes it" stands unchanged: the entry that
quotes them is the next one after a run that reaches the probe job.

**The boundary.** The workflow's fixture job, one row and one step of it; the new script; its row in the gate;
and this entry. Entry 105 and the refusal-status row's code are untouched.

## 107. The audit's findings, the pin, and a guard that reads a named entry (bundle BE6)

**The audit.** Every gate-log block in entries 99 to 106 was checked line by line against a fresh gate run at
`3ac8f7e`, and again against a run of the same tree with core dumps allowed, which is what the runner does.
Entry 100's one line, entry 101's eight blocks and forty-five lines, and entry 106's one line are present in
both. Entry 104 has no gate-log block: its two are `probe-log`. Three entries hold lines that are true quotes of
an earlier run and no longer match this one, because this chain added a row and a script under them: entry 99's
`25 shell scripts and 11 python scripts` against `26 shell scripts and 12 python scripts`, and in entries 102 and
103 the sweep's `12 steps ... 15 objects` and `rows checked: 15, names met: 7, declared: 7` against `13 steps
... 16 objects` and `rows checked: 16, names met: 8, declared: 8`. Entry 105 is the one that does not reproduce
in the other environment, and the rest of this entry is about it.

**The reviewer's reading, corrected.** Entry 105's numbers were taken for a block written from the source's
shape rather than copied from a log, because the same bundle's row is byte-identical and prints something else.
That is not what happened: six gate logs from BE3 and BE4 on this machine print `unix_wait_status(6)` and
`raw 0x00000006 = 6`, and the block is those lines. The defect is different and worse for being invisible: a
measurement of this host was written down as the row's output. The guard could not see it for two reasons that
compound, which are the two mechanisms this bundle adds. It read only the newest entry, so as soon as entry 106
existed entry 105's block was read by nothing; and it compared against the log of whichever job it ran in, so a
number that is right for one host and wrong for another passes on the host that produced it.

**Why the number moves.** On unix `ExitStatusExt::into_raw` returns the raw wait status, which is the signal
number, plus `0x80` when the kernel also wrote a core. Whether that bit is set depends on the host's `ulimit -c`,
not on the code. The same binary, the same object, two shells: with `ulimit -c 0` both children end
`unix_wait_status(6)`, `raw 0x00000006 = 6`; with `ulimit -c unlimited` both end `unix_wait_status(134)`,
`raw 0x00000086 = 134`. Both children move together in both cases, so the row's conclusion, that the two statuses
are the same value, holds either way; only the number moves.

**The pin.** `scripts/ci-log.sh` sets `ulimit -c 0` before it runs a row, and `scripts/gate.sh` sets it once at
the top for the rows it runs itself, both with the reason beside them. Windows has no such limit and the line is
harmless there. Nothing a row prints changes: the same row now prints `6` on every unix host, which is what
entry 105 quotes, and a reader who sees `134` in an older log knows what moved.

**`--entry N`.** `scripts/entry-blocks.py` takes `--entry` any number of times and checks each named entry; with
none it checks the newest, as before. That is the tool this audit needed and did not have: any entry's blocks can
be checked against a log on demand, which is how the three drifted entries and entry 93's line were found.

**The blocks the guards now read.** The fixture job's guard runs `--kind log --entry 105 --entry 107` and
`probe-guard` runs `--kind probe-log --entry 104 --entry 107`, both naming their entries in the step rather than
relying on the default, so the set is visible in the workflow. The block a row produces is checked by the job
that runs that row, and it stays checked when a newer entry exists. Entry 105's block passes under the pin, and
under the pin it is checked by the job that prints the lines it quotes. Two different things failed on that block
and they are worth keeping apart. At #22 the runner's guard did fail on it, on its first line, and for the reason
entry 106 records: the row was not in that job at all, so every line of the block was missing. The number
mismatch has never failed anything, in any run: it was found by this audit, by running the same tree in the other
environment and reading entry 105 against it. So nothing in CI has ever caught a wrong number in a block, and
that is the gap the pin closes.

The line each guard prints is now one line per entry rather than one for the file, and its shape is otherwise
unchanged: `entry blocks checked in entry 105: 2 (log), blocks with a line missing from the log: 0, blocks of the
other kind: 0` and `entry blocks checked in entry 107: 0 (log), blocks with a line missing from the log: 0,
blocks of the other kind: 1` from the fixture job's guard in the gate's run of this bundle, and for `probe-guard`
the same two entries with `(probe-log)`: entry 104's two blocks and entry 107's one. Those lines are prose here
because a guard's own line is printed after the read it reports, so it can never be part of what that read checks
(entry 98). The probe job's log cannot be produced here, so `probe-guard`'s path was verified on a synthetic log
instead: one file carrying every line of entry 104's two blocks and entry 107's one, which passes with `entry
blocks checked in entry 104: 2 (probe-log), blocks with a line missing from the log: 0, blocks of the other kind:
0` and the same for 107 with 1, and a copy of that file with a single line deleted, which fails and names the
line. The real run is the confirmation. If a future change to the row's format breaks entry 105, the answer is to correct entry 105 in
place and record it in the new entry, the same discipline the paragraph below uses.

**Entry 93's line, corrected in place.** Its block at that entry's line 85 held two lines where the log has one:
`child exit status: ExitStatus(unix_wait_status(6))` and, on the next line, `child stderr, first line: "shim:
platform call: eglGetDisplay is from the platform's graphics stack (EGL), which is not implemented: the name is
bound at load as a stand-in, so the first platform call the object reaches is a measurement rather than a wall"`.
The log prints those as a single line, `child exit status: ExitStatus(unix_wait_status(6)), child stderr, first
line: "shim: platform call: ... rather than a wall"`, and the block now holds that line, byte for byte. Neither
of the old two was ever a whole log line, so the block was an abridged quote of the kind entry 97's guard exists
to catch. It was never caught for a reason with two numbers in it: the guard did not exist when entry 93 was
written, it arrived with entry 97, which is four entries after 93, and from the moment it existed it read only
the newest entry, so 93 was already behind it and nothing has read that block since. This entry is the fourteenth
after 93, and the line above is the first time anything checked it. A drifted count can be read as true at its
run; a line cut in half cannot be read as anything but the log's line, which it is not.

**Entry 93 is corrected but not guarded, and that is the answer to the test.** `--entry 93 --kind log` against
the pinned log prints two failures and exits 1, and neither of them is the block this entry corrected: that
block's five lines are all in the log, the corrected one included. The guard names, first, `entry block line not
in the log: entry 93 of docs/DECISIONS.md, block at line 23, its line 1: imports the shim provides and
implements: 209 of 348`, where the log prints `imports the shim provides and implements: 242 of 348 (first ten:
["__cxa_finalize@LIBC", ...])`; and second, the same message for `block at line 39, its line 1: load refused:
symbol: ZSTD_trace_compress_begin is undefined in the object and neither libandroid.so, liblog.so, libOpenSLES.so,
libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it`, for which the log has no line like it at
all: the ZSTD tracing hooks became application-dependency stand-ins in entry 94, so that load does not refuse any
more. The guard reports one missing line per block, so those two are its whole output. Reading the block at line
23 by hand finds more than its line 1 has drifted: its line 5 is `shim table: 249 names on this host` against the
log's `shim table: 291 names on this host`. So entry 93 cannot go on the fixture job's guard list without
correcting those two blocks, which is a different change and not this bundle's. The line this entry fixed is
verified against the pinned log by hand and is unguarded, and it stays that way until someone takes up entry 93's
drifted counts.

**The Windows pair, printed for the first time.** Run #23 at BE4 (`3ac8f7e`; ci #99, run 47753287072;
native-loader #23, run 47753286938, its fixture job 146410820649, its probe job 146411309515, its `probe-guard`
146411685266) had the refusal-status row as the probe job's step 17, and it printed the pair. That rendering is prose and not
a fence, because the row's wording changed after run #23: entry 108 split the ending from the platform's raw
value, so the row prints the ending and the raw value on separate lines now, and a line run #23 printed cannot be
checked against any later run's log. What run #23 printed, both children and the comparison alike, was
`status ExitStatus(ExitStatus(3221226505)), exit code -1073740791, raw 0xC0000409 = 3221226505`. What the same
row prints now, on the platform that builds the objects:

```probe-log
refusal status probe (docs/DECISIONS.md entry 105)
host: windows x86_64
object: target/native-fixture/libplatformcall.so
(a) the shim's refusal, through the object's eglGetDisplay call, in a child: exit code -1073740791, no signal, child stderr, first line: "shim: platform call: eglGetDisplay is from the platform's graphics stack (EGL), which is not implemented: the name is bound at load as a stand-in, so the first platform call the object reaches is a measurement rather than a wall"
(b) std::process::abort(), in a child of this same binary: exit code -1073740791, no signal, child stderr, first line: ""
the refusal child reached the call (its first stderr line is the stand-in's refusal): true
the two endings are the same: exit code -1073740791, no signal
```

**What that answers.** Entry 102 left `0xc0000409` open between two readings, that the status is the abort's or
that it is a stack overrun's, and said no row in this tree could settle it. This row settles it on that host:
the shim's refusal in a child and a plain `std::process::abort()` in another child of the same binary end with
the same status, `0xC0000409` = 3221226505, which is `-1073740791` read as a signed 32-bit integer, and the row's
own comparison says so from the two numbers rather than from reading. It says nothing about whether the refusal
is the right behaviour, nothing about the message, nothing about the refusal's path beyond that one call, and
nothing about overruns elsewhere: a stack overrun somewhere else would report the same status, which is exactly
why the pair is what makes the reading safe for this call. The doubling in `ExitStatus(ExitStatus(...))` is the
outer `Debug` wrapping the platform's own, the same wrapper that prints `ExitStatus(unix_wait_status(6))` on
unix; the exit code is the same number as the raw value read as `i32`, which is why it prints negative.

**Attribution, which is the audit's largest finding.** Entries 99 to 106 hold twenty quoted blocks between them:
one in 99, one in 100, eight in 101, three in 102, two in 103, two in 104, two in 105 and one in 106. Two of the
twenty name their run in the prose before them, entry 103's first with a run, a job and a step and entry 104's
first with a run and a job, so eighteen name no run at all. A
block that does not name its run cannot be audited once that run's logs are gone, and `--entry` is only as useful
as the log you can point it at. So, from this entry on, a quoted block names the run, the job and the step in the
prose immediately before it, and this entry's Windows pair above does that. The historical blocks are covered by
the on-demand check rather than by a claim they do not support: `scripts/entry-blocks.py --entry N` against any
log still in hand is how entries 99, 102, 103 and 93's line were found. They are not annotated after the fact,
because a sentence added now would be a claim about a run nobody can re-read.

**The probe-log half of the audit.** The repo agent's reading of the same entries found one entry with
`probe-log` blocks: entry 104's two, both from the probe job. The variadic row's seven lines are six of seven
verbatim at #19, the run that entry cites, where the seventh is the older wording entry 104 says no run had
printed, and all seven are verbatim at #23 in that job's step 15. The time probe's one line names no run and is
verbatim at #19 and #23 in step 16. Neither block depends on the runner, which is why neither moved when this
host's did.

**The boundary.** The pin in two scripts, `--entry` in the guard, the two guard steps, entry 93's line, and this
entry. Entry 105 is not edited; under the pin its block reproduces on every host. No row's output changes and no
step count changes: no entry cites a fixture-job step number. The probe job's step numbers that entries do cite
are untouched, and this is the five citations the two audits found rather than a census: entry 102 cites the
widened shim row at step 10 and the variadic row at step 11, and entry 103 cites the widened shim row at step 10,
the variadic row at 15 and the time probe at 16.

## 108. The pin did not hold, and the row stops quoting a number the host decides (bundle BE7)

**The red at `6b69bec`.** native-loader #24 went red at the fixture job's guard, on entry 105's block. The
refusal-status step printed, on the runner, `(a) ... in a child: status ExitStatus(unix_wait_status(134)), exit
code none, signal 6, raw 0x00000086 = 134, child stderr, first line: "shim: platform call: ..."`, `(b)
std::process::abort(), in a child of this same binary: status ExitStatus(unix_wait_status(134)), exit code none,
signal 6, raw 0x00000086 = 134, child stderr, first line: ""` and `the two statuses are the same value: status
ExitStatus(unix_wait_status(134)), exit code none, signal 6, raw 0x00000086 = 134`, and the guard named entry
105's block at that entry's line 57, its line 4, the (a) line: the entry has 6, the log has 134. That is the
same failure this machine prints for the same mismatch, which was reproduced here by running the gate after the
row changed and before entry 105's block did: `entry block line not in the log: entry 105 of docs/DECISIONS.md,
block at line 57, its line 4: (a) the shim's refusal, ... status ExitStatus(unix_wait_status(6)), exi...`.

**What that run measured.** With the pin in place, this process's core limit at 0 in the row's own shell, the
refusal child's raw wait status still carried `0x80`: 134, not 6. So the limit does not decide that bit on that
host. The pin held here and did not hold there, and entry 107's claim, that `ulimit -c 0` makes the number 6 on
every host, was wrong; it is corrected here, and the comments beside the pin in `scripts/ci-log.sh` and
`scripts/gate.sh` now say what the pin does and does not do. Why it did not hold is a hypothesis and is left as
one: a host whose core pattern is a pipe asks the kernel for the dump regardless of the limit, and the bit
follows the dump. Nothing here can see the runner's core pattern, which is why the row now prints it.

**The row stops quoting the number.** The lines an entry quotes now carry the signal and the exit code, which
do not move between hosts: `signal 6, no exit code` on unix, and on Windows the exit code `status.code()`
returns there, which run #23's own line recorded as `-1073740791`, so `exit code -1073740791, no signal`. The
unix line is measured; the Windows line is what the code produces, and no run has printed it yet, which is the
next probe job's business. The comparison is made on those and not on the raw value, and its line says the two
endings are the same. The platform's raw value gets lines of its own, one per child, labelled as the
platform's raw value, with a sentence that on unix it carries `0x80` when the kernel also wrote a core and
therefore depends on this host's core policy and not on the code, and that the two raw values are equal here
as well. No entry quotes those lines. The claim entry 102 left open is untouched: the two children end the
same way, and the line that says so is now true on every host instead of on this one.

**The environment, printed rather than assumed.** The row prints its own soft core limit, read from
`/proc/self/limits`, and the kernel's core pattern from `/proc/sys/kernel/core_pattern`, so the next run states
the cause of the 134 instead of leaving it to a hypothesis. On a host with neither file it says so in words
rather than printing an empty value. On this machine they print `ulimit -c (the soft core limit this process runs
under, from /proc/self/limits): 0` and `/proc/sys/kernel/core_pattern: core`.

**Entry 105's block, corrected in place.** Its block at that entry's line 57 held three lines that moved; they
are now the stable ones, byte for byte from the pinned gate log. The four other lines of the block, the title,
the host, the object and the reach line, are unchanged. Old: `(a) the shim's refusal, through the object's
eglGetDisplay call, in a child: status ExitStatus(unix_wait_status(6)), exit code none, signal 6, raw 0x00000006
= 6, child stderr, first line: "shim: platform call: ..."`; `(b) std::process::abort(), in a child of this same
binary: status ExitStatus(unix_wait_status(6)), exit code none, signal 6, raw 0x00000006 = 6, child stderr, first
line: ""`; `the two statuses are the same value: status ExitStatus(unix_wait_status(6)), exit code none, signal
6, raw 0x00000006 = 6`. New: `(a) the shim's refusal, through the object's eglGetDisplay call, in a child:
signal 6, no exit code, child stderr, first line: "shim: platform call: ..."`; `(b) std::process::abort(), in a
child of this same binary: signal 6, no exit code, child stderr, first line: ""`; `the two endings are the same:
signal 6, no exit code`. Entry 105 stays on the fixture job's guard list, and under these lines it is stable on
every host.

**A sentence of entry 105's prose, superseded.** Entry 105 says of the row, in its own text: "Both statuses are
printed in the forms a reader can check against each other: what `Debug` prints, the exit code, the signal where
the host has one, and the raw value in hex and decimal." That was true of the row 105 quoted and it is not true of
the row now: the (a) and (b) lines carry the signal and the exit code, and neither `Debug` nor the raw value, and
the raw value has lines of its own that no entry quotes. Entry 105 is not edited, for the reason it gave when it
corrected entry 104's sentence; this paragraph is what supersedes that one.

**One block comes off a guard list, and why.** Entry 107's `probe-log` block quotes run #23's Windows pair in the
format the row no longer prints, so no future probe log can match it, and inventing the new-format lines before a
run prints them is the thing this chain keeps refusing to do. `probe-guard` therefore checks entry 104 only, whose
two blocks quote rows this bundle does not touch. 107's block stands as a historical quote of run #23, named with
its run, job and step as 107 requires, verified against that run's log by hand and guarded by nothing until a run
prints the new format and an entry quotes it.

**What is still unchecked.** The probe job and `probe-guard` were skipped behind the red fixture job, so entry
104's two `probe-log` blocks have still never been checked by anything in CI, and 107's block never was. The next
green run is the first that checks 104 at all.

**The boundary.** The row, the pin's two comments, entry 105's block, `probe-guard`'s entry list, and this entry.

## 109. The run measured the core policy, and the Windows line 108 predicted is printed (bundle BE8)

**The green run.** native-loader #25, run 47756628674, on `8fee41b`: every job Success, the fixture job
146421374472, the probe job 146421847153 and `probe-guard` 146422214984. ci #101, run 47756628825, Success.
The fixture guard passed on entry 105's stable lines and reported 107's one block of the other kind;
`probe-guard` read entry 104's two blocks and they passed, the first time anything had checked them.

**The runner's two environment lines, from the fixture job's refusal-status step in run #25.** That step
printed `ulimit -c (the soft core limit this process runs under, from /proc/self/limits): 0` and
`/proc/sys/kernel/core_pattern: |/usr/lib/systemd/systemd-coredump %P %u %g %s %t %c %h %d %F`.

**So the mechanism is measured rather than assumed.** Entry 108 left it as a hypothesis: a host whose core
pattern is a pipe asks the kernel for the dump whatever the limit says, and the core bit follows the dump.
Those two lines are that host. The soft limit was 0 and the pattern is a pipe, so the kernel took the dump,
the wait status carried `0x80`, and that is why the pin did not hold at #24 while it holds on this machine,
whose pattern is `core`. This supersedes entry 108's sentence that nothing here can see the runner's core
pattern. Both lines are quoted in this prose and not in a fence, because a guarded block has to be a line that
reproduces, and this one changes when the runner image does.

**The Windows line, printed.** Entry 108 said the Windows line was what the code produces and that no run had
printed it yet. Run #25's probe job, step 17, printed it, and it reads `exit code -1073740791, no signal`: the
value entry 108 took from run #23's own line, now measured. The block below is that step, and only the lines
that do not move with a host's core policy: the two endings, the reach line, the comparison of the endings,
and the two raw lines with their comparison. The raw lines belong here because on Windows the raw value is the
exit code itself, which the row says in the line.

```probe-log
(a) the shim's refusal, through the object's eglGetDisplay call, in a child: exit code -1073740791, no signal, child stderr, first line: "shim: platform call: eglGetDisplay is from the platform's graphics stack (EGL), which is not implemented: the name is bound at load as a stand-in, so the first platform call the object reaches is a measurement rather than a wall"
(b) std::process::abort(), in a child of this same binary: exit code -1073740791, no signal, child stderr, first line: ""
the refusal child reached the call (its first stderr line is the stand-in's refusal): true
the two endings are the same: exit code -1073740791, no signal
(a) the platform's raw value for that child: 0xC0000409 = 3221226505
(b) the platform's raw value for that child: 0xC0000409 = 3221226505
the two raw values are equal on this host as well: 0xC0000409 = 3221226505; on this host the raw value is the exit code itself, and no core policy enters it
```

That block is 7 lines: two endings, the reach line, the comparison, two raw values and the raw comparison.
Where its bytes come from: the format strings are the row's at `8fee41b`, and the ending and the raw values
are run #25's. The log itself could not be read from the build machine, so the block was assembled rather than
copied; it was then checked against a verbatim transcription of that step's log page and matches it line for
line, including the long (a) line and the sentence after the raw comparison. The next probe run is what checks
the seven lines as whole lines against the log file itself.

**What each guard reads now.** The fixture job's guard reads entries 105 and 107, and this entry has no
`log`-kind block for it to read, so that guard says nothing about entry 109. `probe-guard` reads entries 104
and 109, so a Windows block in the current format is read by a run again. Entry 107's block stays what it is:
a quote of run #23 in the format the row no longer prints, named in its prose, verified by hand, read by
neither guard. Entry 108 has no fenced block, so neither guard reads it.

**The boundary.** Two lines of `.github/workflows/native-loader.yml`, the `probe-guard` step's name and its
`run:` command, add `--entry 109` and rename that step to the entries it reads; `docs/DECISIONS.md` gains this
entry. No code, no row output, and nothing in entry 105, 107 or 108 is edited.

## 110. The TLS relocation census, proved on three controls and answered by one app (bundle BE9)

**What this stage is for.** `docs/PLAN-M6.md` A0 says the choice between setting the FS base per thread with
`WRFSBASE` and intercepting `__tls_get_addr` is decided by a relocation census that needs no spike. This entry
is that census: a counter, proved before it is believed, run over every x86_64 library in the app the loader
is measured against.

**The instrument, proved before it is believed.** Three control objects are built by the row, one per TLS
access model, and each has to land in the bucket its model predicts before the app is counted: a counter that
is blind prints a plausible zero, and a zero is the answer that would read as "the guest never touches `%fs`".
On the compiler this machine has, `/usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0`, the three rows
printed `the initial-exec model predicts a TPOFF64 and no DTPMOD64 or DTPOFF64: counted TPOFF64 1, DTPMOD64 0,
DTPOFF64 0: ok`, `the global-dynamic model predicts a DTPMOD64 and a DTPOFF64 and no TPOFF64: counted DTPMOD64
1, DTPOFF64 1, TPOFF64 0: ok` and `the local-exec model predicts no dynamic TLS relocation, the offset being a
link-time constant, and a TLS symbol: counted TLS relocations 0, TLS symbols 1: ok`. Each object is also read
twice, once from its relocation sections and once from its dynamic table, and the two readings have to be the
same total; a file where they disagree fails rather than being quoted, and a control that yields no
relocations at all fails too, because a counter that finds nothing is not measuring.

**The third control is an executable, and that is a finding.** A shared object cannot carry the local-exec
model: the linker refuses it, `relocation R_X86_64_TPOFF32 against symbol 'tls_counter' can not be used when
making a shared object`. So the local-exec control is built as a non-PIE executable, where the offset is a
link-time constant, and what it proves is the absence of a dynamic TLS relocation in an object that plainly
uses the thread pointer: `TLS relocations 0, TLS symbols 1`, with `%fs:` accesses of its own printed beside
them.

**The measurement.** The app is the one the loader is already measured against: Dolphin Emulator, versionCode
42460, from F-Droid, GPL-2.0-or-later, fetched at run time from a pinned URL and never committed, its APK
sha256 `5279425e01c552ba6cde1adc7f08f1c1f5b8f9271c2418a4ad849ee4106ee719`. It carries 6 objects, and 1 of them
is under `lib/x86_64/`. The census of that library, from the row:

```
tls-census: apk target/android-object/org.dolphinemu.dolphinemu_42460.apk 20588646 bytes sha256 5279425e01c552ba6cde1adc7f08f1c1f5b8f9271c2418a4ad849ee4106ee719: 6 objects, 1 under lib/x86_64/
tls-census: lib/x86_64/libmain.so 15285456 bytes sha256 3c9999b9aedf6af505ff7b3fd28ad2f86b80d6a0c958608b1399e8e56b151c81 ELF64 x86_64 DYN (shared object)
tls-census:   relocations 49929 by section, 49929 by the dynamic table: the same
tls-census:   2 relocation sections, TLS relocations 0: DTPMOD64 0, DTPOFF64 0, TPOFF64 0, DTPOFF32 0, GOTTPOFF 0, TPOFF32 0, TLSDESC 0
tls-census:   TLS symbols 0 (no .symtab), TLS data sections 0, __tls_get_addr imported 0
tls-census:   %fs: accesses 14859, by offset: 0x28 14859
tls-census: total across the app's 1 x86_64 libraries: objects 1, objects with a TLS relocation 0, DTPMOD64 0, DTPOFF64 0, TPOFF64 0, DTPOFF32 0, GOTTPOFF 0, TPOFF32 0, TLSDESC 0, TLS symbols 0, __tls_get_addr imported in 0, %fs: accesses 14859
```

That block is 7 lines, and every number in it is printed by the row: the APK's size and sha256, the library's
size and sha256, the two readings of its 49929 relocations agreeing, seven TLS kinds at zero, no TLS symbol,
no TLS data section, no `__tls_get_addr` import, and 14859 `%fs:` accesses.

**What the census decides about this app, and it is less than it looks.** For this app the relocation census
decides nothing between mechanism 1 and mechanism 2, because the library carries no TLS relocation of any
kind. That is a weaker result than a non-zero would have been and it is not a pass: it says this app's own
library needs no TLS block of its own and no dynamic TLS relocation, and it says nothing about another app's
libraries or about games in general. A zero here cannot license mechanism 2, and the row prints it rather than
treating it as agreement.

**What a relocation count cannot see, and why the mechanism question is settled anyway.** A thread-pointer
access with a constant offset needs no relocation at all. The same library has 14859 of them, every one of
them `%fs:0x28`, which is where bionic and glibc both keep the stack canary. Mechanism 2 intercepts
`__tls_get_addr` and leaves `%fs` pointing wherever Windows points it, so it would not cover one of those
reads; mechanism 1 sets the FS base per thread and covers all of them, and the block it points at has to carry
the canary at `0x28` for the check to mean anything. So the zero in the relocation column does not make
mechanism 2 enough: the stack guard is why the spike has to make mechanism 1 work, and that is a conclusion
the relocation census alone could not have produced.

**What would make the canary a false pass, and what the spike prints instead.** The canary is read twice, in a
function's prologue and its epilogue on the same thread, so a `%fs` that pointed at the Windows thread
environment block would compare equal anyway. On x64 the TEB begins with `NT_TIB`, and that structure's field
at offset `0x28` is `ArbitraryUserPointer`: a per-thread pointer the OS sets only around a module-mapping call
and restores afterwards. Two references read here give the layout, the Terminus Project's x64 `_NT_TIB` table
and CodeMachine's note on the field's uses, and both put `ArbitraryUserPointer` at `0x28`. If that reading is
right, a library whose only thread-pointer access is the canary could run with `%fs` left exactly where
Windows put it, look healthy, and pass a test that only asks whether the app runs. So this is stated as a
hypothesis and not asserted, and what settles it is a print rather than an argument: the spike prints
`RDFSBASE` and the value at `%fs:0x28` twice, once with the FS base set to our block and once with it left at
the TEB. If the offset reading is right, those two runs print different values at `0x28` and the canary check
fires in neither. That is why the gate's pass condition is the guest's own value coming back, a value the
loader planted and can name, and not a process that did not crash.

**The hole this leaves in the guard.** A block is checked only when its entry number is added to the step by
hand, so a new entry's block is unchecked until somebody remembers, and nothing fails when they forget. That
is the same species as the guard that ran in CI's order but not in CI. The shape of the fix is a fence that
names the job whose log it quotes, so the guard reads every block in the file and needs no list. It is not
built here: it changes the fence format of every block already in the record, and it is tooling, while the
gate is the question the plan is actually asking. What is done here is smaller and it is stated so nobody
mistakes it for the fix: the step is named after the entries it reads, so the list and the name cannot drift
apart in silence, and adding an entry means editing that name.

**The coverage, stated the way the plan states it.** One app, one x86_64 library, named by its sha256: the
population is that app's own x86_64 libraries, which is a bounded claim a reader can check rather than an
anecdote. The three controls prove the instrument, not the population. A second app would be a second
measurement, and a game whose libraries are full of `R_X86_64_TPOFF64` would be the measurement that decides
the mechanism on relocations alone.

**The boundary.** `scripts/tls-census.py` (the counter), `scripts/tls-census.sh` (the row that builds the
three controls and runs it), `crates/native/tests/fixture/tls_census_control.c` (the control's source), one
row in `scripts/gate.sh`, one step and the guard step's entry list and name in
`.github/workflows/native-loader.yml`, and this entry. No M6 code, no loader change, no spike, and
`docs/PLAN-M6.md` is untouched.

## 111. Row parity compared only the example rows, and the census row is what walked through the gap (bundle
BE10)

**The hole.** `scripts/row-parity.py` kept the gate's `step` lines and the fixture job's `run:` commands that
begin `cargo run -p anyandroid-native --example `, and compared those. Every other row was invisible to it:
not compared, not counted, its position in the two orders never read. The TLS census row, `bash
scripts/tls-census.sh`, is one of them. It happens to sit in the right place in both lists, which is the kind
of right that teaches nothing; a row in the wrong place, or in one list and not the other, prints its lines
into a log the guard reads and then fails there as a quoting error, which is entry 106's failure wearing a
different row.

**What it covers now.** Every `step` line in `scripts/gate.sh`, 33 of them, and every `run:` command in the
fixture job, 24, single-line or a line of a multi-line block, normalised on both sides: the `bash
scripts/ci-log.sh ` prefix the job wraps its commands in, and the ` 2>&1 | tee -a "$GATE_LOG"` suffix the
syntax-check step still carries. Three requirements, each printed with its count so a row that is invisible
cannot hide behind a match. First, every job row appears in the gate, in the job's order. Second, a job step
that is setup rather than a row is declared in the script with its reason and printed: today one, `rustup
target add x86_64-pc-windows-msvc`. Third, every gate row the job does not run appears in one of the other
workflows, so a gate row that no job runs fails here rather than as a guard in CI; the job's own workflow file
is not searched, so a row that lives only in another job of it is not counted as mirrored.

**The runs.** The row passes, and the one line of its output that does not move when rows are added is the
block below. The counts that go with it are prose, with the run named, for a reason this chain has now needed
three times: a guarded block holds only lines that reproduce, and a number that moves when the repository
changes is prose, not a quote. Entry 109's two environment lines were kept out of a fence for the same reason.

```
row parity: the same rows in the same order
```

That block is 1 line. In the run this bundle was cut from, the row also printed `row parity: rows in
scripts/gate.sh 33, in the fixture job of .github/workflows/native-loader.yml 24, compared one for one 23,
declared job-only 1: rustup target add x86_64-pc-windows-msvc` and `row parity: the gate's other 10 rows are
each found in another workflow, so no row runs only in the gate`, and both of those move the first time a row
is added, which is why neither is in the fence. Four mutations were run against copies of the files, and each
was caught: a gate copy with the census row deleted prints `row parity: the fixture job runs a row the gate
does not: bash scripts/tls-census.sh`; a workflow copy with the census step deleted from the fixture job
prints `row parity: the gate runs a row no other workflow runs: bash scripts/tls-census.sh`; a gate copy
carrying an extra `step bash scripts/not-a-row.sh` prints `row parity: the gate runs a row no other workflow
runs: bash scripts/not-a-row.sh`; and a workflow copy with the atexit and pthread steps swapped prints `row
parity: the same rows in a different order: cargo run -p anyandroid-native --example atexit --
target/native-fixture/libatexitfixture.so comes after gate row 25, which the job runs before it`.

**The old check, on the same file, passed.** Run on the gate copy with the census row deleted, the previous
version of the script printed `row parity: 15 example rows in /tmp/rp/gate-no-census.sh, 15 in the fixture job
of .github/workflows/native-loader.yml, the same commands in the same order` and exited 0. That is the hole in
the old check's own words, on the one file that has it: the census row is not an example row, so it was not in
either list, and its absence from the gate was not a difference the check could see.

**A line in the record that is now old.** Entry 106's block quotes the line the row printed when it compared
only example rows. That line no longer exists; the block above is what the row prints now. Entry 106 is not
edited, for the reason it gives about its own predecessor.

**The boundary.** `scripts/row-parity.py`, one line of the guard step and that step's name in
`.github/workflows/native-loader.yml` plus the same list in `scripts/gate.sh` so this entry's block is read
like the others, and this entry. No row added or removed, no counter change, and nothing in entries 105 to
110.

## 112. The gate's guest object, and the census that proves what it carries (bundle BE11a)

**What this is, and what it is not.** The TLS gate needs an object to load, and it cannot be an Android
library: the gate's question is whether a guest's thread pointer survives inside our Windows process, and an
APK would put a second question (bionic's layout) in front of it. So the guest is ours:
`spike/fsgate/guest/tls_gate_guest.c`, the smallest ELF64 x86_64 shared object that carries every way a guest
can reach its thread pointer, built by `scripts/tls-gate-guest.sh`. It is not an Android library and it does
not exercise bionic's TLS layout beyond the canary at `0x28`. What the gate measures is the mechanism, on an
object we built; the Android surface is 6a.

**The three access kinds, and why each is named.** A guest reaches its thread pointer in three ways that fail
differently, so the object carries one of each and the loader prints which one every value came through: an
initial-exec access, the guest's own `%fs:offset` read with no dynamic relocation; a general-dynamic access,
which leaves through `__tls_get_addr` and is the one mechanism 2 intercepts; and the stack canary at
`%fs:0x28`, which every function built with `-fstack-protector-strong` reads twice and which no relocation
records at all. A gate that covered only the second would say nothing about the first or the third, and that
is the false confidence constraint 4 in the plan warns about.

**It is built on Linux and loaded on Windows, and that is why the row is in the Linux job.** The object has to
be an ELF64 x86_64 shared object, and the job that runs the gate is Windows, so the fixture job builds it, the
artifact that already carries the loader's fixtures carries this one beside them, and the Windows job loads
it. The row is a `step` in `scripts/gate.sh` and a step in the fixture job, in the same position in both,
which is what row parity now checks for every row and not only the example rows (entry 111).

**The census proves the coverage before the object is loaded.** `scripts/tls-census.py --expect guest` is the
counter from entry 110 with the guest's shape as its expectation: an initial-exec access, the general-dynamic
pair, a canary read at `%fs:0x28`, a `__tls_get_addr` import and at least one TLS symbol. Its verdict carries
no counts on purpose: how many relocations a compiler emits for these accesses is the compiler's business, so
a line with numbers in it would move between the machine that cut the bundle and the runner that checks it,
and a line an entry quotes has to reproduce (entry 111's rule). The line below is what the row prints when the
object carries all three, and it is the block this entry holds:

```
tls-gate-guest: coverage: an initial-exec access, the general-dynamic pair, the canary and __tls_get_addr: ok
```

That block is 1 line. On the compiler this machine has, `/usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3)
11.4.0`, the census printed `relocations 8 by section, 8 by the dynamic table: the same`, `TLS relocations 3:
DTPMOD64 1, DTPOFF64 1, TPOFF64 1, DTPOFF32 0, GOTTPOFF 0, TPOFF32 0, TLSDESC 0`, `TLS symbols 4 (.symtab
present), TLS data sections 1, __tls_get_addr imported 1` and `%fs: accesses 4, by offset: 0x28 4`. Those
counts are prose and not a fence for the reason above.

**The dialect is pinned, because the coverage claim depends on it.** The compile line carries
`-mtls-dialect=gnu` rather than leaving the choice to the compiler's default. Under the other dialect the
general-dynamic access is a TLSDESC descriptor instead of a `__tls_get_addr` call, so the object would carry
no DTPMOD64 and DTPOFF64 pair, and the coverage check would fail on the runner for a reason that has nothing
to do with the gate. A knob a claim depends on is pinned, and the reason sits beside the flag in
`scripts/tls-gate-guest.sh`.

**A finding the census caught in the object itself.** The first build of this file carried no initial-exec
access at all. Both variables were plain exported `__thread` definitions, and an exported thread-local
variable is preemptible, so the compiler reached both of them through `__tls_get_addr` whatever model the file
was built with: the census printed `TLS relocations 4: DTPMOD64 2, DTPOFF64 2, TPOFF64 0`, which is two
general-dynamic variables and nothing else. The fix is an explicit `tls_model` attribute on each variable, and
the reason is written in the source beside them, because the next person to add a third variable would hit it
again. This is the census doing the job it was built for on the first object that was not one of its own
controls.

**The JNI tables are at the ABI's slots, not at ours.** `JNI_OnLoad` is entered with a JavaVM and a JNIEnv the
loader provides, and it makes one real call through each before it returns a version: `GetEnv` at index 6 of
`JNIInvokeInterface` and `GetVersion` at index 4 of `JNINativeInterface`, both declared in the guest at those
slots. The loader therefore has to build tables of the ABI's shape rather than a structure of its own, and a
loader that gets a slot wrong fails with the negative code the guest returns for that step (-2 for `GetEnv`,
-3 for `GetVersion`, -4 and -5 for the two thread-local round-trips, -6 for the canary) rather than with a
crash.

**What this bundle does not do.** It builds the guest and proves what it carries. Nothing loads it yet: the
loader, the three threads, the `WRFSBASE` path and the control run with the FS base left at the TEB are the
next bundle, and until that run exists no part of M6_NOTES section 3's four steps has been measured on
Windows.

**What a pass would say, and what it would not.** The guest is built for Linux ELF and it loads the way Linux
ELF would, so a pass says the mechanism works for an object whose TLS layout we control end to end. It does
not say anything yet about a bionic-built object, whose TLS block layout, DTV and `__tls_get_addr` are
bionic's rather than ours: that is 6a's question, and it is handed forward here the way entry 110 handed the
population question forward.

**The boundary.** `spike/fsgate/guest/tls_gate_guest.c`, `scripts/tls-gate-guest.sh`, `--expect guest` in
`scripts/tls-census.py`, one row in `scripts/gate.sh`, one step in the fixture job of
`.github/workflows/native-loader.yml`, and this entry. No loader, no product code, no 6a work, and nothing in
entries 105 to 111.
## 113. The TLS gate's loader, and the plan it prints before it runs (bundle BE11b)

**What the loader is, in four files.** `spike/fsgate/src/elf.rs` parses the guest's ELF64 file, the program
headers, the dynamic section, the symbol table through the System V hash, and the relocations, and it refuses
by name any relocation kind or any import it does not implement, before a byte is mapped.
`spike/fsgate/src/tls.rs` is the block arithmetic (TLS variant II: the thread pointer at the block's end, so a
variable at `st_value` is reached at `st_value - block_size`), which needs no platform and is tested on any
host. `spike/fsgate/src/gate.rs` is the half that needs Windows: map the image, apply the relocations, a block
per thread, `WRFSBASE`, the guest's own reads, and the control run. `spike/fsgate/src/main.rs` is the entry
point, and `--inspect` prints the plan the loader will follow from the object it will load.

**What it measures.** All four of M6_NOTES section 3's steps and the two things A0 adds, on the Windows
runner: the guest mapped and its `JNI_OnLoad` entered with a JavaVM and a JNIEnv the loader builds at the
ABI's slots; the guest's own `%fs`-relative read returning the value the loader planted, on a thread the
loader created; the same on the second and the third thread; and the same for the general-dynamic read and for
the canary. The pass condition is the planted value coming back through the guest's own read, not a process
that did not crash and not a canary check that stayed quiet.

**What fails the row and what only reports.** The row fails when the harness is broken: the image did not map,
`JNI_OnLoad` did not return `JNI_VERSION_1_6`, `WRFSBASE` is not available on the runner, or a thread's
readings disagree with each other; whether the base survives and whether the guest's read comes back is a
measurement, printed, quoted here, and left for this entry to say what it means.

**The guest gained two reads, because a round trip cannot measure a planted value.**
`gate_initial_exec_roundtrip` writes the variable and reads it back, and a write followed by a read of the
same wrong address still agrees with itself, so it cannot tell a correct offset from a consistently wrong one.
The loader therefore plants its own value in its copy of the TLS image and calls `gate_read_initial_exec` or
`gate_read_global_dynamic`, which only read. With the accessors the object is 14496 bytes, sha256
`80a23470bdeb17379bdb6107045e1f3deae6744b7f0f94cb1e6c71d351ed7858`, built by `/usr/bin/cc cc (Ubuntu
11.4.0-1ubuntu1-22.04.3) 11.4.0`; the census's counts are unchanged, `relocations 8`, `TLS relocations 3`,
`TLS symbols 4` and `%fs: accesses 4`, because a read of a variable the object already reaches adds no
relocation and no new form of `%fs` access. Entry 112's counts still describe this object; its size and hash
do not, and this entry is where the object's numbers live from now on.

**The canary slot is past the thread pointer, and that is a finding, not a detail.** `%fs:0x28` is 0x28 bytes
beyond the thread pointer, and the block ends at the thread pointer, so a loader that allocates the block and
nothing else leaves the slot every stack-protected function reads twice unmapped, and the guest faults in its
own prologue. The loader allocates 64 bytes of tail with the block and plants the canary there, and the
control run prints the TEB's own word at the same offset beside it, so the two runs are separated by a printed
value rather than by an absence of a crash.

**The loader speaks the guest's ABI, and that is a correctness fact rather than a style one.** Every function
the loader hands the guest (`__tls_get_addr`, `__stack_chk_fail`, the two JNI callbacks, the guest's own
`JNI_OnLoad`) is `sysv64`, because the guest is a Linux object and calls with the Linux ABI; every function
the platform hands the loader is `system`. Getting that backwards is not a compile error: the guest would read
a value that never came from the loader, which is exactly the shape of failure the planted value exists to
catch.

**There is no DTV in this harness, and the row says so on its own line.** `__tls_get_addr` is the loader's own
function and resolves module 1 from the block base the thread keeps, so a general-dynamic read here can fail
only through the DTPMOD64 and DTPOFF64 values or through the call, never through a DTV slot shaped differently
from a guest's expectation. That is what makes a pass a statement about the mechanism and not about bionic: a
guest whose DTV, TLS block layout and `__tls_get_addr` are bionic's is 6a's question, and entry 112 handed it
forward for this reason.

**A partial pass is printed as a partial pass.** Each model has its own line per thread and its own count at
the end, `initial-exec: N of 3` and `general-dynamic: N of 3`, so a pass on the initial-exec read with a
failure on the general-dynamic one cannot be read as the read working.

**What this bundle does not do.** Nothing here has set a `%fs` base: the Windows run is a step in the probe
job of `.github/workflows/native-loader.yml`, and until it has run the pass condition is not claimed. The three
rows that do run here are the arithmetic, the plan and the Windows compile check. The third is `cargo check
--manifest-path spike/fsgate/Cargo.toml --target x86_64-pc-windows-msvc`, and it passes on this box: `check`
does not link, so no MSVC linker is needed, and the fixture job already installs the target. It is there so
that a type error in the Windows half is found where the bundle is cut rather than by the first Windows run,
which is a red row for a reason that is not the gate. The first two are what the blocks below are:

```
fs-gate: plan: every relocation is one this loader applies and every import is one it answers: ok
```

That block is 1 line, printed by `cargo run --manifest-path spike/fsgate/Cargo.toml -- --inspect
target/native-fixture/libtlsgate.so`. The arithmetic's own evidence is the three tests, of which the block
below is one line:

```
test tls::tests::an_empty_image_still_gets_a_block ... ok
```

**The boundary.** `spike/fsgate/src/{elf,tls,gate,main}.rs`, `spike/fsgate/Cargo.toml`, `spike/fsgate/NOTICE`,
the two read accessors in `spike/fsgate/guest/tls_gate_guest.c`, three rows in `scripts/gate.sh`, three steps and
the gate's own step in `.github/workflows/native-loader.yml`, and this entry. No product code, no push, no 6a
work, and nothing in entries 105 to 112's prose.

## 114. The first Windows run of the gate: what it measured, what it mislabelled, and where it died (bundle BE11c)

**Run #30 was red, and it was red in the right place.** `native-loader` run #30, on the push of `5a98d4e`,
died at the gate's step with `0xc0000005` after the `DT_INIT_ARRAY` line, so nothing after that call printed:
the guest's `JNI_OnLoad`. The fixture job was green and `ci` was green, so the object, the plan and the
Windows compile check all held; what failed was the first thing that ever entered the guest. Nothing was
reverted, and entry 113's position stands: the pass condition does not hold.

**The half that landed, and it is a measurement.** The run printed `fs-gate: main thread: fs base 0x0 ->
0x259facf0008, block 0x259facf0000, thread pointer at the block's end` and then `fs-gate: main thread:
%fs:0x28 = 0xc0de1ce0ff00`, the canary the loader planted. That is `WRFSBASE` taking effect on Windows,
`RDFSBASE` reading the block back, and a `%fs`-relative read returning a value this process planted and the
platform never saw. It is the main thread's own read and not the gate's pass condition, but it is the first
half of mechanism 1 measured rather than argued. The addresses are that run's and no future run prints them,
which is why they are prose here and not a fenced block.

**The line was mislabelled, and the mislabel was the interesting part.** The first of those lines called `0x0`
"the TEB". On x64 Windows the TEB is reached through `%gs`; `%fs` is 0 until something sets it. So the
platform's own `%fs` base is 0, and entry 110's paragraph about a canary check that stays quiet because it
compares a foreign value twice describes something that cannot happen at that base: a read of `%fs:0x28` with
the base at 0 is a read of address `0x28`, which is not mapped, so it faults rather than staying quiet. The
accidental pass entry 110 describes needs the base pointed deliberately at the TEB. The gate now measures all
three cases in their own children: the platform's own base, our block, and the TEB read from `%gs:0x30`, with
`%fs:0x28` printed in each. The first case is expected to die and its death is the reading; the third is the
case entry 110's paragraph is about, and it prints the TEB's `ArbitraryUserPointer` where the canary would be.

**The fault was the JavaVM's indirection level.** The guest declares `JavaVM` as a pointer to the table and
calls `(*vm)->GetEnv`, so what it needs is the address of a word holding the table's address, and the loader
was passing the table's address itself: `(*vm)` then read the table's first word, which is a reserved zero,
and the call went to `0x30`. `JNIEnv` is the other way round in this guest, indexed directly as
`env->GetVersion`, and the loader now passes each at its own level and prints both addresses with the level
named. That is a guess confirmed by the code path rather than by a run, which is why the next run is the one
that decides.

**Every measurement that enters the guest now runs in a child process.** That is the change the red run
earned: a fault inside the guest used to take every line after it, so a crash was indistinguishable from a row
that never got there. The parent prints the platform's own `%fs` base and the TEB's address, then runs six
children, `platform-base`, `main`, `thread1`, `thread2`, `thread3` and `teb`, printing each child's lines, its
status and the last line it printed, then the per-model counts and the verdict. A fault is now a status with a
last line beside it, the three threads no longer share a fate, and the row's failure modes are enumerable
instead of being one access violation.

**What this bundle does not do, again.** It does not claim the pass condition, and it does not narrow what the
row measures to make it green: the row still requires the planted value back through the guest's own read on
three threads, and a harness fault is still a red row. Entry 115 is where the next run's lines go, fenced,
once there is a run that printed them.

**The boundary.** `spike/fsgate/src/gate.rs` and `spike/fsgate/src/main.rs`, the two rows already in
`scripts/gate.sh` and the fixture job unchanged, the probe job's gate step unchanged, and this entry. No
change to the guest, the census, the plan or the rows' positions.

## 115. The control cases are asserted, and a red run can be the gate's answer (bundle BE11d)

**A printed control is not a compared one.** The three control cases from entry 114 were printed and nothing
read them, so a control that printed nothing useful would have left the row green and taught us that the
difference between a base we set and a base we did not is a line in a log nobody compared. Two assertions now
run in the parent, before the verdict, and each prints what it compared.

**The first: the platform's own base must not report the planted canary.** The `platform-base` child either
dies before it prints a `%fs:0x28` line, which is what a base of 0 does to a read of address 0x28, or it
prints a value, and that value has to differ from the canary the loader plants. If it reports the planted
value the harness set a base on a thread that should have had none, and the row fails with a line that says
so.

**The second: the TEB case must agree with the TEB.** The `teb` child reads the TEB's own word at `%gs:0x28`
before it sets anything, then sets the base to the TEB and reads `%fs:0x28`, and both numbers go into the log
as values. The parent requires them equal to each other and different from the planted canary, and the
comparison line prints both, the parent's own `%gs:0x28` beside them, and the canary, so a reader can see all
three numbers that make the case. If they disagree, the base was not pointed where the child says it was, and
that is a harness fault rather than a measurement.

**A red run at this step can be the gate's answer rather than a fault.** The plan says a no merges 6a and 6b
and is Ayman's decision, so a row that measures no has to be red rather than green with a sad line in a log,
and what keeps that from reading as a bug is the line beside the verdict: the harness-broken line prints only
when `JNI_OnLoad` did not report the version, and the verdict line prints the per-model counts when the reads
came back wrong. Nobody should make this row green by narrowing what it measures.

**What this bundle does not do.** The assertions are written and the next run is what exercises them; no
Windows line has been printed by the version that asserts them, so nothing here is claimed about what the run
will say. Entry 116 is where its lines go, fenced, with the guard's entry list extended at the same time.

**The boundary.** `spike/fsgate/src/gate.rs` and this entry. No change to the guest, the census, the rows, the
steps or the entries before it.

## 116. The gate measured on Windows: three threads, three planted values, three bases (bundle BE11e)
**`native-loader` #31 is green and the gate step passed with exit status 0.** Run 47763385127, probe job
146443348072, step 18, on the pushed `d704893`. Six children ran: `main`, `thread1`, `thread2`, `thread3` and
`teb` exited 0, and `platform-base` died at `0xc0000005`, which is the designed death of that case and not a
failure. The blocks below are the run's lines, and only the ones a future run prints again: every line
carrying an address, a block base, the TEB's address or a thread's own value is prose in this entry rather
than a fence, because those move between runs.
**What was measured, in the plan's own terms.** The guest was mapped at its own virtual addresses, its
`JNI_OnLoad` was entered with a JavaVM and a JNIEnv the loader built at the ABI's slots, and it returned
`0x10006`. On a thread the loader created, with `%fs` set to a block the loader allocated, the guest's own
`%fs`-relative read returned the value the loader had planted, and so did the read that leaves through
`__tls_get_addr`, and so did the canary read at `%fs:0x28`. The same three reads came back with their planted
values on the second thread and on the third. The pass condition is the planted value coming back through the
guest's own read, and on this object, on this runner, it did.
**The three bases are now distinguishable by measurement, which is what entry 110's paragraph needed.** With
`%fs` left where Windows put it, which is 0, the read of `%fs:0x28` is a read of address `0x28` and the child
dies there: that is the first case, and its death is the reading. With `%fs` at the loader's block, `%fs:0x28`
is `0xc0de1ce0ff00`, the canary the loader planted. With `%fs` set deliberately to the TEB, `%fs:0x28` is the
TEB's `ArbitraryUserPointer`, `0x0` in this run, and the guest's initial-exec read returns `0x0` because it
reads four bytes below the TEB rather than the block. So a canary check that stays quiet because it compares a
foreign value twice needs the base pointed at the TEB, not merely left alone, and the gate now shows the
difference three ways instead of arguing it.
**The JNI step.** `JNI_OnLoad` was entered and returned `JNI_VERSION_1_6`, which is the harness's own
condition: the guest's negative codes name a failed step, and `-2` and `-3` are the two table slots. The
JavaVM it received was the address of a word holding the table's address, one indirection above the table
itself, because the guest dereferences it once before it indexes slot 6; the JNIEnv was the table's address,
indexed directly at slot 4. Entry 114's diagnosis of run #30's fault was that indirection level, and this run
is what confirmed it.
**A correction to entry 114's prose.** Run #30's first line carried the parenthetical that was the mislabel,
`fs base 0x0 (the TEB) -> 0x259facf0008`, and entry 114's prose dropped the parenthetical while describing it
as the mislabel, which reads as though the label had not been there. The label was there, it was wrong, and it
is gone: the line now reads `fs base 0x0 -> ...` because 0 is what the platform leaves, and the TEB's address
is printed separately from `%gs:0x30`.
**The blocks.** The guest's `JNI_OnLoad`, and the child that ran it:
```probe-log
fs-gate: JNI_OnLoad: entered and returned 65542 (0x10006) against JNI_VERSION_1_6 = 0x10006: the constant, so every step the guest checks passed
fs-gate: result: jni ok
fs-gate: child main: status exit code: 0, last line: fs-gate: result: jni ok
```
The first thread's three reads, and the child that ran them. Threads 2 and 3 print the same shape with their
own number, and the same three `ok` lines:
```probe-log
fs-gate: result: initial-exec thread1 ok
fs-gate: result: general-dynamic thread1 ok
fs-gate: result: canary thread1 ok
fs-gate: child thread1: status exit code: 0, last line: fs-gate: result: canary thread1 ok
```
The counts, the DTV line and the verdict:
```probe-log
fs-gate: initial-exec: 3 of 3 threads read back the value the loader planted
fs-gate: general-dynamic: 3 of 3 threads read back the value the loader planted
fs-gate: canary: 3 of 3 threads read back the value the loader planted at %fs:0x28
fs-gate: dtv: there is no DTV array here. __tls_get_addr is this loader's own function and it resolves module 1 from the block base the thread keeps, so a general-dynamic read fails here only through the DTPMOD64/DTPOFF64 values or the call, never through a DTV slot shaped differently from a guest's expectation: a bionic guest's DTV is the question entry 112 handed forward, and this harness cannot answer it
fs-gate: gate: 3 threads, 3 initial-exec reads and 3 general-dynamic reads, each returning the value the loader planted: ok
```
**What this does not settle, stated so it cannot be read into the green run.** The guest is an object we
built, for Linux ELF, whose TLS block layout, thread pointer placement and `__tls_get_addr` are ours end to
end. A bionic-built object's TLS block layout, its DTV and its own `__tls_get_addr` are bionic's, and this
harness answers none of that: it has no DTV array at all, which the `dtv` line above says in the run's own
words. That is 6a's question, and a green row here is not an answer to it. Nor is it an answer about a second
runner or a second compiler: this is one object on one image, and the object's provenance is entry 113's.
**The provenance of this bundle.** It was cut on the tree that carries BE11d
(`0d4df415ae4e6a6a72495aa88e2457fe`) on top of the pushed `d704893`, because BE11d had not landed when it was
cut; it therefore contains BE11d's assertions as well as this entry. The rows, the steps and the guest are
unchanged from BE11d.
**The boundary.** `docs/DECISIONS.md` (this entry), and `probe-guard`'s entry list in
`.github/workflows/native-loader.yml`, which now checks entry 116's three blocks against the probe job's log.
No change to the gate, the loader, the guest or the census.

## 117. The controls asserted on Windows, and what the green row actually rests on (bundle BE11f)
**BE11d is pushed as `33b2667` and run #32 is green on all three jobs, with the gate step at exit 0.** That
run is the first one that carried the two control assertions from entry 115, so it is the first run whose
green row means the controls were compared rather than printed. What #32 printed that #31 did not, in order
between the `teb` child's status line and the three counts, is the TEB's own word read before anything is set,
the two value lines behind the assertions, and then, after the `dtv` line, the assertion's own line.
Everything else is #31's output again apart from the addresses.
**The values, written down because they are the run's and not a promise.** The `teb` child read `0x0` at
`%gs:0x28` before it set anything, then set `%fs` to the TEB `0x81ab2d3000` and read `0x0` at `%fs:0x28`. The
platform-base child never reached its read: it died at `0xc0000005`, at address `0x28`, which is what a base
of 0 does. The parent's own `%gs:0x28` was `0x0`, and the planted canary is `0xc0de1ce0ff00`.
**What the assertion rests on, stated plainly, because a green row invites the wrong reading.** The TEB case's
`%fs:0x28` and the TEB's own `%gs:0x28` were both `0x0`, and what carries the claim is that they are the same
word reached two ways, not that the value is distinctive. That `0x0` also coincides with the general-dynamic
read's zero page in the same run, so the value by itself does not separate those two cases: what separates the
platform case is that it never reached the read at all and died at the access violation instead. A future
reader should take the assertion as evidence that the base was pointed where the child said it was, and not as
evidence that any of these values is characteristic.
**The fence is the assertion's own line.** It carries no address, and it is the line that turns the three
cases from something printed into something compared:
```probe-log
fs-gate: control: the platform's own base did not reach the %fs:0x28 read, which is what a base of 0 does, the TEB case read 0x0 at %fs:0x28 against the TEB's own word 0x0 at %gs:0x28, this process's own %gs:0x28 is 0x0, and the planted canary is 0xc0de1ce0ff00: the three cases are separated: ok
```
**A limit of that fence, said here rather than discovered later.** The line embeds the three values it
compared, so it reproduces while they are `0x0`, which is what this runner leaves in the TEB's
`ArbitraryUserPointer`, and it would stop reproducing if a runner ever set one. The fix at that point is not
to loosen the fence: it is to print the comparison's verdict on a line of its own with no values in it and
fence that, leaving the numbers beside it as prose, which is the same split the rest of this entry uses.
**What this does not settle.** Nothing about a bionic object: the guest is still the object we built for Linux
ELF, its block layout, thread pointer placement and `__tls_get_addr` are ours, and the harness still has no
DTV array, which entry 116's `dtv` line says in the run's own words. 6a's question stays open, and this entry
adds nothing to it.
**The provenance of this bundle.** It was cut on the tree that carries BE11e2 on top of the pushed `33b2667`,
so it contains entries 116 and 117 and the probe-guard change that checks both; BE11e2 had not landed when it
was cut. No change to the gate, the loader, the guest, the census or any row.
**The boundary.** `docs/DECISIONS.md` (entries 116 and 117 as cut here) and `probe-guard`'s entry list in
`.github/workflows/native-loader.yml`, which now checks entries 104, 109, 116 and 117 against the probe job's
log.

## 118. M6 is approved, and the plan it was decided on is committed (bundle A1a)
**The approval.** Ayman approved M6 on 2026-12-08, in his word "ابدا", after the TLS gate closed green and the
next step was put to him as his. A0, the gate before any 6a investment, is closed on that basis, and A1 is the
open stage. 6b is not started and stays a separate decision.
**A0 is closed by pointing at its record, not by re-describing it.** The measurement is docs/DECISIONS.md
entries 114 to 117: the first Windows run, its fault and the mislabel it exposed (114), the control cases
asserted rather than printed (115), the green run with three threads reading back three planted values and the
three bases separated (116), and the assertion's own run with what it rests on stated plainly (117). The
evidence is `spike/fsgate`, which stays where it is: it is what those entries measure, not scaffolding to be
cleaned up, and it is not the 6a loader.
**The plan is committed as `docs/PLAN-M6.md`.** The repository has never tracked it, and two scripts already
cite it by that path (`scripts/tls-census.py` and `scripts/tls-census.sh`, both naming its A0), so the
reference was to a file that was not there. The committed file is the document that was decided on: source md5
`cef80e6455e8dd1cf8f1a51533308b89`, 48310 bytes, committed as md5 `1560301926ebc1282a1a89e3ebdf47a8`, sha256 `6f4cf3a5a3b50eac6391a8f253fe9b3bdb24fab9ee695b38efa78b0a322b53b2`, `49044`
bytes. Three passages differ from the source, each because the document's own statement of its status was no
longer true, and each is quoted in the committed file so the change is auditable rather than silent: the
status line, which read "proposal for Ayman to decide. No M6 code exists. M6 is not approved."; the sentence
in section 10 that nothing in M6 should start before D1 and D2 are answered, which now carries a note that the
approval came first and those decisions are still his; and section 12's list of what is decided, which ended
"and that M6 is not approved." Nothing else in the document was touched, including its base commit, its
numbers and its unverified list.
**What this bundle does not do.** No 6a code. The loader A1 asks for is new code with the plan's acceptance
proofs, and it does not grow out of the spike: the spike's shape is dictated by what the gate had to print,
which is not the shape a loader needs. D1 to D6 in section 10 are still Ayman's, and the acceptance gates for
A5 cannot run until the target app is named.
**The boundary.** `docs/PLAN-M6.md` and this entry. No change to the spike, the gate, the rows, the workflows
or any code.

## 119. A1's first piece: the per-page protection Windows forces on an ELF loader (bundle A1b)
**Why this is first.** A1's acceptance names a page whose protection is not what the loader believes it is as
a failure, and the plan names the trap in the same paragraph: Windows commits and protects at 64 KB allocation
granularity while an ELF's segments, its `PT_GNU_RELRO` range and its W^X rule are all expressed at 4 KB. A
loader that calls `VirtualProtect` on a 4 KB range either fails or changes pages it never named, so the
bookkeeping has to exist before anything is mapped, and it is the one piece of A1 that can be tested with no
platform under it.
**What it is.** `crates/loader`, a new workspace member, and `crates/loader/src/protect.rs` inside it: a
`Tracker` that records the protection each 4 KB page was asked for and the protection each 64 KB region was
told. `want(address, size, protect)` records the intent for the pages the range touches and returns the
regions whose hardware protection has to change, so the caller does not decide when to call the platform and
the tracker cannot drift from it.
**The union, and what it costs.** A region is given the union of its pages' intents, which is the least it can
allow and still allow every page. A read-only page beside a writable one in the same region is therefore
readable and writable at the hardware, and the tracker keeps the intent per page so the loader's own answer to
"what should this page be" stays right and a probe can print both. W^X is preserved where it can be: the union
never adds write to a page that asked for execute or execute to one that asked for write, because a region
whose pages disagree that far is refused with the two protections named instead of being widened. A refused
call leaves the tracker exactly as it was, so a caller that handles the error is not left with half a policy
applied.
**The tests, and what each one is for.** Seven, all in `cargo test -p anyandroid-loader`, which the root's
`cargo test --all` row already runs, so this bundle adds no row and no workflow step: the union of two pages
in one region with both intents kept; a RELRO page keeping `ReadOnly` while its region holds `ReadWrite`; a
second call over the same region reporting no change when the union does not move, because a loader that calls
the platform anyway is a loader that can be caught calling it with the wrong size; a range that crosses a
region boundary yielding one change per region and leaving the page past the range untouched; write against
execute in one region refused with the tracker unchanged; a `NoAccess` page not widening its neighbour; and an
empty range changing nothing.
**What this bundle does not do.** It maps nothing. There is no `PT_LOAD` copy, no relocation, no
`PT_GNU_RELRO` call and no platform call at all in this crate yet: the tracker is the policy, and the next
bundle is the mapping that asks it. A1's acceptance lines are not claimed and no row was added.
**The boundary.** `crates/loader/Cargo.toml`, `crates/loader/src/lib.rs`, `crates/loader/src/protect.rs`, the
workspace member list in `Cargo.toml`, `Cargo.lock`, and this entry. No change to `spike/fsgate`, the gate,
the workflows or the plan.


## 120. Entry 119's refusal was ours, not the plan's, and this bundle was never a tree (bundle A1c)
**The finding.** Entry 119 refused a region whose pages asked for write and for execute, on the reading that
W^X forbids a region from holding both. Then a real object was handed to it: `libtlsgate.so`, the guest object
the TLS gate already builds, 14496 bytes, built in the session that wrote this entry by
`bash scripts/tls-gate-guest.sh`, which prints the compiler and the size beside it and does not commit the
object. Its text lands in the same 64 KB region as its data, so the union is read-write-execute, and the
tracker refused it with `region 0x10000000 cannot hold write and execute at once: page 0x10001000 asked for
read-execute and page 0x10002000 asked for read-write`. That line is the whole finding: the object is not
malformed, the policy was. A loader that cannot load an ordinary `.so` is not a loader, and the rule that
produced the refusal was our addition in A1b, entry 119, not something the plan asked for. So this bundle
corrects toward the plan, not away from it.
**What the policy does now.** `Tracker::want` no longer refuses when one region's pages ask for write and for
execute. It widens the region to the union of its pages' intents, records the widening, and returns it with
the changes: `Outcome { changes, widenings }`, one value, so a caller cannot apply the changes and forget the
widenings. The intent is still kept per page and a region is still handed to the platform as a whole.
**The widening is printed on every load.** `load()` collects the widenings into `Loaded::widenings`, one line
per widened region rather than one per segment that lands in it: `region 0x10000000 widened to
read-write-execute: page 0x10001000 asked for read-execute and page 0x10002000 asked for read-write`. The
region, both protections and both pages that produced them, on every load, whether or not anything failed.
Not a count, not a flag, not a line only on failure.
**What the review found in the first cut of this bundle, and what each one is now.** Five things, all fixed
here rather than in a correction entry about this one. The widening line named the running union rather than
the page: `Region::union` carried the merged value forward as the left-hand page, so a region widened by a
third page printed a middle page as having asked for a protection it never asked for. It now names the
lowest-addressed executable page and the lowest-addressed writable page out of the page array, each with its
own intent, and a test makes the three-call case that exposed it print the line rather than assert the fields.
A `TPOFF64` relocation was returned through `Error::Unresolved`, whose sentence is about an import that was
not resolved, so the refusal read as "the object imports a TPOFF64 relocation needs a thread pointer...". It
has its own variant, `Error::ThreadLocalRelocation`, with its own sentence, and `Unresolved` is left to mean
what it says. The additions in `elf.rs` and `map.rs` were unchecked in exactly the way the tracker's `want`
had just stopped being: the program header walk's `phoff + index * phentsize`, `read_dynamic`'s
`segment.offset + segment.filesz` and its `at + 16 <= end`, `read_relocations`' `table + size` and
`at + 24 <= end`, and `map.rs`'s segment slice, its `base + segment.vaddr`, its `base + addend`, its
RELRO containment test, and the signed addends in `Relocation::Absolute` and `Relocation::ModuleOffset`.
Each now has a named refusal, `elf::Error::RangeOverflow`, `map::Error::BiasOverflow` or
`map::Error::AddendOverflow`, and the two loops compare `end.saturating_sub(at)` against the entry size so the
in-loop `at + 16` and `at + 24` cannot wrap either. This entry's own first draft counted a refusal the code
did not have ("a request that cannot be represented at all") and listed `Cargo.toml`, `Cargo.lock` and
`crates/loader/Cargo.toml` in its boundary when this bundle does not touch them; both sentences are gone.
**What the refusal still means.** In the tracker, one thing: a range whose end would wrap the address space,
checked before the arithmetic rather than after it, leaving the tracker exactly as it was. The write-against-
execute refusal is gone from the code and stays in history in entry 119, where it belongs. The loader's own
refusals are unchanged and still named: an unresolved import, a relocation kind it does not apply, a `DT_REL`
table, a GNU-hash-only object, and now the three this bundle added.
**The mapping.** `crates/loader/src/elf.rs` parses the ELF64 header, the program headers and the dynamic
section, and refuses by name what it does not understand. `crates/loader/src/map.rs` is the load: a `Memory`
trait with `reserve`, `write`, `read` and `protect`, so the mapping is testable with no platform under it;
the `PT_LOAD` copy at the load bias; the `RELATIVE` and `JUMP_SLOT` relocations; `DT_INIT`, `DT_INIT_ARRAY`
and `DT_RELRO`; and the protection calls through the tracker, region by region, the RELRO page last.
**The tests: three failing ones became three passing ones.** The refusal test in A1b asserted that the
ordinary object was refused. It is gone from the code, and the same object now loads and three tests assert
the widening: the region's hardware union is read-write-execute while the RELRO page's own intent stays
read-only; `Loaded::widenings` holds exactly one entry whose line is the one printed above; and the relro
page is never handed to the platform on its own. The sample object was grown to the shape that measured the
refusal: a writable segment of two pages with RELRO over the first, so the second keeps its write. With the test for the three-call case,
`cargo test -p anyandroid-loader` prints 13 passed in the gate log.
**This bundle is a patch, not a tree, and the header now says so.** Its first line states the shape: a patch
of the paths it lists, written over the pushed base, where a path it does not list is left as it is and not
deleted. That matters because entry 118 says "The repository has never tracked it" of `docs/PLAN-M6.md`, and
that sentence is false. Main checked a fresh clone: the path is tracked since `c41f805` on 6 December, 48310
bytes, md5 `cef80e6455e8dd1cf8f1a51533308b89`, blob `72c92562` at `65f488a`, never deleted, so the scripts
that cited it were right and the correction is recorded here rather than edited into entry 118. Why this tree
did not carry it, as an observation rather than a mechanism:
the tree I work in holds exactly the paths a bundle lists, because that is what unpacking a bundle into an
empty directory gives, and no bundle before A1a listed `docs/PLAN-M6.md` - the 453-path lists behind BE11b to
BE11f have no such entry and the tree unpacked from BE11f has no such file. The repository is not built that
way. The repository agent's method, in its own words: clone `origin/main`, extract the bundle beside it, copy over only
the paths that are new or differ, commit, push - additive, never a tree built from a bundle and never a delete of a path
it does not list. Diffed in both directions, the tree at `65f488a` and BE11f's 453 markers
differ by exactly one path, `docs/PLAN-M6.md`, on the tree side only, and nothing in that bundle is absent
from the tree; so nothing was deleted and nothing else was left out. The copy corrected at A1a was fetched
from the repository (48310 bytes, the md5 above), which is the tracked content, so the correction started
from the file that was there. From A1a the path is in the bundle, and this one carries it at line
45190, the 253rd of its 459 markers, with the corrected 49044 bytes, md5 `1560301926ebc1282a1a89e3ebdf47a8`. No push could have
deleted it, because a patch leaves unlisted paths alone; the omission was invisible instead, and a set-diff
between two bundles cannot see a path both of them leave out.
**What this bundle does not do.** It makes no platform call: `Memory` is a trait and the only implementation
in the tree is the test's `Fake`. A1's acceptance rows are not added and no line is claimed for them; the row
that checks the widening reaches the gate log, and the RELRO row that reports intent, hardware union and
widening separately, arrive in A1d with the fixture object and the probe.
**The boundary.** `crates/loader/src/elf.rs`, `crates/loader/src/map.rs`, `crates/loader/src/protect.rs`,
`crates/loader/src/lib.rs` and this entry. No change to `Cargo.toml`, `Cargo.lock`, `crates/loader/Cargo.toml`,
`spike/fsgate`, `spike/fsgsbase`, the gate, the workflows or the plan.

## 121. A1's acceptance rows, and the two faults the first real load produced (bundle A1d)
**What this bundle adds.** A1 asks for a `.so` we build ourselves with a known data layout, its constructors
running in order, a function returning a value only it could produce, and a RELRO page reporting the protection
we intended (docs/PLAN-M6.md's A1). Until now the crate had no platform under it at all: `Memory` was a trait and
the only implementation was a test's fake. This bundle puts three things beside it: `crates/loader/src/platform.rs`,
a real `Memory` over `mmap`/`mprotect` on unix and `VirtualAlloc`/`VirtualProtect` on Windows, declared in the file
rather than pulled in as a dependency; `crates/loader/fixture/a1_fixture.c` and `scripts/loader-fixture.sh`, the
object, built at gate time and never committed; and `crates/loader/examples/a1.rs`, the probe that loads it and
prints the rows.
**The first real load segfaulted, and that is the finding.** The loader asked the tracker for each segment as it
placed it and applied the platform call immediately, which is right for the bookkeeping and wrong for the
platform: an ordinary object's first `PT_LOAD` is read-only, the next segment is writable, and the two share one
64 KB region, so the region was made read-only before the second segment was copied into it. The probe died with
a segfault inside `load`, at the second segment's `memory.write`, and the addresses in its output are the ones
that proved it: the region was protected read-only and the copy was refused by the hardware. The fix is the one
the shape already implied: the tracker is still asked as each segment is placed, so intent and widening are
recorded in the order they happen, but every platform call waits until the copy, the relocations and the RELRO
pass are done, and then each region is protected once, with the protection it ended at. A test with the fake
asserts the shape of that: no protection is applied before a write that needed it, and one call per region.
**The second fault was the reservation's alignment.** `mmap` returns page alignment and the tracker names 64 KB
regions, so a region's base could fall below the reservation and the loader's own bookkeeping refused its own
protection change (`NotReserved`). `Pages` now asks for one allocation unit more than it needs and moves the base
up to the unit a protection change has to name.
**The rows, and what each one is reporting.** The probe prints, in this order: the load bias; every widening the
load returned; the known data read back out of the reservation; the constructors' order as the object recorded
it; the value the object's function returned; and then the RELRO row as three separate statements - what the
loader intended for the page, what the region holds as the union of its pages, and what the hardware holds, read
back from `/proc/self/maps` on unix and `VirtualQuery` on Windows - followed by whether the hardware agrees with
the union. Every address after the first line is printed as an offset from the bias, because the reservation is
the provider's choice and a row that quoted it would differ on every run.
**The lines this entry quotes.**
```
a1 widening: region +0x0 widened to read-write-execute: page +0x1000 asked for read-execute and page +0x3000 asked for read-write
a1: known data reads 5aa1c0de 11223344 55667788 99aabbcc
a1: 2 constructors ran in order: 1 2
a1: a1_value returned 0xa1d00102
a1 relro: the loader intended read-only for page +0x3000
a1 relro: the region +0x0 holds read-write-execute as the union of its pages
a1 relro: the hardware holds the union
```
The RELRO row does not say the hardware holds read-only, because it does not: the page the loader intended to be
read-only sits in a region whose union is read-write-execute, and the row says which of the three it is reporting
on each line. The quoted widening names page +0x3000 as having asked for read-write while the next line says the
loader intended read-only for that same page, and both are true because of the order they happened in: the
widening was recorded in the segment pass, when that page's segment asked for read-write, and the RELRO pass then
set that page's intent to read-only without moving the region's union, which is why that one widening is printed
and not a second. The widening row is printed by the probe from `Loaded::widenings`, with every address made
relative to the load bias so the line is the same on every run; `Widening`'s own `Display` prints absolute
addresses, and that string is not what the log carries. The gate's guard is what checks the quoted line against
the log, rather than the entry taking the probe's word for it.
**The fixture.** Two constructors write their order into a known array instead of printing, because a
`-nostdlib` object has no stdio; `a1_value` is positional, so the declared order gives 0xa1d00102, the other
order 0xa1d00201, and a skipped constructor leaves a zero. The object takes no imports, so the probe's resolver
answers nothing: a fixture that needed one would be measuring A2's surface, which does not exist yet.
**What this bundle does not do.** It adds no Windows row for the probe. The Windows half of `platform.rs` is
type-checked by the existing `windows-build.sh` row, which runs `cargo check` and never assembles, so what is
claimed for it is that it type-checks for `x86_64-pc-windows-msvc`: not assembled, not linked and never run. I
cannot run it here, and a row I cannot run is a row whose lines I cannot quote. The RELRO row's Windows text (`VirtualQuery`'s name for
the protection) has therefore never been printed. It also does not touch A2: no bionic symbol is answered, and
nothing in the product path calls the loader.
**One number this bundle moves.** `docs/PLAN-M6.md` is the 256th of this bundle's 463 markers. Entry 120 named
the line it sat on in A1c's cut, and that line moves whenever an entry is appended, which is why the ordinal is
the number worth recording and the line is not.
**The boundary.** `crates/loader/src/platform.rs`, `crates/loader/src/lib.rs`, `crates/loader/src/map.rs`,
`crates/loader/examples/a1.rs`, `crates/loader/fixture/a1_fixture.c`, `scripts/loader-fixture.sh`,
`scripts/gate.sh`, `.github/workflows/native-loader.yml` and this entry.

## 122. The TLS gate failed once at a commit that passed on a re-run, and what that does to A0 (bundle A1e)
**What happened.** The push of A1c at `e0fb3c3` came back red: native-loader run #37, probe job `147226359925`,
the TLS gate step failed. The same commit, same job, re-run: green, fixture `147228011930`, probe `147228009290`,
guard `147228485864`, and the guard checked the probe-log blocks of entries 104, 109, 116 and 117 with zero
missing lines. Nothing in the repository changed between the two attempts. `spike/fsgate` declares its own
workspace and has no dependencies at all, so the binary was the same bytes both times. The step is intermittent.
**What the failing attempt printed, and where it stopped.** The `main` child died with 0xc0000005 after it printed
`main thread: fs base 0x0 -> 0x147f4760008, block ...` and before the line that reads `%fs:0x28`, so
`JNI_OnLoad` never ran in that child. The `teb` child died with 0xc0000005 after `value: teb-fs-0x28 0x0` and
before `result: teb ok`. Every other child matched the green attempt line for line, including the three worker
threads and the three control cases. The gate's own closing line was the one it prints when the harness is
broken rather than when the guest is wrong: `fs-gate: gate: JNI_OnLoad did not report JNI_VERSION_1_6, so the
harness is broken and the readings above are not a measurement of the guest`.
**Three identicals, and one observation that narrows it.** The repository agent read the two fixture jobs'
logs and both attempts print the same guest object line, at step 8 of each: fixture job `147225798239` and
fixture job `147228011930` each carry `target/native-fixture/libtlsgate.so 14464 bytes sha256
c4b33f06e443e31ff00572d5f12d4e7ae221db3eb8ca552a83b2e6fb6668b5a0`, and each attempt's census line repeats that
hash. So three things are identical between the red and the green: the commit `e0fb3c3`, the fs-gate binary
(`spike/fsgate` is its own workspace and declares no dependencies, so nothing in the root workspace can change
it), and the guest object by hash. What differed is the machine the probe job ran on, which is why the flush in
entry 123 is worth more than a theory. The local gate builds the same source with this machine's `cc`, so the
object in this tree is a different size and hash; the two CI attempts are the ones compared here. One
observation that narrows it and is not a cause: the failing attempt printed `main thread: fs base 0x0 ->
0x147f4760008` and the green attempt `0x142937b0000` plus 8, so both blocks are page-aligned and the canary read
at block plus 0x30 lands inside the same page in both. The obvious story, that the block sat at a page end and
the read walked off it, does not survive the numbers we actually have.
**What the missing line means, and what the platform guarantees.** Rust's `Stdout` is a `LineWriter`
unconditionally, not a C-style buffer that flushes only on a terminal: `println!` writes the formatted line and
its newline through a line-buffered writer, so each completed line has already reached the pipe when the call
returns. The `main` child's last complete line was the base line and the next statement is the canary read, so the
absence of the canary line means the fault is in that read or in printing that line, not somewhere later with the
output lost. That narrows it further than the absence alone would, because the base line's second number is the
value *read back* after the write: it is a fresh `rdfsbase` evaluated as an argument after `write_fs_base`, so
`0x0 -> 0x147f4760008` is a read-back and the `WRFSBASE` write took. Of the two candidates that leaves one, stated
as the shape of the next red rather than as a cause: the write was in effect and the read of `%fs:0x28` faulted,
or the fault is in printing the line that would have reported it. A run with entry 123's instrument and a repeat
count is what tells those apart.
**Why these are quoted as prose and not as a fenced block.** A fenced block is checked against a log this run
produced, by `scripts/entry-blocks.py`; the log of a failing CI attempt is not in this tree and never will be, so
a fence here would either fail the guard or be a block the guard skips. The lines above are quoted inside the
prose, which the guard does not read, and that is stated here so a later reader does not take the absence of a
fence as an oversight.
**Why the commit is not implicated.** `spike/fsgate/Cargo.toml` is its own workspace with an empty dependency
list, so the gate binary that ran in both attempts was built from the same source by the same toolchain and is
the same bytes; the guest object is built by `scripts/tls-gate-guest.sh` from the same source with the same
pinned flags. A red on that step at a fixed commit, followed by a green on a re-run of the same commit, is a
property of the run and not of the code that ran.
**What A0's green now means, stated the same way A0 was.** The values the gate reports reproduce on a green run:
the same planted values come back through the guest's own reads, and the controls separate the three bases. The
gate has an observed intermittent failure at the same commit, in the main-thread path and the TEB path, and the
rate is unknown, because two attempts are not a rate. A red on that step is not evidence of a regression until
the mechanism is known, and a green is not evidence that the mechanism is gone. Nothing in A0's conclusions is
reopened: they rest on green runs whose values are unchanged, and this entry adds a condition on how a red is
read rather than a new claim about the guest.
**What is not claimed.** No cause. The two deaths are consistent with a fault in the harness's own mapping or in
the guest's `JNI_OnLoad`, and this bundle does not distinguish them: the instrument that would have said which
frame the child reached is the thing entry 123 repairs. No rate, and no attempt to estimate one from two runs.

## 123. The gate's children now flush every line, and the gate can be run N times (bundle A1e)
**What the old code did, and what the macro changes.** Rust's `Stdout` is a `LineWriter` unconditionally, so
`println!` had already put each completed line into the pipe before it returned, and nothing in entry 122's
failing attempt was lost to buffering. The macro does not repair lost output, because there was none to lose; the
first version of this entry said it did, and that was wrong. What the macro changes is the guarantee: every line
in `spike/fsgate/src/gate.rs` now flushes explicitly instead of inheriting that behaviour from a choice the
standard library could make differently, and it flushes the partial line a fault can still swallow, which
`println!` cannot do because it returns only once a line is complete. The guest object, the TLS measurement, the
planted values and every line an entry already quotes are unchanged: this is the instrument, not the
measurement.
**The repeat count is the part that buys something new.** `--repeat N` runs the whole gate N times, prints `fs-gate: run i of N` before each run, and
prints `fs-gate: repeat: N runs, M green` at the end. One run is the default, and with one run nothing new is
printed, so every row that exists keeps the shape it had. The point is that a rate can now be measured rather
than guessed: `cargo run --release -- <guest.so> --repeat 20` says how many of twenty runs were green, and the
count is printed rather than inferred. It is deliberately not wired into an acceptance row: a repeat count is a
measurement a person asks for, and a row that ran twenty times would make every other row's log twenty times
longer.
**What is verified here and what is not.** The Windows half of `spike/fsgate` is type-checked for
`x86_64-pc-windows-msvc` by the row that already did that, and its three Linux tests pass; the gate itself sets a
thread's `%fs` base and runs only on Windows, so the new lines have not been printed on this machine and no
entry quotes them. What is claimed is that the repair type-checks and that the lines it prints are the lines the
code writes.
**The boundary.** `spike/fsgate/src/gate.rs` and this entry. No change to the guest object, the TLS measurement,
`scripts/tls-gate-guest.sh`, the gate's rows, the workflows, or A0's recorded numbers.

## 124. A2's census: the bionic surface, read out of the pinned APK rather than recalled (bundle A2a)
**What A2 asks for.** The shim has to cover the libraries that actually appear, and docs/PLAN-M6.md says the honest
way to size that is a census rather than a list from memory. This bundle is the census: `scripts/bionic-census.py`,
which reads the APK's own `lib/x86_64/*.so` members and prints, per library, what it declares in `DT_NEEDED`, how
many dynamic symbols it defines, and every symbol it imports, grouped by binding, by the way the object references
it, and by the platform library that would answer it.
**The artifact, named with its provenance.** `scripts/android-object.sh` already pins it: Dolphin Emulator
(`org.dolphinemu.dolphinemu`) versionCode 42460, F-Droid's build of the app's own sources, GPL-2.0-or-later, APK
sha256 `5279425e01c552ba6cde1adc7f08f1c1f5b8f9271c2418a4ad849ee4106ee719`, 20588646 bytes. Nothing third-party is
committed: the script fetches the APK at run time, checks it against that hash and fails on any other bytes. The
library set is what that APK carries, and it is one library: `lib/x86_64/libmain.so`, 15285456 bytes, sha256
`3c9999b9aedf6af505ff7b3fd28ad2f86b80d6a0c958608b1399e8e56b151c81`. So "per library" here means one library, and
one app is not the population: the entry says so rather than letting a total read as a survey.
**What the script reads, and what it refuses.** `DT_NEEDED` is read as a list, not as a dictionary, because an
object may name several libraries and a dictionary keyed by tag keeps only the last. The symbol count comes from
the System V hash table's chain count, and the script refuses an object with no `DT_HASH` rather than guessing a
count from the section headers. The dynamic symbol table is read through `DT_SYMTAB`/`DT_STRTAB`/`DT_SYMENT`, and
every relocation is read twice, once from the `SHT_RELA`/`SHT_REL` sections and once from `DT_JMPREL`, so a
`JUMP_SLOT` reference is seen whichever way the linker emitted it. Anything it cannot read is a loud failure, not
a zero: a non-ELF64 member, a non-x86_64 object, a dynamic section it cannot find.
**The provider rules, and why one of them is a name list.** A rule maps a symbol to the library that would answer
it on an Android x86_64 image. Most rules are prefixes, because a prefix is what those libraries' namespaces look
like (`ANativeWindow_`, `egl`, `SL_`, `__android_log`). libc is a list of names, not a prefix rule, because a
prefix over C names matches the wrong library's symbols: `open` would claim `opendir` and `read` would claim
`readdir`. The list is in the file and every name in it is printed by the row that uses it, so a reader can check
it against the output rather than take it on trust.
**Three things the script does not do, stated in its own header.** It does not claim reachability: whether an
import is on the path of a class initialiser or is never called cannot be decided from the file, so each import is
classified by what the file does say about it. It does not guess a provider for a symbol no rule covers: those are
printed by name, under a heading that says the rule is missing. And it does not call one app the population.
**What the row prints, quoted.**
```
bionic-census: apk target/android-object/org.dolphinemu.dolphinemu_42460.apk (20588646 bytes, sha256 5279425e01c552ba6cde1adc7f08f1c1f5b8f9271c2418a4ad849ee4106ee719)
bionic-census: x86_64 libraries in the apk: 1
bionic-census: library lib/x86_64/libmain.so (15285456 bytes, sha256 3c9999b9aedf6af505ff7b3fd28ad2f86b80d6a0c958608b1399e8e56b151c81)
bionic-census: needed 7: libandroid.so liblog.so libOpenSLES.so libEGL.so libm.so libdl.so libc.so
bionic-census: dynamic symbols 3432, defined 3084, imported 348 distinct
bionic-census: provider rules naming a library the object does not declare: none
bionic-census: baseline: 1 libraries, 3432 dynamic symbols, 3084 defined, 348 imported, the provider split, the reference split and 4 uncovered names all match the numbers the entries quote
```
**The row asserts those numbers rather than printing them.** `BASELINE` in the script carries the library count,
the `DT_NEEDED` list, the three symbol counts, the provider split, the reference split and the four uncovered names
by name, and the row compares the census against them and exits non-zero on any difference, naming the field that
moved. A change to the APK, to a rule table or to the parsing therefore turns the row red instead of printing a
different census nobody re-reads, and the numbers in this entry and the next are what the run defends.
**The boundary.** `scripts/bionic-census.py`, the row in `scripts/gate.sh` and its mirror in the fixture job of
`.github/workflows/native-loader.yml`, and this entry. No third-party bytes are committed, and nothing in the
product path reads the census.

## 125. What the census says A2 has to cover, and why two of the first run's six uncovered were our own gap (bundle A2a)
**The surface, by provider.** 348 distinct imports across 3432 dynamic symbols, of which 3084 are defined by the
library itself. By the library that would answer them: libc 271, libm 36, libEGL 20, libOpenSLES 5, libandroid 5,
libdl 5, liblog 2, and 4 that no rule covers. By the way the object references them: 328 are calls through the PLT
and nothing else, 15 are both a call and a data address the loader must fill, 5 are a data address only, and none
is a thread-local access at this level, which is a different question from A0's and does not reopen it. The three
buckets are disjoint and add to the distinct total: 328 plus 15 plus 5 is 348.
**The first split was wrong, and the arithmetic is what caught it.** The first run of this census reported 335
imports referenced by a call and 15 by a data address against a distinct total of 348, which is 350: the 15 were
counted twice, once in each bucket. The disjoint split - 328 call-only, 15 both, 5 data-only - is what closes at
348, and the provider split closes there independently. It is recorded because the totals in this entry are
load-bearing and were checked by arithmetic rather than by reading the numbers back, the same way entry 120
checked the plan's marker count and entry 123 its own first version.
**The residual, split by cause rather than listed.** The first run of the script left six names uncovered, and two
of them were a defect in this table rather than a fact about bionic. `__sF` is bionic's own stdio array, the object
Android's `stdio.h` points `stdin`, `stdout` and `stderr` at, and `__cxa_thread_atexit_impl` is the C++
`thread_local` destructor registration bionic's libc exports from API 23; both are listed in
`crates/native/tests/fixture/bionic-headers.txt`, the first under `stdio.h` and the second under the compiler's own
runtime, and that table is the evidence for teaching them to the rule table rather than a recollection of what
bionic exports. The rule table now carries both, and the entry records the gap in those words: a symbol the
platform exports and this table does not cover is a defect in the table, and it is exactly the shape that later
shows up as a call resolved to nothing. The remaining four are the other kind:
```
bionic-census:   weak   call (PLT), data (address) no provider rule covers it   4: ZSTD_trace_compress_begin ZSTD_trace_compress_end ZSTD_trace_decompress_begin ZSTD_trace_decompress_end
bionic-census: references: 328 call-only, 15 call and data, 5 data-only, 0 thread-local, 0 none
bionic-census: by provider: libc.so 273 libm.so 34 libEGL.so 20 libOpenSLES.so 5 libandroid.so 5 libdl.so 5 uncovered 4 liblog.so 2
```
The four `ZSTD_trace_*` are weak imports of a tracing hook that nothing in `DT_NEEDED` provides: zstd declares them
weak on purpose, a build without a tracer leaves them unresolved, and their absence is expected rather than a
defect. They are also the case where the plan's refusal rule needs a second shape: "no symbol resolved to a stub
that returns zero" is about a symbol with a value, and a weak import with no provider has no value at all rather
than a wrong one, so a shim that answered them with zero would be inventing a value the object itself said it
could do without.
**What this means for A2's second half.** The shim is a libc-dominated surface, 271 of 348 imports, with libm and
libEGL next at 36 and 20. The platform surfaces that the plan expects to cost differently - graphics and audio -
are small in this app's own library: 5 android, 5 OpenSLES, 2 log. That is the opposite of what a list from memory
would have produced, which is the reason the census is the instrument and the list is not.
**What is not built, and therefore not claimed.** There is no shim yet: nothing here resolves a symbol, so nothing
has been resolved to a zero stub, and no acceptance line is claimed for A2. This bundle is the size of the job and
the list of names, not a step toward answering them.
**The boundary.** The same files as entry 124. No change to the loader, the guest object, the gate's other rows, or
the plan.

## 126. The two answers to a name nothing provides: a global reference fails the load, a weak one gets zero (bundle A2b)
**The rule, and where it comes from.** The resolver looks in three places, in this order: the object's own
definitions, the modules its `DT_NEEDED` names, and the host's table. When none of the three has the name, what
happens next is decided by the reference rather than by a list in this repository: `st_info`'s high four bits say
whether the object asked for the name as a global or as a weak import. `crates/native/src/syms.rs` now reads that
binding into `Sym::bind`, and `Image::resolve` takes it as an argument. A global reference keeps the answer entries
85 and 87 gave it: the load fails and the message carries the name and its version. A weak reference resolves to
zero, the name is recorded in the new `Image::weak_unresolved`, and the load goes on.
**Why zero is the right answer and a stub is not.** A weak undefined symbol is the object saying it can do without
the name, and ELF gives such a symbol the value zero. Zero is an address: a call through it faults at the call
site, inside the object's own code, which is where the object's own guard would have been. A stub that returns zero
is the failure the plan refuses, because the object's guard sees a name that is present, takes the call, and gets a
number nothing computed. The row keeps those two apart by running the unguarded call in a child: the child ends
with signal 11 and prints no return value, and a resolver that had invented a stub would have printed a number
there.
**What the row measures.** `scripts/native-fixture.sh` builds two objects from one source,
`crates/native/tests/fixture/weak_fixture.c`, so the only difference between them is the binding of the names they
import: `libweakstrong.so` imports five global names nothing defines, and `libweak.so` imports two functions and
one array weak. `crates/native/examples/weak.rs` loads the global object five times, leaving a different name out
of the host table each time, and checks that each refusal names the name it left out, names no other one, and
leaves no module registered; then loads it once with all five provided, where the object's own `strong_sum`
computes 365 through the five call sites, which is what makes the five refusals a measurement of the absence rather
than of a broken object; then loads the weak object with nothing provided, where the loader records all three
names, the object's three questions about them answer 0 and its guarded call takes its own absent branch; then
runs the unguarded call in a child; then loads the weak object with one of the three provided, where the other two
stay unresolved and the provided one answers 22. The row makes 35 checks and exits non-zero when one fails, and
the block below is what it printed.
```
the three weak imports, nothing provided
check: the weak object loads with nothing provided: ok
unresolved weak names, recorded by the loader: ["weak_probe_data", "weak_probe_one", "weak_probe_two"]
resolution: weak_probe_data <- unresolved: the object imports it weak and nothing provides it
resolution: weak_probe_two <- unresolved: the object imports it weak and nothing provides it
resolution: weak_probe_one <- unresolved: the object imports it weak and nothing provides it
check: the loader records all three names as unresolved: ok
weak_one_present() = 0
check: weak_one_present() answers 0 when nothing provides the name: ok
weak_two_present() = 0
check: weak_two_present() answers 0 when nothing provides the name: ok
weak_data_present() = 0
check: weak_data_present() answers 0 when nothing provides the name: ok
weak_call_one_guarded(7) = -1
check: the guarded call takes its own absent branch: ok
the unguarded call through the zero slot, in a child
child: signal 11, no exit code
check: the child did not return a number from the call: ok
check: the child ended abnormally: ok
one weak name provided: unresolved ["weak_probe_data", "weak_probe_two"]
check: a provided weak name is resolved, not left at zero: ok
check: the two names still absent are the two that stay unresolved: ok
check: the object sees the provided weak name: ok
weak_call_one_guarded(7) with the name provided = 22
check: the provided weak name answers 22: ok
weak: 35 checks, 0 failed
```
**The fixture's first version was wrong, and the row caught it.** That version declared the weak data import as a
pointer and asked whether it was non-null. The compiler answered that question by loading through the pointer, so
the presence check itself read address zero and the row died with a segmentation fault inside `weak_data_present`,
after printing the two checks before it and before it reached the child. The fix is to declare the import as an
array of unknown length, which makes the test the address test it was meant to be, and the three questions in the
block above are the check that it is: 0 with nothing provided, 1 once the name is. It is recorded because the
row's later fault is itself a passing check ("the child ended abnormally"), so a fixture that faults for its own
reasons would satisfy that check while proving nothing about the resolver; which function faulted is the whole
difference, and the row's one line per check is what made it visible.
**What this does not prove.** It does not implement any of the 271 libc names. It also does not claim that the
measured app's own weak imports now behave as weak imports: the four `ZSTD_trace_*` names the census found with no
provider rule are answered today by the application-dependency stand-ins in `crates/native/src/shim/appdep.rs`
(entry 94), which bind and end the process on a call, and the resolver consults the host's table before it consults
the binding, so the weak rule does not fire for those four. Whether they should leave the table now that a weak
import can be left unresolved is a change to entry 94's decision and a bundle of its own, and it is put to the
parent rather than made here.
**Where the row runs, and the guarded line that kept it off the second host.** The row is in `scripts/gate.sh` and
mirrored in the fixture job of `.github/workflows/native-loader.yml`, which is the job that builds the objects, so
it runs where the objects are built. It is not among the `probe:` job's Windows steps, which is where every other
probe row is mirrored, and the reason is a quote rather than a judgment about the host: `scripts/probe-refusals.sh`
prints `probe-refusals: 13 steps read from .github/workflows/native-loader.yml, 16 objects`, entry 105 quotes that
line inside a fenced block, and the guard checks that block against every gate log. Adding a step to the probe job
moves both numbers. This bundle did mirror the row there first, and the guard reported it: `entry block line not in
the log: entry 105`, its line 1 being the count line, because the run printed 14 steps and 18 objects. Repairing
that line is an edit to an entry in the record, which is the parent's call and not this bundle's, so the row runs on
one host here and the choice goes to the parent: repair entry 105's line and mirror the row in the probe job, or
leave the row where it is.
**The boundary.** `crates/native/src/syms.rs`, `crates/native/src/lib.rs`, the new fixture source, the two build
lines in `scripts/native-fixture.sh`, the new example, one row in `scripts/gate.sh` and its mirror in the fixture
job of `.github/workflows/native-loader.yml`, and this entry. No change to the shim's table, to the guest object, to
the TLS measurement, or to any other row's object.


## 127. The census put `truncate` in libm, and the header table is what said so (bundle A2d)
**What the row printed, and what was wrong with it.** Entry 124's census printed a libm line ending `... sincos
sincosf tan tanf truncate` and a split of `libc.so 271 libm.so 36 libEGL.so 20 libOpenSLES.so 5 libandroid.so 5
libdl.so 5 uncovered 4 liblog.so 2`, and entry 125 quotes that split in a fenced block and states 271 and 36 in its
prose. The census row was green in every run that printed it, because `BASELINE` asserted those numbers: the wrong
number was not a number the row could disagree with itself about. `truncate` is the file-truncation call. Bionic
declares it in `unistd.h`, which `crates/native/tests/fixture/bionic-headers.txt` lists it under, and exports it
from `libc.so`; libm has `trunc`, `truncf` and `truncl`. The provider table matched every provider's names as
prefixes, so libm's `trunc` claimed `truncate`. That is the failure entry 124 already names on the libc side, where
a prefix rule would let `open` claim `opendir`: the libm list was written as a list and then matched as prefixes
anyway.
**The fix: two kinds of rule, kept apart.** A family rule is a prefix and is only used where the prefix is the
family's own spelling: `ANativeWindow_`, `AInputEvent_`, `__android_log`, `egl`, `SL_`, `SL_IID_`. A name rule is
matched exactly, and the two libraries that need one, libm and libdl, are read out of
`crates/native/tests/fixture/bionic-headers.txt` at run time rather than typed into the script. That last part is
not tidiness: the first version of this fix typed the libm list, and the typed copy lost ten names the header table
carries, `acosf asinf atan2f exp2f expm1 fmodf log10f log2f lroundf sincosf`, which the row then reported as ten
uncovered names and a libm count of 25. A list typed beside a table that already exists is a second copy of that
table, and the copy is what goes wrong; reading it removes the copy. `truncate` itself is named in `LIBC_NAMES`,
with the header that declares it in the comment beside it, so nothing about it is left to a prefix.
**What the number now rests on.** libc 273, libm 34, and nothing else moves: libEGL 20, libOpenSLES 5, libandroid
5, libdl 5, liblog 2, and the four uncovered names, which add to 348. The row now prints where each number came
from, and `BASELINE` carries those counts too: 311 names from the object's own version need, 33 from the family
rules, 4 from nothing. The 33 are the unversioned Android families, where the object has nothing to say and a rule
is still doing the work; the maps bundle is what replaces them, and the four are the weak `ZSTD_trace_*` names that
nothing provides, which that bundle will prove from every library's export list rather than assume from the absence
of a rule.
```
bionic-census: by provider: libc.so 273 libm.so 34 libEGL.so 20 libOpenSLES.so 5 libandroid.so 5 libdl.so 5 uncovered 4 liblog.so 2
bionic-census: version needs: 311 of 348 imports carry one, in 3 files: libc.so (LIBC), libdl.so (LIBC), libm.so (LIBC)
bionic-census: attribution: 311 from the object's version need, 33 from the platform's export lists, 4 from nothing
bionic-census: the object and our tables disagree: ldexp: DT_VERNEED names libc.so, the family rules said libm.so
bionic-census:   ldexp: symbol 166, DT_VERSYM[166] gives version index 2, DT_VERNEED[2] names libc.so, version LIBC
bionic-census: provider rules naming a library the object does not declare: none
bionic-census: header table agreement: 348 of 348 names, 0 disagree, and a disagreement here does not fail this row: the object is the authority and this table is the weaker source
bionic-census: baseline: 1 libraries, 3432 dynamic symbols, 3084 defined, 348 imported, the provider split, the reference split and 4 uncovered names all match the numbers the entries quote
```
**`ldexp` is libc's, and the artifact is what says so.** The rule table put `ldexp` in libm, and the third table
agreed with it because `bionic-headers.txt` lists `ldexp` under `math.h`. The object disagrees with both, and the
fence quotes the object's own reading of the name rather than a description of it:
`bionic-census:   ldexp: symbol 166, DT_VERSYM[166] gives version index 2, DT_VERNEED[2] names libc.so, version LIBC`.
That is `DT_VERSYM` and `DT_VERNEED` read out of the pinned `libmain.so`: the reference's version word points at
version index 2, and `DT_VERNEED`'s entry for index 2 names the file `libc.so` and the version `LIBC`. So the
artifact is right and both of our tables are wrong on this name, which is the strongest case yet for the direction
the next bundle takes: a prefix rule got `truncate` wrong, a hand-typed header table gets `ldexp` wrong, and the
object that has to resolve the name gets it right. `ldexp` is not in the family rules' reach any more, because a
versioned reference is answered by the file its own version need names, before any rule is consulted.
**What the header table is.** `crates/native/tests/fixture/bionic-headers.txt` is a hand-written file in this
tree, 45 header groups and 348 names, written with entry 89 so the real-object row could print its gap grouped by
header. It is not generated from AOSP's headers, it names no source and no commit, and nothing in the tree
regenerates it. How it is counted matters, because the file contains the shape it wants written down: line 6 is
the format example `<header> :: <name> <name> ...`, which carries a ` :: ` and three name tokens and no data, so a
count over every line containing ` :: ` reads 46 groups and 351 names, and a count over the data lines alone reads
45 groups, 45 distinct headers and 348 names. The second is the number, and it is the number the check's own line
carries: the check covers the 348 names this object imports. So a check that reads it is three of this repository's tables agreeing with each other, and a
reader should count them rather than take "second opinion" for two. The first is the census's own provider rules.
The second is that header table. The third is `HEADER_PROVIDERS` in the census, which maps a header prefix to the
library the symbol would come from: a hand-typed table of ours, with named exceptions for
`android/set_abort_message.h`, `link.h` and `zstd.h` and a default, where a header it does not match falls to
`libc.so`. That default leans the wrong way: an unmatched header is called libc's, so a name wrongly bucketed as
libc under a header the third table does not know agrees with itself and passes, which hides a misattribution
rather than exposing one. Only the named headers are checked closely. That does not sink the check, which is what
caught `truncate`, and it sizes it: three of our tables and not one line of Bionic's.
**What the check is and is not.** It compares, name by name, the library this census gives a name against the
library the header table's header implies, in both directions, and it prints and never fails. `header_check`'s
result is discarded at the call site, whose comment says "Printed, never fatal", and the row's only failing return
is the `BASELINE` comparison. That is not an oversight; it is what `ldexp` teaches. The object is right and both of
our tables are wrong on that name, so a check that failed on a header-table disagreement would refuse the correct
answer. What the check is worth is what it prints, in its own words. On the pinned object it prints the agreement
line the fence carries, `bionic-census: header table agreement: 348 of 348 names, 0 disagree, and a disagreement
here does not fail this row: the object is the authority and this table is the weaker source`, and for a name it
does disagree about, `bionic-census: header table disagrees: ` followed by the name, the library this census gives
it, and the library the header table's header implies.
Two mutations show it still detects a disagreement in both directions, and both print, and both leave the row
green. With `truncate` put back in libm's hands the run prints
`bionic-census: header table agreement: 347 of 348 names, 1 disagree, and a disagreement here does not fail this row: the object is the authority and this table is the weaker source`
and `bionic-census: header table disagrees: truncate is libm.so by this table and ['libc.so'] by bionic-headers.txt (unistd.h)`
and exits 0; with `truncate` taken out of the libc set it prints
`bionic-census: header table disagrees: truncate is None by this table and ['libc.so'] by bionic-headers.txt (unistd.h)`
and exits 0 too. That is a change this bundle made: in the first cut of A2d the check was fatal, and it stopped
being fatal when the object became the authority, because from then on our tables are the weaker source and a
disagreement between them is a line to print, not a row to fail.
The other two disagreements the check printed when it was first run are headers whose name does not decide the
library, and both are now named in the mapping rather than left to a default: `dl_iterate_phdr` is `libdl.so`'s and
is declared in `link.h`, and `android_set_abort_message` is `libc.so`'s and is declared in
`android/set_abort_message.h`. What those two rest on is AOSP's own layout, where libdl is the stub the linker
exports the `dl` names through and bionic's libc defines `android_set_abort_message`, and that is not checkable
from this tree: nothing here holds bionic's sources or its export lists. They are named so a later reader knows
which two names are an attribution rather than a measurement.
**The fence in entry 125 had to be edited.** Entry 125's fence contains the `by provider:` line and the guard reads
that fence against every gate log, so a corrected number could not stand beside a fence asserting the old one. That
one line is edited and nothing else in 125 is: its prose still says 271 and 36, which is what the run printed when
it was written, and this entry is the correction, in the shape entry 105 used for entry 104.
**What the next bundle is for, and what it is not.** The object answers for 311 of the 348 imports, so the maps are
being fetched to settle a residual and to prove a negative rather than to be an authority: the 33 unversioned names
get attributed from bionic's own export lists, and the four `ZSTD_trace_*` names get shown to be in no platform
library's export list at all, which is what the bundle after that will lean on when it drops their stand-ins. The
object stays the authority: where a map and the object disagree on a versioned name, the object wins, because it is
the thing that has to resolve. That bundle carries its own pinned commits and hashes and its own entry.
**What this does not prove.** That every name in the libc set is libc's: the header table covers the 348 names this
one object imports, so it is a check over this app's surface and not over the whole of bionic.
**The boundary.** `scripts/bionic-census.py`, the one fence line in entry 125, the guard list that now names this
entry, and this entry.

## 128. The maps decide the 33 names the object has no version need for, and the four nothing exports (bundle A2e)
**What this bundle does.** Entry 127 left the census with 311 imports answered by the object's own version need and
33 answered by a rule of ours, and said what the next bundle was for: settle that residual from the platform's own
export lists, and prove the negative the bundle after it leans on. Both are here. The row now fetches the eight
version scripts that declare what each platform library exports, pins each by sha256 at a tag resolved to a commit
per repository, and attributes every one of the 348 imports to a source it names: 311 from the object's version
need, 33 from the platform's export lists, 4 from nothing.
```
bionic-census: by provider: libc.so 273 libm.so 34 libEGL.so 20 libOpenSLES.so 5 libandroid.so 5 libdl.so 5 uncovered 4 liblog.so 2
bionic-census: version needs: 311 of 348 imports carry one, in 3 files: libc.so (LIBC), libdl.so (LIBC), libm.so (LIBC)
bionic-census: attribution: 311 from the object's version need, 33 from the platform's export lists, 4 from nothing
bionic-census: maps: 8 version scripts, every import checked against all of them: libEGL.so libGLESv2.so libOpenSLES.so libandroid.so libc.so libdl.so liblog.so libm.so
bionic-census: maps: the object and the maps agree on 311 of 311 versioned names
bionic-census: maps: 37 names with no version need, 33 the maps decide, 4 nothing exports
bionic-census: maps: libEGL.so 20: eglBindAPI eglChooseConfig eglCreateContext eglCreatePbufferSurface eglCreateWindowSurface eglDestroyContext eglDestroySurface eglGetConfigAttrib eglGetCurrentContext eglGetCurrentSurface eglGetDisplay eglGetError eglGetProcAddress eglInitialize eglMakeCurrent eglQueryString eglQuerySurface eglSwapBuffers eglSwapInterval eglTerminate
bionic-census: maps: libOpenSLES.so 5: SL_IID_BUFFERQUEUE SL_IID_ENGINE SL_IID_PLAY SL_IID_VOLUME slCreateEngine
bionic-census: maps: libandroid.so 5: ANativeWindow_fromSurface ANativeWindow_getHeight ANativeWindow_getWidth ANativeWindow_release ANativeWindow_setBuffersGeometry
bionic-census: maps: libc.so 1: __cxa_thread_atexit_impl
bionic-census: maps: liblog.so 2: __android_log_print __android_log_write
bionic-census: maps: names exported by more than one map: none
bionic-census: maps: names whose map library the object does not declare: none
bionic-census: maps: nothing exports: 4 names in none of the 8: ZSTD_trace_compress_begin ZSTD_trace_compress_end ZSTD_trace_decompress_begin ZSTD_trace_decompress_end
bionic-census: family rules: 33 of 33 names the maps decide agree with the rule table, 0 disagree
```
**Where the eight come from, and why five repositories.** The version scripts are not all in one repository, and a
reader who assumes `platform/bionic` for libEGL will not find it there. libc.so, libm.so and libdl.so are
`platform/bionic`'s at `e4df46f213d8d363017dce7ded5d1f2159614425`, at `libc/libc.map.txt`, `libm/libm.map.txt` and
`libdl/libdl.map.txt`. liblog.so is `platform/system/logging`'s at `0d18f57987b1dbf3494ca7d2b13645eac002d3cd`, at
`liblog/liblog.map.txt`. libandroid.so is `platform/frameworks/base`'s at
`299fe6f5d6fc6f1af7c3411dcf4e5efdf7217368`, at `native/android/libandroid.map.txt`. libEGL.so and libGLESv2.so are
`platform/frameworks/native`'s at `bfcf75076e562945bae131a4929f29a90d0d2481`, at `opengl/libs/libEGL.map.txt` and
`opengl/libs/libGLESv2.map.txt`. libOpenSLES.so is `platform/frameworks/wilhelm`'s at
`3da03263a5ab1faa896e3cfa28b36f94046c1f09`, at `src/libOpenSLES.map.txt`. The tag is `android-14.0.0_r1`, the tag
this project already cites for AOSP sources, and each repository's commit at that tag is named rather than the tag
itself, because a tag can be moved and a commit cannot.
```
bionic-maps: libc.so libc/libc.map.txt, 46778 bytes sha256 bc7f6e18480e55484ce2ae0f94907197b14ecb5d375df63e950ae90e02be903a
bionic-maps: libm.so libm/libm.map.txt, 7487 bytes sha256 253aa26941f7cd37517da06c24c215e55475506d5de98b4373739812eb660949
bionic-maps: libdl.so libdl/libdl.map.txt, 1182 bytes sha256 66f84b25cbf6548d0bf27eec414e872d51709be9a478281c49d54ded9d7f0823
bionic-maps: liblog.so liblog/liblog.map.txt, 2699 bytes sha256 7477e071de023751db40660ecfde5ec65ce446fe53f53111eeab418c36550b64
bionic-maps: libandroid.so native/android/libandroid.map.txt, 16279 bytes sha256 21664480b7073602ec7531f23002881aacec11b341cb63132bb3d4d2fa41c441
bionic-maps: libEGL.so opengl/libs/libEGL.map.txt, 3435 bytes sha256 80e78f622c06294c952b6abc50cd0a0f03b266412e85071c95ea475930c79f97
bionic-maps: libGLESv2.so opengl/libs/libGLESv2.map.txt, 5815 bytes sha256 4020e92780ff70f7593f9fe03b1175eba7e1ce749a651aeb8a664e902128d014
bionic-maps: libOpenSLES.so src/libOpenSLES.map.txt, 2004 bytes sha256 cca5f11bb355dacc08e3b2eb99eb37e87d6b7942051e81ef72a756cdf65d9012
```
The files are not committed: they are AOSP's source, and this tree's rule is that third-party source is fetched at
a pinned identity and not vendored (entry 84 and its neighbours). `scripts/bionic-maps.py` writes them into
`target/`, checks every one against the sha256 and the byte size in its own `MAPS` table, and exits non-zero on any
other bytes, which is how `scripts/android-object.sh` treats the APK. `scripts/bionic-census.sh` is the row: it
fetches the maps and then runs the census over them, in that order, in one row, because a row that fetched them on
the side would hide which bytes the numbers came from. `scripts/gate.sh` and the fixture job run the same row, in
the same position, so the lines an entry quotes are in the log the guard reads.
**The residual by name.** The row prints the 33 with the library that answers each, grouped by library, so a reader
can see the seam rather than a total: libEGL.so 20, libOpenSLES.so 5, libandroid.so 5, liblog.so 2 and libc.so 1
(`__cxa_thread_atexit_impl`). "The maps agreed" and "the maps decided" are different claims, and this is the second
one: each of those names is answered by the export list of the library printed beside it, not by a rule of ours.
**The negative, and its denominator.** The four `ZSTD_trace_*` names are exported by none of the eight version
scripts, and the row says so in a line that names all eight before it says it, so the claim has a denominator
rather than a silence: `ZSTD_trace_compress_begin`, `ZSTD_trace_compress_end`, `ZSTD_trace_decompress_begin` and
`ZSTD_trace_decompress_end`. That is what the next bundle leans on when it drops their stand-ins: they are not
provided by libc, libm, libdl, liblog, libandroid, libEGL, libGLESv2 or libOpenSLES, at this API level, in this
object. It is read out of every export list rather than inferred from the absence of a rule.
**Three shapes, printed even when they are empty.** A name exported by more than one map would be resolved by what
the object declares in `DT_NEEDED`, and the row prints the map list and the library the object declares; there are
none here. A name whose map library the object does not declare in `DT_NEEDED` is a finding about the object,
because on a device it would not resolve, and the row prints `none`. A name in no map is the measured form of
today's four, printed by name. Each of the three prints whether or not it has members, so an empty one is a
measurement and not a missing line.
**Agreement is recorded, not passed over.** The maps confirm the object on 311 of 311 versioned names and the
family rules on 33 of 33 of the names the maps decide, so the split does not move: libc 273, libm 34, libEGL 20,
libOpenSLES 5, libandroid 5, libdl 5, liblog 2, uncovered 4. A measurement that agrees with a mapping is worth
recording as agreement, and both agreements are printed lines, not an absence of complaint. The older tables stay
where they were: the family rules and the header table are still printed cross-checks that report agreement and
never fail the row, for the reason `ldexp` taught, that a weaker source disagreeing with a stronger one is
information and not a verdict. Where a map and the object disagree on a versioned name the object wins and the row
prints it as a finding; it printed none.
**The correction to entry 127's fence.** One line of that fence changed with this bundle. It read
`bionic-census: attribution: 311 from the object's version need, 33 from the family rules, 4 from nothing` and it
now reads `bionic-census: attribution: 311 from the object's version need, 33 from the platform's export lists, 4
from nothing`. The reason is the subject of this bundle: the 33 are decided by the maps now, and the family rules
are a printed cross-check rather than the answer, so the old line would have claimed a source the row no longer
uses. Nothing else in 127 changed: its prose still says 33 from the family rules, which is what the row printed
when it was written, and `BASELINE` still carries 33, now under `maps` rather than `rules`.
**What this does not prove.** It is the provider of each imported name, not that the name's behaviour is
implemented: the census says which library has to answer `eglSwapBuffers`, not that this project's shim does what
`eglSwapBuffers` does. The four that nothing provides are a property of this object at this API level, not of every
Android app, and a different app's libraries would have to be measured the same way.
**The boundary.** `scripts/bionic-census.py`, `scripts/bionic-maps.py`, `scripts/bionic-census.sh`, the one row in
`scripts/gate.sh` and the matching row in `.github/workflows/native-loader.yml`, the guard list that now names this
entry, the one fence line in entry 127, and this entry.

## 129. Entry 105's fence stops counting the probe job, and the weak row runs on both platforms (bundle A2g)
**What 105's fence said, and why it could not stay.** Entry 105 quoted the sweep's three lines, and two of them
count the probe job's steps and the objects its rows load. That makes every future probe row an edit to a pushed
entry: A3 and A4 will add rows to that job, each one moves both numbers, and the guard checks the block against
every gate log, so the entry would go red for a change that is not about it. The fence is now the one line in it
that carries no count, and the two counting lines still print for anyone who wants them:
```
check: every name whose call can end the process is declared by the row that loads its object: ok
```
What 105 said before this bundle, verbatim, so the record keeps both. It is indented rather than fenced because a
fence would be checked against a log that no longer prints those numbers, which is the whole reason for the change:

    probe-refusals: 13 steps read from .github/workflows/native-loader.yml, 16 objects
    rows checked: 16, names met: 8, declared: 8, undeclared: 0, declarations never met: 0
    check: every name whose call can end the process is declared by the row that loads its object: ok

**The counts, and where they were read.** 13 steps and 16 objects is what entry 105 quoted from the run at
`fcf7a84`, which is the commit that fence was written against, and 16 rows checked with 8 names met and 8 declared.
The run ids for that probe job are not recorded in this tree: 105 quotes the sweep's line and not a run, and this
entry names the commit rather than writing down an id it cannot point at. With this bundle's step the same row
prints `probe-refusals: 14 steps read from .github/workflows/native-loader.yml, 18 objects` and
`rows checked: 18, names met: 8, declared: 8, undeclared: 0, declarations never met: 0`, from the gate run that
produced the fence above.
**The mirror, and the row on both platforms.** Entry 126 held the weak-import row out of the probe job and said
why: adding it moved the two numbers 105's fence quoted, the guard reported `entry block line not in the log:
entry 105`, and repairing a pushed entry was the parent's call rather than that bundle's. This bundle is that call.
The row is now a step of the probe job as well, so the weak rule is measured on the platform that built the
objects, which is the fixture job, and on the Windows host, which is the probe job, with the same two objects and
the same example. It is last of the probe rows, after the TLS gate, so that no step number an entry already names
changes, and `scripts/probe-refusals.sh` reads it out of the workflow like every other row: with it the sweep
reports 14 steps, 18 objects, 18 rows checked, and every name whose call can end the process declared. Entry 126's
paragraph about where the row runs stays as the record of what it said and why; this entry is the correction.
**The other fences in this file that quote a count of something that grows.** Four, and none of them is guarded
today, which is why none of them fails. Entry 93 quotes `shim table: 249 names on this host` and the row prints
`shim table: 291 names on this host`, because the shim's table grew as names were implemented. Entries 102 and 103
quote `probe-refusals: 12 steps read from .github/workflows/native-loader.yml, 15 objects`, and 102 also quotes
`rows checked: 15, names met: 7, declared: 7, undeclared: 0, declarations never met: 0`; the row prints 14 steps
and 18 objects now. Entry 106 quotes `row parity: 15 example rows in scripts/gate.sh, 15 in the fixture job of
.github/workflows/native-loader.yml, the same commands in the same order`, and the row prints 41 rows in the gate,
32 in the fixture job, 31 compared one for one. Each of the four is a record of what a run printed when it was
written, none is in a guard list, and each would fail the moment it was guarded. They are named here rather than
edited, because a count of a thing that grows is a number to read in the log and not to freeze in an entry.
**What this does not prove.** It does not prove the weak rule behaves the same on Windows as on Linux: the probe
job's run is where that gets measured, and this entry is written before that run. If the row goes red there, the
finding is about the rule on that host and it is the next entry's subject, not a reason to take the step out.
**The boundary.** One fence in entry 105, one step in the probe job of `.github/workflows/native-loader.yml`, the
guard lists that now name this entry, and this entry.

## 130. A host that answers 503 is retried, and a wrong pin is not (bundle A2g)
**What the 503 run showed.** A2e's census row went red in the fixture job because `libEGL.so` came back HTTP 503
from `android.googlesource.com`, and the row stopped there. The seven other files in that same job fetched and
hashed to their pins, and the same commit's row had fetched all eight on the machine this bundle was cut on before
the push, so neither the pin nor the hash was at fault: the host was. What the row could not do was say so. Its
message for a failed fetch had the same shape whatever went wrong, so a reader of that log had to work out from
memory whether a red row meant the pin had moved or the network had a bad minute.
**The rule now.** Three attempts, a two-second wait between them, and only for a failure that is about the host: a
5xx, a connection reset, a timeout, a name that does not resolve. A 404, a 403, bytes that are not the pinned ones
and a wrong byte size fail on their first answer and are never retried, because those are facts about this tree's
`MAPS` table: a 404 on a pinned path means the commit or the path is wrong, and retrying it would turn a wrong pin
into a slow wrong pin. Every attempt prints, in order, so a log that survived a bad host shows the bad host instead
of reading like a log that never met one. If any one of the eight cannot be pinned after its attempts the row
fails, and it does not go on with seven.
**What a host failure looks like in the log.** The case below is the real fetch loop with the opener made to answer
503 three times for `libc.so`; the other seven are on disk, so their lines say nothing about the retry.
```
bionic-maps-retry: case 1: the host answers 503 on libc.so
bionic-maps: tag android-14.0.0_r1, 8 version scripts
bionic-maps: libc.so attempt 1 of 3: HTTP 503 Service Unavailable
bionic-maps: libc.so attempt 2 of 3: HTTP 503 Service Unavailable
bionic-maps: libc.so attempt 3 of 3: HTTP 503 Service Unavailable
bionic-maps: WRONG: libc.so libc/libc.map.txt: the host did not answer in 3 attempts (HTTP 503 Service Unavailable, HTTP 503 Service Unavailable, HTTP 503 Service Unavailable); wait and re-run this row, nothing here says the pin is wrong
check: a host failure is tried 3 times and the message is about the host: ok
```
**What a wrong pin looks like, and that it is not retried.** The same loop with the opener made to answer 404, and
then with it answering 200 and bytes that are not the pinned ones. Each is answered once, and the message names the
pin rather than the host:
```
bionic-maps-retry: case 2: the host answers 404 on libc.so
bionic-maps: tag android-14.0.0_r1, 8 version scripts
bionic-maps: libc.so attempt 1 of 3: HTTP 404 Not Found, and this is not retried
bionic-maps: WRONG: libc.so libc/libc.map.txt: HTTP 404 Not Found, not retried: the commit or the path in MAPS is wrong
check: a 404 is answered once and the message is about the pin: ok
```
```
bionic-maps-retry: case 3: the host answers 200 with bytes that are not the pinned ones
bionic-maps: tag android-14.0.0_r1, 8 version scripts
bionic-maps: libc.so attempt 1 of 3: answered, 20 bytes
bionic-maps: WRONG: libc.so libc/libc.map.txt: 20 bytes sha256 efceeaf5fb56a1ccd6fa9bc35662058ea2af228ad6f8275d2b697ced3244d795, pinned 46778 bytes sha256 bc7f6e18480e55484ce2ae0f94907197b14ecb5d375df63e950ae90e02be903a
check: wrong bytes are answered once and the message names both hashes: ok
```
**A transport error with no status at all.** A reset or a name that does not resolve arrives as a `URLError` with no
status code rather than as an `HTTPError`, and it is retried the same way: the classification reads the status off
`HTTPError` and falls back to the exception type only for a `URLError` that carries none, which matters because
`HTTPError` is a subclass of `URLError` and a single `except URLError` would have caught the 404 too and retried the
one case that has to fail fast.
```
bionic-maps-retry: case 4: the connection is reset, which arrives as a URLError with no status
bionic-maps: tag android-14.0.0_r1, 8 version scripts
bionic-maps: libc.so attempt 1 of 3: no answer: connection reset by peer
bionic-maps: libc.so attempt 2 of 3: no answer: connection reset by peer
bionic-maps: libc.so attempt 3 of 3: no answer: connection reset by peer
bionic-maps: WRONG: libc.so libc/libc.map.txt: the host did not answer in 3 attempts (no answer: connection reset by peer, no answer: connection reset by peer, no answer: connection reset by peer); wait and re-run this row, nothing here says the pin is wrong
check: a transport error with no status is tried 3 times and the message names it: ok
```
**How the rule is proved rather than demonstrated once.** `scripts/bionic-maps-retry-test.py` is a row in
`scripts/gate.sh` and in the fixture job of `.github/workflows/native-loader.yml`, and the four cases above are its
output: it runs the real fetch loop against a fake opener, one case per failure kind, in a directory where the
seven other files are on disk so the row makes no network call, and it fails unless each case ends the way its
check line says. The wait is set to zero inside the test so the row takes a second; the wait itself is the same
code path the real fetch takes. The row is in both jobs because a row that runs in one place and not the other
prints its lines into a log the guard does not read (entry 106).
**The cache that would be the other answer, named and not built.** Eight files keyed by their own sha256 could be
cached between runs, and the gate already reuses `target/bionic-maps/` that way within a checkout. It would not
remove the failure this bundle is about: the first run on any new runner still has to fetch, which is exactly the
run that met the 503. So it is a note rather than machinery.
**What this does not prove.** It does not prove the host answers. It proves the row tells the two failures apart,
retries the one that is worth retrying, and leaves a log that says which one it met. Three attempts and a
two-second wait is a bounded answer to a bad minute, not a fix for an unreliable host.
**The boundary.** `scripts/bionic-maps.py`, the new `scripts/bionic-maps-retry-test.py`, one row in
`scripts/gate.sh` and its mirror in the fixture job, the guard lists that now name this entry, and this entry.

## 131. A fence that quotes a fetch was written from a warm run (bundle A2g, with 129 and 130)
**What the guard found.** A2e's probe-guard job failed on entry 128's second fence, and it was right to. Eight of its
lines ended with `(already on disk, the bytes are the pinned ones)`, which is what `scripts/bionic-maps.py` printed
when it found a file it had already written. A runner has no such file: on CI the same eight lines print without the
parenthetical, so no CI log could ever contain the fenced text, and the block failed whatever the maps did. The pin
was never at fault, and neither was the census.
**Why it happened, and why the verification missed it.** The fence was written from this machine's warm run. The repo
agent verified its own bundle by running the row twice and comparing the second run's output against the first, which
is a good check for a row that computes something and exactly the wrong one here: the second run is the warm run, and
the warm run is the one a runner cannot have. A check that reproduces the state the fence was written in cannot find
that the state is the problem.
**The fix: one wording for both branches, and the provenance on a line of its own.** The per-file line now prints
`bionic-maps: <library> <path>, <bytes> bytes sha256 <hash>` and nothing after it, whether the bytes came from the
network or from a file already on disk. What that takes away is put back on a separate line after the eight:
`bionic-maps: bytes from the network: 8, from disk: 0` on a cold run, and `bionic-maps: bytes from the network: 0,
from disk: 8` on a warm one. That line is never fenced, for the reason entry 129 wrote down: it varies by machine, and
a number that varies by machine belongs in the log rather than frozen in an entry. It is worth having, because a run
that read eight files off a disk did not prove that the host serves them, which is what the 503 taught.
**Entry 128's fence, corrected.** Its eight lines are now the neutral wording. What it said before, verbatim and
indented for the reason 129 gives, that a fence would be checked against a log which no longer prints it:
    bionic-maps: libc.so libc/libc.map.txt, 46778 bytes sha256 bc7f6e18480e55484ce2ae0f94907197b14ecb5d375df63e950ae90e02be903a (already on disk, the bytes are the pinned ones)
    bionic-maps: libm.so libm/libm.map.txt, 7487 bytes sha256 253aa26941f7cd37517da06c24c215e55475506d5de98b4373739812eb660949 (already on disk, the bytes are the pinned ones)
    bionic-maps: libdl.so libdl/libdl.map.txt, 1182 bytes sha256 66f84b25cbf6548d0bf27eec414e872d51709be9a478281c49d54ded9d7f0823 (already on disk, the bytes are the pinned ones)
    bionic-maps: liblog.so liblog/liblog.map.txt, 2699 bytes sha256 7477e071de023751db40660ecfde5ec65ce446fe53f53111eeab418c36550b64 (already on disk, the bytes are the pinned ones)
    bionic-maps: libandroid.so native/android/libandroid.map.txt, 16279 bytes sha256 21664480b7073602ec7531f23002881aacec11b341cb63132bb3d4d2fa41c441 (already on disk, the bytes are the pinned ones)
    bionic-maps: libEGL.so opengl/libs/libEGL.map.txt, 3435 bytes sha256 80e78f622c06294c952b6abc50cd0a0f03b266412e85071c95ea475930c79f97 (already on disk, the bytes are the pinned ones)
    bionic-maps: libGLESv2.so opengl/libs/libGLESv2.map.txt, 5815 bytes sha256 4020e92780ff70f7593f9fe03b1175eba7e1ce749a651aeb8a664e902128d014 (already on disk, the bytes are the pinned ones)
    bionic-maps: libOpenSLES.so src/libOpenSLES.map.txt, 2004 bytes sha256 cca5f11bb355dacc08e3b2eb99eb37e87d6b7942051e81ef72a756cdf65d9012 (already on disk, the bytes are the pinned ones)
**The rule, and it is the point of this entry.** A fence that quotes a fetch has to be verified against a run with an
empty cache: delete the directory the fetch writes to, run the row, and quote that. This bundle was verified that way
before it was cut, and `scripts/bionic-maps-retry-test.py` needed no change, because it asserts on the row's refusal
line rather than on the per-file line and so does not care which branch produced the bytes. Two fences in entries
have now moved, both with a named correction: 127's attribution line and this one, and 129 recorded 105's. This one
has a cause worth remembering rather than an accident, which is that it was written from the run that was in front of
me.
**What this does not prove.** It does not prove the host serves the eight files on any given day. A cold run proves it
for that run, and entry 130's retry row is what makes a host failure distinguishable from a wrong pin on the day it
does not.
**The boundary.** `scripts/bionic-maps.py`, one fence in entry 128, the guard lists that now name this entry, and
this entry.


## 132. The four names nothing provides are left unresolved, and the row learns a third bucket (bundle A2h)

**What this bundle does.** Entry 128 proved the negative this bundle spends: the four `ZSTD_trace_*` names are
exported by none of the eight platform version scripts, read from every one of them at a pinned commit. Entry 94
had bound them as application-dependency stand-ins so that the load could complete. This bundle drops those four
bindings, and with them the last members of that class, and teaches the row that was counting them a third answer:
a name the shim does not provide that the object itself imports weak, which nothing provides and which the loader
therefore leaves at zero. The row's arithmetic and its check learn that bucket in the same change, because a
bucket the check does not know is a hole with a name on it.

**The premise, in the entry's own numbers.** Entry 128's negative line names all eight scripts before it says what
none of them exports: `bionic-census: maps: nothing exports: 4 names in none of the 8: ZSTD_trace_compress_begin
ZSTD_trace_compress_end ZSTD_trace_decompress_begin ZSTD_trace_decompress_end`. The census counts the same four in
its own weak line, `bionic-census:   weak   call (PLT), data (address) no provider rule covers it   4:
ZSTD_trace_compress_begin ZSTD_trace_compress_end ZSTD_trace_decompress_begin ZSTD_trace_decompress_end`, and
reports `uncovered 4` in the provider split. Nothing in the object's `DT_NEEDED` (libandroid.so, liblog.so,
libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so) is expected to provide them: they are zstd's own tracing
hooks, declared weak on purpose, and a build without a tracer leaves them at zero.

**The change.** `crates/native/src/shim/appdep.rs` keeps the module and its reasoning and binds nothing:
`pub fn entries() -> Vec<Entry> { Vec::new() }`, with the doc comment saying why the four are gone and what the
class still means. `Facts` gains `weak_imports`, the subset of `imports` the object binds weak, filled in
`inspect` from `st_info`'s high four bits (`syms::binding_of` against `STB_WEAK`), read through a new `u8_at`
beside the existing `u16_at` and `u32_at` readers. `crates/native/examples/android.rs` computes the bucket as the
imports the shim does not provide that are also in `weak_imports`, prints it by name, subtracts it from the
undecided list, and counts it in the line that adds the buckets up and in the check that reads that line.

**Why the bucket comes from the object and not from the loader's record.** Entry 126's `Image::weak_unresolved` is
the loader's own record of the same fact, and this row cannot use it: the row's load is refused at
`vasprintf@LIBC`, the first name in its not-provided list, so no load of this object ever reaches the four. The
row's table is built from `inspect`, so the object's own `st_info` is the source that exists at the point the
table is counted. The row's line says what it read, "the object asked for weakly", and not "the loader left at
zero", which no load here could show.

**What the row printed before this bundle.** At `aabfdc5` the same row printed
`imports the shim binds as an application-dependency stand-in: 4: ["ZSTD_trace_compress_begin",
"ZSTD_trace_compress_end", "ZSTD_trace_decompress_end", "ZSTD_trace_decompress_begin"]`,
`the gap, by Bionic header (23 groups, 72 imports, 0 unmapped)`, `the gap adds up: 72 grouped + 0 unmapped = 72
refused; 242 implemented + 30 platform stand-ins + 4 app-dependency stand-ins + 72 refused = 348 imports`,
`imports the loader neither provides, stands in for, nor refuses: []`, and `checks: 15 of 15 passed`.

**What it prints now.** The measured object, the same row, in the gate log this entry is guarded against:
```
imports the shim binds as an application-dependency stand-in: 0: []
imports nothing provides and the object asked for weakly: 4: ["ZSTD_trace_compress_begin", "ZSTD_trace_compress_end", "ZSTD_trace_decompress_end", "ZSTD_trace_decompress_begin"]
imports the shim does not provide: 75 (first eight: ["vasprintf@LIBC", "localeconv@LIBC", "__vsnprintf_chk@LIBC", "pthread_getattr_np@LIBC", "pthread_attr_getstack@LIBC", "sysinfo@LIBC", "__vsprintf_chk@LIBC", "exit@LIBC"])
the gap, by Bionic header (23 groups, 75 imports, 0 unmapped):
gap: zstd.h (the application's own static dependency, not Bionic): 4 imports: ["ZSTD_trace_compress_begin", "ZSTD_trace_compress_end", "ZSTD_trace_decompress_end", "ZSTD_trace_decompress_begin"]
the gap adds up: 75 grouped + 0 unmapped = 75 not provided; 243 implemented + 30 platform stand-ins + 0 app-dependency stand-ins + 71 refused of the 90 in the table + 4 weak imports nothing provides = 348 imports
refused names: 90 in 9 groups
imports the loader neither provides, stands in for, refuses, nor leaves at zero as a weak import: []
checks: 15 of 15 passed
```
The refusal table holds 91 names and this object imports 72 of them, which is why the line says both numbers: the
bucket is what the object imports, and the table is what the shim refuses.

**The bucket, its count, and why each name is in it.** Four names, each there for two reasons the object states
about itself: its `DT_VERNEED` has no entry for it (311 of the 348 imports carry a version and these are among the
37 that do not), and the eight export lists that answer the other 33 unversioned names export none of the four.
That is entry 128's negative read at the row: not "no provider rule covers it" but "there is no provider to find".

**The real-object start-up row cannot tell them apart, and this entry does not claim it does.**
`crates/native/examples/objectinit.rs` loads the measured object and runs its start-up code. It printed the same
thing before and after this bundle: `load refused: symbol: vasprintf@LIBC is undefined in the object and neither
libandroid.so, liblog.so, libOpenSLES.so, libEGL.so, libm.so, libdl.so, libc.so nor the host's table provides it`,
child exit code 0, `checks: 4 of 4 passed`. The load stops at `vasprintf`, so `DT_INIT` never runs for this object
in either tree and never reaches a ZSTD hook. The reading is therefore narrow: this row shows the four bindings
did not change the measured object's start-up outcome, because the start-up code does not run at all here. It does
not show the application never calls the four, and nothing in this bundle shows that; on a device the app's own
zstd provides them.

**Entry 94's class, narrowed rather than contradicted.** Entry 94 gave the four a stand-in class of their own
because the application links its own zstd statically and that library defines them. That was right about where
the names come from and wrong about what this loader should do with them: the class is for a name the application's
own library is expected to provide, and the census showed nothing in this object's world provides these. The class
keeps its meaning and loses its only members, and a future name of that shape would still belong there. The rule
that makes leaving these unresolved correct is the one the plan words and entry 125 restates: no symbol may resolve
to a stub that returns zero, and a weak import with no provider has no value at all rather than a wrong one, so
zero is the object's own answer and not a value this loader invented.

**The declaration row, unchanged in its counts.** The row that lists every name whose call can end the process no
longer lists the four; it listed them as `an application-dependency stand-in: the call says the name is the
application's own library and ends the process`. Its counts are the same in both trees: `rows checked: 18, names
met: 8, declared: 8, undeclared: 0, declarations never met: 0`. The four were never among the names it counts, so
nothing there was standing on them.

**What this bundle does not prove.** It does not prove the app never calls the four; it proves the loader no longer
invents values for them, and that the row can account for all 348 imports without them. It does not run the
measured object's start-up code, which stays where entry 94 left it, behind the wall at `vasprintf`. It does not
move the four out of the header table: `zstd.h` still answers them as "the application's own static dependency,
not Bionic", which is the group the gap prints them under.

**The boundary.** `crates/native/src/shim/appdep.rs`, `crates/native/src/lib.rs` (`Facts`, `inspect`, `u8_at`),
`crates/native/examples/android.rs`, this entry, and the two guard lists that name it.

## 133. The app's own start-up code reaches none of the 72, and the probe that measured it names what it binds (bundle A2i)

**What this bundle does.** Entry 132 left the measured object unable to load, refused at `vasprintf@LIBC`, with 72
global names nothing provides. Before any of them is implemented the question is which ones the app actually
reaches, and the census cannot answer it because it counts imports and not calls. This bundle adds a probe row that
answers it by binding every one of the 72 to a trap and letting the load complete, and the answer on this object is
none: the app's own start-up code reaches not one of the 72. Nothing in the loader, the shim's table or the
shipping path changed.

**The instrument.** `crates/native/examples/chain.rs` builds a host table for its own run only: `shim::table()` plus
one binding per name nothing provides, each pointing at a trap. The trap prints one line naming the group it was
bound to, or the name itself, and calls `std::process::abort()`, which is the shape entry 105's refusal probe
established. It never returns a value, so a name it reaches is a name the app really called; a probe that returned
one could make an app look like it works, which is the thing this project has not done. The object is loaded in a
child of the probe with the 60 second hard timeout the start-up row uses, and the row reads how the child ended and
what it printed.

**Why the search is a bisection.** One trap cannot say which of 72 addresses it was called through, and a trap per
name would need either a name list in the tree that goes stale or code generated at run time. So the row splits the
candidate set: half the names go to trap a, half to trap b, the child dies in one of them, and that half is the new
candidate set. 72 names take at most seven splits, and one more run binds the last name to a trap that prints it.
Every run is a fresh child, so nothing continues past a trap; continuing past one would mean returning a value.

**The four weak names are left at zero.** The object imports four names weak, and the loader leaves a weak import
nothing provides at zero (entry 126). The probe does the same rather than binding them: zstd tests its tracing hooks
for null before calling them, so a trap there would manufacture a call the app does not make and the first name the
probe reported would be its own doing. The row prints them by name so a reader can see the four are excluded on
purpose, and one of its checks is that every name left at zero is one the object imports weak.

**What the row printed, on the pinned object.** The instrument is measured before the object is used, so the row's
claim about the trap does not rest on a run that happens to reach one:
```
instrument: the trap called directly in a child, with the name the instrument self-test's own name
instrument: the child ended: signal 6, no exit code
instrument: the child's stderr: chain: the object called the instrument self-test's own name, a name nothing provides: the probe's trap ends the process here and returns no value
run 1: the child said: no trap fired: the load was accepted and the start-up code returned
the object's start-up code reaches none of the names nothing provides: the load completes and every initializer returns
```
**The counts, in prose because they move.** The same run prints 348 imports, 272 of them provided by the shim, 76
provided by nothing, 72 of those imported global and 4 weak; the first run bound 36 names to each trap; the load
mapped 29,421,568 bytes and resolved 4902 symbols; and the row's own 8 checks passed. None of those numbers is in the
block, because the first bundle that implements one of the 72 moves every one of them, and a fence that moves goes
red on an entry that is not about that change. That is the repair entry 129 made to the probe job's count and entry
131 made to the map row, and this row is written for it rather than around it: the closing line is the claim and
carries no count, the counts print on the line under it, and if the claim itself ever flips the row's check fails
loudly and the entry gets a named correction.

**Three endings, printed as one of three.** The row distinguishes a trap that named a name, a load that completed
with the start-up code returning, and a child that ended without either, and it says which it saw. The third is not a
measurement and does not pretend to be one: the row prints that it does not claim which phase the child died in,
because a host where the object's own code faults would produce exactly that ending and nothing in the child says
whether the fault was in the load or in the start-up code. Saying so is what lets the row be a row on both platforms
rather than a Linux-only one.

**Where the row runs.** It is a step of `scripts/gate.sh` and of the fixture job, in the same position, so the lines
this entry quotes are in the log the guard reads. Running it on Windows as well needs the object carried across jobs,
and a cross-job artifact has to be named by the attempt that wrote it before it can be trusted; that is the next
bundle's subject and not this one, so this row runs where the object is built and this entry claims nothing about the
Windows host.

**The finding, and what it changes about the order of work.** The 72 names are not needed by the app's start-up
path: `DT_INIT` and every `DT_INIT_ARRAY` entry ran and returned without calling one of them. So the implementation
order cannot start from the start-up path, and the census's 72 are needed somewhere the start-up does not go: a call
the app makes after start-up, a thread it starts later, or a path it only takes on a device with the platform
libraries present. The probe is the instrument for that day rather than an answer today: as soon as a path that
reaches one of the 72 is exercised, the same row names it, and each name it names is the next thing to implement.

**What this does not prove.** It does not prove the app never calls the 72; it proves its start-up code does not.
It does not order the names across a session, and it says nothing about which of the 72 are unreachable and could be
left alone indefinitely. It does not exercise a guest thread other than the main one, and it does not make a call
through a thunk rather than directly; those are where A3 and A4 arrive.

**The probe is not a rule.** The loader's default path still refuses a global import it cannot bind, and this row
changes nothing about that: the trap lives in a host table built inside one example binary, `shim::table()` is
untouched, and no other row's load can reach a trap. The row is a probe that orders the work, and its own line says
so: `trap: one line naming the group or the name, then std::process::abort(); it returns no value`.

**The boundary.** `crates/native/examples/chain.rs`, its `[[example]]` entry in `crates/native/Cargo.toml`, one step
in `scripts/gate.sh`, the matching step in the fixture job of `.github/workflows/native-loader.yml`, this entry, and
the guard lists that name it.

## 134. The weak row measured on Windows: the same ending in the platform's own encoding (bundle A2i)

**What was open.** Entry 126 held the weak-import row out of the probe job, and entry 129 put it in and said plainly
that the Windows behaviour was unmeasured until that job ran it. It has now run: native-loader `48000648608`, probe
job `147255398908`, step 19, `weak: 35 checks, 0 failed`.

**What the run shows.** Every check line matches Linux except one. The unguarded call in a child printed
`child: exit code -1073741819, no signal` on Windows where Linux printed `child: signal 11, no exit code`, and the
two checks that read that line passed on both hosts:
```
child: signal 11, no exit code
check: the child did not return a number from the call: ok
check: the child ended abnormally: ok
```
The object hashes, the five refusals, the three unresolved names, the zero slots, the guarded branch at -1 and the
provided name at 22 are identical on the two hosts, so the rule itself agrees across platforms and only its
encoding differs.

**How to read the number.** A reader should not read `-1073741819` as a different failure from `signal 11`: it is
`0xC0000005`, the same access violation, and it appears as an exit code because Windows reports it that way to the
parent process instead of as a signal. The two checks that read it were written against the ending rather than
against the encoding, which is why they passed on both without being loosened for either host.

**What remains unmeasured.** A guest thread other than the main one, and a call reached through a thunk rather than
directly. Both are where A3 and A4 arrive, and neither is claimed here.

**The boundary.** This entry. No file changed for it: the row and the checks are entry 129's, and this records what
its Windows run printed.

## 135. The TLS gate's JNI check says what it read, on every path (bundle A2i)

**What failed, and why the log could not say why.** The probe job of run `48000648608` (job `147255398908`) went
green on every reading of the Windows TLS gate and then failed at the harness's own self-check:
`fs-gate: gate: JNI_OnLoad did not report JNI_VERSION_1_6, so the harness is broken and the readings above are not a
measurement of the guest`. That line named no value, so the log could not distinguish a guest that returned a wrong
version from a guest that returned one of its own negative step codes from a child that never returned at all, and a
reader had to reproduce the run to find out which. The child did print the value, but the gate line that decides the
row did not carry it, and a check that fails without naming what it saw sends the next person to a reproduction
instead of to the log.

**What this bundle changes.** Three lines in the child and one in the parent, all in `spike/fsgate/src/gate.rs`.
Before the call the child now prints the `%fs` base in force on the thread that is about to enter the guest, so a
crash inside the call leaves that as the last line and the log says whether the base was set. After the call it
prints `fs-gate: value: jni-returned 0x...`, which is how the parent reads the number, and then a line carrying the
returned value in decimal and in hex, the constant it was compared against, and the guest's own name for what that
value means. The parent's gate line now has three shapes and prints the value in the first two: the constant, which
is a pass; a value that is not the constant, printed with the constant and the step it names, which fails; and no
value at all, which fails and points at the child's status and last line, both of which are already in the log. The
row stays fatal in the second and third cases; nothing was loosened.

**The step codes are the guest's own.** `jni_step` maps the numbers `spike/fsgate/guest/tls_gate_guest.c` returns:
-1 a null JavaVM, -2 GetEnv through the JavaVM table, -3 GetVersion through the JNIEnv table, -4 the initial-exec
round trip, -5 the general-dynamic round trip, -6 the stack-protector canary round trip. The mapping is read from the
guest rather than invented here, and printing it turns a number into a diagnosis.

**The shape this instrument was built for is the one the failure had.** The failing attempt's log carries no
`fs-gate: JNI_OnLoad: entered and returned` line at all, on the same guest object and the same harness as the attempt
that passed, so the guest never reached the call in that attempt: the child ended before `JNI_OnLoad` returned. The
observed failure was therefore not a wrong version and not one of the guest's own negative codes. It was a child that
never entered the call, which is the third shape the parent's gate line now names, and the reason the `%fs` base is
printed immediately before the call. So this entry's claim is anchored to an observation: the instrument exists
because a run produced exactly the ending it now reports in words, and the next run of that ending will carry the base
in force and say that no value was reported instead of leaving both to be inferred from a missing line.

**The comparison stays exact.** A guest that returns something other than `JNI_VERSION_1_6` is either a guest whose
own step failed or a harness handing it the wrong table, and both should fail the row. Dropping the comparison and
letting the thread readings stand alone would let a guest that failed its own round trips pass on the strength of a
different measurement in different children. What changes is that the row now says which of the two it was.

**It is not a race with the per-thread base.** The call is made in the `main` child, after that child has set `%fs`
to the thread pointer and run `DT_INIT` and `DT_INIT_ARRAY`, and the base is restored only after the call returns.
So a thread-local read inside the guest's start-up entry point reads the block the loader allocated. The new line
prints that base immediately before the call, so the log says it rather than leaving it to the code.

**What the Windows run printed, written after this entry.** The run happened after this entry was written, so the
paragraph above describes what was true at the time and this one records what came back. Probe job `147265673540` of
native-loader run `48003781845` printed, immediately before the call, `fs-gate: JNI_OnLoad: about to call it with %fs
base 0x20d03100008 set on this thread, so a thread-local read inside it reads the block the loader allocated`, and
then the value and the comparison. The base line is quoted in prose and not fenced: `0x20d03100008` is that thread's
`%fs` base and it changes on every run, so a fence around it would go red on the next attempt for a reason that has
nothing to do with any entry. What it proves is not the number but that the base was non-zero immediately before the
call, so a thread-local read inside the guest read the block the loader allocated.

The four lines below are stable: every character of them is a function of the tree and the input.
```probe-log
fs-gate: value: jni-returned 0x10006
fs-gate: JNI_OnLoad: entered and returned 65542 (0x10006) against JNI_VERSION_1_6 = 0x10006: the constant, so every step the guest checks passed
fs-gate: gate: 3 threads, 3 initial-exec reads and 3 general-dynamic reads, each returning the value the loader planted: ok
fs-gate: gate: JNI_OnLoad returned 0x10006, which is JNI_VERSION_1_6 0x10006: the harness reached the guest's own start-up entry point and the guest reported the version it supports
```

**The rule this run made explicit.** A fence may quote a line whose every character is a function of the tree and the
input, and may not quote one whose characters include an address, a duration, a count of a growing thing, or anything
else the machine supplies. This entry's `%fs` base is the address case, the count-in-a-fence problem is the count
case, and both fail the same way: the block goes red later for a reason that has nothing to do with the entry. A fence
on an instrument's own output is legitimate churn in the other direction: when the instrument's wording changes, the
fence is re-cut with a named correction, which is what entry 136 does for entry 116.

**What is not measured.** No Windows run of this row had happened when this entry was written: it compiled for
`x86_64-pc-windows-msvc` in the gate, the block arithmetic tests passed, and the guest was unchanged, but the first
execution was still ahead. That run has since happened and its output is quoted above. What is still not measured is
what entry 134 names: a guest thread other than the main one, and a call reached through a thunk rather than
directly.

**The boundary.** `spike/fsgate/src/gate.rs` and this entry. No change to the guest, the loader, the TLS
measurement or any other row.

## 136. A run's inputs and its record are named by the attempt, and the guard says which one it read (bundle A2j)

**The stale read that started this.** A2h's probe job failed once at the TLS gate, the repository agent re-ran that
one job, the probe job then went green, and `probe-guard` failed with a docs failure in entry 116 that does not
exist. The run had two artifacts called `native-loader-probe-log`, one per attempt, and `download-artifact@v4`
resolved the older one: the first attempt's upload, 14848 bytes, sha256 `2df587fc...`, against the re-run's 15696
bytes, sha256 `091035a5...`, as the run's own artifact list shows. Run over the re-run's log, entry 116's three blocks
are all present, so the guard was right about the bytes it held and wrong about which attempt's bytes they were. A red
that accuses an entry of a defect it does not have is worse than a red with no detail: it sends the next person to a
document that is correct.

**What this bundle does about it.** Every artifact this workflow passes between jobs now carries the attempt that
wrote it in its name (`tls-fixture-${{ github.run_attempt }}`, `measured-object-${{ github.run_attempt }}`,
`native-loader-probe-log-${{ github.run_attempt }}`), every job that reads one asks for that exact name, and every
such job prints the run id, the attempt and the digest of what it loaded through the new
`scripts/artifact-digest.sh`: one line per file and one digest over the sorted list, which is the number to compare
with the writing job's copy. A guard that reads the wrong attempt's artifact now either finds nothing under the name
it asked for, which fails loudly, or prints a digest that does not match the attempt it claims to be reading. Both
workflows also get a `concurrency` group on the ref with `cancel-in-progress`, so two pushes to one ref cannot race
and "the run" means one attempt at a time per ref.

**`tls-fixture`, and why it is masked today and not tomorrow.** The probe job measures objects the fixture job built,
so a stale read there is the worse of the two: every line the probe rows print would be about bytes this attempt did
not build. It is masked today only because the fixture objects are byte-stable, the same compiler and the same source
producing the same bytes, so a stale copy agrees with the fresh one and nothing shows. It stops being masked the first
time the fixture build changes between two attempts of one run, which is exactly what a re-run after a fixture change
does. With the attempt in the name and the digest printed, the probe job says which bytes it measured instead of
leaving that to be assumed from a name that was never unique.

**The audit of the other fences, and its answer.** A re-run is a warm run, and `Swatinem/rust-cache` survives
attempts, so a fence that quotes cargo's own output could move between attempts of one run. I read all 73 fenced
blocks in this file and searched every line for the shapes cargo prints while it builds: a line starting with
`Compiling`, `Finished`, `Running`, `Blocking`, `Downloaded`, `Downloading` or `Updating crates`, and any line
carrying `test result:`. None contains any of them, so no fence in this tree
depends on a cold compile and a warm re-run cannot change a quoted line through cargo. The only time-dependent lines
in any block are five occurrences of `child finished in 0.05 seconds`, all in entry 4, which is in no guard list and
is a runtime rather than a compile artifact. The answer is "none", and it is recorded as an answer rather than as an
absence.

**The rest of the single-attempt inventory.** `ci.yml` uploads three artifacts (`boot-dex-rebuilt`,
`linux-ui-sample`, `windows-evidence`) and downloads none: they are evidence for a person, nothing resolves them by
name, so a re-run cannot feed one into a job. `tls-spike.yml` has no artifact and no concurrency group, and it stays
as it is. The whole attempt-resolution surface was `native-loader.yml`'s three names, none of which carried the
attempt, and no workflow had a `concurrency` block or used `github.run_attempt` or `github.run_id` anywhere.

**The chain row now runs on Windows too, with its object named by the attempt.** Entry 133 ran the row in the fixture
job only and said why: a cross-job artifact has to be named by the attempt before it can be trusted. It is, so the
fixture job uploads `measured-object-${{ github.run_attempt }}` and the probe job downloads that exact name, prints
both artifacts' digests before it measures anything, and runs the row last of the probe rows so no step number an
entry already names changes.

**The wildcard declaration, and what it can no longer catch.** With the row in the probe job,
`scripts/probe-refusals.sh` asks about 36 of the object's imports, every name whose call can end the process in the
shim's hands. Declaring them one by one would be 36 lines that go stale as the shim grows, so the guard learned one
bulk form: `<example>:*=child`. It is a statement about the row rather than about a name, because the fact it encodes
is the row's, that every load it makes is in a child, and a per-object form would be worse: a second row that loaded
the same object inline would inherit `child` and hide exactly the failure the guard exists to catch. An exact
declaration still wins over the wildcard, so it cannot hide a name a row treats differently. What it can no longer
catch is a row that declares `*` and then calls one name inline: the guard reads declarations, not code, so that
failure is visible only in the row's own line, which prints the name, the host and the fact that the wildcard covered
it, and in the count it prints: `wildcard declaration chain:* covered 36 names`. That number is in this paragraph
rather than in a block, because it moves as the shim and the object do.

**What to do when that count moves on its own.** The wildcard covers whatever the object imports and the shim does not
provide, so the count changing between two runs in which no row changed means the import table or the shim moved, not
the row: read the two runs' `348 imports, 272 provided by the shim, 76 provided by nothing` lines first, since a
change there is the explanation, and if those are identical while the wildcard's count is not, then a name changed
which side of the line it sits on and the shim's own table is where to look. Either way the count is a pointer to a
question and not a pass or a fail, and no entry should be written that quotes it as a stable number. The guard also stopped assuming every row's
object sits in the fixture directory: a row that names an object unpacked elsewhere is read where it says it is, and a
path that exists in neither place still fails on the row's own line.

**A wording rule for citations.** A job URL points at the attempt that produced it, so an entry that quotes a run says
which attempt when the run has more than one. This entry's own numbers are from the artifact list of the run named
above, and it says so rather than citing a job id that would resolve to whichever attempt a reader happened to open.

**What this does not prove.** It does not prove the chain row passes on Windows: the next probe job is where that
gets measured, and if it goes red the finding is about the object or the host and is the next entry's subject. It
does not change what any row measures, and it does not touch the loader, the shim or the guest.

**The boundary.** `.github/workflows/native-loader.yml`, `.github/workflows/ci.yml`, `scripts/artifact-digest.sh`,
`scripts/probe-refusals.sh`, `crates/native/examples/probe_refusals.rs`, this entry, and the guard lists that name it.

**Entry 116's fence, re-cut, and which red this is.** `probe-guard` was red at the commit before this bundle because
entry 116's first block line no longer appears in any probe log: the line the run prints today is longer than the one
the entry quoted. The old line, verbatim:

```record
fs-gate: JNI_OnLoad: entered and returned 0x10006 (JNI_VERSION_1_6)
```

and the line the run prints, which the entry now carries:

```probe-log
fs-gate: JNI_OnLoad: entered and returned 65542 (0x10006) against JNI_VERSION_1_6 = 0x10006: the constant, so every step the guest checks passed
```

The reason is entry 135's change to the instrument, not a change in what the guest did: `spike/fsgate/src/gate.rs`
now prints the returned value in decimal and in hex, the constant it was compared against, and the guest's own name
for the value, because a check that fails without naming what it saw sends the next person to a reproduction. The
old line was correct when it was written and is not a lie about the guest; it is a quote of an instrument that has
since learned to say more.

**This red is not the stale-artifact red, though the two print the same line.** The A2h run's `probe-guard` failed
with a docs failure in entry 116 that did not exist, because it read the first attempt's `native-loader-probe-log`
after a re-run; this one failed because the entry's quote is of an older wording. The stale read is what this bundle
fixes; the wording is what this bundle re-cuts. Both produce "a line in entry 116 is missing from the log" and they
have nothing else in common, which is why the attempt is in the artifact name now: the next reader can tell which
attempt's bytes a guard read before asking which cause it was.

**The sweep's count line, and why a number moved without a name moving.** At `aabfdc5` the row printed `names whose
call ends the process: 75 in this table, over 18 rows of the probe job`; at the commit before this bundle it printed
67, with the row count unchanged. The table is `platform_names()` + `appdep_names()` + five variadic forwards +
`pthread_exit` + `__read_chk`, and the two name groups push every name twice, once bare and once as
`name@<bionic version>`. A2h dropped four application-dependency stand-ins (`ZSTD_trace_compress_begin`,
`ZSTD_trace_compress_end`, `ZSTD_trace_decompress_end`, `ZSTD_trace_decompress_begin`), so eight entries went with
them: 75 - 8 = 67, and nothing was missing. The defect was the wording, which called entries names. The row now prints
`67 entries for 37 names in this table, over 19 rows of the probe job` and, under it, `platform stand-ins 60 entries,
application-dependency stand-ins 0, variadic forwards 5, singletons 2`. Both numbers are counted in the code rather
than written down: the names are a set of base names with the version suffix stripped, and the split counts by the
reason each entry already carries. The 19 is not a second move: the chain row is the probe job's nineteenth step and
this bundle is what adds it.

**Entry 135's closing paragraph, corrected in place.** Its last paragraph said no Windows run had
happened and that the entry claimed nothing about what one would print. Both sentences stopped being true when the
run above executed the change, so the paragraph now reads in the past tense, points at the record above it, and
keeps the heading with what is still unmeasured: the two items entry 134 names, a guest thread other than the main
one and a call reached through a thunk rather than directly. The old text, verbatim:

```record
**What is not measured.** No Windows run of this row has happened since the change. It compiles for
`x86_64-pc-windows-msvc` in the gate, the block arithmetic tests pass, and the guest is unchanged, but the first
execution is the next probe job, and this entry claims nothing about what that run will print beyond the fact that
it will carry the value either way.
```

and the new text:

```record
**What is not measured.** No Windows run of this row had happened when this entry was written: it compiled for
`x86_64-pc-windows-msvc` in the gate, the block arithmetic tests passed, and the guest was unchanged, but the first
execution was still ahead. That run has since happened and its output is quoted above. What is still not measured is
what entry 134 names: a guest thread other than the main one, and a call reached through a thunk rather than
directly.
```

**Entry 135's fence, and where it is guarded.** The four lines it now fences are the probe job's, so 135 joins the
probe-log guard list in `.github/workflows/native-loader.yml` beside 104, 109, 116 and 117 rather than the gate's own
log list, which never produces them.

**The sweep ran before the object it reads existed.** `scripts/probe-refusals.sh` reads the chain row's object, which
is the pinned APK's own `libmain.so`, and it sat above `scripts/android-object.sh` in both lists, so the fixture job at
`1266fe8` printed `target/android-object/libmain.so could not be read`, skipped that row, and reported
`declarations never met: 1`. The row was right to fail and the message is what turned it into a diagnosis in one line,
so that message stays exactly as it is. The row moved below the fetch in `scripts/gate.sh` and in the fixture job
together, because `row-parity` compares the two orders one for one, and it is still ahead of nothing else that reads a
different object.

**What a cold run means now.** The local gate passed on a tree it had not tested. Deleting `target/bionic-maps` and
nothing else left `target/android-object` on disk from an earlier run, so the chain row read an object this run never
fetched and the gate went green on state from before the run. That is the same defect as a fence over a warm cache and
as a guard reading another attempt's artifact: something outside the run deciding what the run says. `scripts/gate.sh
--cold` now deletes every input a row downloads rather than builds, in one step, before the first row:
`target/bionic-maps`, `target/android-object`, `target/tools`, `target/editor-198.apk` and the four font files, and it
prints a line saying it did. The list lives in the script rather than in a brief, so the next cold run does not depend
on anyone remembering which directory mattered.

**The probe job's step numbers all moved by one.** The digest step sits above the probe rows, so every row's step
number in that job is one higher than it was, and a citation of the chain row or the TLS gate uses the new number.

## 137. The Windows bionic gap is 188 names, not 72 (bundle A2l)

**The number.** The probe job of native-loader run `48006872320` ran the chain row on Windows and bound 94 names
to each of its two traps: 188 names nothing provides. The same row prints 72 on Linux (entry 133). The
object imports 348 names on both hosts, so the shim provides 276 of them on Linux and 160 on Windows, and 116 names
that are implemented on one host are missing on the other. Entry 133's 72 is a correct Linux count and this is not a
correction of it: it is the same measurement on the host this milestone is actually about, and the gap is two and a
half times larger there.

**Where the 188 come from, group by group.** `crates/native/src/shim/refuse.rs` declares the Windows side of the
table in five groups, and each group says why the name is refused rather than forwarded. Intersecting those groups
with the object's own import table gives the names below, which is what the Windows trap table is made of. The counts
are the object's imports in each group, not the group sizes.

**This host's `long` is 4 bytes: 8 names.** `fseek`, `ftell`, `lround`, `lroundf`, `strtol`, `strtoul`, `wcstol`,
`wcstoul`. The object's `long` is Bionic's 8 bytes and the MSVC runtime returns 4, so a forward would leave the upper
half of the register carrying whatever was there before the call. The plan for this group cannot be a forward: it is
a shim function that widens the host's answer, which is a decision per name rather than a table entry.

**This host's `wchar_t` is 2 bytes: 32 names.** `btowc`, `iswalpha_l`, `iswblank_l`, `iswcntrl_l`, `iswdigit_l`,
`iswlower_l`, `iswprint_l`, `iswpunct_l`, `iswspace_l`, `iswupper_l`, `iswxdigit_l`, `mbrlen`, `mbrtowc`,
`mbsnrtowcs`, `mbsrtowcs`, `mbtowc`, `towlower_l`, `towupper_l`, `wcrtomb`, `wcscoll_l`, `wcslen`, `wcsnrtombs`,
`wcstod`, `wcstof`, `wcstol`, `wcstoll`, `wcstoul`, `wcstoull`, `wcsxfrm_l`, `wctob`, `wmemchr`, `wmemcmp`. The
object's `wchar_t` is 4 bytes, so a wide string passed to the host would be read at half its length. Same shape as
the first group: our own conversion, not a forward, and the cheapest honest answer is that the names the object
actually reaches get implemented and the rest stay refused with this measurement beside them.

**This host has no POSIX locale objects: 7 names.** `freelocale`, `newlocale`, `strcoll_l`, `strtoll_l`,
`strtoull_l`, `strxfrm_l`, `uselocale`. The MSVC runtime has no locale object, and a locale the shim invented would
be a Bionic-shaped object by another name, which is the thing this tree has consistently refused to do. The plan is
a minimal locale object owned by the shim, or these names stay refused and a caller that needs one fails by name.

**This host's C runtime has no such call: 70 names.** `__ctype_get_mb_cur_max`, `__open_2`, `__read_chk`, `basename`,
`chdir`, `clock_gettime`, `close`, `dirname`, `dlclose`, `dlerror`, `dlopen`, `dlsym`, `dup`, `eventfd`,
`eventfd_read`, `eventfd_write`, `execvp`, `fchmod`, `fchmodat`, `fdopen`, `fileno`, `fork`, `fseeko`, `fsync`,
`ftello`, `ftruncate`, `getcwd`, `geteuid`, `getpid`, `gettimeofday`, `if_nametoindex`, `inet_addr`, `inet_ntoa`,
`inet_ntop`, `inet_pton`, `inotify_add_watch`, `inotify_init1`, `link`, `memrchr`, `mkdir`, `mmap`, `mprotect`,
`munmap`, `nanosleep`, `pathconf`, `posix_memalign`, `pread`, `pwrite`, `raise`, `read`, `readlink`, `realpath`,
`sched_yield`, `sendfile`, `sincos`, `sincosf`, `strcasecmp`, `strdup`, `strerror_r`, `strncasecmp`, `strnlen`,
`symlink`, `sysconf`, `truncate`, `unlink`, `unlinkat`, `usleep`, `utimensat`, `waitpid`, `write`. This is the group
that decides how much of A2 is left for Windows, and it is not one decision: it is file and memory calls
(`open`-family, `read`, `write`, `close`, `mmap`, `mprotect`, `munmap`, `mkdir`, `unlink`), sockets (`inet_*`,
`if_nametoindex`), the dynamic loader (`dlopen`, `dlsym`, `dlclose`, `dlerror`), and process and time calls
(`fork`, `execvp`, `waitpid`, `getpid`, `clock_gettime`, `gettimeofday`, `nanosleep`, `sched_yield`). Each of those
maps onto a Win32 surface this shim would have to own: the file and memory group onto `CreateFile`/`ReadFile`/
`VirtualAlloc`/`MapViewOfFile`, the socket group onto winsock, `dl*` onto `LoadLibrary`/`GetProcAddress`, the clock
group onto `QueryPerformanceCounter` and `GetSystemTimePreciseAsFileTime`. None of them is a forward, so each is a
decision with its own measurement, which is what the rest of A2 has been.

**The time surface: 6 names.** `gmtime`, `gmtime_r`, `localtime`, `localtime_r`, `mktime`, `timegm`. Entry 101
answers these on a unix host by copying the host's answer into Bionic's `struct tm`; on Windows the runtime spells
them differently and no row here has measured that spelling, so they stay refused rather than guessed at. The plan is
the same struct copy with a Windows source.

**The five groups hold 123 of the object's imports, and the arithmetic says 116, and I am not going to smooth the
difference.** 8 + 32 + 7 + 70 + 6 is 123; the run's totals say 116 names differ between the hosts. Five names are
therefore resolved by a path this intersection does not model, and the candidates are a refused name that another
module also provides and a versioned spelling the loader folds. The row that settles it is the chain row printing,
on Windows, each name it traps together with the group it came from: then the 188 is not a total to be trusted but a
list to be read, and the difference is either explained or shown to be a defect. Until that row exists, 188 is the
number the run printed and 123 is the number the tree's own tables account for, and both are in this entry rather
than one of them being rounded into the other.

**The cost of A5 on Windows is this group, and a reader should not have to assemble that from the table above.**
The start-up path is `DolphinApplication.onCreate` → `DirectoryInitialization.start` → `NativeLibrary.Initialize`
and `GetGitRevision`, and `Initialize` sets up a user directory: it creates directories, opens and reads files, maps
memory and asks for the clock. The object imports `open`, `openat`, `fcntl`, `read`, `write`, `close`, `mmap`,
`munmap`, `mkdir`, `getcwd`, `clock_gettime` and `gettimeofday`, and every one of them sits in the 70-name group
above. So the acceptance path meets the Windows bionic gap on its first steps, the cost of A5 is that group rather
than a handful of names, and the trap will name the call that stops it. That is the answer to "how much of A2 is left
for Windows", and 188 is therefore the honest Windows figure: it stands between the load and the value.

**A new entry rather than an edit to 133.** 133's 72 is a correct count on the host it measured, and its claim is
scoped to that host. The Windows figure is a different fact about a different host, and folding it into 133 would
make a scoped claim read as a claim about both hosts.

**The instrument's child exited with `-1073740791` on Windows, and that is an encoding, not a finding.** The same
child exits with signal 6 on Linux. `-1073740791` is `0xC0000409`, the stack buffer overrun code, which is the
encoding difference entry 134 already covers; the two platform readings belong side by side rather than in two
places, and neither says anything the trap's own stderr line does not say better.

**What this does not prove.** It does not prove which of the 188 the start-up path reaches: that is the next row, and
its outcome is one of three lines, not a count. It does not change the loader, the shim's tables, or the Linux
figure. It does not decide the Windows plan for any group; it states that each group needs one.

**The boundary.** `docs/DECISIONS.md` and this entry. No code, no workflow, no table.

## 138. The trap set is printed as a list of groups, not a total (bundle A2m)

**What the row printed before this bundle.** On Linux a single line gave the size of the trap set in names, which was
72 on the run this bundle was cut on and is 71 since `syscall` left the refused set (entry 146). The exact text of the
line as it stood is in the commit that added entry 145, `39eef33bdef81207ac9ef11ac842265fccac8c7e`. It was a fenced
block here until entry 146 and is prose now, because a block that quotes a past log is not a fence on the current log
and cannot be kept as one. On Windows the row printed the same set split in two, 94 names bound to each of the two traps: a total, and then a search that
ends by naming one name. A reader who
wanted to know what the 188 were had to reconstruct them from the shim's tables by hand, and a trap that ends the
start-up run by naming `open` said nothing about which of five different reasons put `open` there.

**What it prints now.** The row looks every name in the trap set up in the shim's own refusal table and prints the
set as groups, one line each, with the names in it:

```
the trap set by group: 9 groups
  Bionic's abort-message API: 1 names: ["android_set_abort_message@LIBC"]
  a formatting language and a timezone database: 2 names: ["strftime@LIBC", "strftime_l@LIBC"]
  long double: 3 names: ["strtold@LIBC", "wcstold@LIBC", "strtold_l@LIBC"]
  the process's own exit: 1 names: ["exit@LIBC"]
```

Those are four of the nine lines, whole and in the order the row prints them, taken from the gate run this bundle
was cut on; the other five are longer because their groups are larger (`a struct the caller allocates and then reads`
holds 25 names, `the host's socket subsystem` 14) and the run's log carries them in the same form. Nothing above is an
abridgement of a line the row printed: an abridged line reads as verbatim and is not, which is what entries 84, 86, 93
and 97 were each about, so the block quotes whole lines and says how many of the nine it is showing.

and the conclusion names the group of the first name the start-up code reaches. A name no refusal group accounts for
is printed under `not in any refusal group` rather than dropped, so the list is the whole set and not the part that
has a reason. Nothing about the trap, the bisection or the conclusion changed: this is the same measurement with its
input made readable.

**Why it matters more on Windows than here.** The same set on a Windows host is five groups of different work
(entry 137): a widening shim for `long`, an own conversion for `wchar_t`, a locale object, seventy names that map
onto Win32 surfaces, and the time surface. A start-up run that stops there now says which of the five it stopped in,
which is the difference between "the gap" and "this piece of the gap".

**What the Windows run has to print for this row to count as settling the five, written before the run.** Three
things, and none of them is "the list appears":
1. The group lines must sum to the trap set's own total, which the row prints on the line above them. If they do not,
   names are being dropped or double-counted and the list is not the set, whatever else it shows.
2. Every name must appear under one of the five Windows groups or under `not in any refusal group`. A name in the
   latter is a name nothing provides that no refusal group explains: that is a hole in the tables and a defect
   whatever the totals say, and the name is the finding.
3. The comparison that settles 123 against 116 is name by name between the two hosts' group lists: the names the
   Windows five groups hold that the Linux run provides are the gap. If that yields 116, my intersection
   over-counted five names that the Windows loader resolves by another path and entry 137's arithmetic stands; if it
   yields 123, the 160-provided figure is off by five and the totals are what is wrong. Either answer is a settled
   question; a list that does not permit the comparison is not.

**What it does not settle.** It does not settle the five itself, because this run is a Linux host and the Windows
list comes from the probe job. And it does not assert any count of groups or names: those move with the host and with
the shim's tables, which is the reason this row prints names at all.

**The boundary.** `crates/native/examples/chain.rs`, the two guard lists that now name this entry
(`scripts/gate.sh` and `.github/workflows/native-loader.yml`), and this entry. No change to the trap, the loader, the
shim's tables or any other row. The guard lists change because a fenced block nothing checks is a block that drifts
from its row the way entry 116's did: entry 138's block is now named by both jobs that print the lines in it.

## 140. The guard read 18 of the file's 36 fenced entries, and the census that found the rest (bundle A2n)

**What this bundle is.** A census of every fence in this file, the repair of every block that no longer reproduces,
a rule for what a fence may quote, and three instruments: a coverage row that fails when an entry carries a fence no
guard list names, a `record` kind for a quote of this file itself, and a lint for a printed line written inline in a
paragraph where no guard reads it.

**The census, before this bundle.** entries: 136, carrying a fence: 36, named for the fixture job: 18, for the probe
job: 5, in neither: 13. The thirteen are entries 93, 94, 95, 96, 97, 98, 99, 100, 101, 102, 103, 106 and 136, and
between them they carried 47 blocks. Twelve of the thirteen failed the log this bundle was cut on; entry 100 passed
and needed only to be named. Twenty-five blocks failed.

**Why thirteen.** The guard reads the entries it is handed, and both jobs hand it an explicit `--entry` list, so its
"newest entry by default" path never runs in either place. Each of those entries was checked on the day it was the
newest entry and never again, which is the shape of the failure the guard exists to prevent: green did not mean the
file was checked, it meant the listed part of it was.

**The rule, and its second clause.** A fenced block quotes only lines the evidence its fence names still contains.
A number that moves as the tree grows cannot be fenced even though the row did print it, because the only log anyone
can check against is the current one and the run that printed the old number expires with the artifact. So a moved
count becomes prose that names the commit: at the commit this entry was cut on, the row printed it, and here is what
it printed. The five census blocks in entries 93 to 97 are that form now.

**The repairs, by kind, and nothing else was touched.**

- **Count moved, 10 blocks** (the five census blocks in entries 93 to 97, and 99, 101, 102, 103 and 106): the fence
  is gone, every line that moved is quoted whole and unchanged in prose, and the sentence says which commit it
  describes. A count that grows with the tree cannot be a block even though the row printed it, because the next
  bundle moves it again: the row-parity block in entry 106 was green when this bundle started and red within it.
- **The row's wording changed, 2 blocks** (97's `gp_offset` table, and 98's row, which is now `windows-build`): the
  block quotes the line the row prints today, whole and unreworded, and a sentence under it says the row changed.
- **A refusal message and the child transcript around it, 6 blocks** (93, 94 twice, 95, 96, 97): `record`. The
  message a loader printed before the shim answered those names is not a line any run prints now, and it is exactly
  what those entries are about.
- **The wall's group, 3 blocks** (95, 96, 97): `record`, beside the prose line for the `the load stops at` sentence,
  which is a moved count and takes the prose form.
- **The probe job's JNI line, 1 block** (136): `probe-log`, because the probe job prints it and that guard can read it.
- **The old and new text of a correction, 3 blocks** (136): `record`. A correction needs its old text verbatim, and
  that text is in this file's history and nowhere else.

That is 25. No block was reworded to make it pass: the seven that changed quote a line a run printed, and the other
eighteen kept their text and changed only what checks them.

**The record kind.** `record <sha>` is checked against `git show <sha>:docs/DECISIONS.md` and a sha that does not
resolve fails the row. `record` with no sha asks the repository's own history whether the line was ever in this file
(`git log -S`), which is the same question without a value typed by hand. The twelve record blocks here use the bare
form, and that is a limit of where this bundle was cut rather than a preference: the repository is private to the
machine that pushes it, so there is no clone here and no way to resolve a sha, and a sha typed into a fence from
memory is the class of error entries 105, 116 and 137 are each about. The sha form is implemented and stronger; when
the commits are at hand the fences can be pinned one line at a time.

**Where the check runs, and what a skip looks like.** CI has the repository, so a missing repository there, or a sha
that does not resolve, fails the step. This tree has none, so the local row prints how many record quotes it did not
check and why, on every run. The command is the same in both places, which is what `scripts/row-parity.py` compares;
the difference is the environment, not a flag, because a flag would have made the two rows different commands.

**The lint, and the gap it leaves.** A printed line written inline in a paragraph is read by no guard, and entry 137
carried one: it quoted the Windows trap split with a word missing, in backticks, in a sentence. The lint fails on the
one shape that is unambiguously a printed line outside a fence, a span that contains a space and is a whole line of
the log, and prints the counts of the shapes it does not fail on. It does not catch an abridged or altered copy, and
entry 137's phrase was exactly that: the row printed `run 1: 94 names bound to trap a, 94 to trap b` and the entry
had dropped `run 1:` and `bound`. What catches that class is the rule applied by a reader, so the rule is written
here and the row's counts are printed beside it: a backticked span inline is a name, a path or a member, and a line
that was printed belongs in a fence where the block guard reads it.

**Entry 137's sentence, corrected.** It said the probe job "printed" the phrase and then quoted it. The new text says
what the run did without pretending to quote it: the probe job of native-loader run `48006872320` ran the chain row
on Windows and bound 94 names to each of its two traps, 188 names nothing provides. The old text is the second line
of the record fence below.

**Entry 138's inline quote.** Its own sentence quoted the Linux line inline; that line is one the row prints today,
so it is a fenced block in that entry now and the fixture guard checks it. The Windows half of the sentence is prose.

**Three more inline quotes, found by the lint.** Two `focus:` lines and one `tls_read()` line were quoted inline in
entries 122 and 126; each is prose now, saying what the row printed without reproducing the line.

**What is not measured here.** The twelve record quotes are checked only in CI: this tree has no repository, and the
local row prints the count it skipped. No probe job has run since this bundle, so the two blocks newly named for the
probe guard, entries 107 and 136, are named on the strength of the run that wrote them and the guard will be the
first thing to say otherwise. And the abridged-copy class has no mechanical check at all; the lint's counts are the
closest thing to one.

**The boundary.** `docs/DECISIONS.md`, `scripts/entry-blocks.py`, `scripts/entry-fence-coverage.py`,
`scripts/inline-quote-lint.py`, `scripts/gate.sh` and `.github/workflows/native-loader.yml`. No row changed what it
measures; three rows were added and one row's list was widened.

**The old lines, verbatim, of the seven blocks that moved out of a fence or changed inside one:**

```record
gp_offset per entry: snprintf 24 (three named), printf 8 (one), __android_log_print 24 (three)
windows-check: rustup target list --installed has x86_64-pc-windows-msvc
syntax: 25 shell scripts and 11 python scripts under scripts/, all parse
the gap adds up: 72 grouped + 0 unmapped = 72 refused; 242 implemented + 30 platform stand-ins + 4 app-dependency stand-ins + 72 refused = 348 imports
probe-refusals: 12 steps read from .github/workflows/native-loader.yml, 15 objects
rows checked: 15, names met: 7, declared: 7, undeclared: 0, declarations never met: 0
row parity: 15 example rows in scripts/gate.sh, 15 in the fixture job of .github/workflows/native-loader.yml, the same commands in the same order
```

**And the two inline quotes, verbatim, before they became prose:**

```record
`94 names to trap a, 94 to trap b`: 188 names nothing provides. The same row prints 72 on Linux (entry 133). The
`94 names to trap a, 94 to trap b` on Windows: a total, and then a search that ends by naming one name. A reader who
```

## 141. Four blocks held this host's values: three went red on the runner, and the fourth was one image from it (bundle A2n2)

**What went red.** The fixture job ran A2n's widened log guard for the first time and failed on three blocks,
every one of them repaired or added by that bundle: the loader's span in entry 93, the fixture objects'
compiler and sizes in the same entry, and the format-spec measurements in entry 97. Each held a value this
host produced. The guard did what it was built to do and the blocks were the defect, so the repair is in the
blocks and not in the guard.

**The rule, with the piece that was missing.** A fenced line has to be a line the run that reads it prints. In
the gate that is this machine's log; in the fixture job it is the runner's log, and the runner's log is not
mine to produce. So a line carrying a version, a byte count, a host-resolved path, or a value this host
measures cannot be fenced for that job at all: it becomes prose, with the value and the host named. The three
that went red are only the ones that happened to differ on this image. A block that matches today is one
image away from the same red, which is why the audit below went looking for the rest instead of stopping at
the three.

**What the three measured, on both hosts.** The loader's span for the same source is 16384 bytes over four
pages on the runner against 20480 bytes over five here; the span is the object's own segment layout, so it
moves with the compiler that lays the object out, and entry 83 already records the same pair for another
fixture. The compiler: `/usr/bin/cc cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0` built the two fixture objects
here, to 13856 bytes and 13896 bytes, and the runner's `/usr/bin/cc cc (Ubuntu 15.2.0-16ubuntu1) 15.2.0`
builds the same two sources to different sizes. This entry does not print the runner's sizes: the line that
carries them is in a log I do not have, and a number typed from someone's summary is the defect entries 105,
116 and 137 are each about.

**`%w8d` is the finding, not the noise.** On the runner, `%w8d` with 42 returned 2 and printed `42`; on the
host this entry was cut on it returned 4 and printed `%w8d`. That is not a rounding difference. The older C
runtime treats the spec as invalid and echoes it; the newer one consumes it and prints the value, which is
what Bionic does with it. So entry 97's sentence characterising what this host does with `%w8d` is true of one
C runtime and false of another, and it is now prose that says whose answer it is. Both versions named as far
as the two logs go: `cc (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0` with glibc 2.35 here (`ldd --version` on this
host), and `cc (Ubuntu 15.2.0-16ubuntu1) 15.2.0` on the runner. The runner's C runtime version is not in any
line either log prints, so this entry names the compiler there rather than inventing a version number. The
stronger finding is the one the block was for: it is not that Bionic and the host disagree, it is that the
host disagrees with itself across versions, and a claim of the form "this host does X" is a claim about a
version.

**The audit, and where the line is.** Every fenced block in the thirty entries the log row names was scanned
for a version, a path, a byte count, or the phrase "this host": 105 lines in 16 entries out of 60 blocks.
Most of that is not the hazard. Bionic's own header paths and tag (`bits/pthread_types.h`,
`android-14.0.0_r1`), a `target/` path that is the same relative path on both hosts, and a sentence that says
"this host" without measuring anything are all fixed by the tree and cannot move with the image. The blocks
that can move are four, in two entries, and all four are prose now: the two in entry 93, and in entry 97 the
format-spec measurements and the long-line fingerprint, whose two digests are this host's C runtime formatting
the fixture's own text and move together, leaving the row green while the numbers change. Six blocks in five
entries carry a size or a digest of data the tree pins and stay fenced: the APK and `libmain.so` in entry 110,
the eight map files in entry 128, the made case's 20 bytes in entry 130, and the two sentences in entries 100
and 101 that say "this host" without a measured value. Those numbers are pinned by the sha256 the row compares,
so a divergence there is the row failing, not the host changing, and fencing them is what makes that check
work.

**Three step names, not two.** The record step's name omitted `--entry 140`, the log step's name still named
seven entries where its command names thirty, and the probe-log step's name named four where its command names
seven. All three now name the row the entries come from instead of listing them, so a name cannot drift away
from its command again: a name that disagrees with its command is the same defect as a check that does not say
what it read.

**What the guard prints for entry 138.** A2n added a block to entry 138, and the guard now counts two log
blocks there where A2m counted one. That is the repair working, not a regression, and it is written here so a
reader does not have to notice it from the per-entry counts.

**The boundary.** `docs/DECISIONS.md` and `.github/workflows/native-loader.yml`. No source, no row, no guard
script, and no change to what any row measures: the four blocks now say the same things in prose, naming the
host each value came from.

## 142. A fenced value is safe only when the tree determines it, and a `record` fence is never checked against a machine (bundle A2n3)

**What A2n2's run caught, and what it could not.** The fixture job came back red on entry 93's child wait status,
`unix_wait_status(6)` on the host that cut it and 134 on the runner. That is not a second status: `134 & 0x7f` is
6, SIGABRT, and `134 & 0x80` is the WCOREDUMP bit, set because the runner's kernel wrote a core for the child and
this host's did not, an rlimit and `core_pattern` difference and not the tree's. The child died the same way on
both machines. It is also the fourth shape in a row that the first rule's list did not have, which is the reason
the rule below is written as a question.

**The rule, as the question and not the list.** A fenced value is safe only when the tree or the input determines
it. Anything the host's kernel, C runtime or toolchain produces while the row runs cannot be fenced, and the ways
that happens are open-ended: A2n2 caught the compiler, the object sizes and the mapping span, and the first run
after it caught the kernel's wait status. A list of categories would have missed that one too, and did. So the rule
is the question: could this line differ on a different machine running the same tree? If the answer is not
provably no, it is prose, with the value and the host that produced it named.

**A `record` fence is checked against history and never against a machine, which is the same lesson one level
down.** `scripts/entry-blocks.py` picks a block by its fence's info string, so a `record` block is compared with
the repository's history and a `log` block with the fixture job's log; nothing compares a `record` block with a
machine. That is a measurement of the row and not a reading of its script: on `3883da9`'s own run the record row
checked all fourteen of this file's record quotes, reported none with a line not in the record and none it could
not check, which is what the row prints when it can resolve every quote against the history it fetches with
`fetch-depth: 0`. Five lines of the form `child finished in 0.05 seconds` sat in `record` blocks, in entries 94 (one for
each child), 95, 96 and 97 — and those four entries are in the record guard list of `scripts/gate.sh` and of the
workflow, so the coverage was there and the comparison was against the wrong thing. A host value can never
contradict a history it was written into. That is why none of the five was ever red or could be. They are prose
now because the entry asserts a number a machine decided, not because a guard caught them. The one line in that
class that could go red, entry 93's wait status, sat in a bare fence, which is `log`, and it did.

**The timing lines move between runs on one machine, which is the measurement behind the rule.** The chain row
printed `child finished in 0.10 seconds` at A2i (run `48003781845`, job `147264968970`, line 2078), `0.05` at A2m
(run `48009667867`, job `147284272668`, line 2127) and `0.10` again at A2n2 (run `48011897563`, job `147291572530`,
line 2133), with no change to that row between them: A2n and A2n2 touch the docs and the workflow. Same row, same
image, no code change, two different values, so a duration is not merely at risk of differing across machines, it
differs across runs on one.

The five start-up children's lines have printed `0.05` in every log so far, and that is not evidence they cannot
move. Their case is analytic and needs no sample: the line is a wall-clock duration formatted to two decimals, so a
slower or a faster machine prints something else, and identical runs on one image say nothing about the next. A
reader who notices that 0.05 has never moved in those rows and proposes fencing it back is making the mistake this
rule exists to stop: repetition on one machine is not determination by the tree or the input, and a duration fails
the question on the first ask.

**What the two guard failures were, and only one of them was a host value.** Entry 93's wait status was the
host's, above. Entry 107's block quoted the refusal-status row's Windows pair in a rendering the row no longer
prints: run #23 at `3ac8f7e` printed `status ExitStatus(ExitStatus(3221226505)), exit code -1073740791, raw
0xC0000409 = 3221226505`, and entry 108's split of the ending from the platform's raw value changed the row's
wording afterwards, so the block was a stale quote and not a host measurement. The fence now carries what the row
prints now, the run #23 rendering is prose with the run named, and the paragraph after the block that explains
the doubled `ExitStatus(...)` still explains it, because that rendering is now the prose above the fence. A
coverage repair found a stale quote; the guard is not only a detector of host values, and a bundle that fixes
only the values it can see would leave this one red forever.

**A `record` block may hold a one-run value, and this is the whole of the exception.** The distinction is what a
block claims. A `log` fence says this line is what the run prints now, so a host value in it is a false claim. A
`record` fence says this is what the stored record held, and an ASLR address inside a faithful quote is a true
statement about one run. So: a `record` block may hold a one-run value only when the block is a verbatim quote of
a stored artifact and the prose beside it names, specifically, which values in it are the machine's and says
they are not reproducible. Entry 94's quote is the case: its two `DT_INIT_ARRAY` addresses are the loader's under
ASLR and differ on every run, its mapping span is the host's, and the prose beside it now says so. A block being
used to say what the tree does is the wrong kind and is prose, which is what happened to the five timing lines
and to entry 93's wait status.

**Entry 136's audit paragraph names the wrong entry, and its guard-list claim is false the other way.** Entry 136
says the only time-dependent lines in any block are five occurrences of `child finished in 0.05 seconds`, all in
entry 4, which is in no guard list. Entry 134 carries no such sentence; I checked both. Both halves of 136's are
wrong: entry 4 holds none of them, the five were in entries 94, 95, 96 and 97, and those entries are in the record
guard list of `scripts/gate.sh` and of the workflow. The log row never looks at them, and reading that row's silence
as absence is how the entry came to name an entry it had not read. The paragraph is left as it stands and this is
its correction: after this bundle the count it names is zero, so its conclusion holds for the first time even
though its evidence never did.

**Entry 141's rule paragraph, corrected in place, and why.** At the parent's order, the rule in entry 141 no
longer states a list of shapes. It read that a line carrying `a version, a byte count, a host-resolved path, or a
value this host measures` cannot be fenced; it now states the test the list was a proxy for, a number being safe
when it is a function of the tree and the input and unsafe when the host measures it, because the checking run is
a different machine from the one that produced it. The literal list would un-fence a digest the row itself
compares and the byte count of an object the tree pins, which is how entry 110's APK, entry 128's map files and
entry 130's made case would lose the check that makes them worth quoting. Nothing else in entry 141 changed.

**The boundary.** `docs/DECISIONS.md`. No source, no row, no guard script, no workflow: every change here is a
block becoming prose, and the same facts are stated with the host that produced each value named beside it.
## 143. `java.lang.Thread` was absent, and the class that replaces it runs its Runnable inline (bundle A2o)

**The finding, on its own line.** This tree had no `java.lang.Thread`. Not a Thread that did nothing and not a
thread model unimplemented behind a class that was there: the class itself was not there. `tests/java-lib/src/java/lang/`
held `CharSequence`, `Comparable`, `Enum`, `Iterable` and `Runnable`, and `crates/vm` registers no `java/lang/Thread`
builtin, so the VM has no threads at all and no class for an app to name. An app that writes `new Thread(r).start()`
therefore failed where the class is first resolved, which is a different failure from a thread that starts and does
nothing, and it is the failure Dolphin's start-up path meets before its first native call: `DirectoryInitialization.start`
starts a Thread, and only that Runnable reaches `NativeLibrary.SetUserDirectory`.

**The choice, and it is a choice.** `start()` runs the Runnable on the calling thread and prints one line saying so,
naming the Runnable's class: `thread: <class> ran inline on the calling thread, not on a thread of its own
(single-thread model, docs/DECISIONS.md entry 143)`. The alternative was to leave the class absent and let the start-up
row report the resolution failure, which measures nothing beyond the absence. This way the row measures how far the
app's own start-up code gets under a model the tree can actually run, and every use of the class says in the log what
ran inline, so a later reader is not left to infer it from the absence of a thread.

**A Runnable that throws, which is the decision this entry exists to make.** The throwable goes up the caller's stack,
out of `start()`. On a device it would go to the thread's uncaught-exception handler and the caller would carry on, so
this is a real difference in shape, and it is forced rather than chosen: this VM has no exception handling at all, no
`athrow` and no exception table, so a `try`/`catch` in this class would not run, and neither would a `finally` to reset
a flag. Capturing the throwable and printing it with the Runnable's class named would be the closer analogue of the
device's shape, and it is not available. What the row has to do about it, and does: a throw cannot be mistaken for the
outcome that says the start-up code reached `SetUserDirectory` and returned, because that call does not return; the
row prints the throw as the outcome that says the run ended at a name it can print, which is what the run did. The
four outcomes hold because the one a throw could impersonate is the one it cannot reach.

**The limit, not just the choice.** A Runnable that blocks waiting for another thread to make progress deadlocks:
`start()` does not return until the work it started has returned, and there is no other thread to make that progress.
The class of code this rules out is specific: a producer and a consumer handing work to each other through a queue, a
Runnable that waits on a latch a second Runnable counts down, a worker that waits for the main `Looper` to post to it.
None of those can run under this model, and a row that hangs on one is measuring the model, not the app.
`Looper#getThread` continues to throw `UnsupportedOperationException`, so code that asks which thread it is on is told
that threads are not implemented, rather than handed the caller's thread and quietly given a wrong answer.

**What the class is not.** It is not a Thread, and this entry does not describe it as one: `isAlive()` answers false
always, because a flag would be left stuck at true by a throw with no `finally` to reset it and false is the only answer
that cannot mislead; `join()` returns immediately, which is true, since the work it would wait for has already returned;
a second `start()` runs the work again rather than throwing, because `IllegalThreadStateException` is not in the tree;
and `getName()` defaults to `main` rather than to a thread number that would imply a sequence of threads.
`currentThread()`, `sleep`, `interrupt` and the monitor surface are not in the class at all: a name that is absent
fails where it is resolved, which is a finding a row can print, while a name that is present and wrong is not.

**`Executors.newFixedThreadPool` gets the same disclosure.** androidx's `ArchTaskExecutor` reaches it through
`LiveData#postValue`, so an app posting from a Runnable it thinks is a worker would otherwise look like it had a pool.
It returns the same inline executor entry 35 chose for `newSingleThreadExecutor` and prints
`executors: newFixedThreadPool(<n>) returned an inline executor: each task runs on the calling thread (single-thread
model, docs/DECISIONS.md entry 143)`, whatever count it was asked for: the count is not honoured, and the line says so.

**Where the claim it supports is written down.** The A5 acceptance sentence in `docs/PLAN-M6.md` now says the run
happens under a single-thread model, where `Thread.start` runs its Runnable inline. The value still reaches Java, which
is what A5 asks for; what the sentence no longer implies is a thread.

**What it does not do.** It does not make threading work and it does not measure a thread model. A real
`java.lang.Thread` on top of host threads, with `Looper` bound to one of them, is a separate decision with its own row,
and nothing here shortens it.

**Why the boot dex's size and digest can be quoted at all.** They are reproducible under the toolchain the build
pins, and that is a narrower claim than it sounds. `scripts/build-boot-dex.sh` fixes R8 at 8.3.37 and checks the
jar against a sha256 before it uses it, reads the JDK's major version and refuses `--check` under anything but 11,
and `--check` rebuilds into a temporary directory and compares the result with the committed hex byte for byte,
`cmp -s`, not by size. That check is a row in `scripts/gate.sh` and a step in `ci.yml` on Temurin 11, and it has
been green on the runner for every bundle since the dex was last rebuilt, so the bytes this host produced are the
bytes the runner produces: a byte comparison on two hosts, which is more than most of the fences in this file have
behind them. What it is not is a function of the tree alone. A different javac moves the bytes, which the script
says in as many words, so a digest here is a statement about the tree plus JDK 11 and R8 8.3.37. A reader who is
about to fence one should know that first, because the first JDK bump would turn the fence red and the diagnosis
would read like a host value when it is a toolchain value.

**The boundary.** `tests/java-lib/src/java/lang/Thread.java`, `tests/java-lib/src/java/util/concurrent/Executors.java`,
the rebuilt `crates/vm/boot/classes.dex.hex` (a class added to the boot dex changes it), the A5 sentence in
`docs/PLAN-M6.md`, and this entry. No change to the loader, the shim's tables, `Looper`, `Handler` or any row.

## 144. A5 measures the JNI route, and the Activity path is rejected as its instrument (bundle A2p)

**The finding, on its own line.** The Dolphin probe stopped before any app logic. `run-activity` on
`Lorg/dolphinemu/dolphinemu/ui/main/MainActivity;` with the pinned APK's `classes.dex` exited 1 with one line,
`vm error: unresolved class Ljava/util/concurrent/atomic/AtomicReference;`, and printed no `thread:` line at all: the
count is zero, not an inference from a missing summary. The same run with `--trace` puts the resolution inside the
Activity's own constructor chain, `MainActivity.<init>`, then `AppCompatActivity.<init>`, `FragmentActivity.<init>`,
both `ComponentActivity.<init>`, `LifecycleRegistry.<init>`, `Lifecycle.<init>`, and last
`androidx/lifecycle/AtomicReference.<init>(Ljava/lang/Object;)V`, which fills its one instance field `base`, of type
`Ljava/util/concurrent/atomic/AtomicReference;`. The app class is not the gap: `androidx/lifecycle/AtomicReference`
extends `Object`, and the class that is missing is the platform's.

**The size of the gap, measured from two start classes.** From `MainActivity`: 734 classes that neither app dex nor the
boot dex defines, by first path segment `android` 447, `java` 245, `javax` 19, `androidx.window` 12, `org` 10
(bouncycastle, conscrypt, openjsse, xmlpull) and `sun` 1; the largest single packages are `android/view` 71,
`android/widget` 48, `java/lang` 46, `android/graphics` 42 and `java/util` 39. From `DirectoryInitialization` alone:
622, barely smaller because that class is reached from Activities and pulls their UI graph in with it. The method is a
reader over `classes.dex`, `classes2.dex` and the boot dex that collects every type, method and field reference in
every body, walks class by class from the start class and expands only classes the app defines, counting a reference
only when no dex defines the class; the app defines 5,554 classes and 4,751 of them are reachable from `MainActivity`,
and every name in the 734 was checked to be a descriptor string that occurs in an app dex, so none is a parser
artifact.

**Both directions of the error, because the number is used as a reason.** It is an upper bound because the VM resolves
lazily: okhttp, bouncycastle and conscrypt sit on network and TLS paths this run never reaches, and `androidx.window.*`
is the platform extension surface the app references and does not bundle. It is low by an unknown amount because 239
method bodies in 117 classes could not be walked by the reader and references from them are missing entirely, array
types were normalised to their element class, primitives were skipped, and interfaces count as classes. A reader who
takes 734 as the total needs both halves.

**Why that rejects the Activity as A5's instrument.** 447 `android.*` and 245 `java.*` is the M3/M4 surface, and 622
from `DirectoryInitialization` alone says the Thread path is not reachable before the platform is. The Activity is
therefore not a probe that happens to be blocked but the wrong instrument, and walking the tail would be a stage of its
own.

**What A5 measures instead, and it has to be green on both hosts.** One real released APK, pinned by sha256 as M5 pins
its APK, whose x86_64 native code produces a value Java cannot fake: `libmain.so` exports 280 `Java_*` entry points
plus `JNI_OnLoad`, and the app's `NativeLibrary` declares 45 name-based native methods, so no `RegisterNatives` is
needed. The primary value is `GetGitRevision()Ljava/lang/String;`, and the assertion is on `2603a-dirty` rather than on
`2603a`: the object carries `Dolphin 2603a-dirty`, `2603a-dirty` and `Dolphin/2603a-dirty`, `2603a-dirty` occurs zero
times in `classes.dex` and zero in `classes2.dex`, and the bare `2603a` occurs once in `classes.dex`, so a row
asserting the version name would be asserting something Java can produce while the `-dirty` build string exists only
inside the binary. The second value is the `SetUserDirectory` then `GetUserDirectory` round trip, because
`SetUserDirectory` is the call the app's own Runnable makes and the path that comes back is the library's own stored
state. A Linux-only pass does not close it.

**What a green A5 does not establish, in as many words.** Not that the app starts, not that its Activity runs, not that
the Thread path is reachable, and not that any of the 734 is satisfied. A green A5 says one thing: the pinned APK's
x86_64 code ran on this host and returned a value that exists only inside it.

**The boundary.** `docs/DECISIONS.md`. No source, no row, no guard list, no workflow, and nothing about entry 143,
whose evidence is its own row outcomes and does not depend on Dolphin.

## 145. Entry 144 assigned the property to the wrong method: `GetGitRevision` returns a git hash, and `GetVersionString` returns `Dolphin 2603a-dirty` (bundle A2p2)

**What entry 144 got wrong, and where.** The paragraph headed "What A5 measures instead" in entry 144 says "The primary
value is `GetGitRevision()Ljava/lang/String;`, and the assertion is on `2603a-dirty`". That sentence is wrong. The
method name was taken from its symbol name, an inference that was labelled as one when it was made and was then written
into the entry as a fact. Entry 144 stays as it is in the record, and this entry is the correction. Everything else in
144 stands: the 734 and 622 figures, the rejection of the Activity as A5's instrument, the sentence that says what a
green A5 does not establish, and the three strings the object carries.

**The measurement that shows it.** A working-tree harness, run on linux x86_64 against the pinned `libmain.so`, called
both entry points through a JNI environment the harness owns, with the one name the first call reached (`syscall`,
number 186) answered by a harness-local stub. `GetVersionString` returned `Dolphin 2603a-dirty`. `GetGitRevision`
returned `5e7cc91d8c9a43ca189b288937f65c9763af9c22`, a 40-character git hash. Both strings are functions of the pinned
object and the entry point, so they are stated here as values; they are not printed by any row in this tree yet.

**The counts, which anyone can reproduce.** Each is the number of occurrences of the string, counted with
`grep -a -o -F STRING FILE | wc -l`, in `libmain.so` extracted by `scripts/android-object.sh`, and in `classes.dex` and
`classes2.dex` extracted from the pinned APK with `unzip -p`. `Dolphin 2603a-dirty`: 1 in `libmain.so`, 0 in
`classes.dex`, 0 in `classes2.dex`. `2603a-dirty`: 3 in `libmain.so`, 0 and 0. The hash `5e7cc91d...9af22` (the 40
characters above): 1 in `libmain.so`, **1 in `classes.dex`**, 0 in `classes2.dex`.

**The corrected assignment.** The property "a value Java cannot produce" belongs to `GetVersionString`, whose result
occurs in the object and in neither dex. `GetGitRevision` cannot carry it: its value occurs once in `classes.dex`, so
the Java side already holds it, and a row asserting it would be asserting something Java can produce. The harness will
assert on `GetVersionString` and will print `GetGitRevision`'s value and its three counts as a second line of
evidence, not as the property. The row will not contain either string as a constant: the value is whatever the object
returns, and the check is that it is non-empty, occurs in the object and occurs in neither dex.

**The second value comes out of A5.** Entry 144 names the `SetUserDirectory` then `GetUserDirectory` round trip as
A5's second value. It is removed, because `SetUserDirectory` is not a setter: it creates the directory. In the same
harness run, with every other name nothing provides answered by returning zero, the call reached `syscall` 186 again,
then `stat` from module offset `0xdaa449`, which `readelf --dyn-syms` places inside
`std::__ndk1::__fs::filesystem::__create_directories`, then `stat` again from `0xdac207`, inside
`std::__ndk1::__fs::filesystem::__status`. That is libc++'s `std::filesystem` and the filesystem surface with Windows
semantics that follows it. It is not free, and A5 does not need it. The round trip stays a named probe that is not
started, with those two offsets as the evidence that it is not small. The offsets are positions in the pinned object
and `objdump -d` shows the call to `stat@plt` at each; the order in which names were reached is a fact about that one
Linux run and about the stubs it used.

**What the first value costs, and what this entry does not do.** Both entry points reached one name, `syscall` with
number 186, once, from `__cxa_guard_acquire`. A static scan of the whole object finds eight direct calls to
`syscall@plt`: two in `__cxa_guard_acquire`, both with 186 loaded into `edi` immediately before the call, and six in
libc++'s atomic wait and notify functions, each with 202 loaded within 64 bytes before the call. Only 186 ran. The scan
reads direct calls and immediates in a 64-byte window, so a call through a pointer would not appear in it. This entry
changes no source, no row, no guard list and no workflow, and implements nothing: providing `syscall` for 186 is its
own bundle, and the harness change is a third.

**The boundary.** `docs/DECISIONS.md`.

## 146. `syscall` answers one number, 186, and refuses every other by name (bundle A2q)

**What this bundle does.** It moves `syscall` from the shim's refused set to its implemented set, for one number. The
object's own C++ runtime calls it from `__cxa_guard_acquire` with 186 to learn the calling thread's id, and that is
the first name both JNI value calls reach (entry 145). `crates/native/src/shim/syscall.rs` is new, `crates/native/src/shim.rs`
lists it in the table and gives it a shape, and `crates/native/src/shim/refuse.rs` no longer names it.

**What it is not.** It is not a Linux syscall emulator. 186 is `SYS_gettid` on x86_64 Linux and it is the only number
answered. The object holds six more direct calls to `syscall` that load 202, `SYS_futex`, from libc++'s atomic wait and
notify functions (entry 145's static scan); those are not implemented here, and 202 is refused like every other number.

**What a refusal does, and why.** A number other than 186 prints the number and stops: the shim's own abort path prints
`number N is not implemented: this shim answers only 186 (gettid)` and ends the process, and it returns no value. The
reason is the whole justification for the shim being this narrow. A `syscall` that returned zero for every number would
let the object take branches that never happened, and a row that recorded those branches as measured would be
recording fiction. A named stop makes the next stop a name instead of a silence. The test that holds this is
`crates/native/tests/syscall.rs`: for 0, 202 and 999 a child process of the test binary makes the refused call, and the
parent asserts that the child exits non-zero, never prints a return, and names the number on its standard error. The
same file asserts that 186 is positive, stable on one thread and different on a second live thread.

**What 186 returns, both halves.** The id is the host's. On a Linux host it is what the kernel's `gettid` answers for
the calling thread. On a Windows host it is `GetCurrentThreadId`, a different number space. That is the right value
for `__cxa_guard_acquire`, which stores the id in a guard to tell threads apart and needs a value that is stable per
thread and different between threads. It is the wrong value for anything that compares the id with a Linux thread id,
for instance a value the app reads from `/proc`. Nothing on the path measured so far does that. A host that is neither
Linux nor Windows has no answer in this shim and refuses 186 by name too.

**Two blocks in older entries moved: one was corrected in place and one became prose.** `syscall` leaving the refused set changes counts
that entries 132 and 138 quote in fenced `log` blocks, and the guard reported both as lines not in the log. Entry 132's
block had four lines change: the unprovided count went from 76 to 75, the gap header from 24 groups and 76 imports to
23 groups and 75 imports, the sum line from 76 grouped and 76 not provided to 75 and 75 with 242 implemented and 72
refused of the 91 in the table becoming 243 implemented and 71 refused of the 90, and the line `refused names` went from
91 to 90. Entry 138's block, the one headed "What the row printed before this bundle", had its first line change from
72 names to 71. Both are fixture-job blocks, named by the `log` list that the fixture job runs, so the Linux log
reproduces them. Entry 132's block was corrected in place, as ordered, and its old text is in the commit
`39eef33bdef81207ac9ef11ac842265fccac8c7e`. Entry 138's was not: its block was headed "What the row printed before this
bundle", a historical snapshot, and correcting it to 71 would have made it say something the row never printed on the
day. It is converted to prose that carries both numbers, 72 at A2m and 71 now, with the reason, and cites the same
commit for the old text instead of reproducing it.

**The cost of fencing a count the tree determines.** A count that is a function of the tree is safe from hosts and is
not safe from the tree: every change that moves it re-opens the block that quotes it. This is the first shim change
since entry 140 put the guard on every fence, and it re-opened two blocks and five lines, and one of them could not be re-opened at all. A reader should expect that
rate on the next shim change, and expect the guard to name the block rather than the count.

**A second lesson about fences, different from the first.** A block that quotes a past log is not a fence on the
current log at all, and it cannot be maintained as one: the guard compares lines and does not read headings, so it will
call a historical quote stale the first time the tree moves, and the only ways to satisfy it are to falsify the
history or to leave the block unlisted, which the coverage row reports as a fence in no list. A historical quote
belongs in prose that carries the before and the after. Entry 138 is the instance. It still carries one other fenced
block, the nine-group listing, so it stays in the lists and the count of entries carrying a fence is unchanged by this
bundle; the gate run this bundle was cut on prints that count and it is the number to read.

**What moved in the rows, all printed by the gate run this bundle was cut on.** The shim provides 273 of the object's
348 imports, where it provided 272. Nothing provides 75 of them, 71 imported global and 4 weak, where it was 76, 72
and 4. The chain row's trap set is 71 names, and its group `a variable argument list` holds 9 names where it held 10.
The census row says 243 implemented and 71 refused of the 90 in the table. The chain row's finding is unchanged: the
start-up code reaches none of the 71 names, and the new count of provided names changes no result of it.

**The boundary.** `crates/native/src/shim/syscall.rs`, `crates/native/src/shim.rs`, `crates/native/src/shim/refuse.rs`,
`crates/native/tests/syscall.rs`, the four lines of entry 132's block, the first block of entry 138 (now prose), and this entry. No row, no guard list and no workflow changes, and the harness that calls the object is its own
bundle.

## 147. The first value the object returns to a caller: `GetVersionString` from the pinned APK's `libmain.so` (bundle A2r)

**What this bundle does.** It adds the harness entry 144 promised and entry 145 reassigned: the example `jni`
(`crates/native/examples/jni.rs`), a row of the gate and of both workflow jobs that runs it, and the changes the row
needs. The example loads the object in a child with every name nothing provides bound to a trap, calls the exported
entry point for `GetVersionString` directly, and checks the string it gets back against the object and against both
dex files. `crates/native/Cargo.toml` declares the example, `scripts/android-object.sh` now also extracts
`classes.dex` and `classes2.dex` from the pinned APK, the `measured-object` artifact now carries the whole
`target/android-object/` directory and not only `libmain.so` so the Windows job has the two dex files, and
`scripts/probe-refusals.sh` declares the row's names as called in a child, the same declaration the chain row has.

**A tightening of entry 146's test, recorded here so 146 is not read as describing a weaker test than the one in the
tree.** Entry 146 says the refusal test names the number on standard error. It was tightened in
`17766ef48b08401fff4af6ace0a97fd7d9a6e8de` to assert the function name as well as the number for all three refused
numbers, because a refusal that named only the number would still pass if some other shim function ever printed that
sentence.

**What the row asserts.** The property is that the string `GetVersionString` returns occurs inside `libmain.so` and
occurs zero times in `classes.dex` and in `classes2.dex`, so Java cannot have produced it. `GetGitRevision` is also
called, and its value and counts are printed as evidence and not asserted on, because its hash occurs in `classes.dex`
(entry 145). The two blocks below are quoted from one run of the row: the property lines, then the check lines.

```log
  | property value: obtained
  | GetVersionString: "Dolphin 2603a-dirty" (19 bytes) via the exported entry point, called directly
  | occurrences of that value in the object: 1
  | occurrences of that value in target/android-object/classes.dex: 0 (4864340 bytes read)
  | occurrences of that value in target/android-object/classes2.dex: 0 (493040 bytes read)
  | second value: GetGitRevision: "5e7cc91d8c9a43ca189b288937f65c9763af9c22" (40 bytes)
  | second value: occurrences in the object 1
  | second value: occurrences in target/android-object/classes.dex 1
  | second value: occurrences in target/android-object/classes2.dex 0
  | second value: obtained, printed as evidence and not asserted on
```

```log
  | check: GetVersionString returned a string: ok
  | check: the returned string is not empty: ok
  | check: the returned string occurs inside the object it came from: ok
  | check: the returned string does not occur in target/android-object/classes.dex, so Java cannot have produced it: ok
  | check: the returned string does not occur in target/android-object/classes2.dex, so Java cannot have produced it: ok
  | checks: 5 of 5 passed
check: the child ran to an ending of its own, not to the timeout: ok
check: every check the child printed passed: ok
check: the child exited 0, so the value was obtained and the property held: ok
checks: 3 of 3 passed
```

The load line of the same row is a count the tree determines, so it is fenced too:

```log
  | imports: 348, the shim provides 273, this row binds 71 to a trap each, 4 weak left at zero
```

These counts re-open this block whenever the shim changes, which is the known cost of fencing a count the tree
determines (entry 146).

**A line the row prints that is not fenced.** The row prints `child finished in N seconds`, a wall time the host
measures. It is prose here, on purpose: a different machine running the same tree prints a different number, so no
fence may quote it. The mapped size and symbol count on the load line are left out of the fence for the same reason.

**The limit of what the row can see.** The object's exception functions never report, so a Java exception raised
inside the object is visible only as a null or empty return, which fails the row. No mechanism for the object to raise
one was built.

**The failure shapes, and which of them were measured.** These are four, and they are different claims.
- Measured against a fake dex: a dex that holds the value. The row printed that the value occurs once in that file,
  so Java holds the string too, and the check failed with exit 1. The dex was a scratch file in `/tmp`, not committed.
- Measured with the dex files absent: before the extraction ran in a fresh sandbox, the row printed that each dex
  could not be read or is empty and that it therefore cannot say Java does not hold the value, and both dex checks
  failed. The same line was measured with a path that does not exist.
- In the code, never seen to print: the value comes back empty or null. The row prints that the value was not obtained
  and names which of the two happened, then the failing checks. It was designed and not run against the real object.
- In the code, never seen to print: the value is non-empty and occurs nowhere in the object. The row prints the value
  and says the object's own data cannot have produced it. It could not be produced by mutation, and the reason is a
  property of the measurement and not an accident: a mutated copy of the object changes the bytes and the string the
  object returns together, so the count stays at 1. The value and the bytes cannot come apart unless the environment
  assembles the string itself, which is the case the check exists to catch, so the check is sound and not lucky.

**What a Windows red here means.** The probe job runs the row on Windows, and a red there is acceptable and expected,
and it is not a reason to hold this bundle. It is the first test of `global_asm!` Intel syntax on Windows for the
calls the object makes, so a red is the measurement and not a fault of the job. The row is last of the probe rows and
is also placed after the chain row in the fixture job, so that the gate and the fixture job keep the same rows in
the same order (entry 106).

**A named, unstarted probe.** `SetUserDirectory` and `GetUserDirectory`. The evidence that it needs a filesystem
surface is a `stat` call at 0xdaa449 in `__create_directories` and another at 0xdac207 in `__status`, both measured in
a scratch run (entry 145). Nothing in this bundle starts it.

**What A5 does not establish.** It does not establish that the Activity runs, that `SetUserDirectory` works, or that
Windows passes. A green Linux row says that the object's own code returned a value Java does not hold, on Linux.

**The boundary.** `crates/native/examples/jni.rs`, `crates/native/Cargo.toml`, `scripts/android-object.sh`,
`scripts/gate.sh`, `scripts/probe-refusals.sh`, `.github/workflows/native-loader.yml`, and this entry.

## 148. The TLS gate died at `e5cf536` the way it did at `e0fb3c3`, and the gate cannot tell a lost base from a read that landed elsewhere (bundle A2s)

**A withdrawal first.** When the Windows probe job at `e5cf53697251d25e5e67b4268892cc5079ac46cd` (A2r) came back red
at the TLS gate, the first reading was that the `syscall` shim of entry 146 had broken it. That reading was wrong, and
it is wrong for a structural reason that does not depend on a measurement. `spike/fsgate` is its own workspace with
an empty dependency list, so `anyandroid-native` and its shim table are not in the binary. The guest is validated
against `ANSWERED`, two names, `__tls_get_addr` and `__stack_chk_fail`, and refuses any other import, so it cannot
call `syscall`. A search of the gate's source and guest for `syscall` and `gettid` finds neither. The harness uses no
thread id. Nothing between `da222898707486db41dd05e7bdf4747f707c26c6` and `e5cf536` that touches the gate's binary or
guest changed, and the shim cannot cause a fault inside a binary that does not contain it.

**What the red was.** The repo agent compared the probe logs of the two commits and reported the following; the logs
are CI's and were not re-read for this entry. At `da222898707486db41dd05e7bdf4747f707c26c6` the `main` child exited 0
with `result: jni ok` and the `teb` child exited `0xc0000005` with last line `value: teb-fs-0x28 0x0`. At `e5cf536` the
`main` child exited `0xc0000005` with last line `thread pointer at the block's end`, and the `teb` child exited 0
with `result: teb ok`. The same swap is reported for A2m and A2i. That is the signature entry 122 recorded at
`e0fb3c3`: `main` dead after the base line and before the `%fs:0x28` line, `teb` dead after
`value: teb-fs-0x28`, green on a re-run of the same commit, no cause, rate unknown. This entry does not claim a cause
either. It records that the intermittency is old and that it recurred. In the green runs the repo agent compared
(`da222898707486db41dd05e7bdf4747f707c26c6`, A2m and A2i) the `teb` child died, and entry 116 records a green run, #31 at
`d704893`, in which `teb` exited 0, so the `teb` death is not on every green run and the record holds one run where it
did not happen.

**The first defect: the gate is blind to the guest-read half of the `teb` child.** `teb_ok` in `spike/fsgate/src/gate.rs`
is true when the `teb` child printed both `teb-fs-0x28` and `teb-gs-0x28`, they are equal and neither is the planted
canary. The `teb` child prints both before it makes the guest's initial-exec and general-dynamic reads. A `teb` child
that dies inside those reads has already delivered both values, so `teb_ok` stays true. The line `result: teb ok` is
parsed into the results and nothing reads it. The reads where the child dies are not seen by the gate's verdict.
What the child is for is stated in the record: entry 114 makes it the third control, the base pointed deliberately at
the TEB, and entry 115 asserts only that its `%fs:0x28` equals the TEB's own word at `%gs:0x28` and differs from
the planted canary. Entry 116 says that in run #31 the guest's initial-exec read in this child returned `0x0`, because
it reads four bytes below the TEB. The record does not say that the guest reads were expected to fault, and it does not
assert them: they are printed. So the guest-read half was observed to complete at least once, as the record reports,
and nothing checks that it still does.

**The second defect: the pass condition rides on one child.** The closing verdict is `pass && jni`, and `jni` is read from
the `main` child only. So the gate is red when `main` dies and green when it survives, and `main` is the child that
died at `e5cf536`. This bundle does not change either defect: the verdict, `teb_ok` and the parsing are as they were. They
are named here so a later bundle can take them as its own change.

**What the planted values do and do not show, which is the sentence A0's record needed.** Entries 114 to 117 are not
edited. The planted values are read back through the guest's own reads whenever the child survives. Survival is
not guaranteed: a child that sets `%fs` and reads `%fs:0x28` has died with an access violation on a commit that passed on
a re-run, twice. Whether that is the runner or the mechanism is not settled, and a log does not say which runner it
came from, so no per-runner statement is made. One hypothesis, labelled as one and not tested: Windows may not preserve the
`%fs` base across some context switch or asynchronous procedure call between the `wrfsbase` write and the read, in
which case the read addresses `0x28`, as the `platform-base` control does on purpose. If that is so the question A0
answered has a sometimes-no answer that green runs hid. The handler below is what settles it.

**The instrument.** `crates/native`'s gate is not touched. `spike/fsgate/src/gate.rs` installs a vectored exception
handler first thing in every child, before the child writes the `%fs` base, so the window it observes is the one the
fault happens in. On an access violation it prints one line starting `fs-gate: fault: `: the exception code, the
instruction address, the kind of access, the address it touched from `ExceptionInformation[1]`, and the `%fs` base. The
base is read with `rdfsbase`, not through `%fs`, so the line does not depend on the base being valid. The handler
writes through `WriteFile` from a fixed stack buffer rather than through the standard library's stdout, because the thread
may have faulted while holding that lock. It then returns "continue search", so the process ends exactly as before. Two
limits of what it prints. The base it reads is the base in force when the handler runs, after the kernel has
delivered the exception, which is not proof of the base at the instant of the fault. And an access address of `0x28` or
anything below `0x1000` is the address a base of 0 gives `%fs:0x28`, which is consistent with a lost base and does not
prove one.

**Two outcomes, and neither is to be read as the other.** A red run with a fault line says where the read went. A red
run with no `fs-gate: fault:` line says the handler did not run, so the instrument failed and the base can not be
called fine. Each child also prints one line starting `fs-gate: fault: handler installed`, or one saying it could not
be installed, so a missing fault line is attributable. The parent leaves lines with that prefix out of `last line`,
so `last line` keeps meaning the last line the child reached.

**What was measured and what was not.** The handler has never run: there is no Windows host where this bundle was cut. Its
Windows build was checked by the gate's `cargo check` for the Windows target, which compiles it and does not run
it. The format of the fault line, its parse, the buffer that drops overlong text, and the tally lines are covered by five unit
tests in `spike/fsgate/src/fault.rs`, which run on the host that cuts the bundle. A fault line printed by a real fault
has not been seen, and the first one is the first measurement.

**The probe step.** The probe job's one TLS step now runs `--repeat 5 --pass-if-any`. Each measurement of each repeat is a
fresh child process, so a first `%fs` setup is exercised five times and not once. All five share one runner, so what
the step reports is a rate on a runner and not a rate. The step passes when at least one run is green. It prints, after
the existing `repeat` line, a tally line per child saying in how many of the runs it died, with `platform-base` marked
as a death by design, one line counting the access violations the handler reported in the other children and how many
were at an address below `0x1000`, and a line saying which rule decided the exit code and how many runs were green.
Without `--pass-if-any` the exit code is as before, every run green, so the flag changes nothing for another caller. The
Linux gate runs the gate only to inspect and to test it, so nothing there changes.

**What a green step now means, and must not be quoted as.** A green probe step under the at-least-one rule means one
run in five was green. It does not mean the gate passed. The `jni` row of entry 147 on Windows runs in a job whose TLS
step may have survived on one run in five, so a Windows result for A5 is a measurement of the JNI path on a run where the
TLS setup survived, M of N, and the M and the N are printed by the step.

**What does not move.** The probe-log blocks of entries 116, 117, 135 and 136 quote lines that a run prints only when
the gate's own condition held, so any green run contains them, and a run set with no green run fails the step. The
probe-refusals row reads only the probe job's lines that contain `--example`, which this step does not, so the new
arguments are not read by it. Entry 147's statement that a Windows red on the jni row is the measurement stands for the row
itself; this entry adds that the TLS step can fail first, as it did at `e5cf536`, before the row runs.

**The boundary.** `spike/fsgate/src/fault.rs` (new), `spike/fsgate/src/gate.rs`, `spike/fsgate/src/main.rs`,
`.github/workflows/native-loader.yml` (the probe job's TLS step), and this entry. No fence, so no guard list changes. Nothing in
`crates/native`, nothing on Linux, no change to entries 114 to 117.

## 149. The trap table was sized for one host: the Windows jni row has never run, and the fs-gate's first printed fault line was the control (bundle A2t)

**What this bundle does.** Two changes, both in `crates/native/examples/jni.rs`, and this entry. The row's trap table
goes from 96 hand-written stubs to 256 generated by a macro from one index list, and the comment above it, which said
the table was long enough for every name this object lacks, is replaced with what is true. Nothing else moves: the
guard, the check labels, the row's place in the gate and in both workflow jobs, and the Linux output are as entry 147
left them.

**The fs-gate's first printed fault line, and it was the control.** The Windows probe run at
`28af0f184a6f8c3cdc6f1b6cbd963ff0eaf2184d` (A2s) printed, once per run, five times, each directly after the
`platform-base` control's own line: `fs-gate: fault: code 0xc0000005, instruction at 0x7ff7eb5b84d5, read of address
0x28, %fs base read inside the handler 0x0`. That is entry 148's instrument firing for the first time, on the child that
faults by design, and it reports the three things entry 148 said it would: the exception code, the address the read
touched, `0x28`, which is the address a zero base gives `%fs:0x28`, and the base read with `rdfsbase` rather than
through `%fs`. Entry 148's statement that a printed fault line had not been seen is now false, and this is that line's
first measurement. The instruction address is the host's, so the line is quoted here and not fenced. Every Windows
line quoted in this entry comes from the report of that run; the CI logs were not read here. The line saying the
handler was installed, first in the chain, for access violations only, appeared in all 30 child-runs of the five
repeats, and in none of them did it fail to install, so a missing fault line in a later run is attributable to the
handler and not to the child.

**The gate is green 5 of 5, and the intermittency is not reproduced.** `fs-gate: repeat: 5 runs, 5 green`. In the tally,
`platform-base` died 5 of 5, a death by design, and `main`, `teb` and the three thread children died 0 of 5. That is
five more runs with no recurrence, and `e5cf53697251d25e5e67b4268892cc5079ac46cd` attempt 3 had `main` and `teb` both
survive, so the number is six runs without the signature of entry 122. Six runs without a recurrence is not the
intermittency being gone, and this entry does not claim it is.

**Why the Windows jni row is red, and has been since the day it was added.** The Windows child printed
`the object lacks 187 names and the row has 96 traps`, then a check line saying that every name nothing provides having
a trap of its own FAILED, and exited 1. The row's claim is that every name nothing provides has a trap of its own, and
on Windows it does not. The counts, and the mechanism behind them:

- The unprovided set is computed by the same code on both hosts. `child()` in `crates/native/examples/jni.rs` takes
  `shim::table().names()` and collects the object's strong imports it does not offer. There is no platform branch
  there, and none in the counting.
- The host table is what differs. `shim::entries()` adds `posix::entries()` and `time::entries()` only under
  `#[cfg(unix)]`, and `own::entries()` adds `clock_gettime` and `gettimeofday` only under `#[cfg(windows)]`. On Linux
  the table offers 288 names and 273 of the object's 348 imports; on Windows it offers 168 and 157.
- The refuse table is longer on Windows, not shorter: 24 names in the unix groups against 118 across the five
  `#[cfg(windows)]` groups, which are this host's `long` being 4 bytes, this host's `wchar_t` being 2 bytes, no POSIX
  locale objects, the C runtime having no such call, and the time surface. Every one of the 116 names Windows leaves
  unprovided that Linux provides is named by one of those groups, and every one of the 71 names Linux leaves unprovided
  is named by a unix group. On both hosts the unprovided set is the refuse table intersected with the object's imports.
- The trap table was the thing that did not move. `trap_table()` was a literal list of 96 `jni_trap_N` stubs, sized 25
  above Linux's 71 and derived from nothing. So the child stopped at the guard, `missing.len() > table.len()`, before it
  bound a name or loaded the object: 187 against 96.

The two sets are Linux 71 and Windows 187, the Linux set entirely inside the Windows set. The 116 extra are 110 names
that only `posix::entries()` provides, among them `read`, `write`, `close`, `mmap`, `fork`, `dlopen`, `dup`, the
`inet_*` calls and the `isw*_l` and `wcs*` families, and 6 that only `time::entries()` provides: `localtime`,
`localtime_r`, `gmtime`, `gmtime_r`, `mktime`, `timegm`. The count of 187 was computed from the tree before it was read
from the run. The Windows table is `shim::entries()` without `posix` and `time` plus the two names `own::entries()`
adds under `#[cfg(windows)]`, and the intersection with the object's imports came out at 187, which is what the run
printed. The same computation without those two names gives 189, so the agreement is a check on the enumeration and not
a coincidence.

**What the row's red reads like, and is not.** The child's first outer line was the child ran to an ending of its own,
marked ok, and then every check the child printed passed FAILED and the child exited 0 FAILED, with one check of three
passing. A reader takes that for a wrong value from `GetVersionString`. It is a table size: the child never loaded the
object and never called it. The check labels are technically right and are not changed here; the shape is recorded
rather than papered over.

**What the table is now.** 256 stubs, generated by `trap_stubs!` from one index list, with the address of each stub
emitted by the same assembly as a signed distance from the table's own start. 256 is 69 above the largest gap measured
and 185 above Linux's 71, and the number is a constant because the gap is an intersection of the object's imports with
the host's table and exists only at run time. The guard is unchanged: a future object that leaves more than 256 names
unprovided still fails loudly with its own counts rather than walking past the end of the table, which is what the guard
was for. The emitted code was checked rather than assumed. The binary the row builds carries 256 `jni_trap_N` labels 16
bytes apart, every one of the 256 table entries resolves to its own stub, and the stub at index 187 loads 187 into
`edx` and jumps to `trap_common`.

**What did not move, measured.** On Linux the row still binds 71 names to a trap each, still provides 273 of the 348
imports and still leaves 4 weak at zero, which is the line entry 147 fences, and it did not change. The row passed, its
five checks and its three, and returned the same 19-byte value it returned before this bundle.

**What comes next.** Providing the 116 names on Windows is the next stage and is not part of this bundle. The Windows
refuse groups already give a reason for each one, so that stage is about which of those reasons can be answered on that
host, not about which names are missing.

**The fencing.** No fence in this entry, so no guard list changes. 187 is a number the host determines, so it could only
be fenced in a Windows-side block and there is none; the Linux line stays the one entry 147 fences.

**What this entry does not establish.** It does not establish that the row goes green on Windows after this bundle. With
256 stubs the row will bind 187 names and load, and the object's own start-up may then reach one of them, which prints
its name and ends the child. Either outcome is the measurement entry 147 wanted from a Windows red and did not get. It
does not establish that the TLS intermittency is gone. It does not measure the fault line on any host but the one CI ran
on.

**The boundary.** `crates/native/examples/jni.rs` and this entry.

## 150. The Windows child binds 187 names, loads the object, and then dies with no trap: the fault line is what A2u measures (bundle A2u)

**What A2t did on Windows.** With the table at 256 the guard passed. The child printed
`imports: 348, the shim provides 157, this row binds 187 to a trap each, 4 weak left at zero`, then
`the load was accepted: 29421568 bytes mapped, 4902 symbols resolved, started: true`, then the object's own line with
its sha256, and then it died: `child exit: exit code Some(-1073741819)`, which is `0xc0000005`, after 1.43 seconds, with
nothing printed after the object line and no trap line at all.

**What that rules out, and what it leaves.** No trap printed a name, so the object did not call any of the 187 names
bound to traps: the death is not a call to an unprovided name, and it is not the table, which A2t's object check
covered before the run (entry 149). What is left is a fault in the object's own code or in the environment this row
hands it. Which of those it is cannot be read off an exit code, and this bundle does not guess.

**The instrument.** `crates/native/src/fault.rs` builds the fault line and is the same shape entry 148 measured on a
real Windows run: the exception code, the instruction address, the kind of access, the address from
`ExceptionInformation[1]` and the `%fs` base read with `rdfsbase`. The text is built with no allocation and no host
call, because the code that prints it runs in a vectored exception handler and the thread may have faulted holding
the standard library's stdout lock; the handler writes it through `WriteFile` from a fixed 512-byte buffer. It is
installed first in the chain at the top of the child, before the object is loaded and so before any of its code runs,
and it returns "continue search", so the process still ends exactly as it would have. The module compiles on every
host, so its format, its kinds and its buffer are covered by four unit tests that run where the bundle is cut.

**What the child prints, and why each line is there.** On a Windows host the child prints six lines of evidence, four before the load and two after it, in five pieces because the weak names are printed on both sides of the load:

- `fault handler: installed in this child, first in the chain, for access violations only`, or a line saying it could
  not be installed, so a run with no fault line can be attributed. On a host that is not Windows the row prints that
  the instrument is a Windows vectored exception handler and is not installed there.
- `this process's own code: the example's child at 0x...`, `Image::load_with at 0x...`, and this module's base, so a
  faulting instruction can be placed inside our own code as well as inside the object.
- `%fs base before the object is loaded: 0x...`, read with `rdfsbase`. The A0 record left the bionic object's own
  thread pointer and DTV unsettled, and if this base is 0 when the object's first `%fs` read happens, that question
  has arrived in a real object. This is the line that would show it before the fault rather than after.
- `weak imports nothing provides, which the loader leaves at zero: [...]`, printed before the load, and after it the
  loader's own record of what it left at zero. For this object the four are `ZSTD_trace_compress_begin`,
  `ZSTD_trace_compress_end`, `ZSTD_trace_decompress_begin` and `ZSTD_trace_decompress_end`, and the loader's record
  lists each twice, once per relocation. If the faulting instruction is at or near zero, these are the names a null
  call would have gone through.
- `the object's addresses: base 0x..., N bytes, so 0x... to 0x...`, printed after the load, so the fault line's
  instruction address can be placed inside the object or outside it.

**Three outcomes this distinguishes, written here as a prediction and not as a finding.** An access address of `0x28`
with a `%fs` base of 0 is the guest's thread pointer never having been set, which is the A0 question in a real object.
An instruction address at or near zero is a call through a pointer that was left at zero, which the four weak names
would explain. An instruction address inside the object's own range with any other access address is a fault in the
object's code and a different problem. No run has been read, so none of the three is a conclusion.

**What did not move.** The row's checks, the 187, the 116 and the table are untouched. On Linux the row prints the
four new lines, still binds 71 names to a trap each, and still passes its five checks and its three.

**What this entry does not establish.** It does not establish where the Windows fault is: no fault line has been
printed by this row yet, and the first one is the first measurement, exactly as entry 148 said of the gate's. It does
not establish that the instrument works on this host, only that the same shape did on the gate's control. And it does
not establish anything about the object's behaviour on Linux, where the child runs to the end and returns the value.

**The boundary.** `crates/native/src/fault.rs` (new), `crates/native/src/lib.rs` (one line, the module), 
`crates/native/examples/jni.rs`, and this entry. No fence, so no guard list changes.

## 151. The guest never had a thread pointer: `%fs` was 0 before the object loaded, and A2v gives it a Bionic TCB at `%fs` (bundle A2v)

**What A2u's Windows run printed.** Three lines, quoted from the report of that run:

- `jni: fault: code 0xc0000005, instruction at 0x1a9bd2c965c, read of address 0x28, %fs base read inside the handler 0x0`
- `%fs base before the object is loaded: 0x0`
- `the object's addresses: base 0x1a9bce10000, 29421568 bytes, so 0x1a9bce10000 to 0x1a9bea1f000`

The instruction is inside the object: its offset from the base is 0x4b965c, and the load mapped 0x1c0f000 bytes, so it is not a call through a pointer left at zero. The read is at 0x28. And the base is 0 on the line printed before the object was loaded as well as in the handler, so nothing this row did gave the guest a thread pointer at all. The loader has no path that would: `readelf` on the object this bundle's row loads reports no `PT_TLS` program header, no TLS relocation and no TLS dynamic symbol, so the loader's TLS code never runs for it and the base is whatever the host started the thread with.

**The A0 hypothesis, measured, with its caveat.** A0's record left the Bionic object's thread pointer and DTV unsettled, and entry 150 wrote the prediction that "an access address of `0x28` with a `%fs` base of 0 is the guest's thread pointer never having been set". That is the shape the run shows, and the pre-load line shows it before any of the object's code ran. Two caveats belong with it. The handler reads the base after the kernel delivered the exception, so that reading alone does not prove the base was zero at the moment of the fault; the access address does, because a read through `%fs:0x28` with any nonzero base reports base plus 0x28, and the address reported is 0x28 itself. And the pre-load line is the stronger reading of the two, because it is a separate read taken before the object started rather than a reconstruction after it stopped.

**The same two numbers in the gate's run 3 of 5.** In that run the gate's `main` died, and its fault line reads `read of address 0x28, %fs base read inside the handler 0x0`, printed after a line from the child saying `fs base 0x0 -> 0x1d8a92b0008, block 0x1d8a92b0000 of 8 bytes, thread pointer at the block's end`. So a process that had written a base still faulted with 0x28 and 0 in the handler, which is exactly the shape entry 148 said the gate could not interpret, and the caveat above applies to it identically: the handler's reading is after the fact, and the access address is the independent evidence. That the two deaths have one cause is not established here; they are different processes on different rows.

**The death rate, as counted.** 12 green child-runs of 13, one `main` death, on two of three commits' runs, so it is not tied to a commit. Those counts are the parent's, from the run reports; the CI logs were not read here.

**The at-least-one rule earned itself.** The rule was that a run keeps going and every row prints its own evidence, rather than one verdict standing for the whole run. In run 3 of 5 a death landed inside the gate and the run still reached the jni row, so a single run carried both the gate's fault line and the object's, and neither had to be re-run to be read.

**What Bionic's thread control block is, read at `android-14.0.0_r1`.** Not taken from a report or from memory; these are the lines read for this bundle:

- `libc/private/bionic_tls.h:52-53` — `struct bionic_tcb { void* raw_slots_storage[BIONIC_TLS_SLOTS]; }`, and `:54-55` — "Return a reference to a slot given its TP-relative TLS_SLOT_xxx index. The thread pointer (i.e. `__get_tls()`) points at `&tls_slot(0)`."
- `libc/platform/bionic/tls_defines.h:89` — `#elif defined(__i386__) || defined(__x86_64__)`, and inside it `:93` `#define MIN_TLS_SLOT 0`, `:94` `TLS_SLOT_SELF 0`, `:95` `TLS_SLOT_THREAD_ID 1`, `:99` `TLS_SLOT_STACK_GUARD 5`, `:102` `TLS_SLOT_DTV 8`, `:104` `MAX_TLS_SLOT 9`.
- `libc/platform/bionic/tls_defines.h:124` — `#define BIONIC_TLS_SLOTS (MAX_TLS_SLOT - MIN_TLS_SLOT + 1)`, which is 10 here.
- `libc/bionic/__libc_init_main_thread.cpp:79-86` — `__init_tcb` sets slot 0 to the address of slot 0 ("On x86, slot 0 must point to itself so code can read the thread pointer by loading %fs:0 or %gs:0") and slot 1 to the thread; `:87-92` — `__init_tcb_dtv` points slot 8 at a static empty `TlsDtv`.
- `libc/bionic/pthread_create.cpp:54-56` — `__init_tcb_stack_guard` copies `__stack_chk_guard` into slot 5, and `libc/private/bionic_ssp.h:34` declares it `extern uintptr_t __stack_chk_guard;`.

So the thread pointer points at slot 0, a slot is a pointer, and the stack guard is slot 5, which is byte offset 5 times 8 = 0x28 from the thread pointer: the address the object read is the guard its own prologue was checking. On Android that slot always holds a value; here it held nothing, because there was no block.

**What A2v builds.** `crates/native/src/tcb.rs` (new) holds the layout as constants cited to the lines above, the guard offset, and `init`, which fills slot 0 with the block's own address, slot 1 with 0, slot 5 with a constant guard, and slot 8 with the empty DTV, leaving the other six slots zeroed. Three unit tests cover the offset, the block's size and every word `init` writes; they run on the host that cuts the bundle, where the register write does not. In the Windows child, before `Image::load_with`, `guest_tcb::build` takes two zeroed pages from `sys::alloc`, one for the block and one for the empty DTV, calls `init`, writes `%fs` with `wrfsbase`, and the child prints the block's base, the guard's value and offset, the DTV's base, and the base read back with `rdfsbase` immediately after the write. The existing `%fs base before the object is loaded` line follows as a third reading of the same register, still before the object starts.

**The limits of that block, stated rather than papered over.** Slot 1, `TLS_SLOT_THREAD_ID`, holds 0: nothing here supplies a `pthread_internal_t`, so a guest that asked for the thread would get 0 rather than a lie shaped like a thread. Slot 9, `TLS_SLOT_BIONIC_TLS`, is left 0, as are the slots Bionic leaves unused for this object. The guard is a constant, not `__stack_chk_guard`'s random value, which the object cannot detect because its prologue and epilogue read the same slot. No TLS module is ever registered, so the DTV stays empty and a guest that asked for a dynamic TLS variable would find no module there.

**Why the same read succeeds on Linux.** Measured on the host that cut this bundle: reading the word at the thread pointer plus 0x28 from a small C program returns a nonzero 64-bit value, which is glibc's stack canary in its own thread control block. The object's prologue does the same load on both hosts; on Linux the host has already put a guard there, and on Windows nothing had.

**What this entry does not establish.** It does not establish that the block fixes the Windows death: no run has been made with it, and the next Windows run is the first measurement of that. It does not establish that `wrfsbase` is available on the runner; the read-back line is what tells a write apart from a faulting instruction. It does not establish how the object behaves with slot 1 at 0, since the object's code past the prologue has not been reached on Windows at all. It does not establish that the gate's run-3 death and the object's death have one cause. And it does not establish that a nonzero base at 0x28 is the only thing the Windows child needs, only that the address it faulted on is the guard slot and that the slot was empty.

**The boundary.** `crates/native/src/tcb.rs` (new), `crates/native/src/lib.rs` (one line, the module), `crates/native/examples/jni.rs`, and this entry. The Linux row is unchanged and still passes: 71 names bound to a trap each, 4 weak left at zero, the load accepted at 29421568 bytes with 4902 symbols resolved, and the same two values returned. No fence, so no guard list changes.

## 152. The fault at object offset 0x4b965c is the stack canary read, and the base is gone by the time it runs: A2w measures when it goes (bundle A2w)

**What A2v's run printed.** Quoted from the report of that run, six lines in order:

- `the guest's thread control block: 0x25ce9000000, 10 slots of 8 bytes, the stack guard 0x5a1720246b100001 at slot 5 (0x28), the empty dtv 0x25ce9010000`
- `%fs written with wrfsbase: asked for 0x25ce9000000, read back immediately after the write 0x25ce9000000`
- `%fs base before the object is loaded: 0x25ce9000000`
- `the load was accepted: 29421568 bytes mapped, 4902 symbols resolved, started: true`
- `the object's addresses: base 0x25cea0d0000, 29421568 bytes, so 0x25cea0d0000 to 0x25cebcdf000`
- `jni: fault: code 0xc0000005, instruction at 0x25cea58965c, read of address 0x28, %fs base read inside the handler 0x0`

The block is built, the guard is in slot 5 at offset 0x28, `wrfsbase` took, and the reading before the load is the block's base. The faulting instruction is `0x25cea58965c - 0x25cea0d0000 = 0x4b965c` into the object, the same offset as the run with no thread control block at all, and by then the base is 0. So the block's shape and the register write are not in question and the only thing wrong is that the base does not survive.

**What the instruction at that offset is.** Disassembled from the object this row loads, `target/android-object/libmain.so`, sha256 `3c9999b9aedf6af505ff7b3fd28ad2f86b80d6a0c958608b1399e8e56b151c81`, with `objdump -d -M intel`:

    4b9650: 55                    push   rbp
    4b9651: 48 89 e5              mov    rbp,rsp
    4b9654: 53                    push   rbx
    4b9655: 48 83 ec 28           sub    rsp,0x28
    4b9659: 48 89 fb              mov    rbx,rdi
    4b965c: 64 48 8b 04 25 28 00  mov    rax,QWORD PTR fs:0x28
    4b9663: 00 00
    4b9665: 48 89 45 f0           mov    QWORD PTR [rbp-0x10],rax
    4b9669: 48 8d 7d d8           lea    rdi,[rbp-0x28]
    4b966d: e8 de 8d 02 00        call   4e2450 <JNI_OnUnload@@Base+0x265b0>

and the same line in the AT&T syntax objdump prints by default: `4b965c: 64 48 8b 04 25 28 00 00 00  mov %fs:0x28,%rax`.

The encoding is the FS prefix `64`, then `48 8b 04 25`, a `mov r64, m64` whose SIB byte names no base register and no index register, then disp32 `28 00 00 00`. The address is therefore the FS base plus 0x28 and **no register takes part in forming it**, so there is no register whose earlier instructions could be the cause of the address, and no null pointer could produce it either: a null pointer plus 0x28 would be written `[reg+0x28]` and this is not that form.

**The function it is in.** The object carries no `.symtab`, only `.dynsym`, so the containing function has no name in the file. The nearest exported symbol at or below the address is `Java_org_dolphinemu_dolphinemu_utils_WiiUtils_syncSdImageToSdFolder` at 0x4b8ef0 with size 116, which ends at 0x4b8f64; 0x4b965c is 0x76c past that symbol's start and 0x6f8 past its end, which is why objdump labels the whole region with that symbol plus 0x760. The function's real extent is in `.eh_frame`: one FDE covers pc=0x4b9650 to 0x4b96d1, so the function begins at 0x4b9650 and the faulting instruction is the sixth in it.

**The epilogue is the other half of the same canary.** The same function reloads `fs:0x28` into `rcx` before it returns, compares it against the copy in `[rbp-0x10]`, and on a mismatch calls `__stack_chk_fail@plt` at 0xdcfe60. The object imports `__stack_chk_fail` and the shim provides it (`crates/native/src/shim/own.rs`), so the instruction that faulted is the guard being loaded, not a guard being compared.

**14,859 occurrences of `fs:0x28` in the object's text.** Counted over the whole object with `objdump -d -M intel` and `grep -c`. Every stack-protected function in it begins with that read, so whichever protected function the object enters first is the one that faults, which is why the run with a thread control block and the run without one fault at the same offset with the same access address.

**The four readings that rule out every writer in reach.** Each is a source read of the tree this bundle cuts, not a measurement of a run. First, our loader never writes the register: `sys::write_fs_base` is defined in `sys.rs` and called only from `examples/probe.rs`, and `Image::load_with`'s TLS install records `image.tls_tp` only for a module with `PT_TLS`, which this object does not have (0 `PT_TLS` program headers, 0 TLS relocations, 0 TLS dynamic symbols), so that branch does not run for it. Second, the object cannot write it: 0 `wrfsbase` and 0 `wrgsbase` instructions in its entire disassembly. Third, of its 348 undefined dynamic symbols, none is a thread-pointer setter: not `__set_tls`, `__init_tcb`, `__init_tcb_dtv`, `__set_tcb_dtv`, `__tls_get_addr`, `__libc_init_tls`, `__libc_init_main_thread`, `__emutls_get_address`. Fourth, the pthread family it does import, `pthread_setspecific`, `pthread_getspecific`, `pthread_self`, `pthread_key_create`, `pthread_key_delete` and `pthread_create`, is in the shim's refusal list (`crates/native/src/shim/refuse.rs`, group "a pthread type the object allocates"), so the row binds each of them to a trap and no trap printed; `__cxa_thread_atexit_impl`, the one TLS-adjacent name it imports that the shim does provide, does not set a thread pointer. What clears the register is therefore neither our code nor the object's, and the only remaining window is a call we make into the host while the object is loading.

**The handler's reading, and the asymmetry, resolving usefully here.** The handler reads `%fs` after the kernel delivered the exception, so its 0 is not by itself proof of the base at the moment of the fault. The access address is: a read of `fs:0x28` through a nonzero base reports base plus 0x28, and the address reported is 0x28 itself. Because the instruction is segment-relative, that reasoning holds and the handler's 0 is corroborated by an independent number. Had the instruction been `[reg+0x28]`, the access address would have said nothing about `%fs` and the handler's own reading, the one the caveat discounts, would have been the only evidence there was. It is the segment-relative case that obtains.

**What A2w measures.** Four changes, all in `crates/native/examples/jni.rs`, with every line A2u and A2v printed left where it was, and each new reading on its own line naming the moment it was taken:

1. after the block is built and `%fs` written and read back, sleep 100 ms and read the base again, printing that reading next to the one taken before the sleep;
2. read the base immediately after `Image::load_with` returns;
3. read the base immediately before each call into the object, which is the first `GetVersionString` call, `JNI_OnLoad`, the call after it, and `GetGitRevision`;
4. re-write `%fs` with `wrfsbase` and read it back immediately before the first entry-point call, then make that call.

The readings are ordered so that the first answers whether a plain sleep with no object in the window loses the base, the second splits the load from the gap after it, the third localises the loss to a call, and the fourth asks whether freshness alone is enough.

**What this entry does not establish.** No run has been made with the sleep test or the re-write, so nothing here says when the base goes, whether a sleep alone loses it, or whether re-writing it before the call saves the canary read. It does not establish that the base was the block's at the moment the object's first instruction ran, only at the last reading taken before the load. It does not establish what clears the register, only that no code of ours, no instruction in the object and no import of the object can be the writer. And it does not establish that this canary read is the only place the object touches `%fs` on a path A5 needs, only that it is the first.

**The boundary.** `crates/native/examples/jni.rs` and this entry. The 187, the row's checks and the gate's verdict are untouched, the Linux row is unchanged and still passes its 5 of 5 and its 3 of 3, and no fence is added, so no guard list changes.

## 153. A yield takes the guest's `%fs` base away: the sleep test settles it, and a re-write before the call gets the object's own value on Windows (bundle A2x)

**What A2w's run printed.** Quoted from the report of that run, the seven readings in the order they were taken:

- `%fs written with wrfsbase: asked for 0x14dad250000, read back immediately after the write 0x14dad250000`
- `%fs base after a 100 ms sleep, the reading before the sleep being 0x14dad250000: 0x0`
- `%fs base before the object is loaded: 0x0`
- `%fs base immediately after the load returned: 0x0`
- `%fs base immediately before the first entry-point call: 0x0`
- `%fs re-written with wrfsbase immediately before the first entry-point call: asked for 0x14dad250000, read back 0x14dad250000`
- `%fs base immediately before the GetGitRevision call: 0x0`

and the rest of the same run, in order:

- `property value: obtained`
- `GetVersionString: "Dolphin 2603a-dirty" (19 bytes) via the exported entry point, called directly`
- `occurrences of that value in the object: 1`
- `occurrences of that value in target/android-object/classes.dex: 0 (4864340 bytes read)`
- `occurrences of that value in target/android-object/classes2.dex: 0 (493040 bytes read)`
- `jni: fault: code 0xc0000005, instruction at 0x14dae7d965c, read of address 0x28, %fs base read inside the handler 0x0`

Exit `Some(-1073741819)`, the same object offset 0x4b965c, `checks: 1 of 3`.

**The sleep test is the decisive measurement.** The write took, and a 100 ms sleep with no object loaded, nothing loaded and nothing else in the window took the base back to 0. That is one number doing the work entry 152's four readings were built to place: the loss is not in the object, not in our loader and not in anything the row does, because at that point the row had done nothing but sleep.

**The object's own code does not lose it.** After the re-write immediately before the first entry-point call, `GetVersionString` returned `"Dolphin 2603a-dirty"` in 19 bytes, with the value occurring once in the object and in neither dex. So every canary read inside that function's body succeeded, and so did its epilogue's compare against the value it stored on entry. The base was 0 again at the reading before the `GetGitRevision` call, which is after five printed lines and after reading 4864340 bytes of `classes.dex` and 493040 bytes of `classes2.dex`.

**Measured, and inferred, kept apart.** Measured on that run: a yield loses the base; a re-write immediately before a call restores it; executing the object's own code does not lose it; and the loss appears after operations that yield, which in this run were the sleep and the file reads. Inferred and not read out of any source: that the kernel restores the `%fs` base from its own per-thread state when it switches the thread, so a base written with `wrfsbase` is not a property of the thread that survives a switch. Nothing in this bundle read that out of a specification or a source file, and it is written here as the explanation the measurements are consistent with, not as a finding.

**What A2x changes.** One helper takes the call as its argument: write `%fs`, read the base back into a variable, make the call, and only then print the read-back on a line that names which call it was for. There is no I/O between the write and the call any more, which is the point, since a printed line is a yield and a yield is what takes the base. All four calls into the object go through it, the first `GetVersionString` call, `JNI_OnLoad`, the entry call that follows `JNI_OnLoad` and `GetGitRevision`, and each keeps its own reading taken before the write, because that reading is what separates a base that was already gone from one the write restored. On a host that is not Windows the helper is the call and nothing else, so the Linux row's output does not change.

**The transitions the shim already makes into the object.** A source read of the tree this bundle cuts: five names the object imports and the shim provides can call guest code. `qsort` and `bsearch` (`crates/native/src/shim/own.rs`) each call the object's comparator from inside a host function, synchronously, through a transmuted pointer. `__cxa_atexit`, `__cxa_thread_atexit_impl` and `__cxa_finalize` (`crates/native/src/shim/atexit.rs`) register and run guest handlers. A re-write before a call the row itself makes therefore does not cover a guest path that reaches any of those, and this row does not exercise them.

**The fragility, named as a defect rather than worked around.** A one-time re-write before a call is sound only if the guest does not yield inside that call. Any guest code that blocks, allocates from the host, does file I/O, prints or waits will lose the base part way through and fault at 0x28 with a base that was live when the call was made. Candidates, written as candidates and not as decisions, and belonging to their own entry: re-assert the base at every host-to-guest transition, including the shim's comparator and atexit paths; a vectored handler that recognises a read of `fs:0x28` at a low address, supplies the guard and skips the instruction; and the possibility that this host simply does not preserve the register across a yield, so that it has to be treated as dead on the far side of one.

**What this entry does not establish.** The row is not green: that run exited `0xc0000005` with `checks: 1 of 3`, so a value arriving is not a passing row. It does not establish that the property holds for any other function in the object, since `GetVersionString` is one exported entry point called directly. It does not establish how a long guest call behaves, or whether a call that yields inside itself survives. It does not establish the mechanism, which is inferred. And it does not establish that a re-write before each call is the right fix, which is a design decision this entry does not make.

**The boundary.** `crates/native/examples/jni.rs` and this entry. The 187, the row's checks, the four weak names and the gate's verdict are untouched, the value lines and the three occurrence counts are unchanged, the Linux row still passes its 5 of 5 and its 3 of 3, and no fence is added, so no guard list changes.

## 154. A5's Windows side is green: the object produced its value in a Windows process and the child exited 0, on a call shape whose window is three instructions (the run of bundle A2x)

**What the run showed.** The `native-loader` run of commit `bc73a99c0cf4110c2e72bf7b6f2fc2b85ac83155` came back with all five jobs green. Quoted from the report of that run: `child exit: exit code Some(0)`, `checks: 5 of 5 passed`, `checks: 3 of 3 passed`, `GetVersionString: "Dolphin 2603a-dirty" (19 bytes) via the exported entry point, called directly`, and `GetGitRevision: "5e7cc91d8c9a43ca189b288937f65c9763af9c22" (40 bytes)`. The property value occurred once in the object and zero times in each dex; the second value occurred once in the object and once in `classes.dex`, printed as evidence and not asserted on. Two re-write lines printed, the one before the first entry-point call and the one before the `GetGitRevision` call, and on both the value asked for equalled the value read back. The addresses themselves are in the run log, which was not read here.

**Only two of the four wrapped calls ran, and that is the row's own shape.** The direct `GetVersionString` call returned a non-empty string, so the `JNI_OnLoad` branch was not entered and neither of the two calls inside it happened. Two re-write lines mean two calls into the object, not two of four missing.

**What that is worth.** This is the first run in which an Android x86_64 object loaded by this loader produced a value on a Windows host and the child exited 0. The JNI table, the trap table, the shim, the relocation and the calling convention all worked together there, and the three checks the row asserts on passed, including the two that say the value cannot have come from Java.

**The window the green rests on.** `with_guest_fs` writes `%fs`, reads the base back into a variable, and calls, in that order and with no I/O between the three. The green is therefore a statement about calls whose whole body runs inside a window that no yield crosses: three instructions, `wrfsbase`, `rdfsbase`, `call`. It is not a statement that the object runs on this host in general.

**A correction to the record: `probe-guard`.** The seven runs before this one reported `probe-guard` skipped, and the record treated that as a workflow defect, with the guard unable to run on a red commit. The cause is in the workflow and it is not a defect: `probe-guard` declares `needs: probe` and no `if:`, so it runs only when `probe` succeeds, and `probe` had failed on each of those runs. On this run `probe` succeeded and `probe-guard` ran for the first time. What remains is a documentation mismatch: the comment on the probe job's upload step says the guard job "needs a file to read either way", which is an intent the job's condition does not implement. Why `probe` passed on this run when it failed on the seven before it is not explained here and is worth a look of its own.

**The fs-gate's one death in thirteen child-runs, as a hypothesis about that row.** Entry 148 recorded a `main` death in the gate's run 3 of 5 whose fault line read `read of address 0x28` with a base of 0 in the handler, printed after a line showing the child had written a base. Entry 153 measured that a yield alone takes the base away. A preemption between the child's write and its read would produce exactly that pair of lines, and the gate's repeat loop is the one place in this tree where a write and a read are separated by nothing but a scheduling decision. That is a hypothesis about that row and not a measurement of it: nothing in the gate prints when it was preempted.

**What this entry does not establish.** It does not establish anything about the object's other symbols: 4902 symbols resolved, of which this row calls two entry points, so one exported function returning its value says nothing about the rest. It does not establish that a call which yields inside itself survives, and every call in this row is short and none of them yields. It does not establish that the row would be green with a longer call, with a call that allocates from the host, or with a guest path that reaches `qsort`, `bsearch` or the atexit list. And the `%fs` defect of entry 153 is open and untouched by this run: the green rests on re-writing the register immediately before each call, which is a workaround whose soundness depends on the guest not yielding inside the call.

**The boundary.** `docs/DECISIONS.md` and this entry. No code changes, and no fence, so no guard list changes.

## 155. The `%fs` question gets a fixture that asks it five ways, plus the two other readings from the same run: three attempts of the jni row, and a gate that died twice in one attempt (bundle A2y)

**Why this exists before any fix.** The order was to reproduce the defect before building anything against it: a scheduler preemption losing the register "has to be reproduced ... I am not shipping a patch to 14,859 instructions to fix something we have not seen break in a library". So this bundle adds an instrument and no fix. Nothing in it changes the shim, the row's checks, the 187 or the gate.

**The fixture.** `crates/native/tests/fixture/guard_fixture.c` holds five functions, all compiled with the stack guard, so every one of them reads the guard at `%fs:0x28` on entry and compares it on exit. It is built by `scripts/native-fixture.sh` with `-nostdlib -fstack-protector-all -ftls-model=initial-exec`, so the object also carries a thread-local block and a `%fs`-relative access of its own. What the object is, as the row prints it: `14472 bytes`, `20480 bytes mapped, 4 symbols resolved, started: true`, and `pt_tls: vaddr 0x3eb0, filesz 8, memsz 8, align 8`. It imports four names: `fopen`, `fread`, `fclose` and `__stack_chk_fail`. It carries one `R_X86_64_TPOFF64` relocation, for `guard_slot` at `.rela.dyn` offset `0x3ff8`, and the code that uses it is `mov 0x2d39(%rip),%rdx` then `mov %fs:(%rdx),%rax` and `mov %rdi,%fs:(%rdx)`.

**The five functions.**

- `guard_host_io(path, rounds)` yields through the host: `fopen`, `fread`, `fclose` in a loop of `2000` rounds, then it writes a local after those calls. This is the case where a yield happens inside the guest's own call, with no re-write possible between the host call and the guard's compare.
- `guard_spin(iterations)` makes no host call at all: a `volatile` accumulator over `1000000000` iterations, then a local written after the loop. It exists to cross several scheduling quanta without the guest yielding, which is the preemption case rather than the yield case.
- `guard_null()` is a control: it reads `*(volatile u64*)0x28`, the same address the guard is read from, so the row can see what a real fault at that address looks like.
- `guard_tls(value)` is a real thread-local variable and not the guard: `__thread u64 guard_slot = 0x1111222233334444UL`, and it returns the value read before the store exclusive-ored with the value stored. The return therefore names the memory the access found: the module's initial value if the offset landed in the loader's block, something else if it landed anywhere else.
- `guard_smash(count)` is the second control: it writes `64` bytes into a `16`-byte local, so the guard must be detected and the epilogue must call `__stack_chk_fail`.

**The row.** `crates/native/examples/guard.rs` spawns one child per function, the same shape the other rows use, and the child is what makes a fault reportable: the parent prints the child's stdout with `  | `, its stderr with `  ! `, and its exit status. The child loads the object, prints the object's size, the fault handler's status, the load line, the `pt_tls` line, the `%fs` line and this row's own module base, and then makes its one call through `crates/native/examples/common/fsguest.rs`, which writes `%fs` with `wrfsbase` where the row owns the register and does nothing where it does not. It is registered as the last row of the probe job, after the `jni` row, so no earlier row's step number moves. It needs no declaration in `scripts/probe-refusals.sh`: that check asks the shim for the names whose call ends the process, and none of this object's four imports is in that table, so the row has nothing to declare.

**What the row does on the host that cut this bundle, Linux x86_64.** On this host the row does not write `%fs`: the register belongs to the C library, so the block line reads `the guest's thread control block: none, so this row does not write %fs and the call runs on the register the host runtime set`, and the `%fs` line says it was not read here rather than printing a zero. The five results, each the parent's line for that child:

- `guard_host_io returned 0x1f41c`, `child exit: exit code 0, no signal`
- `guard_spin returned 0x65e5bbc71d522b1c after 239 ms of spinning, 1000000000 iterations, no host call in the loop`, `child exit: exit code 0, no signal`
- `guard_null`: `child exit: signal 11, no exit code`, with no result line
- `guard_tls: passed 0x777788889999aaaa, returned 0x777788889999aaab, so the value the function read before its store was 0x1`, `child exit: exit code 0, no signal`
- `guard_smash`: the shim's line `shim: __stack_chk_fail: the stack canary was wrong` on stderr, then `child exit: signal 6, no exit code`

The guard reads on this host are `%fs:0x28` against the C library's own canary, which is why the three functions that return do return: nothing on this host moves the register the guard is read from. The `0x1` in the `guard_tls` line is the same fact seen from the other side: the object's offset is `guard_slot`'s value minus the block's size, so it is `-8`, and with the host's register in place that read lands eight bytes below the host's thread pointer, not in the loader's block. The loader's own block and thread pointer are non-zero and distinct for every child, printed on the `pt_tls` line.

**The jni row on the same commit, three times.** Entry 154 records one green read. The same commit's `native-loader` run was then read three times: the original run and two re-run-all-jobs attempts of it, which are three attempts of one run and not three runs. All three reads were identical on the five items entry 154 quotes: the child exit code, both `checks:` lines, both re-written lines printed with the value asked for equal to the value read back, and no fault line from the row anywhere. So the row is green in three attempts on one commit, which is a stronger statement than one attempt and a weaker one than three commits.

**The gate reproduced its death twice in one attempt, and one of the two is new.** In attempt #3 of that run, runs 2 and 3 of the gate's five child-runs died. Run 3, child `main`, ended after the line `fs-gate: main thread: fs base 0x0 -> 0x236658f0008, block 0x236658f0000 of 8 bytes, thread pointer at the block's end`, with `fs-gate: fault: code 0xc0000005, instruction at 0x7ff71fca8860, read of address 0x28, %fs base read inside the handler 0x0`. That is the shape entry 148 recorded in A2u's run 3: a base written, and then read back as zero. Run 2, child `teb`, is a child that had never died before; its last line was `fs-gate: value: teb-fs-0x28 0x0` and its fault was `fs-gate: fault: code 0xc0000005, instruction at 0x135dec910fb, read of address 0xfffffffffffffffc, %fs base read inside the handler 0x0`. The attempt's own tallies, quoted: `repeat: 5 runs, 4 green`, `main died in 1 of 5`, `teb died in 1 of 5`, `access violations the handler reported in the other children: 2, of which at an address below 0x1000: 1`, and `rule at least one green run, 4 of 5 runs green`. Across every gate run read so far that is 36 green child-runs of 38, with deaths in three runs: A2u's run 3, and this attempt's run 3 and run 2.

**What the two deaths say, and what they do not.**

- The `teb` death is at `0xfffffffffffffffc`, minus four, and not at `0x28`. That is a different instruction shape, in the gate's own spike code rather than in a guest object. The statement that the guard read is the only use of the register in this library was measured on `libmain.so` and stays a statement about that object: it does not become the claim that a dead register can only ever be seen at `0x28`. The `teb` child is a caveat on that sentence and not a contradiction of it.
- This is the strongest evidence the tree has for the preemption claim, because it reproduces the shape in our own code with no guest object loaded at all. It is still evidence and not proof: nothing in the gate prints when it was preempted, so the preemption stays consistent with these deaths rather than shown by them. The fixture's `guard_spin` is the direct test, and it is the one that decides whether re-writing the base before each call could ever have been enough.
- Two deaths in five runs in one attempt, after an attempt with none, is a wide spread. That is what a scheduling-dependent defect looks like, and it is why a green gate is not a fix.

**What this entry does not establish.** It does not establish anything about Windows: the four results the order asks for are that host's, and they are not in this entry because they do not exist yet. No fix is designed against them, and this entry is the instrument, not a finding about the defect. It does not establish how many quanta `239 ms` of spinning crosses on the Windows runner: a quantum is a property of that host's scheduler, and the row prints elapsed time rather than quanta. It does not establish that a yield inside a guest call loses the base, because on this host the row never writes the base to lose. The Linux numbers above are this host's and are prose for that reason: another host running the same tree would print a different elapsed time and a different `guard_tls` value, and a zero would mean the same thing only if its thread pointer happened to sit at zero. Nothing here measures the object's own `14,859` guard reads: the fixture's five functions are the whole sample. And the row does not say which thread made the call, so it cannot distinguish a preemption of the calling thread from anything else that moves the register. Nor does anything here show that the gate's two deaths were preemptions: they are consistent with it and nothing more, and the fixture's `guard_spin` result that would test it is not in yet.

**The boundary.** `crates/native/tests/fixture/guard_fixture.c`, `crates/native/examples/common/fsguest.rs`, `crates/native/examples/guard.rs`, one build line in `scripts/native-fixture.sh`, one step in `.github/workflows/native-loader.yml`, and this entry. No fence, so no guard-list change.

## 156. The guard row never ran because a red jni row came first, and that red is the defect firing inside a live guest call at the instruction entry 152 predicted (bundle A2z)

**The instrument was blocked, and that was a design error in the workflow.** The guard row is the last step of the probe job, so when the `jni` step went red the step after it was skipped: the probe log of that attempt holds no `example guard` group at all, and the only trace of the fixture is the artifact the fixture job built. An instrument that runs only when the row before it passed is not an instrument, and a red `jni` row is exactly when its numbers are worth reading. The fix is one line on that one step, `if: always()`, with the step left last so no earlier step number moves. It is enough as the workflow stands: the objects the row reads arrive in two `actions/download-artifact` steps at the top of the same job, which run before any probe row and are not affected by a probe row failing. If the fixture artifact were ever missing, the row would fail visibly instead of silently.

**What the red run printed.** Quoted from the report of that run: `child exit: exit code Some(-1073741819)`, and the row's own summary `checks: 1 of 3 passed`, with `check: the child ran to an ending of its own, not to the timeout: ok`, `check: every check the child printed passed: FAILED` and `check: the child exited 0, so the value was obtained and the property held: FAILED`. The child printed no `checks: N of 5` line, so it died before its own summary. The first call's line printed with both numbers equal, `%fs re-written with wrfsbase immediately before the first entry-point call: asked for 0x1d4be8b0000, read back 0x1d4be8b0000`, so the first call returned its value. Then `%fs base immediately before the GetGitRevision call: 0x0` and `jni: fault: code 0xc0000005, instruction at 0x1d4bfe4965c, read of address 0x28, %fs base read inside the handler 0x0`, with the object base `0x1d4bf990000` and the object `29421568` bytes.

**The offset, checked against the object rather than subtracted from the report.** `0x1d4bfe4965c` minus `0x1d4bf990000` is `0x4b965c`. The object in this tree at `target/android-object/libmain.so` is `15285456` bytes with sha256 `3c9999b9aedf6af505ff7b3fd28ad2f86b80d6a0c958608b1399e8e56b151c81`, the pinned one, and at that address it holds `64 48 8b 04 25 28 00 00 00`, `mov %fs:0x28,%rax`, in a prologue: `push %rbp`, `mov %rsp,%rbp`, `push %rbx`, `sub $0x28,%rsp`, `mov %rdi,%rbx`, and then the canary read. So this is the instruction entry 152 recorded, reached in a released object inside a live guest call, with no part of it in our own spike code. It is the strongest instance of the defect the tree has: the gate's two deaths are our own code, and entry 154's green was a call shape whose window was three instructions.

**Why the second re-written line is absent, read out of the row's source.** `with_guest_fs` writes `%fs`, reads the base back into a variable, makes the call, and prints the line naming the call only after the call returns. That order is entry 153's fix and it is deliberate: the print is itself a yield, so it cannot sit between the write and the call. A call that faults therefore cannot print its own re-written line. The `%fs base immediately before the GetGitRevision call` line is printed before the write and is the reading taken before it, `0x0`, which is the state entry 153 records once the first call has returned and the row has printed and read two dex files. So the second write was attempted, through the helper, and the line is missing because the call it names did not return. None of the three explanations that were on the table is what happened, and this is not a row bug.

**What the row cannot say, and that is a cost of entry 153.** The second call's read-back exists only in a variable in the child that died, so the log cannot separate a write that took and a base lost afterwards from a write that did not take. It bounds the loss to the window between the write and the canary read, which holds the read-back, the call instruction and five prologue instructions, and no host call and no I/O; it does not place the loss inside that window. A row that printed the read-back before the call would separate the two and would put back the yield entry 153 removed, so the ambiguity is the price of the measurement being honest.

**The count, honestly.** The `jni` row on this object has now been read four times: `bc73a99` three times, the original run and two re-run-all-jobs attempts, all five items identical each time, and `c1060de` once, red at the second call. Three greens and then a red, on the same object with the same row in the same session, is what a scheduling-dependent defect looks like, and it means `bc73a99`'s three greens were never a stable baseline.

**What this entry does not establish.** It does not establish that the second write took: the read-back that would say so died with the child. It does not establish that a preemption caused this red, only that the loss happened in a window with nothing in it that a guest would call a yield. It says nothing about `guard_spin`, which still has not run, and so nothing about the patch decision. It is not a patch and contains none. And the two gate deaths remain consistent with a preemption rather than proof of one.

**The boundary.** One step in `.github/workflows/native-loader.yml`, `if: always()` on the guard step, still last. No code, no shim, no change to the row's checks, and no fence, so no guard-list change.

## 157. The write a faulting call was made under is now printed by the handler, because a diagnostic between the write and the call would be part of the defect (held, not cut)

**A correction of the framing, recorded rather than footnoted.** The red of entry 156 left three explanations on the table: the second write was never attempted, it was attempted outside the printing helper, or it was attempted and did not take. Reading the row's source settled it and none of the three is what happened. `with_guest_fs` writes `%fs`, reads the base back into a variable, makes the call, and prints the line naming the call only after the call returns, because the print is itself a yield and entry 153 removed every print from between the write and the call. So the second write was attempted, through the helper, and its line is missing because the call it names did not return. The missing line is the row's intended shape, and that red is not a row bug. This entry carries the correction because entry 156 is already committed with the run it describes.

**The rule this session keeps re-learning.** Any diagnostic that prints between the write and the call is part of the defect and not a measurement of it: a printed line yields, a yield takes the base away, and a row that printed there would be measuring its own instrument. Entry 153 applied that rule by deleting the print. This bundle applies the same rule from the other side: the write's read-back is stored in a static before the call, and the printing is deferred to the vectored exception handler, where the call has already faulted and no yield can sit in front of anything.

**What was added, in `crates/native/examples/jni.rs` only.** `with_guest_fs` now takes the call's name as a `&'static str` and, immediately after the read-back and before the call, records the block asked for, the value read back and the name in four statics. The handler prints one more line after the fault line it already prints: `jni: the write the last call was made under, for <the call's name>: asked for 0x<block>, read back 0x<value>`, formatted into the same `Buffer` and written by the same `WriteFile`, so the two lines arrive together. Three properties are deliberate: the statics are per process and each child is its own process, so no child can report another's write, and every child starts at "not recorded"; the line names the call, because the row makes up to four and the question is which one's write landed; and the value read back is stored last, so its being set is what tells the handler there is a write to report.

**It is diagnostic and nothing else.** No check reads it, `checks: 5 of 5` and `checks: 3 of 3` are untouched, and the line is printed evidence like the second value's occurrence counts. On this host, where the handler does not run, the row is unchanged after the edit: `checks: 5 of 5 passed` and `checks: 3 of 3 passed`, measured on the Linux row in this run.

**What this entry does not establish.** No Windows run of it exists: the line has never been printed on a host that writes `%fs`, so the entry establishes what the row will report and not what it reported. It reports the last write only, which is the one that matters when a later call faults and says nothing about an earlier write that succeeded. And it does not resolve entry 156's ambiguity by itself: on a red run it will say what the write produced, and the reader still has to decide whether a base lost after a good read-back was lost in the window before the call or inside the callee.

**The boundary.** `crates/native/examples/jni.rs`, and this entry. No fence, so no guard-list change. No bundle is cut with it yet: the A2z run has to be read first, because the workflow cancels a run in progress on a new push and that run is the one that answers `guard_spin`.

## 158. The guard row becomes a test: the write the call runs under, the phase a fault happened at, five repeats and an expected class per function (bundle A3)

**What changed, and why each piece.** Five things in the row, and one in the shared helper. The static read-back entry 157 built for `jni.rs` is folded in here rather than cut separately, as ordered: `fsguest::with_guest_fs` records the block it asked for, the value it read back and the call's name in statics immediately before the call, and the handler prints them, so a call that faults still reports what its own write produced. The line that used to read `%fs base before the call` now says what it is: `%fs base after the thread control block was built and written, before this call's own write`, because `fsguest::build_block` calls `rewrite(block)` itself and that line was reporting `build_block`'s write and not the call's. The child prints where the object was mapped, `load: N bytes mapped at 0x<base>`, so a faulting instruction's offset into the object can be read off. The fixture carries a phase word, `volatile u64 guard_phase`, set to 1 at the top of each body and to 2 just before each return, so the handler can print how far the function had got: phase 0 is the prologue's canary read with the body never run, phase 1 is a fault inside the body, phase 2 is the epilogue's canary read with the body finished. And each function is run five times, with a per-class tally printed and an expected class that a repeat has to land in.

**The expected classes are today's, so this commit changes no verdict.** On Windows: `guard_host_io` and `guard_spin` are expected to fault with the base lost, `guard_null` and `guard_tls` to fault with the base live, `guard_smash` to report the canary. On a host whose C library owns `%fs` the row writes nothing, so `guard_host_io`, `guard_spin` and `guard_tls` are expected to return, `guard_null` to die with no fault line, and `guard_smash` to report the canary. A repeat outside its class makes the row print `guard: N of 5 functions had a repeat outside its expected class, so this step fails` and exit 1. What that buys is the thing the row could not do before: a change in behaviour fails the step instead of sitting in a log someone has to read.

**Measured on this host while cutting this bundle.** `native-fixture: target/native-fixture/libguardfixture.so 14576 bytes sha256 f8f7fea9d8bf7bcb2c598824b4fe5470013c3cab2f84d5c26d26e9ecb3acfb07`, 25 children in one run, and per function `5 of 5 repeats landed in the expected class`: `guard_host_io` and `guard_spin` and `guard_tls` returned, `guard_null` died with signal 11 and no fault line, `guard_smash` printed `shim: __stack_chk_fail: the stack canary was wrong` and died with signal 6, and the row printed `guard: every function's repeats landed in its expected class` and exited 0.

**What this entry does not establish.** It establishes what the row will report and not what it reported on Windows: no run of it exists there, so the phase counts and the five-repeat tallies are unmeasured. The expected classes will have to change in the patch's own commit, and until they do, a patched row will fail this step by design. And the phase word says where the fixture had got, not what took the base: it separates a loss before entry from a loss during the body, and nothing more.

**The boundary.** `crates/native/tests/fixture/guard_fixture.c`, `crates/native/examples/common/fsguest.rs`, `crates/native/examples/guard.rs`, `crates/native/examples/jni.rs` (the static read-back of entry 157), and this entry. No fence, so no guard-list change.

## 159. The five guard children on Windows: two faulted with the base lost, two with the base live, one reported the canary, and the row could not yet say where the loss happened

**What the five children did.** Quoted from the report of that run: `guard_host_io` and `guard_spin` each faulted on a read of address `0x28` with `%fs base read inside the handler 0x0`, after the row had printed a base present; `guard_spin` is the one that matters, because a spin of `1000000000` iterations has no host call in it and no yield available to it; `guard_null` faulted at `0x28` with the base live, so the row discriminates rather than failing everything; `guard_smash` reached `__stack_chk_fail` and exited `0xC0000409`; and `guard_tls` faulted with the base live, for the reason entry 160 gives.

**The confound, recorded and then ruled out from the source.** The row printed `%fs base before the call` and that print is a yield, so a base present there and gone at the canary read had two candidate causes: the print, or the call. It is ruled out from the source and not from a run. That line is printed before `build_block` writes and before the call; the call's own write happens inside `with_guest_fs`, whose Windows body is `rewrite(block)`, `let read_back = fs_base()`, `let out = call()`, and the print only after the call returns, so between the write and the call there is one `rdfsbase` and nothing else. The print cannot have taken a base away from a write that comes after it.

**A write in the row that nobody had accounted for.** `build_block` calls `rewrite(block)` and then prints the base it reads back, which is why the old line could print a live base before any call had been made. So that line described `build_block`'s write, not the call's, and its label was wrong. Entry 158 corrects the label and adds the static that reports the call's own write, which is the only thing that can report it when the call faults.

**The hypothesis, and the limitation that has to be said before any patch is read as a success.** The loss looks like it scales with time spent in guest code without a re-write: the jni row's short windows are green most reads while a spin of `1000000000` iterations faulted, and the gate's own children die in the same shape with no guest code at all. That is a hypothesis and entry 158's phase counts are what measure it. What does not depend on the measurement: patching the canary read fixes the most common use of the register in this object and leaves genuine `__thread` access exposed for any guest that runs longer than a quantum, so a green patch is not "TLS works", and `guard_tls` staying red after the patch is the line that says so.

**What this entry does not establish.** It does not establish that the spin lost the base, because nothing in that run placed the faulting read: the phase classification that would place it had not been built yet, so "the loss needs no guest yield" is not established by this run and is not written here as though it were. It does not establish a rate: one run, one child each. And option 1 stays dead on both branches regardless of the classification, because a prologue fault leaves no transition for a re-assert to hook and an epilogue fault happens inside a spin that has none either; the only route that would have revived it was the print's yield, and the source closes that.

## 160. `guard_tls` faulted because `%fs` pointed at the Bionic TCB while the module's block lived in another allocation: the relocation is right and the layout is wrong (a correction)

**The correction first.** When this fault was read, the loader was taken to be computing a positive `TPOFF64` where a negative thread-pointer-relative offset was due, and that is wrong. The object's `.rela.dyn` holds one entry, offset `0x3ff8`, type `R_X86_64_TPOFF64`, symbol `guard_slot`, `Sym. Value 0`, addend `0`, with `PT_TLS` at `filesz 0x8, memsz 0x8, align 0x8`, and the loader's arm computes `s.value - tls_size`, which is `-8`, and writes that into the slot. Negative, thread-pointer-relative, correct. What the earlier reading got wrong was to treat an address that did not match the loader's own thread pointer as evidence about the relocation; the object and the loader's own line settle it, and the entry that carries the correction is this one.

**What the fault actually was.** The child's block line reads `the guest's thread control block: 0x2025eee0000, 10 slots of 8 bytes, the stack guard 0x5a1720246b100001 at slot 5 (0x28), the empty dtv 0x2025eef0000, read back 0x2025eee0000`, its `%fs` line reads `0x2025eee0000`, and its fault is a read of address `0x2025eedfff8`. `0x2025eee0000 - 8 = 0x2025eedfff8`: the object computed the correct offset from the base it was given, and the base was the Bionic TCB page, which the row wrote with `build_block`'s `rewrite`. The module's own block is at `0x2025eed0008` with its thread pointer at `0x2025eed0010`, sixteen pages below, in an allocation of its own. So the access landed in the unmapped gap below a page-aligned TCB, with the base perfectly live.

**What that is, and it is not the row alone.** The loader puts the module's thread-local block in one allocation and the guest runs on a Bionic TCB in another, so a negative offset from the TCB can never reach the block: `guard_tls` cannot work as built however correct the relocation is, and neither can a real library. Bionic puts the block below the thread pointer in the same thread region and points `%fs` at the TCB, which is why both the guard at `%fs:0x28` and initial-exec references work there.

**The proposed fix, accepted as the design, not built here.** One allocation holding `[module TLS blocks][TCB]`, `%fs` at the TCB base, and `tpoff` the negative distance from that pointer to the block, so the relocation arithmetic stays exactly as it is and only the address the loader chooses changes. What it covers: the guard and genuine `__thread` access, with one layout and no change to the relocation code. What it costs: the loader's TLS allocation path and every row that builds its own block. The test that tells it apart from today: `guard_tls` returns `0x6666aaaabbbbeeee` with the base live, while `guard_null` stays red at `0x28` and `guard_smash` still reaches `__stack_chk_fail`.

**What this entry does not establish.** That the layout fix is needed for the pinned object: entry 161 shows it is not. That the fix is correct: nothing has been built. And that `guard_tls` would then pass on Windows: the acceptance above is what would say so.

## 161. The pinned object needs no module TLS: no `PT_TLS`, no TLS relocation of any kind, and all 14,859 `%fs` accesses at `0x28`

**The census.** `readelf -lW target/android-object/libmain.so` lists no `TLS` program header. `readelf -rW` holds no `R_X86_64_TPOFF64`, and no TLS relocation of any kind: the count for `TPOFF64`, `DTPMOD64`, `DTPOFF64` and `TLS*` together is empty. `objdump -d --no-show-raw-insn` gives 2,481,731 lines, and every `%fs` reference in them is `%fs:0x28`: 14,859 of them, and no second offset at all.

**What that settles.** Module TLS is not on 6a's path, because this object has no thread-local data, so the layout gap of entry 160 cannot make 6a fail and the layout fix is a recorded limitation for 6b rather than a rebuild of the loader's allocation path. It also means the canary patch covers every `%fs` use this pinned object actually makes.

**What this entry does not establish.** Anything about libraries in general. The first `__thread` variable in any other library makes the last sentence above false, and the layout fix of entry 160 is what would make it true again. The census is about one file, at sha256 `3c9999b9aedf6af505ff7b3fd28ad2f86b80d6a0c958608b1399e8e56b151c81`, `15285456` bytes.

## 162. A green probe now means the defect is unchanged, and the phase word is a deliberate divergence from the order that asked for the classification from the object (bundle A4, pending)

**A correction to what entry 158 says about the step going red.** When the row was ordered to assert, the expectation recorded alongside it was that the probe job would be red on this commit and every one after until the patch landed. That is wrong, and it is worth writing down before a green probe is read as a fix. The row fails when a repeat lands **outside** its expected class, and the expected classes are today's, which are the defect reproducing. So on this commit a green probe means the defect is unchanged and reproducible, not absent. Red now means the behaviour changed, in either direction. That is the right way round for a test that has to be compared against a patch, and the patch bundle is the one that flips the expected classes for `guard_host_io` and `guard_spin` and says so in its own entry. Anyone reading a green probe next to no patch should read "still broken, still reproducing".

**The divergence, with its reasoning.** The order asked for each fault to be classified as a prologue or an epilogue canary read from the row's load base and the object. The row classifies it from a phase word the fixture keeps instead: `volatile u64 guard_phase`, set to 1 at the top of each body and to 2 just before each return, so 0 is the prologue's read with the body never run, 1 is a fault inside the body, and 2 is the epilogue's read with the body finished. Two reasons. It gives three cases rather than two, and the middle one is not hypothetical: a fault inside the body is a different finding from a fault at either canary read. And it does not require the row to know where the object's canary reads are, so it keeps working when the fixture changes or when a different object is measured. What the order asked for is printed as well and not discarded: the child prints `load: N bytes mapped at 0x<base>` and the handler prints the faulting instruction's offset into the object, so the classification can be checked against the address every time. If the two ever disagree, the disagreement is the finding, and neither is authoritative by fiat.

**What this does not establish.** That the phase word cannot be fooled: a fault after the phase is set to 2 but before the epilogue's read would be reported as the epilogue, and a compiler that reordered the store past the compare would too. Both are checked by the address the handler prints, which is why it is printed.

**The base of bundle A3.** `d06ba89feb3973e59da1ac33ec6bf1d1201533ce`, which is what the abbreviation `d06ba89` in that bundle's header resolves to. Entries 157 and 158 are already committed with it, so their text stands as written and this entry carries the two corrections.

## 163. The canary patch: every guard read in the loaded image becomes a `%rip`-relative read of one process-wide value, and the shape the order named is the shape every site in both objects has (bundle A4)

**What it does.** `crates/native/src/canary.rs` runs at load, after the relocations and before anything of the object's runs. It scans the executable segments for instructions that read the guard through `%fs`, places one guard page beside the image, fills it with a value from the platform's random source, and rewrites each site in place to read that page through `%rip`. `%rip`-relative rather than a 32-bit absolute because an absolute form only works if the guard lands below 4 GB, which this loader cannot promise; the page is placed adjacent to the image instead, so the displacement fits, and a site that cannot reach it is refused and reported rather than patched with a wrong address.

**One shape, two opcodes, and the mistake the fixture caught.** The order named one 9-byte sequence, `64 48 8b 04 25 28 00 00 00`, the prologue's `mov` through a SIB byte. The first version of this patch also carried a second pattern for an 8-byte form, `64 48 2b 15 28 00 00 00`, on the reading that the epilogue's `sub` was a shorter instruction with a `%rip`-relative ModRM. The object does not contain that instruction. `objdump -d` on the fixture prints its epilogues as `113a: 64 48 2b 04 25 28 00 00 00  sub %fs:0x28,%rax` and `126a: 64 48 2b 14 25 28 00 00 00  sub %fs:0x28,%rdx`: nine bytes, ModRM `0x04`/`0x14` with `rm` 100, a SIB byte, a disp32, and only the opcode differs from the prologue, `0x2b` against `0x8b`. A disassembly prints two mnemonics; the bytes hold one shape. The patch therefore copies the site's own opcode and ModRM register field rather than assuming a `mov`, so a `sub` stays a `sub`, and both keep their length and their register with two `nop`s after the disp32.

**The 8-byte disp32 form is handled and unmeasured.** No object measured here emits `64 48 2b 15 28 00 00 00`: not the fixture, and not the real object, whose census in entry 161 counts 14,859 sites and this run prints `14859 in the 9-byte SIB shape, 0 in the 8-byte disp32 shape`. The second branch stays in the scan because another compiler is expected to emit it, and it is recorded as defensive and unmeasured rather than as something an object has shown. The fixture proves the `sub` opcode path, not a second length.

**Where the guard page goes, and the earlier run that patched nothing.** The page is taken from beside the image where a page there is free, and from anywhere in the process where none is: the first version only tried pages adjacent to the image, and on this host every candidate beside the 29 MB real object was occupied, so that run printed `canary: nothing patched: no guard page could be placed beside the image, or no random value was available` and the five passing classes in it came from the host's own `%fs`, not from this patch. That is the failure the fallback removes. A site more than 2 GB from the page is refused with its address and the reason, and a row that patched none of the sites it found now fails instead of printing, so a run that certifies nothing cannot exit 0.

**What it costs, in plain words.** We are modifying the shipped library's own code in memory. The canary becomes one process-wide value rather than a per-thread one: two threads now share it, where the compiler intended each thread to have its own, and it lives at a known address inside the process. It still detects what it was for: the prologue stores the value it read, the epilogue compares against the same value, and anything that overwrote the stack copy still differs, so `guard_smash` still reaches `__stack_chk_fail`. What it no longer does is make one thread's canary distinct from another's, so a value learned in one thread is the value another thread holds. An attacker inside the process is out of scope here and named as out of scope rather than left implied: this patch is not a defence against code that already runs with the process's own access.

**Unconditional, with no flag, and why that was acceptable.** The patch runs for every image this loader maps. A flag would mean the row's green depends on which build of the loader ran it, and every row in this tree would have to say which; and the object cannot ask for a per-thread canary it cannot have anyway, because the register it would read is not there. Where no random value is available, or no page can be placed beside the image, nothing is patched and the row prints why, so a silent half-patch is not possible.

**What the row now expects.** `guard_host_io` and `guard_spin` move from *faulted with the base lost* to *returned*; `guard_null` stays red at `0x28` with the base live, because it is a plain read and not a `%fs` one; `guard_tls` stays red with the base live, because that is the layout defect of entry 160 and not this patch's business. On this host the row prints `5 of 5 repeats landed in the expected class` for all five functions and `guard: every function's repeats landed in its expected class`, and the jni row is unchanged at `checks: 5 of 5 passed` and `checks: 3 of 3 passed`. Both rows print the patch's own count: the fixture `canary: 10 sites (10 in the 9-byte SIB shape, 0 in the 8-byte disp32 shape), 10 patched, 0 already patched, guard 0x… = 0x… (randomised at load), none refused`, and the real object `canary: 14859 sites (14859 in the 9-byte SIB shape, 0 in the 8-byte disp32 shape), 14859 patched, 0 already patched, guard 0x… = 0x… (randomised at load), none refused`, so the patched count is printed beside the census rather than inferred from a green row.

**What this entry does not establish.** That the patch works on Windows: no run of it exists there, and the classes above are the expectations the Windows row will be measured against. That `guard_tls` returning on this host means anything about Windows: on this host the register is the host's own and the layout question never arises. That the 8-byte disp32 branch works: no object here emits it, so it is unmeasured code. And that the scan finds every guard read in any object: it finds the shape the compiler emitted here, and another encoding would be a site this scan does not see, which is why the row prints the site count next to the census count of entry 161 rather than assuming they agree.

**The boundary.** `crates/native/src/canary.rs`, `crates/native/src/sys.rs` (`alloc_at`, `alloc`, `random_u64`, `flush_instructions`), `crates/native/src/lib.rs` (the module, the `canary` field and the call), `crates/native/examples/guard.rs` (the report line and the expected classes), `crates/native/examples/jni.rs` (the report line and the failure when no site was patched), and this entry. No fence, so no guard-list change.

## 164. The ARM64 execution layer starts with an interpreter and an oracle, and the oracle found three decoder bugs before any of them could become a green row (bundle B1a)

**What this bundle is.** Rung B1 of docs/PLAN-M6.md section 4, first part: `crates/arm64` decodes and executes the integer data-processing groups (add/subtract immediate and shifted-register, logical immediate and shifted-register, move wide, bitfield, conditional select, two-source shifts and divides, three-source multiply) and the branch groups (immediate, conditional, compare-and-branch, test-bit, register). It is an interpreter, not a JIT, because the plan puts an interpreter first: it is the instrument that proves the semantics, and a JIT is a decision taken after these rungs pass. A group that is not in the crate traps with the address and the word instead of guessing, so "not covered" is a visible result and not a wrong one.

**The oracle, and what it is.** The plan's pass condition is equality with `qemu-aarch64`. The `qemu-aarch64` binary is not what measures this. A hand-written ELF for a twelve-byte program, with the same header shape a linked static binary has, exits 1 under `qemu-aarch64-static` 5.2 and 7.2 in this environment without a word on stderr, while the same binary runs a linked static `busybox` normally, so the binary refuses this input rather than the host refusing the binary. What measures it instead is Unicorn 2.0.1, which is QEMU's CPU core as a library: the same instruction implementation the `qemu-aarch64` binary drives, with the ELF loader removed. Both sides run the identical `.text` blob at the identical addresses, and the fixture's own input table is read from that blob by both, so there is no second build and nothing to differ except the execution. The row prints which oracle it used, so a reader never has to assume it.

**The three bugs the oracle found in the interpreter's first version.** A logical immediate with an element smaller than the register: the bitmask decoder took the element size from the highest set bit of `imms` instead of `N:NOT(imms)`, and rotated the pattern inside the 32-bit word instead of inside the element, so `orr x2, x0, #0xf0f0f0f0f0f0f0f0` produced no change at all while the 64-bit masks around it were right. Conditional select: `o2` is bit 10, not bits 11:10, so `csneg` ran as `csinc` and returned 8 where the architecture returns `0xfffffffffffffff9`. Bitfield: `lsl #4` encodes as `ubfm` with `immr` 60 and `imms` 59, where `immr > imms`, and the field then wraps through the top of the register; the first version masked it off and lost the four bits that had rotated in. Each of the three was a wrong answer the row would have printed green if it had only checked that the cases ran.

**What the row does.** `scripts/row-arm64-b1a.sh` assembles `fixtures/arm64/b1a/cases.s` once with clang for `aarch64-linux-gnu`, pulls the `.text` bytes and the label addresses out of the object with `scripts/arm64-obj.py` (no `llvm-objcopy`, no `llvm-nm`, so the row needs clang and nothing else), runs every case through `scripts/arm64-oracle.py` and through `crates/arm64/examples/run.rs`, and compares the eight registers and the condition flags line by line. Every case starts from flags zero on both sides, so a case that does not touch the flags reports the zero it started from rather than the flags the case before it left behind. A trap in the interpreter fails the row even if the registers would have matched, because a trap means the group is not covered. On this host the row prints a fixture of 1296 bytes, the oracle's own version, and `8 cases, every register and the flags equal to the oracle's`.

**What this entry does not establish.** That loads and stores work: they are not in this bundle and trap. That the extended-register forms, `BFM`, floating point or Advanced SIMD work: none is decoded, and each arrives with its own fixture and its own oracle comparison. That the interpreter is correct beyond these eight cases: eight cases cover the groups listed above and not every operand form of them, and the rungs after B1 are where the operand-form coverage becomes the pass condition. That the oracle is an independent hardware run: it is the same CPU core the emulator uses, so an error in that core would be invisible here; what it is independent of is this crate. And that any of this runs on Windows: no row of it exists there, and this crate is not built for Windows yet.

**The boundary.** `crates/arm64` (the crate, the decoder and interpreter, and the `run` example), `fixtures/arm64/b1a/cases.s`, `scripts/arm64-obj.py`, `scripts/arm64-oracle.py`, `scripts/row-arm64-b1a.sh`, the row in `scripts/gate.sh` and in `.github/workflows/native-loader.yml`, the cold-run list in `scripts/gate.sh` (`target/arm64-b1a`, the oracle's install directory), and this entry. No fence, so no guard-list change.
