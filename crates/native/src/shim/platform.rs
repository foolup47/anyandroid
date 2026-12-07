//! The platform's own stacks, bound at load and refused at call (docs/DECISIONS.md entry 93).
//!
//! The measurement's first blocker was a platform name, and a load that stops there says nothing about
//! what the object would do first. So these names bind: the load completes, and the first call through one
//! of them records the name and the stack it belongs to and fails through the shim's own abort path. That
//! line is the measurement, and it is the only thing this shape claims.
//!
//! This is tolerance at load and refusal at call, not support. Nothing here implements EGL, OpenSLES or
//! ANativeWindow: a real app's graphics path will not work until each stack is its own stage, and a
//! stand-in exists so the loader can report which call comes first instead of stopping before the object
//! runs at all.

use super::{Entry, PLATFORM};

/// What a stand-in does when the object calls it: one line naming the call and its stack, then the shim's
/// own abort. The line is the measurement, so it names both.
fn unimplemented(name: &str, stack: &str) -> ! {
    super::own::fail(
        "platform call",
        &format!(
            "{name} is from the {stack}, which is not implemented: the name is bound at load as a stand-in, so the first platform call the object reaches is a measurement rather than a wall"
        ),
    )
}

const WINDOW: &str = "platform's window stack (android/native_window.h)";
const GRAPHICS: &str = "platform's graphics stack (EGL)";
const AUDIO: &str = "platform's audio stack (OpenSLES)";

macro_rules! stand_ins {
    ($( ($name:ident, $stack:ident) ),* $(,)?) => {
        $(
            #[allow(clippy::missing_safety_doc, non_snake_case)]
            pub unsafe extern "sysv64" fn $name() -> ! {
                unimplemented(stringify!($name), $stack)
            }
        )*

        /// Every name in this module: the stand-ins, then the three interface ids, which are data.
        pub fn entries() -> Vec<Entry> {
            let mut out = vec![
                $( Entry { name: stringify!($name), addr: $name as *const () as usize, shape: PLATFORM } ),*
            ];
            out.push(Entry {
                name: "SL_IID_ENGINE",
                addr: core::ptr::addr_of!(SL_IID_ENGINE_STORAGE) as usize,
                shape: PLATFORM,
            });
            out.push(Entry {
                name: "SL_IID_VOLUME",
                addr: core::ptr::addr_of!(SL_IID_VOLUME_STORAGE) as usize,
                shape: PLATFORM,
            });
            out.push(Entry {
                name: "SL_IID_PLAY",
                addr: core::ptr::addr_of!(SL_IID_PLAY_STORAGE) as usize,
                shape: PLATFORM,
            });
            out.push(Entry {
                name: "SL_IID_BUFFERQUEUE",
                addr: core::ptr::addr_of!(SL_IID_BUFFERQUEUE_STORAGE) as usize,
                shape: PLATFORM,
            });
            out
        }

        /// The stand-ins grouped by the stack they belong to, in the order the list names them. The probe
        /// prints these counts, so the entry's per-stack numbers come from the run.
        pub fn by_stack() -> Vec<(&'static str, Vec<&'static str>)> {
            let mut out: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
            $(
                {
                    let name = stringify!($name);
                    match out.iter_mut().find(|(stack, _)| *stack == $stack) {
                        Some((_, names)) => names.push(name),
                        None => out.push(($stack, vec![name])),
                    }
                }
            )*
            out
        }

        /// The data names, which stand in for an interface id rather than for a call.
        pub const DATA: [&str; 4] =
            ["SL_IID_ENGINE", "SL_IID_VOLUME", "SL_IID_PLAY", "SL_IID_BUFFERQUEUE"];
    };
}

stand_ins![
    (ANativeWindow_fromSurface, WINDOW),
    (ANativeWindow_release, WINDOW),
    (ANativeWindow_getWidth, WINDOW),
    (ANativeWindow_getHeight, WINDOW),
    (ANativeWindow_setBuffersGeometry, WINDOW),
    (eglBindAPI, GRAPHICS),
    (eglGetCurrentSurface, GRAPHICS),
    (eglMakeCurrent, GRAPHICS),
    (eglDestroySurface, GRAPHICS),
    (eglGetCurrentContext, GRAPHICS),
    (eglDestroyContext, GRAPHICS),
    (eglTerminate, GRAPHICS),
    (eglSwapBuffers, GRAPHICS),
    (eglSwapInterval, GRAPHICS),
    (eglGetProcAddress, GRAPHICS),
    (eglChooseConfig, GRAPHICS),
    (eglGetConfigAttrib, GRAPHICS),
    (eglGetDisplay, GRAPHICS),
    (eglInitialize, GRAPHICS),
    (eglQueryString, GRAPHICS),
    (eglCreateContext, GRAPHICS),
    (eglGetError, GRAPHICS),
    (eglCreateWindowSurface, GRAPHICS),
    (eglQuerySurface, GRAPHICS),
    (eglCreatePbufferSurface, GRAPHICS),
    (slCreateEngine, AUDIO),
];

/// The four interface ids OpenSLES publishes as data. A data name cannot fail at a call, so these hold
/// the one value that claims nothing: a null pointer. The shim never reads them, and the call that would
/// consume one, `slCreateEngine`, is a stand-in that aborts first. A data name is the one place this shape
/// is weaker than a call: an object that reads one gets a null pointer rather than the shim's line, and
/// what happens next is the object's own null dereference. Entry 93 says so.
static SL_IID_ENGINE_STORAGE: usize = 0;
static SL_IID_VOLUME_STORAGE: usize = 0;
static SL_IID_PLAY_STORAGE: usize = 0;
static SL_IID_BUFFERQUEUE_STORAGE: usize = 0;
