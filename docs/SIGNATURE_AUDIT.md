# Framework signature audit

The dex resolves a member by exact name and descriptor. A member we declare with a looser type than
the framework is therefore a wall an app hits as `unresolved method`, in whatever order apps touch
it, one round trip at a time. `scripts/signature-audit.py` finds them up front.

    scripts/signature-audit.py            # compiles tests/java-lib/src, then compares with javap

It reads our compiled classes and `target/tools/android-34.jar` with javap (JDK 11 jdeps module) and
compares name, parameter types and return type for every class in the shim.

## Result at m5f (26 classes)

SIGNATURE DEVIATIONS: 8. These are walls; each one breaks an app that calls it.

| member | ours | framework |
| --- | --- | --- |
| `android.content.Context#getResources` | returns `java.lang.Object` | returns `android.content.res.Resources` |
| `android.view.View#getParent` | returns `android.view.ViewGroup` | returns `android.view.ViewParent` |
| `android.view.View#<init>` | `(int)` handle | `(android.content.Context)`, `(Context, AttributeSet)`, ... |
| `android.view.ViewGroup#<init>` | `(int)` | `(Context)`, ... |
| `android.widget.TextView#<init>` | `(int)` | `(Context)`, ... |
| `android.widget.Button#<init>` | `(int)` | `(Context)`, ... |
| `android.widget.LinearLayout#<init>` | `(int)` | `(Context)`, ... |
| `android.preference.PreferenceManager#<init>` | `(Context)` | `()` (deprecated) and `(Context, int)` |

ONLY OURS: 42 helpers the framework does not declare (`attach`, `performCreate`, `viewHandle`,
`pointInside`, `enqueue`, ...). Harmless: no app can call what the framework does not declare.

MISSING CLASS: 1, `android.util.SuperNotCalledException`, which is real AOSP but not in the public
SDK jar; ours comes from the boot DEX.

## Order of work

1. `Context#getResources` is on the editor's path and is the current wall: it needs
   `android.content.res.Resources` (with `Configuration` and `DisplayMetrics`) wired to the resource
   system from 4a, and `Context.getResources()` declared to return it. Next bundle.
2. The five view constructors: apps that build views in code (`new TextView(this)`) fail to resolve.
   Fixing them means a Java constructor that asks the host for a view handle, so it belongs with the
   Java-facing view work, not with a signature tweak.
3. `View#getParent` returning `ViewParent`: cheap, needs a `ViewParent` interface in the shim.
4. `PreferenceManager(Context)`: apps use the static accessors, not the constructor; lowest value.

Everything below the first item is recorded in `compat/tracker.json`.
