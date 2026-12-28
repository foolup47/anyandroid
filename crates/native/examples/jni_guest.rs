//! A guest of our own, driven through the same loader and the same tables as the released object.
//!
//! The released Dolphin object reaches no static call from any of its exports (docs/DECISIONS.md entry 395), so a call
//! back into Java cannot be observed through it. This example loads `fixtures/jni-guest/guest.c` - a shared object we
//! own, which the gate builds from source - attaches the thread with a heap behind the environment, enters its
//! `JNI_OnLoad`, calls its exported entry point, and prints what the heap recorded and what the environment read back.
//!
//! It is a fixture. It proves that a guest can be entered and call back through our tables; it says nothing about any
//! released application, and the Dolphin row remains the evidence for that (docs/DECISIONS.md entry 396).

use std::sync::{Arc, Mutex};

use anyandroid_native::jnienv::{Argument, Objects, StaticMethod};
use anyandroid_native::{inspect, register_host_module, shim, Image, SysV2, SysV3};

/// What the guest asked the VM to do, recorded so the run can print it after the call returned.
type Log = Arc<Mutex<Vec<(String, Vec<Argument>)>>>;

/// A heap that resolves the class and the method the fixture names, makes strings, and records every call. It is not a
/// VM: it records, and nothing runs.
#[derive(Default)]
struct FixtureHeap {
    strings: Vec<Vec<u16>>,
    calls: Log,
}

impl Objects for FixtureHeap {
    fn find_class(&mut self, name: &str) -> Option<u32> {
        if name == "anyandroid/Fixture" {
            Some(1)
        } else {
            None
        }
    }

    fn static_method(&mut self, class: u32, name: &str, signature: &str) -> StaticMethod {
        if class != 1 {
            return StaticMethod::NoSuchName;
        }
        match (name, signature) {
            ("displayToastMsg", _) => StaticMethod::Found { id: 1 },
            // The method the failure case calls: it takes an int, and the guest hands it a string.
            ("count", "(Ljava/lang/String;I)V") => StaticMethod::Found { id: 2 },
            _ => StaticMethod::NoSuchName,
        }
    }

    fn call_static_void(
        &mut self,
        _class: u32,
        _method: u32,
        arguments: &[Argument],
    ) -> Result<(), String> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(("displayToastMsg".to_string(), arguments.to_vec()));
        }
        Ok(())
    }

    fn throwable(&mut self, class: u32, message: &str) -> Option<u32> {
        if class != 1 {
            return None;
        }
        self.strings.push(message.encode_utf16().collect());
        Some(0x7000 + self.strings.len() as u32)
    }

    fn new_string(&mut self, utf16: &[u16]) -> Option<u32> {
        self.strings.push(utf16.to_vec());
        Some(self.strings.len() as u32)
    }

    fn string_utf8(&mut self, object: u32) -> Option<Vec<u8>> {
        let units = self.strings.get(object.checked_sub(1)? as usize)?;
        Some(String::from_utf16_lossy(units).into_bytes())
    }

    fn string_length(&self, object: u32) -> Option<usize> {
        Some(self.strings.get(object.checked_sub(1)? as usize)?.len())
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let mode = arguments
        .iter()
        .find(|a| a.starts_with("--"))
        .cloned()
        .unwrap_or_default();
    let object = arguments
        .get(1)
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .unwrap_or_else(|| "target/jni-guest/guest.so".to_string());
    let data = std::fs::read(&object).unwrap_or_else(|e| {
        eprintln!("jni-guest: {object} could not be read: {e}");
        std::process::exit(2);
    });
    let facts = inspect(&data).expect("the guest's headers");
    for name in &facts.needed {
        register_host_module(name);
    }
    let host = shim::table();
    let image = match Image::load_with(&object, data, &host) {
        Ok(image) => image,
        Err(e) => {
            println!("jni-guest: the guest did not load: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "jni-guest: {object} loaded, {} bytes, {} symbols resolved",
        image.size,
        image.resolutions.len()
    );

    let calls: Log = Arc::new(Mutex::new(Vec::new()));
    // One heap behind the VM, so a thread the guest creates reaches the same objects this thread does
    // (docs/DECISIONS.md entry 792).
    let heap: Arc<Mutex<Box<dyn Objects + Send>>> = Arc::new(Mutex::new(Box::new(FixtureHeap {
        strings: Vec::new(),
        calls: Arc::clone(&calls),
    })));
    let env = anyandroid_native::threads::attach_with(Box::new(
        anyandroid_native::jnienv::SharedHeap::new(Arc::clone(&heap)),
    ));
    let mut vm = anyandroid_native::javavm::JavaVm::with_heap(Arc::clone(&heap));
    let vm_argument = vm.as_java_vm() as i64;

    if mode == "--pending" {
        // The failure side: an exception is pending when the guest makes its call, and the entry that is not in the
        // specification's safe set must refuse rather than run (docs/DECISIONS.md entry 396).
        anyandroid_native::threads::with_env(|env| {
            let throwable = env
                .reference(0x9000)
                .expect("a reference for the throwable");
            env.raise(throwable);
            println!("jni-guest: a throwable reference {throwable} is pending");
        });
        let exported: SysV2 = unsafe {
            std::mem::transmute::<usize, SysV2>(
                image
                    .symbol("Java_anyandroid_fixture_Guest_call")
                    .expect("the exported call")
                    .0,
            )
        };
        let answered = unsafe { exported(env as i64, 0) };
        println!("jni-guest: the call answered {answered}, which a pending exception should have prevented");
        return;
    }

    let on_load: SysV3 = unsafe {
        std::mem::transmute::<usize, SysV3>(image.symbol("JNI_OnLoad").expect("JNI_OnLoad").0)
    };
    let returned = unsafe { on_load(vm_argument, 0, 0) };
    println!("jni-guest: JNI_OnLoad returned {returned} ({returned:#x})");

    let entry_point = match mode.as_str() {
        "--mismatch" => "Java_anyandroid_fixture_Guest_mismatch",
        "--raise" => "Java_anyandroid_fixture_Guest_raise",
        "--raise-clear" => "Java_anyandroid_fixture_Guest_raise_clear",
        "--free" => "Java_anyandroid_fixture_Guest_free",
        "--freed-use" => "Java_anyandroid_fixture_Guest_freed_use",
        "--thread" => "Java_anyandroid_fixture_Guest_thread",
        "--global-across" => "Java_anyandroid_fixture_Guest_global_across",
        "--foreign-local" => "Java_anyandroid_fixture_Guest_foreign_local",
        _ => "Java_anyandroid_fixture_Guest_call",
    };
    let exported: SysV2 = unsafe {
        std::mem::transmute::<usize, SysV2>(image.symbol(entry_point).expect("the exported call").0)
    };
    // The reference count around the call, for the mode whose subject is a reference lifetime: a guest that issues a local
    // and frees it leaves the environment holding what it held, and the pair of numbers is the environment's own count
    // rather than the guest's word for it (docs/DECISIONS.md entry 791).
    let before = if mode == "--free" {
        anyandroid_native::threads::with_env(|env| env.live()).unwrap_or(0)
    } else {
        0
    };
    let answered = unsafe { exported(env as i64, 0) };
    println!("jni-guest: the exported call answered {answered}");
    if mode == "--global-across" {
        // The two directions of the global reference across threads (docs/DECISIONS.md entry 829): the guest answers a
        // step number, and 0 means the loading thread's global resolved on the guest thread and the guest thread's
        // resolved back here.
        if answered == 0 {
            println!(
                "jni-guest: the global references crossed: the loading thread's resolved on the guest thread, and the guest thread's resolved on the loading thread"
            );
        } else {
            println!("jni-guest: the global references did not cross, at step {answered}");
        }
    }
    if mode == "--free" {
        let after = anyandroid_native::threads::with_env(|env| env.live()).unwrap_or(0);
        println!("jni-guest: references live before the call: {before}");
        println!("jni-guest: references live after the call: {after}");
    }

    let recorded = calls.lock().map(|c| c.clone()).unwrap_or_default();
    println!(
        "jni-guest: the guest made {} static call(s)",
        recorded.len()
    );
    for (name, arguments) in &recorded {
        println!(
            "jni-guest: {name} with {} argument(s) {arguments:?}",
            arguments.len()
        );
        for argument in arguments {
            let Argument::Object(object) = argument else {
                continue;
            };
            anyandroid_native::threads::with_env(|env| {
                let reference = env.reference(*object).expect("a reference to the argument");
                let units = env.string_length(reference).expect("the string's length");
                let pointer = env
                    .get_string_utf_chars(reference)
                    .expect("the string's bytes");
                let text = unsafe { std::ffi::CStr::from_ptr(pointer) }
                    .to_string_lossy()
                    .into_owned();
                println!(
                    "jni-guest: argument read back through GetStringLength and GetStringUTFChars: {units} UTF-16 unit(s), {text:?}"
                );
            });
        }
    }
    let _ = vm_argument;
}
