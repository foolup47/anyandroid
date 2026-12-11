# Working rules

Rules that came out of a specific mistake, each with the mistake named, so a reader can check the
reason instead of taking the rule on trust.

## The instruction is the intent, the source is the behaviour

Where an instruction and the source disagree, the source wins, and the disagreement is recorded. An
instruction says what somebody wants. Only the source says what the system does. Following the
instruction when the source contradicts it produces a picture that looks right and is not, and the
record is what stops the same instruction being followed a second time.

Four times in one session on this project the instruction was the main agent's, was wrong, and the
source was right:

1. **The bar's title.** The plan was to draw `Activity.title` in the action bar. The app's own
   bytecode sets a custom view and turns on `setDisplayShowCustomEnabled`, and a custom view replaces
   the title in the framework's `ActionBarView`, so there was no title path to draw. Nothing was drawn
   (docs/DECISIONS.md, the bar entries).
2. **`removeCallbacks`' return value.** The instruction was to return false when no callback was
   removed. The documented contract is that the value says whether the view asked its handler, "may or
   may not have been actually removed", and that is what the app branches on. The method returns true
   (entry 49).
3. **Vertical centring of the bar's custom view.** The claim was that the framework centres a custom
   view vertically. It does, for a custom view that brings no layout params of its own
   (`DEFAULT_CUSTOM_GRAVITY`), and it does not for this app's view, which carries
   `ActionBar.LayoutParams` with `layout_gravity` 0x5: masking 0x5 with the vertical mask gives 0,
   which is not a gravity of 0, so the `NO_GRAVITY` substitution does not fire and the view sits at
   the top (entry 52).
4. **The font.** The prediction was that a family name we do not register (`sans-serif`) would measure
   differently from our own `Roboto`, and that this would explain a 16px line height on Linux against
   17px on Windows. On Linux all four requests - ours, the framework's, an impossible name, and our
   three families in order - measure identically to six decimals and the same height. The family name
   selects nothing there, so the prediction was wrong and the measurement stands.
5. **The font probe's output.** The probe was written to answer a platform question by printing, and it
   passed by design. `cargo test` captures a passing test's stdout, so the run went green and printed
   nothing anyone could read: the evidence existed in the process and not in the record. A probe whose
   output is captured has produced no evidence, and the run being green makes it look as though it did.
   It now runs a second time with `-- --nocapture` on both jobs.

The habit that catches these: when a number, a return value or a placement decides what gets drawn,
read the source that owns it before building on it, and say where you read it. Reading to learn
behaviour is allowed and is logged in NOTICE; copying code is not.

## Measure the measurer

Before a number shapes a plan, run the tool unchanged, then run it differently, and explain any
difference before believing either. A tool that has never been checked against a second reading of the
same fact has been measured once, by itself. (Written up with the tracker's own defect, where the
count of implemented classes was 200 against 272 depending on one regex.)

### A build configuration is part of the measurement

The same code gave two answers depending on how the binary was built. `run-activity` attaches a view
tree only when the CLI is built with `--features render`: without the feature the run dies in
`onCreate` at `setContentView` with "no window is attached: the host has not created a view tree",
and with it the same run exits 0 through create, start and resume. Nothing in that error names the
feature, so the first reading of the failure looks like a wall in the repository and is not one.
Record the build configuration next to the result, and when a run fails in a way no code change
explains, check what the binary was built from before reading the code.

### A throwaway tool that answered a question goes in the repository

A throwaway that answers a question is worth keeping; the one that vanished cost a run. The decoder
that read the editor's bytecode was written in `/tmp`; the sandbox restarted, took it with it, and the
next question about the same bytecode could not be answered until it was written again. It is not
shipped code and it does not belong in a bundle, but it does belong in the tree under a name that says
what it is (`scripts/dev/`), because a tool the work depends on does not exist if it lives somewhere
that does not survive.

## The gate is a script, not a list

A bundle is checked by running something, not by remembering something. AJ changed
`tests/java-lib/src/android/view/ViewHost.java`; the list of checks kept for the bundle did not
include `scripts/build-boot-dex.sh --check`, so every row that was run came back green and run #72
failed on the one row that was not (docs/DECISIONS.md entry 75). The cost was a whole run, and the
same stale DEX also hid the real defect behind it: the binary carried Java that had no `focus` method,
the call that focused the editor returned an error that was discarded, and nothing printed.

`scripts/gate.sh` is that list, in the order CI runs it. When a check matters, it goes there, and the
next person does not have to know it exists.

## A line an entry quotes is echoed by the script that writes the log

Three times a claim about a printed line has not been carried by the log. Entry 71 quoted three
measurements that the tests asserted and never printed. Entry 72 said every keyed run prints
`focus: handle N focused=true`; the program printed it, the script that writes the log printed only
the key and count lines, and in that run the call never reached the print either. Run #73 printed it
again into `target/editor/key.log` while the CI log showed a reader nothing.

A line a reader is meant to check has to travel the whole way: the program writes it, the script
echoes it, the log carries it. When a script prints a subset of a log, the subset is the record.
`scripts/editor-key-delivery.sh` echoes every focus line now and fails the row when the key row has
none, so the claim and the log cannot part company again.

## A new entry's fence is covered by a named list

A new entry's fence must be covered by a named `entry-blocks.py` list in `scripts/gate.sh` and in the fixture
job, and `scripts/entry-fence-exceptions.txt` is closed above its ceiling: it records entries whose fence
quotes evidence that no longer exists on this host, not entries nobody has got round to naming
(docs/DECISIONS.md entry 264).
