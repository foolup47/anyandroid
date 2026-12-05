//! The Win32 side: register a window class, create one overlapped window, run the message loop.
//! Nothing here has run on real Windows yet (see compat/tracker.json): it is checked by compiling
//! for Windows and by a Wine + Xvfb smoke test, neither of which proves it works on Windows.
//!
//! Design points (user's 3c review):
//! - the window procedure is `extern "system"` and wrapped in `catch_unwind` (a panic across FFI is
//!   undefined behaviour); a panic is stored and turned into an error after the loop;
//! - its state lives in GWLP_USERDATA, set at WM_NCCREATE from CREATESTRUCT.lpCreateParams; messages
//!   that arrive before that (or while the state is already borrowed, i.e. re-entrantly) take the
//!   default path instead of touching the state;
//! - WM_CLOSE never destroys the window: it only records the request. The loop then asks the host to
//!   finish (onPause, onStop, onDestroy) and only afterwards calls DestroyWindow, whose WM_DESTROY
//!   posts WM_QUIT;
//! - waiting is MsgWaitForMultipleObjectsEx with the timeout clamped to u32. Its precision is the
//!   system timer tick, about 15.6 ms by default (a high-resolution waitable timer is for M4/60 fps);
//! - the process is per-monitor-v2 DPI aware and the default size is 360x800 dp converted to pixels.

use crate::{wait_millis, Error, Wake, WindowHost, WindowOptions};
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetPixel, InvalidateRect,
    StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLR_INVALID, DIB_RGB_COLORS, PAINTSTRUCT,
    SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
    TIMER_ALL_ACCESS,
};
use windows_sys::Win32::UI::HiDpi::{
    AreDpiAwarenessContextsEqual, GetDpiForSystem, GetThreadDpiAwarenessContext,
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetWindowLongPtrW, LoadCursorW, MsgWaitForMultipleObjectsEx, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterClassExW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, GWLP_USERDATA,
    IDC_ARROW, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, SWP_NOACTIVATE, SWP_NOZORDER,
    SW_SHOW, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WM_QUIT, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};

/// Window state reached from the window procedure through GWLP_USERDATA.
struct WinState {
    close_requested: Cell<bool>,
    /// Set while the procedure is inside the state (guards re-entrancy).
    busy: Cell<bool>,
    panicked: Cell<bool>,
    frame: std::cell::RefCell<Option<crate::Frame>>,
    /// Mouse events and DPI changes seen by the window procedure, handed to the host by the loop.
    mouse: std::cell::RefCell<Vec<(crate::Mouse, i32, i32)>>,
    pressed: Cell<bool>,
    dpi: Cell<u32>,
    verify: bool,
    /// Paint statistics: WM_PAINT count, paints that had a frame, StretchDIBits scanlines copied by
    /// the last blit, readback samples compared / matching / non-white (in the frame).
    paints: Cell<u32>,
    blits: Cell<u32>,
    last_lines: Cell<i32>,
    samples: Cell<(u32, u32, u32, u32)>,
}

const BACKGROUND_RGB: u32 = 0x00FF_FFFF; // fixed white (COLORREF 0x00BBGGRR): no garbage, no drawing yet

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The state pointer of this window, or null before WM_NCCREATE stored it.
const MK_LBUTTON: usize = 1; // wparam flag: left button down

/// Signed x and y of a mouse message's lparam (GET_X_LPARAM / GET_Y_LPARAM).
fn lo_i16(lp: LPARAM) -> i32 {
    (lp & 0xffff) as u16 as i16 as i32
}
fn hi_i16(lp: LPARAM) -> i32 {
    ((lp >> 16) & 0xffff) as u16 as i16 as i32
}

unsafe fn state_of<'a>(hwnd: HWND) -> Option<&'a WinState> {
    let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WinState;
    if p.is_null() {
        None
    } else {
        Some(&*p)
    }
}

unsafe fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = lp as *const CREATESTRUCTW;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let Some(st) = state_of(hwnd) else {
        // Before WM_NCCREATE stored the state: nothing of ours to do.
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    if st.busy.replace(true) {
        // Re-entrant call (a message sent from inside this procedure): default handling only.
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let r = match msg {
        // The host decides when the window really closes: it must run onPause/onStop/onDestroy first.
        WM_CLOSE => {
            st.close_requested.set(true);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_DPICHANGED => {
            // Moved to a monitor with another DPI: take the size Windows suggests (lparam = RECT).
            st.dpi.set((wp & 0xffff) as u32);
            let r = &*(lp as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            st.pressed.set(true);
            SetCapture(hwnd);
            st.mouse
                .borrow_mut()
                .push((crate::Mouse::Down, lo_i16(lp), hi_i16(lp)));
            0
        }
        WM_MOUSEMOVE => {
            if st.pressed.get() && (wp & MK_LBUTTON) != 0 {
                st.mouse
                    .borrow_mut()
                    .push((crate::Mouse::Move, lo_i16(lp), hi_i16(lp)));
            }
            0
        }
        WM_LBUTTONUP => {
            if st.pressed.replace(false) {
                st.mouse
                    .borrow_mut()
                    .push((crate::Mouse::Up, lo_i16(lp), hi_i16(lp)));
                ReleaseCapture();
            }
            0
        }
        WM_CAPTURECHANGED => {
            // Capture taken away (another window, Alt+Tab) while the button was down: cancel.
            if st.pressed.replace(false) {
                st.mouse.borrow_mut().push((crate::Mouse::Cancel, 0, 0));
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            st.paints.set(st.paints.get() + 1);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let brush = CreateSolidBrush(BACKGROUND_RGB);
            FillRect(hdc, &rc, brush);
            DeleteObject(brush);
            if let Ok(f) = st.frame.try_borrow() {
                if let Some(f) = f.as_ref() {
                    if f.bgra.len() as i64 == f.width as i64 * f.height as i64 * 4 && f.width > 0 {
                        let mut bi: BITMAPINFO = std::mem::zeroed();
                        bi.bmiHeader = BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: f.width,
                            biHeight: -f.height, // negative: top-down rows
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB,
                            biSizeImage: 0,
                            biXPelsPerMeter: 0,
                            biYPelsPerMeter: 0,
                            biClrUsed: 0,
                            biClrImportant: 0,
                        };
                        let lines = StretchDIBits(
                            hdc,
                            0,
                            0,
                            f.width,
                            f.height,
                            0,
                            0,
                            f.width,
                            f.height,
                            f.bgra.as_ptr() as *const _,
                            &bi,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                        st.blits.set(st.blits.get() + 1);
                        st.last_lines.set(lines);
                        if st.verify {
                            // Read 24x24 sample points back from the window's own DC.
                            let (mut total, mut same, mut nonwhite, mut invalid) =
                                (0u32, 0u32, 0u32, 0u32);
                            for gy in 0..24 {
                                for gx in 0..24 {
                                    let x = (f.width - 1) * gx / 23;
                                    let y = (f.height - 1) * gy / 23;
                                    let i = ((y * f.width + x) * 4) as usize;
                                    let (b, g, r) = (f.bgra[i], f.bgra[i + 1], f.bgra[i + 2]);
                                    let got = GetPixel(hdc, x, y);
                                    total += 1;
                                    if got == CLR_INVALID {
                                        // Not readable: clipped by the screen edge or covered.
                                        invalid += 1;
                                    } else {
                                        let (gr, gg, gb) =
                                            (got & 0xff, (got >> 8) & 0xff, (got >> 16) & 0xff);
                                        if (gr as u8, gg as u8, gb as u8) == (r, g, b) {
                                            same += 1;
                                        }
                                    }
                                    if (r, g, b) != (255, 255, 255) {
                                        nonwhite += 1;
                                    }
                                }
                            }
                            st.samples.set((total, same, nonwhite, invalid));
                        }
                    }
                }
            }
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    };
    st.busy.set(false);
    r
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match catch_unwind(AssertUnwindSafe(|| handle(hwnd, msg, wp, lp))) {
        Ok(r) => r,
        Err(_) => {
            if let Some(st) = state_of(hwnd) {
                st.panicked.set(true);
                st.busy.set(false);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

/// dp to physical pixels at the given DPI (96 = 100%).
pub fn dp_to_px(dp: i32, dpi: u32) -> i32 {
    ((dp as i64 * dpi as i64 + 48) / 96) as i32
}

pub fn run_window(opts: &WindowOptions, host: &mut dyn WindowHost) -> Result<(), Error> {
    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u64;
    let state = Box::new(WinState {
        close_requested: Cell::new(false),
        busy: Cell::new(false),
        panicked: Cell::new(false),
        frame: std::cell::RefCell::new(None),
        mouse: std::cell::RefCell::new(Vec::new()),
        pressed: Cell::new(false),
        dpi: Cell::new(0),
        verify: opts.verify_paint,
        paints: Cell::new(0),
        blits: Cell::new(0),
        last_lines: Cell::new(-1),
        samples: Cell::new((0, 0, 0, 0)),
    });
    // SAFETY: plain Win32 calls on the calling thread; every pointer passed is valid for the call,
    // and `state` outlives the window (it is dropped after the loop, after DestroyWindow).
    unsafe {
        // Per-monitor v2 from the start: adding it later changes every coordinate. (A manifest entry
        // is the stronger form and is still to do; this call does the same for Windows 10 1703+.)
        // ANYANDROID_NO_DPI_CALL=1 skips the call so a test can see what the exe manifest alone gives.
        if std::env::var_os("ANYANDROID_NO_DPI_CALL").is_none() {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let per_monitor_v2 = AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        ) != 0;
        eprintln!("platform: per-monitor-v2 dpi awareness active: {per_monitor_v2}");
        let dpi = GetDpiForSystem().max(96);
        let hinst = GetModuleHandleW(null());
        let class = wide("AnyAndroidWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class.as_ptr(),
            hIconSm: null_mut(),
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(Error::Win32("RegisterClassExW", GetLastError()));
        }
        // The client area is width x height dp; the frame comes on top of it.
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: dp_to_px(opts.width_dp, dpi),
            bottom: dp_to_px(opts.height_dp, dpi),
        };
        AdjustWindowRectEx(&mut rc, WS_OVERLAPPEDWINDOW, 0, 0);
        let title = wide(&opts.title);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rc.right - rc.left,
            rc.bottom - rc.top,
            null_mut(),
            null_mut(),
            hinst,
            &*state as *const WinState as *const _,
        );
        if hwnd.is_null() {
            return Err(Error::Win32("CreateWindowExW", GetLastError()));
        }
        ShowWindow(hwnd, SW_SHOW);

        // For smoke tests: another thread posts WM_CLOSE, as if the user pressed the close button.
        if let Some(ms) = opts.auto_close_ms {
            let h = hwnd as usize;
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                PostMessageW(h as HWND, WM_CLOSE, 0, 0);
            });
        }

        // Smoke tests: post a press and a release as window messages (not real input).
        if !opts.synthetic_clicks.is_empty() {
            let h = hwnd as usize;
            let clicks = opts.synthetic_clicks.clone();
            std::thread::spawn(move || {
                let started = Instant::now();
                for (ms, x, y) in clicks {
                    let due = std::time::Duration::from_millis(ms);
                    if let Some(wait) = due.checked_sub(started.elapsed()) {
                        std::thread::sleep(wait);
                    }
                    let lp = ((y as u16 as isize) << 16) | (x as u16 as isize);
                    PostMessageW(h as HWND, WM_LBUTTONDOWN, MK_LBUTTON, lp);
                    PostMessageW(h as HWND, WM_LBUTTONUP, 0, lp);
                }
            });
        }

        // High-resolution waitable timer (Windows 10 1803+): ~1 ms instead of the ~15.6 ms tick.
        // Unavailable (old Windows, some Wine versions): fall back to the MsgWait timeout.
        let timer = CreateWaitableTimerExW(
            null(),
            null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS,
        );
        eprintln!("platform: high-resolution timer: {}", !timer.is_null());
        // Ask the host for a picture at the current client size and repaint.
        let frames_asked = Cell::new(0u32);
        let draw = |host: &mut dyn WindowHost| {
            let mut c: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut c);
            let got = host.frame(c.right - c.left, c.bottom - c.top);
            let n = frames_asked.get();
            frames_asked.set(n + 1);
            if n < 3 {
                eprintln!(
                    "platform: host.frame({}x{}) -> {}",
                    c.right - c.left,
                    c.bottom - c.top,
                    match &got {
                        Some(f) =>
                            format!("Some({}x{}, {} bytes)", f.width, f.height, f.bgra.len()),
                        None => "None".to_string(),
                    }
                );
            }
            if let Some(f) = got {
                *state.frame.borrow_mut() = Some(f);
                InvalidateRect(hwnd, null(), 0);
            }
        };
        let mut last_size = (0, 0);
        let mut result: Result<(), Error> = Ok(());
        let mut due: Option<u64> = None;
        let mut closing = false;
        host.on_dpi(dpi);
        match host.on_created(now()) {
            Ok(Wake::Quit) => closing = true,
            Ok(Wake::At(t)) => due = Some(t),
            Ok(Wake::Idle) => {}
            Err(e) => {
                result = Err(Error::Host(e));
                closing = true;
            }
        }
        if closing {
            DestroyWindow(hwnd);
        } else {
            draw(host);
        }
        'outer: loop {
            let wait = wait_millis(due, now());
            if let (Some(ms), false) = (wait, timer.is_null()) {
                // Relative due time in 100 ns units, negative = relative.
                let due_100ns = -((ms.min(i64::MAX as u64 / 10_000) as i64) * 10_000);
                SetWaitableTimer(timer, &due_100ns, 0, None, null(), 0);
                MsgWaitForMultipleObjectsEx(1, &timer, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            } else {
                let timeout = match wait {
                    Some(ms) => ms.min(u32::MAX as u64 - 1) as u32,
                    None => INFINITE,
                };
                MsgWaitForMultipleObjectsEx(0, null(), timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break 'outer;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if state.panicked.get() && !closing {
                result = Err(Error::Host("panic in the window procedure".into()));
                closing = true;
                DestroyWindow(hwnd);
            }
            if closing {
                continue;
            }
            if state.close_requested.replace(false) {
                if let Err(e) = host.on_close_requested(now()) {
                    result = Err(Error::Host(e));
                }
                closing = true;
                DestroyWindow(hwnd);
                continue;
            }
            let dpi = state.dpi.replace(0);
            if dpi != 0 {
                host.on_dpi(dpi);
            }
            let events: Vec<_> = state.mouse.borrow_mut().drain(..).collect();
            for (kind, x, y) in events {
                match host.on_mouse(kind, x, y, now()) {
                    Ok(Wake::Quit) => {
                        closing = true;
                        DestroyWindow(hwnd);
                        break;
                    }
                    Ok(Wake::At(t)) => due = Some(due.map_or(t, |d| d.min(t))),
                    Ok(Wake::Idle) => {}
                    Err(e) => {
                        result = Err(Error::Host(e));
                        closing = true;
                        DestroyWindow(hwnd);
                        break;
                    }
                }
                draw(host);
            }
            if closing {
                continue;
            }
            let mut c: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut c);
            let size = (c.right - c.left, c.bottom - c.top);
            if size != last_size {
                last_size = size;
                draw(host);
            }
            if due.is_none_or(|t| now() >= t) {
                let r = host.tick(now());
                draw(host);
                match r {
                    Ok(Wake::Idle) => due = None,
                    Ok(Wake::At(t)) => due = Some(t),
                    Ok(Wake::Quit) => {
                        closing = true;
                        DestroyWindow(hwnd);
                    }
                    Err(e) => {
                        result = Err(Error::Host(e));
                        closing = true;
                        DestroyWindow(hwnd);
                    }
                }
            }
        }
        let (total, same, nonwhite, invalid) = state.samples.get();
        let readable = total - invalid;
        eprintln!(
            "platform: paint summary: WM_PAINT {}, blits {}, last StretchDIBits scanlines {}, readback samples: {} compared, {} unreadable (GetPixel CLR_INVALID, e.g. clipped by the screen edge), {} of the readable match, {} non-white in frame",
            state.paints.get(),
            state.blits.get(),
            state.last_lines.get(),
            total,
            invalid,
            same,
            nonwhite
        );
        if opts.verify_paint && result.is_ok() {
            // Points the screen cannot show (CLR_INVALID) are left out; at least half must be readable.
            let ok = state.blits.get() > 0
                && readable * 2 >= total
                && total > 0
                && same * 100 >= readable * 98
                && nonwhite > 0;
            if !ok {
                result = Err(Error::Host(
                    "paint check failed: no blit, readback differs from the frame, or the frame is blank".into(),
                ));
            }
        }
        result
    }
}
