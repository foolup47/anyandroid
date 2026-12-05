//! Platform layer (M3 3c): one empty top-level window and the message loop that drives the UI thread.
//! No drawing at all (the Skia / Direct3D decision is reopened at M4). On Windows this is Win32; on
//! other systems `run_window` returns `Error::Unsupported`, so the rest of the workspace still builds
//! and tests on Linux.
//!
//! The loop knows nothing about Android. It owns the clock and the waiting: it asks the host what is
//! due next (`WindowHost::tick`), sleeps in `MsgWaitForMultipleObjects` until then or until a window
//! message arrives, and tells the host when the user closed the window.

use std::fmt;

/// What the host wants after a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// Nothing pending: sleep until a window message arrives.
    Idle,
    /// Call `tick` again at this time (milliseconds since the loop started).
    At(u64),
    /// The app is done (its Activity was destroyed): close the window and leave the loop.
    Quit,
}

/// The app side of the loop. Called on the UI thread only.
/// One finished picture for the window: 32-bit BGRA, top-down, `width * height * 4` bytes.
pub struct Frame {
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
}

/// Left-button mouse events, in client pixels. The window loop turns them into the host's
/// MotionEvent ACTION_DOWN / ACTION_MOVE / ACTION_UP / ACTION_CANCEL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mouse {
    Down,
    Move,
    Up,
    /// The window lost the mouse capture in the middle of a press.
    Cancel,
}

pub trait WindowHost {
    /// A left-button mouse event at client pixel (x, y). Return what the host wants next, like `tick`.
    fn on_mouse(&mut self, _kind: Mouse, _x: i32, _y: i32, _now_ms: u64) -> Result<Wake, String> {
        Ok(Wake::Idle)
    }
    /// The window moved to a monitor with this DPI (96 = 100%). The client size is changing too.
    fn on_dpi(&mut self, _dpi: u32) {}
    /// Draw the UI at this client size (pixels). Called after `on_created`, after every `tick` and
    /// when the client size changed. `None` keeps the previous picture (or the white background).
    fn frame(&mut self, _width: i32, _height: i32) -> Option<Frame> {
        None
    }
    /// The window exists and is visible. Launch the app here.
    fn on_created(&mut self, now_ms: u64) -> Result<Wake, String>;
    /// A timer or message woke the loop, or `Wake::At` time arrived.
    fn tick(&mut self, now_ms: u64) -> Result<Wake, String>;
    /// The user pressed the close button (or `auto_close_ms` elapsed). The window is still open;
    /// run onPause/onStop/onDestroy here, the loop closes the window afterwards.
    fn on_close_requested(&mut self, now_ms: u64) -> Result<(), String>;
}

#[derive(Debug, Clone)]
pub struct WindowOptions {
    pub title: String,
    /// Client size in density-independent pixels (1 dp = 1 px at 96 DPI).
    pub width_dp: i32,
    pub height_dp: i32,
    /// For smoke tests: a second thread posts WM_CLOSE to the window after this many milliseconds, as if the user closed it.
    pub auto_close_ms: Option<u64>,
    /// For smoke tests: a second thread posts these as WM_LBUTTONDOWN / WM_LBUTTONUP window
    /// messages, `(delay_ms, client_x, client_y)`: a press and a release at each point. This
    /// exercises the message path only; it is not real mouse input.
    pub synthetic_clicks: Vec<(u64, i32, i32)>,
    /// After each blit, read sample pixels back from the window's own device context and compare
    /// them with the frame that was just drawn. The loop reports the result on stderr and returns
    /// an error at exit if nothing was drawn or the readback disagrees. This is how a test proves
    /// a frame was presented, rather than that a file was written.
    pub verify_paint: bool,
}

impl Default for WindowOptions {
    fn default() -> Self {
        WindowOptions {
            title: "AnyAndroid".into(),
            width_dp: 360,
            height_dp: 800,
            auto_close_ms: None,
            synthetic_clicks: Vec::new(),
            verify_paint: false,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    /// Not running on Windows.
    Unsupported,
    /// A Win32 call failed: name and GetLastError code.
    Win32(&'static str, u32),
    /// The host reported an error.
    Host(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unsupported => write!(f, "windows are only implemented on Windows"),
            Error::Win32(what, code) => write!(f, "{what} failed (Win32 error {code})"),
            Error::Host(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

/// Milliseconds to sleep so that `due` (loop time) is reached, `None` meaning forever.
/// Pure, so it is tested on every platform.
pub fn wait_millis(due: Option<u64>, now: u64) -> Option<u64> {
    due.map(|t| t.saturating_sub(now))
}

#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub use win32::run_window;

#[cfg(not(windows))]
pub fn run_window(_opts: &WindowOptions, _host: &mut dyn WindowHost) -> Result<(), Error> {
    Err(Error::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_is_the_distance_to_the_due_time() {
        assert_eq!(wait_millis(None, 5), None);
        assert_eq!(wait_millis(Some(20), 5), Some(15));
        assert_eq!(wait_millis(Some(5), 20), Some(0));
    }

    #[cfg(not(windows))]
    #[test]
    fn other_platforms_say_so() {
        struct H;
        impl WindowHost for H {
            fn on_created(&mut self, _: u64) -> Result<Wake, String> {
                Ok(Wake::Quit)
            }
            fn tick(&mut self, _: u64) -> Result<Wake, String> {
                Ok(Wake::Quit)
            }
            fn on_close_requested(&mut self, _: u64) -> Result<(), String> {
                Ok(())
            }
        }
        assert!(matches!(
            run_window(&WindowOptions::default(), &mut H),
            Err(Error::Unsupported)
        ));
    }
}
