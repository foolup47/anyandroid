//! The host side of an app run: owns the Activity, drives its lifecycle and pumps the UI thread's
//! message queue. Nothing here knows about windows; the Win32 loop (M3 3c) calls the same methods.

use crate::{Vm, VmError};

/// Where the Activity is in its life, as the host sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Created,
    Started,
    Resumed,
    Stopped,
    Destroyed,
}

/// One running Activity.
pub struct ActivityHost {
    pub activity: u32,
    pub phase: Phase,
    /// The layout generation this host last reported to Java (see `report_layout`).
    last_layout: u64,
}

/// What a pump step found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pump {
    /// The queue is empty and nothing is pending.
    Idle,
    /// Messages are pending, the first one is due at this `uptimeMillis` time.
    WaitUntil(u64),
}

/// Give the launch Intent its action and category, then say what it carries, on stderr, before any
/// lifecycle method runs, so a log states the launch instead of leaving it to be inferred.
fn host_intent_setup(vm: &mut Vm, intent: u32) -> Result<(), VmError> {
    let action = vm.new_string("android.intent.action.MAIN")?;
    vm.call_virtual(
        intent,
        "setAction",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        &[action],
    )?;
    let category = vm.new_string("android.intent.category.LAUNCHER")?;
    vm.call_virtual(
        intent,
        "addCategory",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        &[category],
    )?;
    let d = vm
        .call_virtual(intent, "describeLaunch", "()Ljava/lang/String;", &[])?
        .unwrap_or(0) as u32;
    let text = match vm.heap.get(d) {
        Ok(crate::Obj::Str(u)) => String::from_utf16_lossy(u),
        _ => "(the Intent could not describe itself)".to_string(),
    };
    eprintln!("launch: {text}");
    Ok(())
}

/// The text of the action bar's custom view, which is where the editor's count lands.
fn count_view_text(vm: &Vm) -> Option<String> {
    let ui = vm.ui.as_ref()?;
    let h = ui.bar_custom_view();
    if h < 0 {
        return None;
    }
    ui.text(h)
}

impl ActivityHost {
    /// Instantiate the Activity class, attach it, and run onCreate, onStart, onResume in that order.
    pub fn launch(vm: &mut Vm, class_desc: &str, package: &str) -> Result<ActivityHost, VmError> {
        let activity = vm.new_object(class_desc)?;
        vm.host_roots.push(activity);
        let pkg = vm.new_string(package)?;
        // A launcher starts an app with ACTION_MAIN and CATEGORY_LAUNCHER and no data. That is the
        // launch an app is built for; an Intent with no action is one no launcher sends
        // (docs/DECISIONS.md entry 44). No data is supplied: inventing a Uri would be fabricating input.
        let intent = vm.new_object("Landroid/content/Intent;")?;
        host_intent_setup(vm, intent)?;
        vm.call_virtual(
            activity,
            "attach",
            "(Ljava/lang/String;Landroid/content/Intent;)V",
            &[pkg, intent],
        )?;
        let mut h = ActivityHost {
            activity,
            phase: Phase::Created,
            last_layout: 0,
        };
        vm.call_virtual(activity, "performCreate", "(Landroid/os/Bundle;)V", &[0])?;
        vm.call_virtual(activity, "performStart", "()V", &[])?;
        h.phase = Phase::Started;
        vm.call_virtual(activity, "performResume", "()V", &[])?;
        h.phase = Phase::Resumed;
        Ok(h)
    }

    /// Type one character: find the editor, give it focus the way a window does, and deliver the key
    /// through the view's own `dispatchKeyEvent` so the app's TextWatcher sees the edit. Nothing here
    /// writes text into the app's Editable; the app does that itself.
    ///
    /// Returns the count view's text before and after, and whether the view consumed the key.
    pub fn type_character(
        &mut self,
        vm: &mut Vm,
        code: i32,
    ) -> Result<(Option<String>, Option<String>, bool), VmError> {
        let handle = match vm.ui.as_ref() {
            Some(ui) => ui.first_of_kind(7),
            None => -1,
        };
        let before = count_view_text(vm);
        if handle < 0 {
            eprintln!("key: no EditText in the tree; nothing to type into");
            return Ok((before.clone(), before, false));
        }
        // A window gives the editor focus before it delivers a key; there is no window-level
        // dispatcher in this host yet, so focus is set here and the run says so.
        // A failed focus call must be visible: entry 75 is the run where this result was discarded,
        // the boot DEX had no `focus`, and the editor was never focused while nothing said so.
        match vm.run_static("Landroid/view/ViewHost;", "focus", "(I)I", &[handle as u32]) {
            Ok(r) => eprintln!("focus: ViewHost.focus({handle}) returned {r:?}"),
            Err(e) => eprintln!(
                "focus: ViewHost.focus({handle}) FAILED: {e:?}; the editor is not focused"
            ),
        }
        let consumed = vm
            .run_static(
                "Landroid/view/ViewHost;",
                "dispatchKey",
                "(II)I",
                &[handle as u32, code as u32],
            )?
            .unwrap_or(0)
            != 0;
        let after = count_view_text(vm);
        eprintln!(
            "key: typed {code} into handle {handle} consumed={consumed} count_text={before:?} -> {after:?}"
        );
        Ok((before, after, consumed))
    }

    /// Tell Java that the tree finished a layout pass, once for each pass since the last report.
    ///
    /// A device fires `ViewTreeObserver.OnGlobalLayoutListener` after every layout pass, so the
    /// editor's count view gets its text from its own listener rather than from anything the host
    /// writes. A listener that changes the tree causes another pass, so this is bounded: at most
    /// [`MAX_LAYOUT_PASSES`] passes are reported per call, and a run that hits the bound says so
    /// instead of spinning (docs/DECISIONS.md entry 53).
    fn report_layout(&mut self, vm: &mut Vm) -> Result<(), VmError> {
        const MAX_LAYOUT_PASSES: u32 = 4;
        for _ in 0..MAX_LAYOUT_PASSES {
            let generation = match vm.ui.as_ref() {
                Some(ui) => ui.layout_generation(),
                None => return Ok(()),
            };
            if generation == self.last_layout {
                return Ok(());
            }
            self.last_layout = generation;
            let before = count_view_text(vm);
            let ran = vm
                .run_static("Landroid/view/ViewTreeObserver;", "dispatchAll", "()I", &[])?
                .unwrap_or(0);
            let after = count_view_text(vm);
            eprintln!(
                "global layout: pass={generation} listeners={ran} count_text={before:?} -> {after:?} changed={}",
                if before == after { "no" } else { "yes" }
            );
        }
        eprintln!(
            "global layout: stopped after {MAX_LAYOUT_PASSES} passes in one pump; a listener keeps \
             requesting layout"
        );
        Ok(())
    }

    /// Deliver every message that is due at `vm.uptime_ms`, then report what is pending. If the
    /// Activity called `finish()`, run onPause, onStop, onDestroy first.
    pub fn pump(&mut self, vm: &mut Vm) -> Result<Pump, VmError> {
        self.report_layout(vm)?;
        let before = count_view_text(vm);
        let next = vm.run_static("Landroid/os/Looper;", "dispatchDue", "()J", &[])?;
        let after = count_view_text(vm);
        if before != after {
            // A message the app posted itself has just run and changed the count view's text. This
            // is printed, not asserted: it is the line the key run's evidence reads, and what it
            // says is the app's own output, whatever that output is (docs/DECISIONS.md entry 59).
            eprintln!("count: a delivered post set the count text {before:?} -> {after:?}");
        }
        self.report_layout(vm)?;
        if self.phase == Phase::Resumed && self.is_finishing(vm)? {
            self.shut_down(vm)?;
        }
        let next = next.unwrap_or(u64::MAX) as i64;
        Ok(if next < 0 {
            Pump::Idle
        } else {
            Pump::WaitUntil(next as u64)
        })
    }

    /// The title the Activity stored with `setTitle`, if any (nothing draws it yet).
    pub fn stored_title(&self, vm: &mut Vm) -> Result<Option<String>, VmError> {
        let t = vm
            .call_virtual(
                self.activity,
                "storedTitle",
                "()Ljava/lang/CharSequence;",
                &[],
            )?
            .unwrap_or(0) as u32;
        Ok(match vm.heap.get(t) {
            Ok(crate::Obj::Str(u)) => Some(String::from_utf16_lossy(u)),
            _ => None,
        })
    }

    pub fn is_finishing(&self, vm: &mut Vm) -> Result<bool, VmError> {
        Ok(vm
            .call_virtual(self.activity, "isFinishing", "()Z", &[])?
            .unwrap_or(0)
            & 1
            != 0)
    }

    /// A mouse event for the window, in window pixels: `action` is a MotionEvent ACTION_* value
    /// (0 down, 1 up, 2 move, 3 cancel). `down_time` is when the gesture's DOWN happened.
    /// Returns whether a view handled it. Does nothing (false) before setContentView.
    pub fn touch(
        &mut self,
        vm: &mut Vm,
        action: i32,
        x: f32,
        y: f32,
        down_time: u64,
        event_time: u64,
    ) -> Result<bool, VmError> {
        let args = [
            action as u32,
            x.to_bits(),
            y.to_bits(),
            down_time as u32,
            (down_time >> 32) as u32,
            event_time as u32,
            (event_time >> 32) as u32,
        ];
        let r = vm.run_static(
            "Landroid/view/ViewHost;",
            "dispatchTouch",
            "(IFFJJ)Z",
            &args,
        )?;
        Ok(r.unwrap_or(0) & 1 != 0)
    }

    /// Run until nothing is pending, jumping the virtual clock to each due time (tests).
    /// `limit_ms` stops a message that keeps re-posting itself: the clock may not pass it.
    pub fn run_virtual(&mut self, vm: &mut Vm, limit_ms: u64) -> Result<(), VmError> {
        loop {
            match self.pump(vm)? {
                Pump::Idle => return Ok(()),
                Pump::WaitUntil(t) => {
                    if t > limit_ms {
                        return Ok(());
                    }
                    if t > vm.uptime_ms {
                        vm.uptime_ms = t;
                    }
                }
            }
        }
    }

    /// The user closed the window (WM_CLOSE): call `Activity.finish()`, then run onPause, onStop and
    /// onDestroy in order. Only after this returns may the window be destroyed.
    pub fn request_close(&mut self, vm: &mut Vm) -> Result<(), VmError> {
        if self.phase == Phase::Destroyed {
            return Ok(());
        }
        vm.call_virtual(self.activity, "finish", "()V", &[])?;
        self.shut_down(vm)
    }

    /// onPause, onStop, onDestroy (what happens after finish(), or when the user closes the window).
    pub fn shut_down(&mut self, vm: &mut Vm) -> Result<(), VmError> {
        if self.phase == Phase::Resumed {
            vm.call_virtual(self.activity, "performPause", "()V", &[])?;
            self.phase = Phase::Started;
        }
        if self.phase == Phase::Started {
            vm.call_virtual(self.activity, "performStop", "()V", &[])?;
            self.phase = Phase::Stopped;
        }
        if self.phase == Phase::Stopped {
            vm.call_virtual(self.activity, "performDestroy", "()V", &[])?;
            self.phase = Phase::Destroyed;
            vm.host_roots.retain(|h| *h != self.activity);
        }
        Ok(())
    }
}
