//! M3 3b: an Activity without a window, driven by the Rust host pump on Linux.
//! The app DEX is `tests/activity/*.java` compiled by `scripts/activity-fixtures.sh`.
//! There is no real-Android oracle here (an emulator is not available): the expected output is the
//! order the Android documentation specifies for the lifecycle and for Handler delivery
//! (by due time, then by posting order), written down by hand.

use anyandroid_dex::Dex;
use anyandroid_vm::host::{ActivityHost, Phase, Pump};
use anyandroid_vm::{on_big_stack, Vm, VmError};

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

fn with_vm<T: Send + 'static>(f: impl FnOnce(&mut Vm, &Buf) -> T + Send + 'static) -> T {
    on_big_stack(move || {
        let hex = include_str!("fixtures/activity/classes.dex.hex");
        let boot = [Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap()];
        let app = Dex::parse(unhex(hex)).unwrap();
        let buf = Buf::default();
        let mut vm = Vm::with_boot(&boot, &app, Box::new(buf.clone()));
        vm.use_big_stack_budget();
        f(&mut vm, &buf)
    })
}

fn text(b: &Buf) -> String {
    String::from_utf8(b.0.lock().unwrap().clone()).unwrap()
}

#[test]
fn lifecycle_and_handler_order() {
    let out = with_vm(|vm, buf| {
        let mut host = ActivityHost::launch(vm, "LMainActivity;", "org.test.app").unwrap();
        // After launch: created, started, resumed, nothing dispatched yet.
        assert_eq!(host.phase, Phase::Resumed);
        assert_eq!(text(buf).lines().count(), 4);
        host.run_virtual(vm, 1_000).unwrap();
        assert_eq!(host.phase, Phase::Destroyed);
        assert_eq!(host.pump(vm).unwrap(), Pump::Idle);
        text(buf)
    });
    let expected = "\
onCreate saved=null pkg=org.test.app intent=true @0
pending 7=true 8=false @0
onStart @0
onResume state=2 @0
A (post) @0
A2 (posted from A, same time, runs after A) @0
C (delay 20) @20
message what=7 obj=payload @20
B (delay 50) then finish() @50
onPause @50
onStop @50
onDestroy finishing=true @50
";
    assert_eq!(out, expected);
}

#[test]
fn pump_reports_the_next_due_time_and_waits_for_the_clock() {
    with_vm(|vm, _| {
        let mut host = ActivityHost::launch(vm, "LMainActivity;", "org.test.app").unwrap();
        // Due now: A. Next pending: the 20 ms messages.
        assert_eq!(host.pump(vm).unwrap(), Pump::WaitUntil(20));
        // The clock has not moved, so pumping again changes nothing.
        assert_eq!(host.pump(vm).unwrap(), Pump::WaitUntil(20));
        vm.uptime_ms = 20;
        assert_eq!(host.pump(vm).unwrap(), Pump::WaitUntil(50));
        vm.uptime_ms = 49;
        assert_eq!(host.pump(vm).unwrap(), Pump::WaitUntil(50));
        assert_eq!(host.phase, Phase::Resumed);
        vm.uptime_ms = 50;
        assert_eq!(host.pump(vm).unwrap(), Pump::Idle);
        assert_eq!(host.phase, Phase::Destroyed);
    });
}

#[test]
fn a_lifecycle_override_that_skips_super_fails_like_android() {
    let (r, out) = with_vm(|vm, buf| {
        let r = ActivityHost::launch(vm, "LForgetfulActivity;", "org.test.app");
        (r.err(), text(buf))
    });
    assert_eq!(out, "ForgetfulActivity.onCreate\n");
    match r {
        Some(VmError::Uncaught { class, message }) => {
            assert_eq!(class, "android.util.SuperNotCalledException");
            assert_eq!(
                message.as_str(),
                "Activity {org.test.app/ForgetfulActivity} did not call through to super.onCreate()"
            );
        }
        other => panic!("expected SuperNotCalledException, got {other:?}"),
    }
}

/// What the window loop does on WM_CLOSE, without any Win32: finish(), then onPause, onStop,
/// onDestroy in that order, and only then may the window go (the loop destroys it after the call).
#[test]
fn closing_the_window_finishes_and_runs_the_teardown_in_order() {
    let out = with_vm(|vm, buf| {
        let mut host = ActivityHost::launch(vm, "LMainActivity;", "org.test.app").unwrap();
        host.pump(vm).unwrap();
        assert!(!host.is_finishing(vm).unwrap());
        host.request_close(vm).unwrap();
        assert!(host.is_finishing(vm).unwrap());
        assert_eq!(host.phase, Phase::Destroyed);
        // Closing twice does nothing more.
        host.request_close(vm).unwrap();
        text(buf)
    });
    let tail: Vec<&str> = out.lines().rev().take(3).collect();
    assert_eq!(
        tail,
        ["onDestroy finishing=true @0", "onStop @0", "onPause @0"]
    );
}

/// SharedPreferences through PreferenceManager, with no device or emulator oracle: the expected
/// output is what the Android documentation says the shim must do. getDefaultSharedPreferences
/// uses "<package>_preferences"; an editor stages changes until commit/apply; remove and clear take
/// effect at commit; a registered listener hears each changed key once and nothing after
/// unregistering; two names are two separate stores.
#[test]
fn preferences_through_preference_manager() {
    let out = with_vm(|vm, buf| {
        ActivityHost::launch(vm, "LPrefsActivity;", "org.test.prefs").unwrap();
        text(buf)
    });
    let expected = "\
default name = org.test.prefs_preferences
missing = fallback 42 true
contains before = false
staged not applied = false
commit = true
after commit = 18 dark true
same instance = true
other is separate = true false
other values = 1234567890123 15
changed font
font now = 20 notifications = 1
after unregister = 22 notifications = 1
removed = false gone
cleared = false -1
";
    assert_eq!(out, expected);
}

/// getResources(), Configuration and DisplayMetrics. No device or emulator oracle: the expected
/// output follows the Android documentation (density is densityDpi/160, scaledDensity tracks
/// density at fontScale 1, getResources hands back the same instance, and a resource lookup that is
/// not wired yet throws a named exception instead of returning something plausible).
#[test]
fn resources_configuration_and_display_metrics() {
    let out = with_vm(|vm, buf| {
        ActivityHost::launch(vm, "LResourcesActivity;", "org.test.res").unwrap();
        text(buf)
    });
    let expected = "\
same resources = true
metrics = 360x800 dpi=160 density=100 scaled=100
config = 360x800 sw=360 dpi=160 fontScale=100
config size mask = 2 touch=3 keys=1 nav=1
config toString = {360x800 sw360 dpi160}
metrics toString = DisplayMetrics{360x800, densityDpi=160}
reset = 160 100
getString throws = true
";
    assert_eq!(out, expected);
}

/// The host resource table behind Resources.getString / getStringArray / getIdentifier. The table
/// here is fixed by the test (1 a string, 2 a string array, everything else absent), so this pins
/// the seam: values come from the host, a missing id or the wrong kind is a NotFoundException.
struct TestResources;

impl anyandroid_vm::res::ResourcesBridge for TestResources {
    fn string(&self, id: i32) -> Option<String> {
        if id == 1 {
            Some("Hello".to_string())
        } else {
            None
        }
    }

    fn string_array(&self, id: i32) -> Option<Vec<String>> {
        if id == 2 {
            Some(vec![
                "one".to_string(),
                "two".to_string(),
                "three".to_string(),
            ])
        } else {
            None
        }
    }

    fn identifier(&self, name: &str, def_type: &str, _def_package: &str) -> i32 {
        if name == "hello" && def_type == "string" {
            1
        } else {
            -1
        }
    }
}

#[test]
fn string_resources_come_from_the_host_table() {
    let out = on_big_stack(|| {
        let hex = include_str!("fixtures/activity/classes.dex.hex");
        let boot = [Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap()];
        let app = Dex::parse(unhex(hex)).unwrap();
        let buf = Buf::default();
        let mut vm = Vm::with_boot(&boot, &app, Box::new(buf.clone()));
        vm.use_big_stack_budget();
        vm.res = Some(Box::new(TestResources));
        ActivityHost::launch(&mut vm, "LResValuesActivity;", "org.test.res").unwrap();
        text(&buf)
    });
    let expected = "\
string = Hello
array length = 3
item 0 = one
item 1 = two
item 2 = three
identifier = 1
unknown identifier = -1
missing string throws = android.content.res.Resources$NotFoundException
wrong kind throws = android.content.res.Resources$NotFoundException
";
    assert_eq!(out, expected);
}

#[test]
fn the_host_launches_with_a_launchers_main_action_and_no_data() {
    // What a launcher sends: ACTION_MAIN, CATEGORY_LAUNCHER, no data. The category is stated on the
    // "launch:" line the host prints to stderr; the app side sees the action and that data is null.
    let out = with_vm(|vm, buf| {
        ActivityHost::launch(vm, "LIntentActivity;", "org.test.app").unwrap();
        text(buf)
    });
    assert_eq!(out, "action=android.intent.action.MAIN data=null\n");
}

#[test]
fn set_title_stores_the_string_on_the_activity() {
    let (stored, none) = with_vm(|vm, _| {
        let h = ActivityHost::launch(vm, "LTitleActivity;", "org.test.app").unwrap();
        let stored = h.stored_title(vm).unwrap();
        // An Activity that never calls setTitle has stored nothing.
        let h2 = ActivityHost::launch(vm, "LIntentActivity;", "org.test.app").unwrap();
        (stored, h2.stored_title(vm).unwrap())
    });
    assert_eq!(stored.as_deref(), Some("notes.txt"));
    assert_eq!(none, None);
}
