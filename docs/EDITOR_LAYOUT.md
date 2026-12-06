# The editor's layouts, read from the APK

**The first screen has no walls left at the class level.** `layout/edit` (`0x7f060001`) is
ScrollView > HorizontalScrollView > EditText, and all three classes exist. What remains for it is
attribute work, listed below, and then the paint path.

## How it was read

- APK: `/tmp/apkc/org.billthefarmer.editor.apk`, sha256
  `343d17e11d0914e1a7708df2781580a0413e52501c0a41d91f7ef725d9615fe9`, from f-droid
  (`org.billthefarmer.editor_198.apk`).
- Id to file: `./target/debug/anyandroid resources <apk>`, which reads the APK's `resources.arsc` with
  our own parser.
- Tags: `./target/tools/aapt2 dump xmltree --file <file> <apk>`, the aapt2 2.20-14304508 binary in the
  repo, which is the oracle for compiled XML. Our own `anyandroid layout` reads the same file through
  `crates/apk/layout.rs` and agrees on the tag tree.

## The seven layouts

| Layout | File | Tag tree |
| --- | --- | --- |
| `0x7f060000` layout/custom | res/bn.xml | TextView |
| `0x7f060001` layout/edit | res/PG.xml | ScrollView > HorizontalScrollView > EditText |
| `0x7f060002` layout/file | res/1h.xml | TextView |
| `0x7f060003` layout/open_file | res/54.xml | LinearLayout > [ EditText, EditText, LinearLayout > [ Button, Button, Button ] ] |
| `0x7f060004` layout/save_path | res/fX.xml | LinearLayout > EditText |
| `0x7f060005` layout/seek_bar | res/ae.xml | LinearLayout > SeekBar |
| `0x7f060006` layout/wrap | res/uS.xml | ScrollView > EditText |

## The first screen: layout/edit (0x7f060001), the one CI run #23 reached

Not a flat list. One chain, three deep, every node with exactly one child:

```
ScrollView             id 0x7f05002d  w=-1 h=-1  fillViewport=true  margins 8dp left/right/bottom
  HorizontalScrollView id 0x7f05000f  w=-1 h=-2  fillViewport=true
    EditText           id 0x7f050026  w=-2 h=-1  typeface=3 (monospace)  gravity=0x30 (TOP)
                                                   inputType=0x00020001 (class TEXT, flag MULTI_LINE)
```

Class by class:

| Tag | Class | Status |
| --- | --- | --- |
| ScrollView | `android.widget.ScrollView` | have it (one child, offset a field, scroll members throw) |
| HorizontalScrollView | `android.widget.HorizontalScrollView` | have it (same shape, sideways) |
| EditText | `android.widget.EditText` | have it (a text node in the host tree; hint and input type are Java fields) |

**Walls left in this layout at the class level: none.** Every tag it contains exists as of the bundle
that added HorizontalScrollView. The nesting also says the container work is done for this screen: one
child per container, three levels, no siblings.

## Attributes in this layout that nothing applies

The inflater reads `id`, `layout_width`, `layout_height`, `layout_weight`, `padding`, `enabled`,
`text`, `textSize`, `textColor` and `orientation`. Everything else in this file is dropped silently,
which is the same class of problem as a missing class, one level down:

| Attribute | Value here | What is lost |
| --- | --- | --- |
| `typeface` | 3 = monospace | the editor draws its text in the default sans font, not monospace |
| `gravity` | 0x30 = TOP | nothing visible: TOP is where drawing already puts the text, and gravity is now applied for the other cases |
| `inputType` | class TEXT, flag MULTI_LINE | nothing yet (no input connection exists), but it is a field an EditText should carry |
| `fillViewport` | true, on both scrollers | nothing yet (the offset is never applied), and the Java setter throws if called from code |
| `layout_marginLeft/Right/Bottom` | 8dp on the root | nothing measurable: the root is placed at 0,0, and margins are not implemented at all |

Of these, `typeface` changes the pixels of a first frame; `gravity`, `fillViewport` and the margins
are now applied (gravity for TOP is a no-op, which is why this layout looks the same either way);
`inputType` changes behaviour only and stays dropped and recorded.

## Across the whole app

Distinct tags in all seven layouts: `TextView`, `LinearLayout`, `EditText`, `Button`, `ScrollView`,
`HorizontalScrollView`, `SeekBar`.

Missing classes: **SeekBar**, in `layout/seek_bar` only. Everything else exists. So the next class wall
in the app, after the first screen, is one class.

## What could not be determined

- Which of these layouts the editor inflates on which action. Only `layout/edit` is confirmed, by the
  run that named `0x7f060001`; the rest are read from the APK, not from a run.
- Whether the editor also builds views in code, which the earlier `api-usage` read suggested and which
  the inflation of `layout/edit` does not rule out. The dex is the place to answer that, and it has not
  been read for `addView`/constructor calls.
- How Android applies `gravity` to a `ScrollView` child versus an `EditText` (the attribute is on the
  EditText here, so it is the EditText's own gravity), and the exact pixel effect of `typeface=3` with
  our bundled fonts: there is no device oracle in this repo for either.
