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
