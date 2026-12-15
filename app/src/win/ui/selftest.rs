//! A scripted walk through the editor for testing without a mouse: draws one
//! object with each tool through the canvas, edits properties through the
//! view model, opens the other windows, and writes window screenshots, the
//! exported image and a log to the directory named by `JIFFSHOT_UITEST`.
//! `JIFFSHOT_UITEST_IMAGE` optionally names the image to annotate (and turns
//! on the image-tool, template and window steps), `JIFFSHOT_UITEST_VIDEO` a
//! video to step through; `JIFFSHOT_UITEST_KEEP` leaves the test window open.
//! `JIFFSHOT_UITEST_CAPTURE_ONLY` checks the Capture window and chooser
//! without running the editor and overlay walk.
//! `JIFFSHOT_UITEST_CANVAS` checks canvas handles through view-coordinate input.
//! On macOS, `JIFFSHOT_UITEST_CANVAS_KEYS` checks canvas deletion shortcuts.
//! `JIFFSHOT_UITEST_SELECTION` checks selecting, copying and cutting image pixels.
//! `JIFFSHOT_UITEST_NEW_FROM_CLIPBOARD` checks creating images without touching the system clipboard.
//! `JIFFSHOT_UITEST_CAPTURE_MENUS` checks menu switching and DarkBlue popups.
//! `JIFFSHOT_UITEST_WIDGET` checks the floating bar with an isolated tray model.
//! `JIFFSHOT_UITEST_GRAB_TEXT` checks a live screen-text capture.
//! On macOS, `JIFFSHOT_UITEST_APP_NAME` checks the native application menu name.
//! On macOS, `JIFFSHOT_UITEST_NATIVE_MENU` checks native menus and shortcuts.
//! On macOS, `JIFFSHOT_UITEST_OVERLAY` runs only the synthetic overlay test.
//! `JIFFSHOT_UITEST_TRANSPARENCY` checks capture overlays and notifications.
//! `JIFFSHOT_UITEST_STARTUP` checks login-item status without changing it.
//! `JIFFSHOT_UITEST_RECENT` checks recent-file actions with a scratch library.
//! `JIFFSHOT_UITEST_LIBRARY` checks library actions with synthetic captures.
//! `JIFFSHOT_UITEST_LIBRARY_LATENCY` checks large-library refresh and capture delivery.
//! On Windows, `JIFFSHOT_UITEST_LIBRARY_NAVIGATION` checks tray clicks and arrow keys.
//! On macOS, `JIFFSHOT_UITEST_CAPTURE_EDITOR` checks captured images in a reopened or already-open editor.
//! `JIFFSHOT_UITEST_LIBRARY_COPY` checks library copy using a private pasteboard.
//! `JIFFSHOT_UITEST_LIBRARY_DRAG` checks outgoing library drag gestures.
//! `JIFFSHOT_UITEST_CONTROL` leaves an isolated control server for an external fixture.
//! `JIFFSHOT_UITEST_CLIPBOARD` checks editor clipboard behavior without using
//! the system clipboard.
//! `JIFFSHOT_UITEST_FONTS` checks editor font notices without sending input.
//! `JIFFSHOT_UITEST_PERMISSIONS` checks permission guidance without requesting access.
//! `JIFFSHOT_UITEST_SHARE_PROGRAM` checks the custom application picker and
//! sharing with a disposable application bundle.
//! `JIFFSHOT_UITEST_SHARE_PREFS` checks an actual stale Preferences submission.
//! `JIFFSHOT_UITEST_PANEL_SHUTDOWN` checks quitting with a pending share panel.
//! On Windows, `JIFFSHOT_UITEST_TASKBAR` checks the taskbar preference.
//!
//! The steps run one after another on the UI thread, each followed by a pause
//! so the windows can render; screenshots come from the windows themselves
//! (`PrintWindow`), so they work for windows left out of screen captures.

use super::overlay::overlay_api as api;
use super::UiOnly;
use crate::canvas::{POINTER_MOVED, POINTER_PRESSED, POINTER_RELEASED};
use crate::vm::{MainViewModel, MainViewModelSink};
#[cfg(windows)]
use jiffshot_capture::gdi::Dib;
use jiffshot_capture::Rect;
use rustolonia::{AppScope, Signal};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "macos")]
use std::sync::Arc;
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
#[cfg(windows)]
use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
#[cfg(windows)]
use windows_sys::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowDisplayAffinity, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SetWindowDisplayAffinity, WindowFromPoint, WDA_NONE, WM_CLOSE,
};

/// `PW_RENDERFULLCONTENT`: what the compositor shows, for GPU-drawn windows.
#[cfg(windows)]
const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = 2;

static FAILED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "macos")]
static EXIT_ENGINE_BLOCKED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static EXIT_UI_PROGRESS: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static EXIT_ENGINE_RELEASE: std::sync::Mutex<Option<std::sync::mpsc::Sender<()>>> = std::sync::Mutex::new(None);
#[cfg(target_os = "macos")]
static RECORDING_QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static NATIVE_CLEANUP_VERIFIED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static RECORDING_FAILURE_VERIFIED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static NATIVE_TERMINATION_OBSERVED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static FINAL_NATIVE_REQUESTED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static IMAGE_QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static IMAGE_JOB_RELEASED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static IMAGE_FAILURE_VERIFIED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static IMAGE_JOB_READY: std::sync::Mutex<Option<std::sync::mpsc::Receiver<std::result::Result<(), String>>>> =
    std::sync::Mutex::new(None);
#[cfg(target_os = "macos")]
static IMAGE_JOB_RELEASE: std::sync::Mutex<Option<std::sync::mpsc::Sender<()>>> = std::sync::Mutex::new(None);
#[cfg(target_os = "macos")]
static PANEL_QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static PANEL_RETRY_VERIFIED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static PANEL_SHARE_RESULT: std::sync::Mutex<Option<std::sync::mpsc::Receiver<std::result::Result<Vec<String>, String>>>> =
    std::sync::Mutex::new(None);
#[cfg(target_os = "macos")]
thread_local! {
    static TEST_PENDING_EXPORT: RefCell<Option<crate::video::PendingWork>> = const { RefCell::new(None) };
    static DENIED_RECORDING_PUBLICATION: RefCell<Option<DeniedRecordingPublication>> = const { RefCell::new(None) };
    static DENIED_IMAGE_PUBLICATION: RefCell<Option<DeniedImagePublication>> = const { RefCell::new(None) };
}
#[cfg(target_os = "macos")]
static RECORDING_QUIT_RESULT: std::sync::Mutex<Option<std::sync::mpsc::Receiver<std::result::Result<Option<PathBuf>, String>>>> =
    std::sync::Mutex::new(None);

pub(super) fn failed() -> bool {
    FAILED.load(Ordering::Acquire)
}

#[cfg(target_os = "macos")]
#[path = "selftest_macos.rs"]
mod platform;
#[cfg(target_os = "macos")]
use platform::{affinity, close_window, main_window, probe, process_windows, window_rect};

#[cfg(target_os = "macos")]
thread_local! {
    static EDITOR_TEST_MENU: RefCell<Option<rustolonia::MenuFlyout>> = const { RefCell::new(None) };
}

/// What the steps share.
struct Test {
    dir: PathBuf,
    log: String,
    /// The document size after the first fit.
    w: f64,
    h: f64,
    /// Values a step saves for a later one.
    note: String,
    windows_before: Vec<isize>,
    #[cfg(target_os = "macos")]
    popup: Option<(i64, u32)>,
    #[cfg(target_os = "macos")]
    probe_area: Option<Rect>,
    #[cfg(target_os = "macos")]
    popup_samples: Vec<usize>,
    #[cfg(target_os = "macos")]
    editor_popup_rect: Option<Rect>,
    #[cfg(target_os = "macos")]
    probe_deadline: Option<Instant>,
    #[cfg(target_os = "macos")]
    window_reveal: Option<(isize, Instant)>,
    #[cfg(target_os = "macos")]
    application_name_check: Option<(isize, Instant)>,
    #[cfg(target_os = "macos")]
    gate_probe: Option<super::hud::native_popup_macos::GateDropProbe>,
}

type Step = Box<dyn FnOnce(&mut Test) -> u64>;

/// The steps still to run, and the pause after each.
struct Runner {
    scope: AppScope,
    test: Test,
    steps: VecDeque<Step>,
}

fn sink() -> MainViewModelSink {
    super::main().sink
}

/// Sends `action` to the model, as the window's controls do.
fn run(action: impl Into<String>) {
    let action = action.into();
    super::main().model.run(|m| m.run(action));
}

fn call(f: impl FnOnce(&mut dyn MainViewModel) -> rustolonia::Result<()>) {
    super::main().model.run(f);
}

/// Changes a property as a control would: the model's setter runs.
fn set<T: 'static>(signal: Signal<T>, value: T) {
    signal.set(value);
}

fn canvas_feed(kind: i32, x: f64, y: f64) {
    if let Some(canvas) = super::canvas() {
        canvas.simulate(kind, x, y, 0);
    }
}

// ---- windows ------------------------------------------------------------------

/// This process's visible top-level windows.
#[cfg(windows)]
fn process_windows() -> Vec<isize> {
    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> i32 {
        let mut pid = 0;
        // SAFETY: `hwnd` comes from EnumWindows; `list` is the Vec below.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == GetCurrentProcessId() && IsWindowVisible(hwnd) != 0 {
                (*(list as *mut Vec<isize>)).push(hwnd as isize);
            }
        }
        1
    }
    let mut list: Vec<isize> = Vec::new();
    // SAFETY: the callback only runs during the call, with `list` alive.
    unsafe { EnumWindows(Some(each), &mut list as *mut Vec<isize> as LPARAM) };
    list
}

#[cfg(windows)]
fn window_rect(hwnd: isize) -> Rect {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a plain query; a stale handle only fails.
    unsafe { GetWindowRect(hwnd as HWND, &mut r) };
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// The window's display affinity (0x11: left out of captures).
#[cfg(windows)]
fn affinity(hwnd: isize) -> u32 {
    let mut a = 0;
    // SAFETY: a plain query.
    unsafe { GetWindowDisplayAffinity(hwnd as HWND, &mut a) };
    a
}

/// What the screen shows over `r`, with `hwnd` not left out of captures
/// while it is grabbed.
#[cfg(windows)]
fn grab_shown(hwnd: isize, r: Rect) -> std::io::Result<jiffshot_capture::frame::Frame> {
    let was = affinity(hwnd);
    // SAFETY: changing, then restoring, one of this process's windows.
    unsafe { SetWindowDisplayAffinity(hwnd as HWND, WDA_NONE) };
    // The compositor needs a frame to show the window in captures.
    std::thread::sleep(Duration::from_millis(120));
    let frame = jiffshot_capture::screen::grab(r);
    unsafe { SetWindowDisplayAffinity(hwnd as HWND, was) };
    frame
}

/// "#RRGGBB, hits: yes|no": what is on screen at a point, and whether it is
/// `hwnd` there.
#[cfg(windows)]
fn probe(x: i32, y: i32, hwnd: isize) -> String {
    // SAFETY: the screen DC is released before returning.
    let (color, hit) = unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let color = GetPixel(dc, x, y);
        ReleaseDC(std::ptr::null_mut(), dc);
        (color, WindowFromPoint(POINT { x, y }) as isize == hwnd)
    };
    format!("#{:02X}{:02X}{:02X}, hits: {}", color & 0xFF, (color >> 8) & 0xFF, (color >> 16) & 0xFF, if hit { "yes" } else { "no" })
}

#[cfg(windows)]
fn main_window() -> Option<isize> {
    super::main_window_handle()
}

#[cfg(windows)]
fn close_window(hwnd: isize) {
    // SAFETY: posting to one of this process's windows.
    unsafe { PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0) };
}

impl Test {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Saves what `hwnd` shows as `name`.
    #[cfg(windows)]
    fn shot_of(&mut self, hwnd: isize, name: &str) {
        let r = window_rect(hwnd);
        let result = Dib::new(r.width.max(1), r.height.max(1)).and_then(|dib| {
            // SAFETY: the DIB's DC is valid for the DIB's life.
            if unsafe { PrintWindow(hwnd as HWND, dib.dc(), PW_RENDERFULLCONTENT) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let mut frame = dib.to_frame();
            // A per-pixel transparent window prints black: take it from the
            // screen instead, with its capture exclusion lifted meanwhile.
            if frame.pixels.chunks_exact(4).all(|p| p[..3] == [0, 0, 0]) {
                frame = grab_shown(hwnd, r)?;
            }
            frame.save_png(&self.path(name))
        });
        match result {
            Ok(()) => writeln!(self.log, "wrote {}", self.path(name).display()),
            Err(e) => writeln!(self.log, "{name}: {e}"),
        }
        .ok();
    }

    #[cfg(target_os = "macos")]
    fn shot_of(&mut self, hwnd: isize, name: &str) {
        let result = jiffshot_capture::screen::grab_window(hwnd as u32).and_then(|frame| frame.save_png(&self.path(name)));
        match result {
            Ok(()) => writeln!(self.log, "wrote {}", self.path(name).display()),
            Err(error) => writeln!(self.log, "{name}: {error}"),
        }
        .ok();
    }

    /// Saves the editor window.
    fn shot(&mut self, name: &str) {
        match main_window() {
            Some(hwnd) => self.shot_of(hwnd, name),
            None => self.line(format!("{name}: no editor window")),
        }
    }

    /// The windows shown since [`Test::remember_windows`].
    fn new_windows(&self) -> Vec<isize> {
        process_windows().into_iter().filter(|w| !self.windows_before.contains(w)).collect()
    }

    fn remember_windows(&mut self) {
        self.windows_before = process_windows();
    }

    fn line(&mut self, text: impl AsRef<str>) {
        self.log.push_str(text.as_ref());
        self.log.push('\n');
    }

    /// Keeps the log on disk current, so a hang shows where it stopped.
    fn flush(&self) {
        if let Err(error) = std::fs::write(self.path("ui-log.txt"), &self.log) {
            FAILED.store(true, Ordering::Release);
            eprintln!("ui self-test: could not write the log: {error}");
        }
    }

    fn describe(&self) -> String {
        let s = sink();
        format!("selection={} panel={} status={}", s.selection.get_untracked(), s.panel.get_untracked(), s.status.get_untracked())
    }
}

// ---- the script ---------------------------------------------------------------

/// Builds the steps; each returns how long to wait after it, in milliseconds.
struct Script(VecDeque<Step>);

impl Script {
    fn step(&mut self, f: impl FnOnce(&mut Test) -> u64 + 'static) -> &mut Self {
        self.0.push_back(Box::new(f));
        self
    }

    fn wait(&mut self, ms: u64) -> &mut Self {
        self.step(move |_| ms)
    }

    /// Drags with `tool` between two points given as fractions of the document.
    fn drag(&mut self, tool: &'static str, a: (f64, f64), b: (f64, f64), steps: u32) -> &mut Self {
        self.step(move |t| {
            run(format!("tool:{tool}"));
            let (x0, y0, x1, y1) = (t.w * a.0, t.h * a.1, t.w * b.0, t.h * b.1);
            canvas_feed(POINTER_PRESSED, x0, y0);
            for i in 1..=steps {
                let f = f64::from(i) / f64::from(steps);
                canvas_feed(POINTER_MOVED, x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
            }
            canvas_feed(POINTER_RELEASED, x1, y1);
            120
        })
        .step(move |t| {
            let line = format!("{tool}: {}", t.describe());
            t.line(line);
            0
        })
    }

    fn click(&mut self, tool: &'static str, at: (f64, f64)) -> &mut Self {
        self.step(move |t| {
            run(format!("tool:{tool}"));
            canvas_feed(POINTER_PRESSED, t.w * at.0, t.h * at.1);
            canvas_feed(POINTER_RELEASED, t.w * at.0, t.h * at.1);
            120
        })
        .step(move |t| {
            let line = format!("{tool} click: selection={}", sink().selection.get_untracked());
            t.line(line);
            0
        })
    }

    fn shot(&mut self, name: &'static str) -> &mut Self {
        self.wait(250).step(move |t| {
            t.shot(name);
            0
        })
    }

    fn log(&mut self, f: impl FnOnce(&mut Test) -> String + 'static) -> &mut Self {
        self.step(move |t| {
            let line = f(t);
            t.line(line);
            0
        })
    }

    /// Runs `open`, then saves each window it showed and closes it.
    fn shot_new_windows(&mut self, name: &'static str, open: impl FnOnce(&mut Test) + 'static) -> &mut Self {
        self.step(move |t| {
            t.remember_windows();
            open(t);
            500
        })
        .step(move |t| {
            let shown = t.new_windows();
            if shown.is_empty() {
                t.line(format!("{name}: no window shown"));
            }
            for (i, hwnd) in shown.iter().enumerate() {
                let file = if i == 0 { name.to_owned() } else { name.replace(".png", &format!("-{i}.png")) };
                t.shot_of(*hwnd, &file);
            }
            for hwnd in shown {
                close_window(hwnd);
            }
            200
        })
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn editor_walk(s: &mut Script) {
    let image = env("JIFFSHOT_UITEST_IMAGE");
    s.wait(800);
    if let Some(image) = image.clone() {
        s.step(move |_| {
            run(format!("open:{image}"));
            600
        });
    }
    s.step(|t| {
        run("zoom:fit");
        let (w, h) = super::canvas().map(|c| c.document_size()).unwrap_or((0, 0));
        (t.w, t.h) = (f64::from(w), f64::from(h));
        let zoom = super::canvas().map(|c| c.zoom()).unwrap_or(0.0);
        t.line(format!("document {w}x{h}, zoom {zoom:.2}"));
        120
    });
}

fn check_canvas_handle_cursors(view: &super::canvas_view::CanvasView) {
    use jiffshot_doc::object::{H_B, H_BL, H_BR, H_L, H_R, H_T, H_TL, H_TR};
    use rustolonia::pixel_surface::{Cursor, PointerKind};

    let handles = crate::canvas::overlay().handles;
    assert_eq!(handles.len(), 8, "all canvas handles must be visible");
    for (handle, point) in handles {
        let expected = match handle {
            H_TL | H_BR => Cursor::TopLeftCorner,
            H_TR | H_BL => Cursor::TopRightCorner,
            H_T | H_B => Cursor::SizeNorthSouth,
            H_L | H_R => Cursor::SizeWestEast,
            _ => panic!("unexpected canvas handle {handle}"),
        };
        let (x, y) = view
            .selftest_view_point(f64::from(point.x), f64::from(point.y))
            .expect("the canvas view is busy");
        view.selftest_view_pointer(PointerKind::Moved, x, y)
            .expect("hover the canvas handle");
        assert_eq!(
            view.selftest_cursor(),
            Some(expected),
            "canvas handle {handle}"
        );
    }
}

fn drag_canvas_view(view: &super::canvas_view::CanvasView, start: (f64, f64), end: (f64, f64)) {
    use rustolonia::pixel_surface::PointerKind;

    let start = view
        .selftest_view_point(start.0, start.1)
        .expect("the canvas view is busy");
    let end = view
        .selftest_view_point(end.0, end.1)
        .expect("the canvas view is busy");
    assert!(view
        .selftest_view_pointer(PointerKind::Pressed, start.0, start.1)
        .expect("press the canvas handle"));
    assert!(view
        .selftest_view_pointer(PointerKind::Moved, end.0, end.1)
        .expect("move the canvas handle"));
    let overlay = crate::canvas::overlay();
    assert!(overlay.marquee.is_some(), "the resize preview is missing");
    assert!(!overlay.box_select, "the resize preview is a box selection");
    assert!(view
        .selftest_view_pointer(PointerKind::Released, end.0, end.1)
        .expect("release the canvas handle"));
}

fn canvas_handle_script() -> Script {
    use jiffshot_doc::{Document, Rgba};

    let mut s = Script(VecDeque::new());
    s.wait(800)
        .step(|_| {
            crate::canvas::with_editor(|editor| {
                editor.load(Document::blank(400, 300, Rgba::TRANSPARENT));
            })
            .expect("the editor is unavailable");
            run("tool:Move");
            let view = super::canvas().expect("the canvas is unavailable");
            view.refresh();
            view.zoom_to("fit");
            assert_eq!(view.document_size(), (400, 300));
            250
        })
        .step(|test| {
            let view = super::canvas().expect("the canvas is unavailable");
            check_canvas_handle_cursors(&view);
            assert!(main_window().is_some(), "the editor window is unavailable");
            test.shot("canvas-handles-fit.png");
            test.line("canvas handles: eight view-coordinate cursors at fit");
            100
        })
        .step(|test| {
            let view = super::canvas().expect("the canvas is unavailable");
            drag_canvas_view(&view, (0.0, 150.0), (20.0, 150.0));
            assert_eq!(view.document_size(), (380, 300), "left crop");
            drag_canvas_view(&view, (190.0, 0.0), (190.0, 10.0));
            assert_eq!(view.document_size(), (380, 290), "top crop");
            view.set_zoom(view.zoom() * 1.25);
            check_canvas_handle_cursors(&view);
            test.line("canvas handles: left and top crop at fit; eight cursors at zoom");
            100
        })
        .step(|test| {
            let view = super::canvas().expect("the canvas is unavailable");
            drag_canvas_view(&view, (0.0, 145.0), (-15.0, 145.0));
            assert_eq!(view.document_size(), (395, 290), "left expansion");
            view.set_zoom(view.zoom() * 1.25);
            drag_canvas_view(&view, (197.5, 0.0), (197.5, -12.0));
            assert_eq!(view.document_size(), (395, 302), "top expansion");
            test.line("canvas handles: left and top expansion at zoom");
            100
        })
        .step(|test| {
            let view = super::canvas().expect("the canvas is unavailable");
            drag_canvas_view(&view, (0.0, 151.0), (-1_000_000.0, 151.0));
            assert_eq!(
                view.document_size(),
                (395, 302),
                "invalid resize changed the document"
            );
            test.line("canvas handles: rejected resize leaves the document intact");
            100
        })
        .step(|test| {
            assert!(
                sink()
                    .status
                    .get_untracked()
                    .starts_with("Could not resize canvas:"),
                "invalid resize was not reported in the status"
            );
            test.line("canvas handles: rejected resize reports the error");
            let view = super::canvas().expect("the canvas is unavailable");
            drag_canvas_view(&view, (0.0, 151.0), (20.0, 151.0));
            assert_eq!(view.document_size(), (375, 302), "resize after an error");
            100
        })
        .step(|test| {
            assert_eq!(
                sink().status.get_untracked(),
                "Resized canvas to 375 × 302 px",
                "a successful resize must replace the error status"
            );
            test.line("canvas handles: successful resize replaces the error status");
            100
        })
        .step(|test| {
            // Closing the editor to the tray frees its rendered copies; showing
            // it again re-renders them without changing the document or view.
            let view = super::canvas().expect("the canvas is unavailable");
            let zoom = view.zoom();
            view.release();
            let released = || crate::canvas::with_editor(|editor| editor.display_released()).expect("the editor is unavailable");
            assert!(released(), "the editor display was not released");
            view.refresh();
            assert!(released(), "a refresh while hidden restored the display");
            view.restore();
            assert!(!released(), "the editor display was not restored");
            assert_eq!(view.document_size(), (375, 302), "restoring changed the document");
            assert_eq!(view.zoom(), zoom, "restoring changed the zoom");
            let display = crate::canvas::with_display(|display| (display.width(), display.height()));
            assert_eq!(display, Some((375, 302)), "the restored display has the wrong size");
            check_canvas_handle_cursors(&view);
            test.shot("canvas-restored.png");
            test.line("canvas release: hidden rasters are freed and restored with the same document and zoom");
            0
        });
    s
}

#[cfg(target_os = "macos")]
fn canvas_keys_script() -> Script {
    use jiffshot_doc::object::{Kind, ShapeKind, Style};
    use jiffshot_doc::{Box2, Document, Rgba};
    use objc2_core_graphics::CGEventFlags;
    use rustolonia::{KeyModifiers, NavigationMethod};

    fn select_first_two() {
        crate::app::act(|_| {
            crate::canvas::with_editor(|editor| {
                let ids = editor.document().objects.iter().take(2).map(|object| object.id).collect();
                editor.set_selection(ids);
            })
            .expect("the editor is unavailable");
        })
        .expect("select annotations");
    }

    let mut script = Script(VecDeque::new());
    script.wait(500).step(|_| {
        let handle = super::main_window_handle().expect("the editor is unavailable");
        crate::mac_window::activate(handle).expect("activate the keyboard fixture");
        crate::app::act(|app| {
            app.load(Document::blank(180, 90, Rgba::WHITE), None, None);
            crate::canvas::with_editor(|editor| {
                let ids = [10.0, 60.0, 110.0].map(|x| {
                    editor.add_object(
                        "Annotation",
                        Kind::Shape {
                            rect: Box2::new(x, 10.0, x + 30.0, 50.0),
                            shape: ShapeKind::Rectangle,
                        },
                        Style::default(),
                    )
                });
                editor.set_selection(ids[..2].to_vec());
            })
            .expect("the editor is unavailable");
        })
        .expect("load the keyboard fixture");
        300
    });
    script.step(|test| {
        assert!(sink().delete_enabled.get_untracked(), "selected annotations must be deletable");
        test.note = crate::canvas::with_editor(|editor| editor.document().objects[2].id.to_string())
            .expect("the editor is unavailable");
        super::canvas()
            .expect("the canvas is unavailable")
            .control()
            .focus_with_navigation_method_and_key_modifiers(NavigationMethod::Unspecified, KeyModifiers::NONE)
            .expect("focus the canvas");
        platform::press_native_key("\u{7f}", 51, CGEventFlags::empty()).expect("send Backspace");
        150
    });
    script.step(|test| {
        let kept: u64 = test.note.parse().expect("the unselected annotation ID");
        crate::canvas::with_editor(|editor| {
            let remaining: Vec<_> = editor.document().objects.iter().map(|object| object.id).collect();
            assert_eq!(remaining, [kept], "Backspace must delete only the selected annotations");
            assert!(editor.selected_ids().is_empty());
        })
        .unwrap();
        test.line("canvas keys: Backspace deletes the selected annotations");
        call(|model| model.undo());
        150
    });
    script.step(|_| {
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(3), "Undo restores both annotations");
        select_first_two();
        150
    });
    script.step(|_| {
        platform::press_native_key("\u{7f}", 51, CGEventFlags::MaskCommand).expect("send Command+Backspace");
        150
    });
    script.step(|test| {
        let kept: u64 = test.note.parse().expect("the unselected annotation ID");
        assert_eq!(
            crate::canvas::with_editor(|editor| editor.document().objects.iter().map(|object| object.id).collect::<Vec<_>>()),
            Some(vec![kept]),
            "Command+Backspace must delete only the selected annotations"
        );
        assert!(!sink().status.get_untracked().contains("Only library captures"), "Command+Backspace must not invoke Delete file");
        test.line("canvas keys: Undo restores annotations and Command+Backspace deletes them");
        platform::press_native_key("\u{7f}", 51, CGEventFlags::empty()).expect("send Backspace without a selection");
        platform::press_native_key("\u{7f}", 51, CGEventFlags::MaskCommand).expect("send Command+Backspace without a selection");
        150
    });
    script.step(|_| {
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(1), "Backspace without a selection must do nothing");
        assert!(!sink().status.get_untracked().contains("Only library captures"), "Command+Backspace must not invoke Delete file");
        call(|model| model.undo());
        150
    });
    script.step(|_| {
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(3));
        select_first_two();
        150
    });
    script.step(|_| {
        for modifiers in [
            CGEventFlags::MaskShift,
            CGEventFlags::MaskAlternate,
            CGEventFlags::MaskControl,
            CGEventFlags::MaskCommand | CGEventFlags::MaskShift,
        ] {
            platform::press_native_key("\u{7f}", 51, modifiers).expect("send a modified Backspace");
        }
        150
    });
    script.step(|test| {
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(3), "unrelated Backspace combinations must not delete");
        platform::press_native_key("\u{f728}", 117, CGEventFlags::empty()).expect("send forward Delete");
        test.line("canvas keys: empty and unrelated modified Backspace leave the document unchanged");
        150
    });
    script.step(|test| {
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(1), "forward Delete must still work");
        test.line("canvas keys: forward Delete still deletes selected annotations");
        crate::app::act(|app| {
            app.load(Document::blank(180, 90, Rgba::WHITE), None, None);
            crate::canvas::with_editor(|editor| {
                editor.add_object(
                    "Annotation",
                    Kind::Shape {
                        rect: Box2::new(16.0, 16.0, 40.0, 40.0),
                        shape: ShapeKind::Rectangle,
                    },
                    Style::default(),
                );
                editor.set_tool(jiffshot_doc::editor::Tool::Select);
                editor.mark_saved();
            })
            .unwrap();
            crate::canvas::pointer(POINTER_PRESSED, 10.0, 10.0, 0, 1.0);
            crate::canvas::pointer(POINTER_MOVED, 30.0, 30.0, 0, 1.0);
            crate::canvas::pointer(POINTER_RELEASED, 30.0, 30.0, 0, 1.0);
            app.sync();
        })
        .unwrap();
        150
    });
    script.step(|_| {
        assert!(!sink().delete_enabled.get_untracked(), "an overlapping image region must not be deletable");
        platform::press_native_key("\u{7f}", 51, CGEventFlags::empty()).expect("send Backspace to the protected region");
        platform::press_native_key("\u{7f}", 51, CGEventFlags::MaskCommand).expect("send Command+Backspace to the protected region");
        150
    });
    script.step(|test| {
        crate::canvas::with_editor(|editor| {
            assert_eq!(editor.document().objects.len(), 1);
            assert_eq!(editor.selected_region(), Some(jiffshot_doc::IRect::new(10, 10, 20, 20)));
            assert!(!editor.is_modified(), "a protected image region must not be deleted");
        })
        .unwrap();
        assert!(!sink().status.get_untracked().contains("Only library captures"), "Command+Backspace must not invoke Delete file");
        test.line("canvas keys: a protected overlapping image region remains unchanged");
        crate::app::act(|app| app.load(Document::blank(180, 90, Rgba::WHITE), None, None)).unwrap();
        run("tool:Text");
        canvas_feed(POINTER_PRESSED, 20.0, 20.0);
        canvas_feed(POINTER_RELEASED, 20.0, 20.0);
        300
    });
    script.step(|_| {
        for (text, key_code) in [("a", 0), ("b", 11), ("c", 8)] {
            platform::press_native_key(text, key_code, CGEventFlags::empty()).expect("type in the annotation text field");
        }
        150
    });
    script.step(|_| {
        assert_eq!(sink().text.get_untracked(), "abc", "typing must reach the text field");
        platform::press_native_key("\u{7f}", 51, CGEventFlags::empty()).expect("send Backspace to the text field");
        150
    });
    script.step(|_| {
        assert_eq!(sink().text.get_untracked(), "ab", "Backspace must edit text");
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(1));
        platform::press_native_key("\u{7f}", 51, CGEventFlags::MaskCommand).expect("send Command+Backspace to the text field");
        150
    });
    script.step(|test| {
        let text = sink().text.get_untracked();
        assert!(text.len() < 2, "Command+Backspace must edit text: {text:?}");
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(1), "text editing must not delete the annotation");
        crate::canvas::with_editor(|editor| editor.mark_saved()).unwrap();
        test.line("canvas keys: Backspace and Command+Backspace keep normal text editing");
        0
    });
    script
}

/// The whole walk, in order.
fn script() -> Script {
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_CAPTURE_EDITOR").is_some() {
        return capture_editor_script();
    }
    if env("JIFFSHOT_UITEST_CAPTURE_WORKFLOW").is_some() {
        return capture_workflow_script();
    }
    if env("JIFFSHOT_UITEST_SELECTION").is_some() {
        return selection_clipboard_script();
    }
    if env("JIFFSHOT_UITEST_NEW_FROM_CLIPBOARD").is_some() {
        return new_from_clipboard_script();
    }
    let mut s = Script(VecDeque::new());
    if env("JIFFSHOT_UITEST_CANVAS").is_some() {
        return canvas_handle_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_CANVAS_KEYS").is_some() {
        return canvas_keys_script();
    }
    if env("JIFFSHOT_UITEST_GRAB_TEXT").is_some() {
        return grab_text_script();
    }
    if env("JIFFSHOT_UITEST_LIBRARY_LATENCY").is_some() {
        return library_latency_script();
    }
    if env("JIFFSHOT_UITEST_LIBRARY_SELECTION").is_some() {
        return library_selection_script();
    }
    #[cfg(windows)]
    if env("JIFFSHOT_UITEST_LIBRARY_NAVIGATION").is_some() {
        return library_navigation_script();
    }
    #[cfg(windows)]
    if env("JIFFSHOT_UITEST_TASKBAR").is_some() {
        return taskbar_script();
    }
    if env("JIFFSHOT_UITEST_IDLE").is_some() {
        return idle_memory_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_NATIVE_MENU").is_some() {
        return native_menu_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_APP_NAME").is_some() {
        return application_name_script();
    }
    if env("JIFFSHOT_UITEST_WIDGET").is_some() {
        return capture_widget_script();
    }
    #[cfg(windows)]
    if env("JIFFSHOT_UITEST_EDITOR_PLACEMENT").is_some() {
        s.wait(800);
        editor_placement_steps(&mut s);
        return s;
    }
    if env("JIFFSHOT_UITEST_CAPTURE_VISIBILITY").is_some() {
        s.wait(800);
        s.step(|test| {
            let scope = super::scope().expect("the application scope is unavailable");
            let editor = scope.main_window().expect("the editor is unavailable");
            editor.show().expect("show the editor");
            let hidden = rustolonia::Window::new().expect("create a hidden test window");
            scope.mount_hidden(hidden.clone()).expect("mount the hidden test window");
            let shown = rustolonia::Window::new().expect("create a visible test window");
            scope.mount(shown.clone()).expect("mount the visible test window");
            let activated = editor.show_activated().unwrap();
            #[cfg(target_os = "macos")]
            let native = crate::mac_window::window(scope.platform_handle(&editor).unwrap()).unwrap();
            #[cfg(target_os = "macos")]
            let animation = native.animationBehavior();
            #[cfg(target_os = "macos")]
            native.setAnimationBehavior(objc2_app_kit::NSWindowAnimationBehavior::DocumentWindow);
            let first = jiffshot_capture::visibility::hide().expect("hide application windows");
            let ready = first.hidden_since().expect("hiding did not publish a safe frame timestamp");
            assert!(ready <= Instant::now(), "capture returned before the compositor settled");
            assert!(scope.windows().iter().all(|window| !window.is_visible().unwrap()),
                "a Jiffshot window remained visible");
            let second = jiffshot_capture::visibility::hide().expect("nest window hiding");
            assert_eq!(second.hidden_since(), Some(ready), "nested capture changed the frame cutoff");
            drop(first);
            assert!(!editor.is_visible().unwrap(), "nested capture restored the editor too early");
            drop(second);
            assert!(editor.is_visible().unwrap(), "capture did not restore the editor");
            assert!(shown.is_visible().unwrap(), "capture did not restore another visible window");
            assert!(!hidden.is_visible().unwrap(), "capture opened a previously hidden window");
            assert_eq!(
                editor.show_activated().unwrap(),
                activated,
                "capture changed the editor's activation policy"
            );
            #[cfg(target_os = "macos")]
            {
                assert_eq!(native.animationBehavior(), objc2_app_kit::NSWindowAnimationBehavior::DocumentWindow,
                    "capture changed the editor's animation policy");
                native.setAnimationBehavior(animation);
            }
            let failed = (|| -> std::io::Result<()> {
                let _hidden = jiffshot_capture::visibility::hide()?;
                Err(std::io::Error::other("synthetic capture failure"))
            })();
            assert!(failed.is_err());
            assert!(editor.is_visible().unwrap(), "failed capture did not restore the editor");
            assert!(shown.is_visible().unwrap(), "failed capture did not restore another window");
            assert!(!hidden.is_visible().unwrap());
            let dismissed = Instant::now();
            for window in scope.windows() {
                if window.is_visible().unwrap() {
                    super::capture_visibility::hide_window(&window).expect("dismiss a window before capture");
                }
            }
            let capture = jiffshot_capture::visibility::hide().expect("capture after dismissing windows");
            assert!(capture.hidden_since().expect("dismissed windows lost their settling deadline")
                >= dismissed + Duration::from_millis(150),
                "the safe frame timestamp predates compositor settling");
            assert!(dismissed.elapsed() >= Duration::from_millis(150),
                "capture did not wait for already-dismissed windows");
            drop(capture);
            assert!(!editor.is_visible().unwrap(), "capture reopened a dismissed window");
            editor.show().expect("restore the editor after dismissal test");
            shown.close().expect("close the visible test window");
            hidden.close().expect("close the hidden test window");
            test.line("capture visibility: non-animated hides, safe frame cutoff, nested guards, restoration, and already-dismissed windows checked");
            100
        });
        #[cfg(windows)]
        editor_placement_steps(&mut s);
        let (send, receive) = std::sync::mpsc::channel();
        s.step(move |_| {
            let scope = super::scope().expect("the application scope is unavailable");
            std::thread::spawn(move || {
                let result = (|| -> std::result::Result<(), String> {
                    let hidden = jiffshot_capture::visibility::hide().map_err(|error| error.to_string())?;
                    let target = scope.clone();
                    let (send, receive) = std::sync::mpsc::channel();
                    scope.post(move || {
                        let hidden = target.windows().iter().all(|window| window.is_visible().is_ok_and(|visible| !visible));
                        let _ = send.send(hidden);
                    }).map_err(|error| error.to_string())?;
                    if !receive.recv_timeout(Duration::from_secs(5)).map_err(|error| error.to_string())? {
                        return Err("a worker capture left a Jiffshot window visible".into());
                    }
                    drop(hidden);
                    Ok(())
                })();
                let _ = send.send(result);
            });
            1000
        });
        s.step(move |test| {
            receive.try_recv().expect("the worker capture did not finish")
                .expect("worker capture visibility failed");
            assert!(super::main_window().unwrap().is_visible().unwrap(),
                "the worker capture did not restore the editor");
            test.line("capture visibility: worker-thread hiding acknowledged before capture and restored afterward");
            0
        });
        #[cfg(target_os = "macos")]
        if env("JIFFSHOT_UITEST_CAPTURE_VISIBILITY_SCREEN").is_some() {
            capture_visibility_pixel_steps(&mut s);
        }
        return s;
    }
    if env("JIFFSHOT_UITEST_VIDEO_EDIT").is_some() {
        video_edit_steps(&mut s);
        return s;
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_PERMISSIONS").is_some() {
        return permissions_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_NARRATION").is_some() {
        return narration_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_RECENT").is_some() {
        return recent_files_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_LIBRARY").is_some() {
        return library_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_LIBRARY_COPY").is_some() {
        return library_copy_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_LIBRARY_DRAG").is_some() {
        return library_drag_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_CONTROL").is_some() {
        s.step(|test| {
            platform::create_control_video_fixture(&test.dir.join("control-video.mp4")).expect("create the control video fixture");
            std::fs::write(test.dir.join("control-video-ready"), b"ready").expect("publish the control video fixture");
            100
        });
        if env("JIFFSHOT_UITEST_CONTROL_CAPTURE").is_some() {
            s.step(|test| {
                let (area, window) = platform::start_control_capture_fixture().expect("create the control capture fixture");
                let focus_window = platform::start_control_focus_fixture().expect("create the control focus fixture");
                let fixture = serde_json::to_vec(&serde_json::json!({ "rect": area, "window": window, "focus_window": focus_window }))
                    .expect("serialize the control capture fixture");
                std::fs::write(test.dir.join("control-capture.json"), fixture).expect("publish the control capture area");
                let directory = test.dir.clone();
                std::thread::spawn(move || {
                    let result = objc2::rc::autoreleasepool(|_| jiffshot_capture::targets::element_at_checked(area.center().0, area.center().1));
                    let value = match result {
                        Ok(Some((name, kind))) => serde_json::json!({ "name": name, "kind": kind }),
                        Ok(None) => serde_json::json!({ "error": "no Accessibility element at the fixture" }),
                        Err(error) => serde_json::json!({ "error": error.to_string() }),
                    };
                    let pending = directory.join("control-element.tmp");
                    let published = directory.join("control-element.json");
                    let result = std::fs::write(&pending, value.to_string()).and_then(|_| std::fs::rename(pending, published));
                    if let Err(error) = result {
                        eprintln!("could not publish the Accessibility fixture result: {error}");
                    }
                });
                300
            });
        }
        s.log(|_| "control fixture ready".to_owned());
        return s;
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_CLIPBOARD").is_some() {
        return clipboard_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_FONTS").is_some() {
        return fonts_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_PANEL_SHUTDOWN").is_some() {
        return panel_shutdown_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_SHARE_PROGRAM").is_some() {
        return share_program_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_SHARE_PREFS").is_some() {
        return share_preferences_window_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_RECORDING_SHUTDOWN").is_some() {
        return recording_shutdown_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_IMAGE_SHUTDOWN").is_some() {
        return image_shutdown_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_TERMINATION_TRAY_ONLY").is_some() {
        return tray_termination_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_ENGINE_QUIT").is_some() {
        return engine_quit_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_OVERLAY").is_some() {
        return overlay_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_TRANSPARENCY").is_some() {
        return transparency_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_SAVED_AREAS").is_some() {
        return saved_areas_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_SETTINGS_HANDOFF").is_some() {
        return capture_settings_handoff_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_STARTUP").is_some() {
        return startup_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_GUIDES").is_some() {
        return video_guides_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_MULTISTREAM_EXCLUSION").is_some() {
        return multistream_exclusion_script();
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_EXCLUSION").is_some() {
        return exclusion_script();
    }
    #[cfg(target_os = "macos")]
    if let Some(case) = env("JIFFSHOT_UITEST_POPUP_SHUTDOWN") {
        return popup_shutdown_script(&case);
    }
    #[cfg(windows)]
    if env("JIFFSHOT_UITEST_CAPTURE_MENUS").is_some() {
        return capture_menus_script();
    }
    if env("JIFFSHOT_UITEST_CAPTURE_ONLY").is_some() {
        capture_ux_steps(&mut s);
        return s;
    }
    if env("JIFFSHOT_UITEST_HUD_ONLY").is_some() {
        hud_steps(&mut s);
        return s;
    }
    #[cfg(target_os = "macos")]
    native_lifetime_steps(&mut s);
    #[cfg(target_os = "macos")]
    if let Some(expected) = env("JIFFSHOT_UITEST_EXPECT_OPEN") {
        let wait = env("JIFFSHOT_UITEST_OPEN_WAIT_MS").and_then(|value| value.parse::<u64>().ok()).unwrap_or(8000).min(60_000);
        s.log(|_| "waiting for external file activation".to_owned()).wait(wait).step(move |t| {
            let status = sink().status.get_untracked();
            t.line(format!("external file activation: {status}"));
            assert!(status.starts_with("Opened ") && status.contains(&expected), "the external file was not opened");
            0
        });
    }
    let image = env("JIFFSHOT_UITEST_IMAGE");
    editor_walk(&mut s);
    let k = sink();
    s.drag("Arrow", (0.08, 0.12), (0.30, 0.30), 12)
        .drag("Shape", (0.35, 0.10), (0.55, 0.30), 12)
        .step(move |_| {
            set(k.variant.local(), "Rounded".into());
            set(k.stroke_color.local(), "#FF1E88E5".into());
            120
        })
        .drag("Text", (0.60, 0.08), (0.92, 0.18), 12)
        .step(move |_| {
            set(k.text.local(), "Jiffshot text".into());
            120
        })
        .drag("Callout", (0.06, 0.42), (0.30, 0.58), 12)
        .step(move |_| {
            set(k.text.local(), "A callout with a tail".into());
            set(k.fill2.local(), "#FF8E24AA".into());
            set(k.underline.local(), true);
            set(k.v_align.local(), "Middle".into());
            120
        })
        .click("Step", (0.40, 0.45))
        .click("Step", (0.47, 0.45))
        .click("Step", (0.54, 0.45))
        .drag("Pen", (0.62, 0.40), (0.90, 0.55), 30)
        .drag("Highlight", (0.60, 0.62), (0.90, 0.70), 12)
        .drag("Blur", (0.06, 0.68), (0.26, 0.90), 12)
        .drag("Magnify", (0.32, 0.66), (0.46, 0.88), 12)
        .click("Stamp", (0.52, 0.78))
        .drag("Line", (0.60, 0.80), (0.90, 0.92), 12)
        .step(move |_| {
            set(k.shadow.local(), true);
            set(k.shadow_distance.local(), 10.0);
            set(k.end_cap.local(), "Diamond".into());
            120
        })
        .step(move |_| {
            run("tool:Shape");
            set(k.variant.local(), "Polygon".into());
            120
        })
        .step(|t| {
            for (px, py) in [(0.92, 0.30), (0.98, 0.40), (0.90, 0.48)] {
                canvas_feed(POINTER_PRESSED, t.w * px, t.h * py);
                canvas_feed(POINTER_RELEASED, t.w * px, t.h * py);
            }
            run("finish");
            120
        })
        .log(move |_| format!("polygon: selection={} {}", k.selection.get_untracked(), k.document_info.get_untracked()))
        .step(move |_| {
            set(k.variant.local(), "Rectangle".into());
            0
        })
        .shot("ui-1-annotated.png")
        .step(|_| {
            call(|m| m.cycle_theme());
            300
        })
        .log(move |_| format!("theme: {}", k.theme.get_untracked()))
        .shot("ui-1b-light.png")
        .step(|_| {
            call(|m| m.cycle_theme());
            call(|m| m.cycle_theme());
            300
        })
        .log(move |_| format!("theme back: {}", k.theme.get_untracked()))
        // Select, move and restyle the first arrow; undo and redo.
        .drag("Select", (0.19, 0.21), (0.24, 0.26), 12)
        .step(move |_| {
            set(k.stroke_width.local(), 14.0);
            120
        })
        .step(|_| {
            call(|m| m.undo());
            call(|m| m.redo());
            120
        })
        .log(move |_| format!("after edits: {}; title {}", k.document_info.get_untracked(), k.title.get_untracked()))
        .step(|t| {
            run(format!("export-to:{}", t.path("ui-export.png").display()));
            run(format!("export-to:{}", t.path("ui-export.pdf").display()));
            run("deselect");
            120
        })
        .step(|t| {
            // A drag from the canvas's corner outwards (past the document).
            run("tool:Select");
            let (w, h) = (t.w, t.h);
            canvas_feed(POINTER_PRESSED, w, h);
            for i in 1..=12 {
                let f = f64::from(i) / 12.0;
                canvas_feed(POINTER_MOVED, w + 120.0 * f, h + 60.0 * f);
            }
            canvas_feed(POINTER_RELEASED, w + 120.0, h + 60.0);
            120
        })
        .log(move |_| format!("canvas drag: {}", k.document_info.get_untracked()))
        .step(|_| {
            call(|m| m.undo());
            240
        })
        .step(|_| {
            run("effect:Border");
            300
        })
        .step(|_| {
            run("effect:Shadow");
            300
        })
        .shot("ui-2-effects.png")
        .log(move |_| format!("after effects: {}", k.document_info.get_untracked()))
        .drag("Crop", (0.1, 0.1), (0.6, 0.6), 12)
        .shot("ui-3-cropped.png")
        .log(move |_| format!("after crop: {}", k.document_info.get_untracked()))
        .log(move |_| format!("status: {}", k.status.get_untracked()));

    if let Some(fresh) = image.clone() {
        image_tools(&mut s, fresh);
    }
    if let Some(video) = env("JIFFSHOT_UITEST_VIDEO") {
        video_steps(&mut s, video);
    }
    library_steps(&mut s);
    if let Some(drop) = image {
        windows_steps(&mut s, drop);
    }
    s
}

#[cfg(windows)]
fn taskbar_script() -> Script {
    let phase = env("JIFFSHOT_UITEST_TASKBAR").expect("the taskbar test phase is set");
    let restart = match phase.as_str() {
        "initial" | "lazy" => false,
        "restart" => true,
        _ => panic!("JIFFSHOT_UITEST_TASKBAR must be initial, lazy, or restart"),
    };
    assert!(env("JIFFSHOT_UITEST_IDLE").is_some(), "the taskbar test requires lazy Capture window creation");

    let mut script = Script(VecDeque::new());
    if phase == "lazy" {
        script.wait(800).step(|_| {
            assert_eq!(crate::app::with(|app| app.settings.separate_taskbar_windows), Some(false));
            assert!(crate::capture_window::window().is_none(), "Capture must start unmounted");
            run("prefs:editor");
            500
        });
        script.step(|_| {
            change_taskbar_preference(false, true);
            assert!(crate::capture_window::window().is_none(), "changing Preferences must not mount Capture");
            crate::app::act(|app| app.show_capture_window()).expect("show Capture");
            700
        });
        script.step(|test| {
            assert_taskbar_windows(true);
            test.line("an enabled preference was applied when Capture was first created");
            0
        });
        return script;
    }
    script.wait(800).step(move |test| {
        assert_eq!(
            crate::app::with(|app| app.settings.separate_taskbar_windows),
            Some(restart),
            "unexpected taskbar preference at startup",
        );
        assert!(crate::capture_window::window().is_none(), "Capture must start unmounted");
        crate::app::act(|app| app.show_capture_window()).expect("show Capture");
        test.line(if restart { "reopened with separate taskbar windows" } else { "opened with the default taskbar grouping" });
        700
    });
    script.step(move |test| {
        assert_taskbar_windows(restart);
        test.note = taskbar_capture_handle().to_string();
        run("prefs:editor");
        500
    });
    script.step(move |test| {
        change_taskbar_preference(restart, !restart);
        assert_taskbar_windows(!restart);
        assert_eq!(taskbar_capture_handle().to_string(), test.note, "changing the preference replaced the Capture window");
        run("prefs:editor");
        500
    });
    if !restart {
        script.step(|test| {
            change_taskbar_preference(true, false);
            assert_taskbar_windows(false);
            assert_eq!(taskbar_capture_handle().to_string(), test.note, "restoring grouping replaced the Capture window");
            run("prefs:editor");
            500
        });
        script.step(|test| {
            change_taskbar_preference(false, true);
            assert_taskbar_windows(true);
            test.line("default grouping and live preference changes were saved");
            0
        });
    } else {
        script.step(|test| {
            assert_taskbar_preference(false);
            test.line("the saved preference survived restart and was turned off live");
            0
        });
    }
    script
}

#[cfg(windows)]
fn taskbar_capture_handle() -> isize {
    let scope = super::scope().expect("the application scope is unavailable");
    let capture = crate::capture_window::window().expect("Capture is unavailable");
    assert!(capture.is_visible().expect("read Capture visibility"), "Capture is not visible");
    scope.platform_handle(&capture).expect("the Capture window has no native handle")
}

#[cfg(windows)]
fn assert_taskbar_windows(separate: bool) {
    fn identity(hwnd: isize) -> Option<String> {
        use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
        use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};

        // SAFETY: hwnd belongs to a live window on this UI thread.
        let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(windows::Win32::Foundation::HWND(hwnd as _)) }
            .expect("read the window property store");
        // SAFETY: the property key and store are valid.
        let value = unsafe { store.GetValue(&PKEY_AppUserModel_ID) }.expect("read the taskbar identity");
        (!value.is_empty()).then(|| windows::core::BSTR::try_from(&value).expect("read the taskbar identity string").to_string())
    }

    let scope = super::scope().expect("the application scope is unavailable");
    let editor = scope.main_window().expect("the editor is unavailable");
    assert!(editor.is_visible().expect("read editor visibility"), "the editor is not visible");
    let editor = scope.platform_handle(&editor).expect("the editor has no native handle");
    assert_eq!(identity(editor), None, "the editor's taskbar identity changed");
    assert_eq!(
        identity(taskbar_capture_handle()).as_deref(),
        separate.then_some("Devolutions.Jiffshot.Capture"),
        "Capture has the wrong taskbar identity",
    );
    assert_eq!(crate::settings::Settings::load().separate_taskbar_windows, separate, "the preference was not saved");
}

#[cfg(windows)]
fn taskbar_preference_rows(expected: bool) -> Vec<super::capture_view::parts::Row> {
    use super::capture_view::parts;
    use serde_json::Value;

    assert!(super::prefs_window::showing_for_selftest(), "Preferences did not open");
    let encoded = sink().prefs.get_untracked();
    let dialog: Value = serde_json::from_str(parts::payload(&encoded).expect("Preferences payload")).expect("Preferences JSON");
    let rows = dialog["tabs"].as_array().expect("Preferences tabs")
        .iter().find(|tab| tab["id"] == "editor").expect("Editor preferences")["rows"].clone();
    assert_eq!(rows[4]["label"], "Export as", "the existing Export setting moved");
    assert_eq!(rows[5]["label"], crate::prefs::TASKBAR_OPTION);
    assert_eq!(rows[5]["value"], expected, "Preferences did not reflect the saved taskbar setting");
    serde_json::from_value(rows).expect("Editor preference rows")
}

#[cfg(windows)]
fn assert_taskbar_preference(expected: bool) {
    let _ = taskbar_preference_rows(expected);
}

#[cfg(windows)]
fn change_taskbar_preference(expected: bool, separate: bool) {
    use super::capture_view::parts::{self, Form, Input, Subscriptions};
    use rustolonia::{NodeRef, Window};
    use serde_json::json;

    let rows = taskbar_preference_rows(expected);
    let scope = super::scope().expect("the application scope is unavailable");
    let mut inputs = Vec::new();
    let owner = NodeRef::<Window>::new();
    let subscriptions = Subscriptions::default();
    let _controls: Vec<_> = rows.iter().map(|row| {
        parts::row(&scope, Form::Prefs, row, owner, &mut inputs, &subscriptions).expect("build an Editor preference")
    }).collect();
    let Some(Input::Switch(toggle)) = inputs.get(5) else {
        panic!("the taskbar preference must be a toggle switch");
    };
    assert_eq!(toggle.is_checked().expect("read the taskbar toggle"), Some(expected));
    toggle.set_checked(Some(separate)).expect("change the taskbar toggle");
    let values = super::prefs_window::editor_values(&inputs).expect("read Editor preferences");
    assert_eq!(values[5], separate, "the taskbar toggle did not submit its new state");
    run(format!("prefs-apply:{}", json!({"editor": values})));
}

fn new_from_clipboard_script() -> Script {
    use jiffshot_capture::clipboard::Pasted;
    use jiffshot_doc::{Document, Rgba};

    fn image() -> Pasted {
        Pasted::Image {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 128, 0, 0, 255, 255],
        }
    }

    fn assert_original() {
        crate::canvas::with_editor(|editor| {
            assert_eq!(editor.document().size(), (8, 4));
            assert!(editor.is_modified(), "the original edits must remain unsaved");
        }).expect("read the original editor document");
    }

    let mut script = Script(VecDeque::new());
    script.wait(800)
        .step(|test| {
            empty_scratch_library(test);
            crate::app::act(|app| {
                app.load(Document::blank(7, 3, Rgba::WHITE), None, None);
                app.resize_to(8, 4);
                app.new_from_clipboard_data(Err(std::io::Error::other("fixture read failure")));
            }).expect("create the original document");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("New from clipboard failed: fixture read failure"));
            assert_original();
            crate::app::act(|app| app.new_from_clipboard_data(Ok(None))).unwrap();
            test.line("new from clipboard: read failure preserves the current document");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("The clipboard has no image"));
            assert_original();
            crate::app::act(|app| app.new_from_clipboard_data(Ok(Some(Pasted::Text("text".into()))))).unwrap();
            test.line("new from clipboard: empty clipboard preserves the current document");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("The clipboard has no image"));
            assert_original();
            crate::app::act(|app| app.new_from_clipboard_data(Ok(Some(Pasted::Image {
                width: 2, height: 1, rgba: vec![0; 4],
            })))).unwrap();
            test.line("new from clipboard: non-image clipboard preserves the current document");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("New from clipboard failed: the image has invalid"));
            assert_original();
            crate::app::act(|app| app.new_from_clipboard_data(Ok(Some(image())))).unwrap();
            test.line("new from clipboard: invalid pixels preserve the current document");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("Save the current document"));
            assert_original();
            crate::canvas::with_editor(|editor| editor.mark_saved()).unwrap();
            crate::app::act(|app| {
                app.library_view(|view| view.expanded = true);
                app.new_from_clipboard_data(Ok(Some(image())));
            }).unwrap();
            test.line("new from clipboard: unsaved edits block replacement");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().starts_with("New image from the clipboard (2 × 1)"));
            assert!(!sink().library_expanded.get_untracked(), "the imported image must open in the editor");
            crate::canvas::with_editor(|editor| {
                assert_eq!(editor.document().size(), (2, 1));
                assert!(editor.document().objects.is_empty());
                assert_eq!(
                    jiffshot_doc::io::to_rgba_image(editor.document().background()).as_raw(),
                    &[255, 0, 0, 128, 0, 0, 255, 255],
                );
                assert!(editor.is_modified(), "the new image has not been saved");
                assert_eq!(editor.undo_label(), None, "import must not create a no-op undo step");
            }).expect("read the imported image");
            crate::app::act(|app| app.new_from_clipboard_data(Ok(Some(image())))).unwrap();
            test.line("new from clipboard: image pixels and transparency are imported as a new document");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("Save the current document"));
            crate::canvas::with_editor(|editor| {
                assert_eq!(editor.document().size(), (2, 1));
                assert!(editor.is_modified(), "the imported image must remain unsaved");
                editor.mark_saved();
            }).unwrap();
            let blocker = test.path("clipboard-autosave-blocker");
            std::fs::write(&blocker, b"file").expect("block the autosave destination");
            let missing = blocker.join("unsaved.jsd");
            crate::app::act(|app| {
                app.load(Document::blank(3, 2, Rgba::WHITE), Some(missing), None);
                app.resize_to(4, 3);
                app.new_from_clipboard_data(Ok(Some(image())));
            }).unwrap();
            test.line("new from clipboard: an unsaved imported image blocks replacement");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("Could not save edits"));
            crate::canvas::with_editor(|editor| {
                assert_eq!(editor.document().size(), (4, 3));
                assert!(editor.is_modified());
                editor.mark_saved();
            }).unwrap();
            let saved = test.path("autosaved-before-clipboard.jsd");
            crate::app::act(|app| {
                app.load(Document::blank(3, 2, Rgba::WHITE), Some(saved), None);
                app.resize_to(4, 3);
                app.new_from_clipboard_data(Ok(Some(image())));
            }).unwrap();
            test.line("new from clipboard: a failed autosave preserves the current document");
            150
        })
        .step(|test| {
            let saved = jiffshot_doc::io::open(&test.path("autosaved-before-clipboard.jsd"))
                .expect("open autosaved prior document");
            assert_eq!(saved.size(), (4, 3));
            assert_eq!(crate::canvas::with_editor(|editor| editor.document().size()), Some((2, 1)));
            assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true));
            test.line("new from clipboard: autosaves a saved document before importing");
            let path = test.path("clipboard-file.png");
            jiffshot_doc::io::export(&Document::blank(5, 2, Rgba::RED), &path)
                .expect("create an image-file clipboard fixture");
            crate::app::act(|app| app.new_from_clipboard_data(Ok(Some(Pasted::Files(vec![path]))))).unwrap();
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("Save the current document"));
            assert_eq!(crate::canvas::with_editor(|editor| editor.document().size()), Some((2, 1)));
            crate::canvas::with_editor(|editor| editor.mark_saved()).unwrap();
            crate::app::act(|app| app.new_from_clipboard_data(Ok(Some(Pasted::Files(Vec::new()))))).unwrap();
            test.line("new from clipboard: image files do not replace an unsaved document");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("The clipboard has no image"));
            assert_eq!(crate::canvas::with_editor(|editor| editor.document().size()), Some((2, 1)));
            let missing = test.path("clipboard-file-missing.png");
            crate::app::act(|app| {
                app.library_view(|view| view.expanded = true);
                app.new_from_clipboard_data(Ok(Some(Pasted::Files(vec![missing]))));
            }).unwrap();
            test.line("new from clipboard: an empty file list preserves the current document");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("Could not open"));
            assert!(sink().library_expanded.get_untracked(), "an unreadable file must leave the library view open");
            assert_eq!(crate::canvas::with_editor(|editor| editor.document().size()), Some((2, 1)));
            let path = test.path("clipboard-file.png");
            crate::app::act(|app| app.new_from_clipboard_data(Ok(Some(Pasted::Files(vec![path]))))).unwrap();
            test.line("new from clipboard: an unreadable image file preserves the current document");
            150
        })
        .step(|test| {
            assert!(sink().status.get_untracked().starts_with("Opened "));
            assert!(!sink().library_expanded.get_untracked(), "a clipboard image file must open in the editor");
            crate::canvas::with_editor(|editor| {
                assert_eq!(editor.document().size(), (5, 2));
                assert_eq!(jiffshot_doc::raster::pixel(editor.document().background(), 0, 0), Rgba::RED);
                assert!(!editor.is_modified(), "a clipboard image file already has a source");
            }).unwrap();
            test.line("new from clipboard: copied image files open in the editor");
            0
        });
    script
}

fn selection_clipboard_script() -> Script {
    use jiffshot_doc::editor::{BackgroundFill, Tool};
    use jiffshot_doc::{Document, Pt, Rgba};

    let mut s = Script(VecDeque::new());
    s.wait(800)
        .step(|test| {
            crate::app::act(|app| {
                app.load(Document::blank(80, 60, Rgba::rgb(200, 40, 20)), None, None);
                crate::canvas::with_editor(|e| e.set_tool(Tool::Select)).unwrap();
            }).unwrap();
            call(|m| m.select_all());
            crate::canvas::with_editor(|e| {
                assert_eq!(e.selection_box(), Some(jiffshot_doc::Box2::new(0.0, 0.0, 80.0, 60.0)));
                assert_eq!(e.selected_region(), Some(jiffshot_doc::IRect::new(0, 0, 80, 60)));
                assert!(!e.is_modified());
            }).unwrap();
            test.line("selection: Select All selects a screenshot without annotations");
            100
        })
        .step(|test| {
            crate::app::act(|app| {
                assert!(app.copy_with(|frame, _| {
                    assert_eq!((frame.width, frame.height), (80, 60));
                    assert_eq!(&frame.pixels[..4], &[20, 40, 200, 255]);
                    Ok(())
                }));
                app.load(Document::blank(80, 60, Rgba::rgb(200, 40, 20)), None, None);
            }).unwrap();
            crate::canvas::with_editor(|e| {
                e.set_tool(Tool::CutOut);
                assert_eq!(e.variant(Tool::CutOut), "Rectangle", "Cut Out defaults to a rectangle");
                e.background_fill = BackgroundFill::Transparent;
                let mods = jiffshot_doc::editor::Modifiers::default();
                e.pointer_down(Pt::new(10.0, 12.0), mods, 1.0);
                e.pointer_move(Pt::new(30.0, 28.0), mods);
                e.pointer_up(Pt::new(30.0, 28.0), mods);
            }).unwrap();
            test.line("selection: full-image Copy delivers pixels; Cut Out defaults to a rectangle");
            100
        })
        .step(|test| {
            crate::app::act(|app| {
                assert!(app.copy_with(|frame, _| {
                    assert_eq!((frame.width, frame.height), (20, 16), "rectangle clipboard size");
                    assert!(frame.pixels.as_chunks::<4>().0.iter().all(|p| *p == [20, 40, 200, 255]));
                    Ok(())
                }));
                app.cut_with(|_, _| Err(std::io::Error::other("fixture clipboard busy")));
            }).unwrap();
            crate::canvas::with_editor(|e| {
                assert_eq!(e.selected_ids().len(), 1, "failed copy must not delete pixels");
                assert_eq!(e.document().flatten().pixel(15, 15).unwrap().alpha(), 255);
            }).unwrap();
            test.line("selection: rectangle Copy has exact dimensions; failed Cut preserves it");
            100
        })
        .step(|test| {
            assert!(sink().status.get_untracked().contains("Copy failed: fixture clipboard busy"));
            crate::app::act(|app| {
                app.cut_with(|frame, _| {
                    assert_eq!((frame.width, frame.height), (20, 16));
                    Ok(())
                });
            }).unwrap();
            crate::canvas::with_editor(|e| {
                assert!(e.selected_ids().is_empty());
                assert_eq!(e.document().flatten().pixel(15, 15).unwrap().alpha(), 0, "cut rectangle");
                assert_eq!(e.document().flatten().pixel(5, 5).unwrap().alpha(), 255, "outside rectangle");
                assert!(e.undo(), "cut must be undoable");
                assert_eq!(e.document().flatten().pixel(15, 15).unwrap().alpha(), 255);
            }).unwrap();
            test.line("selection: Cut removes just the rectangle and Undo restores it");
            100
        })
        .step(|test| {
            crate::canvas::with_editor(|e| {
                assert!(e.redo(), "redo the cut before pasting");
            }).unwrap();
            crate::app::act(|app| {
                app.paste_from_clipboard(Ok(Some(jiffshot_capture::clipboard::Pasted::Image {
                    width: 20,
                    height: 16,
                    rgba: [200, 40, 20, 255].repeat(20 * 16),
                })));
            }).unwrap();
            crate::canvas::with_editor(|e| {
                let selected = e.selected().expect("pasted rectangle");
                let jiffshot_doc::object::Kind::Image { rect, image } = &selected.kind else {
                    panic!("paste did not create an image");
                };
                assert_eq!((rect.width(), rect.height()), (20.0, 16.0));
                let pixels = image.pixmap.as_ref().expect("pasted pixels");
                assert_eq!((pixels.width(), pixels.height()), (20, 16));
                assert_eq!(pixels.pixel(0, 0).unwrap().red(), 200);
            }).unwrap();
            test.line("selection: Paste restores a clipboard image at the rectangle's size");
            100
        })
        .step(|test| {
            use jiffshot_doc::object::{Kind, ShapeKind, Style};
            use jiffshot_doc::Box2;

            crate::app::act(|app| {
                app.load(Document::blank(80, 60, Rgba::rgb(200, 40, 20)), None, None);
            }).unwrap();
            crate::canvas::with_editor(|e| {
                e.add_object(
                    "Annotation",
                    Kind::Shape {
                        rect: Box2::new(16.0, 16.0, 24.0, 24.0),
                        shape: ShapeKind::Rectangle,
                    },
                    Style {
                        width: 0.0,
                        fill: Rgba::rgb(20, 40, 200),
                        ..Style::default()
                    },
                );
                e.set_tool(Tool::Select);
                e.background_fill = BackgroundFill::Transparent;
                e.mark_saved();
            }).unwrap();
            crate::canvas::pointer(POINTER_PRESSED, 10.0, 12.0, 0, 1.0);
            crate::canvas::pointer(POINTER_MOVED, 30.0, 28.0, 0, 1.0);
            crate::canvas::pointer(POINTER_RELEASED, 30.0, 28.0, 0, 1.0);
            crate::app::act(|app| app.sync()).unwrap();
            crate::canvas::with_editor(|e| {
                assert_eq!(e.selected_region(), Some(jiffshot_doc::IRect::new(10, 12, 20, 16)));
                assert_eq!(e.document().objects.len(), 1);
                assert_eq!(jiffshot_doc::raster::pixel(&e.document().flatten(), 20, 20), Rgba::rgb(20, 40, 200));
                assert!(!e.is_modified(), "selecting must not change the document");
            }).unwrap();
            assert_eq!(sink().selection.get_untracked(), "Image region");
            assert_eq!(sink().panel.get_untracked(), "region;fill;backfill");
            assert_eq!(sink().selection_count.get_untracked(), 1);
            test.line("selection: Select exposes a non-destructive image region and its fill controls");
            100
        })
        .step(|test| {
            crate::app::act(|app| {
                assert!(app.copy_with(|frame, _| {
                    assert_eq!((frame.width, frame.height), (20, 16));
                    assert_eq!(
                        &frame.pixels[(8 * 20 + 10) * 4..(8 * 20 + 10) * 4 + 4],
                        &[200, 40, 20, 255],
                        "the image region copy includes visible annotation pixels"
                    );
                    Ok(())
                }));
                assert!(app.copy_background_with(|frame, _| {
                    assert_eq!((frame.width, frame.height), (20, 16));
                    assert_eq!(
                        &frame.pixels[(8 * 20 + 10) * 4..(8 * 20 + 10) * 4 + 4],
                        &[20, 40, 200, 255],
                        "background-only copy excludes the visible annotation"
                    );
                    Ok(())
                }));
                app.cut_with(|_, _| panic!("overlapping-region cut must be rejected before copying"));
                app.sync();
            }).unwrap();
            crate::canvas::with_editor(|e| {
                assert_eq!(e.selected_region(), Some(jiffshot_doc::IRect::new(10, 12, 20, 16)));
                assert!(!e.is_modified(), "blocked Cut must not change the document");
                assert_eq!(e.document().objects.len(), 1);
                assert_eq!(
                    jiffshot_doc::raster::pixel(&e.document().flatten(), 20, 20),
                    Rgba::rgb(20, 40, 200)
                );
            }).unwrap();
            assert!(sink().status.get_untracked().contains("Cut blocked"));
            test.line("selection: region Copy composites annotations, background-only Copy excludes them, and overlapping Cut is blocked");
            100
        })
        .step(|test| {
            crate::app::act(|app| {
                crate::canvas::with_editor(|e| {
                    e.set_tool(Tool::Select);
                    let mods = jiffshot_doc::editor::Modifiers::default();
                    e.pointer_down(Pt::new(40.0, 30.0), mods, 1.0);
                    e.pointer_move(Pt::new(60.0, 46.0), mods);
                    e.pointer_up(Pt::new(60.0, 46.0), mods);
                }).unwrap();
                app.cut_with(|frame, _| {
                    assert_eq!((frame.width, frame.height), (20, 16));
                    Ok(())
                });
            }).unwrap();
            crate::canvas::with_editor(|e| {
                assert_eq!(e.selected_region(), None);
                assert_eq!(e.document().background().pixel(45, 35).unwrap().alpha(), 0);
                assert_eq!(e.document().objects.len(), 1, "Cut keeps the annotation editable");
                assert!(e.undo());
                assert_eq!(e.document().background().pixel(45, 35).unwrap().alpha(), 255);
                assert_eq!(e.document().objects.len(), 1);
            }).unwrap();
            test.line("selection: a non-overlapping region Cut and Undo preserve editable annotations");
            100
        })
        .step(|test| {
            use rustolonia::pixel_surface::PointerKind;

            run("tool:Select");
            crate::canvas::with_editor(|e| {
                e.select(None);
                e.mark_saved();
            }).unwrap();
            let view = super::canvas().expect("the editor canvas is unavailable");
            view.refresh();
            assert!(crate::canvas::overlay().handles.is_empty(), "Select Region must leave the image edges free");
            let start = view.selftest_view_point(0.0, 30.0).expect("the canvas view is busy");
            let end = view.selftest_view_point(20.0, 46.0).expect("the canvas view is busy");
            for (kind, point) in [
                (PointerKind::Pressed, start),
                (PointerKind::Moved, end),
                (PointerKind::Released, end),
            ] {
                assert!(view.selftest_view_pointer(kind, point.0, point.1).expect("select from the image edge"));
            }
            crate::canvas::with_editor(|e| {
                assert_eq!(e.selected_region(), Some(jiffshot_doc::IRect::new(0, 30, 20, 16)));
                assert_eq!(e.document().size(), (80, 60), "selection must not resize the canvas");
                assert!(!e.is_modified(), "selection must not edit the document");
            }).unwrap();
            test.line("selection: image-edge drag selects a region without modifiers");
            100
        })
        .step(|test| {
            use rustolonia::pixel_surface::{Modifiers, PointerKind};

            run("tool:Select");
            let view = super::canvas().expect("the editor canvas is unavailable");
            let origin = view.selftest_view_point(0.0, 0.0).expect("the canvas view is busy");
            let start = view
                .selftest_view_point(20.0, 20.0)
                .expect("the canvas view is busy");
            let end = view
                .selftest_view_point(55.0, 45.0)
                .expect("the canvas view is busy");
            let alt = Modifiers(rustolonia::KeyModifiers::ALT.bits());
            for (kind, point) in [
                (PointerKind::Pressed, start),
                (PointerKind::Moved, end),
                (PointerKind::Released, end),
            ] {
                assert!(view
                    .selftest_view_pointer_with_modifiers(kind, point.0, point.1, alt)
                    .expect("Alt-drag the canvas"));
            }
            assert_eq!(
                view.selftest_view_point(0.0, 0.0),
                Some(origin),
                "Alt-Select must not pan"
            );
            crate::canvas::with_editor(|e| {
                assert_eq!(e.selected_region(), Some(jiffshot_doc::IRect::new(20, 20, 35, 25)));
                assert_eq!(e.document().objects.len(), 1);
            }).unwrap();
            test.line("selection: Alt-drag over an annotation selects a region without panning");
            100
        })
        .step(|test| {
            run("tool:Select");
            canvas_feed(POINTER_PRESSED, 10.0, 12.0);
            canvas_feed(POINTER_MOVED, 30.0, 28.0);
            canvas_feed(POINTER_RELEASED, 30.0, 28.0);
            crate::canvas::with_editor(|e| {
                assert_eq!(e.selected_region(), Some(jiffshot_doc::IRect::new(10, 12, 20, 16)));
            }).unwrap();

            run("tool:Arrow");
            canvas_feed(POINTER_PRESSED, 20.0, 20.0);
            canvas_feed(POINTER_MOVED, 65.0, 40.0);
            canvas_feed(POINTER_RELEASED, 65.0, 40.0);
            crate::canvas::with_editor(|e| {
                assert_eq!(e.selected_region(), None);
                assert_eq!(e.document().objects.len(), 2);
                assert!(matches!(e.selected().map(|o| &o.kind),
                    Some(jiffshot_doc::object::Kind::Line { a, b, .. })
                        if *a == Pt::new(20.0, 20.0) && *b == Pt::new(65.0, 40.0)));
            }).unwrap();

            run("tool:Select");
            canvas_feed(POINTER_PRESSED, 42.5, 30.0);
            canvas_feed(POINTER_RELEASED, 42.5, 30.0);
            crate::canvas::with_editor(|e| {
                assert!(e.selected_ids().is_empty(), "Select must not pick the existing arrow");
                assert_eq!(e.selected_region(), None, "a click does not create an image region");
            }).unwrap();
            run("tool:Arrow");
            canvas_feed(POINTER_PRESSED, 42.5, 30.0);
            canvas_feed(POINTER_MOVED, 60.0, 52.0);
            canvas_feed(POINTER_RELEASED, 60.0, 52.0);
            crate::canvas::with_editor(|e| {
                assert_eq!(e.document().objects.len(), 3);
                assert!(matches!(e.selected().map(|o| &o.kind),
                    Some(jiffshot_doc::object::Kind::Line { a, b, .. })
                        if *a == Pt::new(42.5, 30.0) && *b == Pt::new(60.0, 52.0)));
                assert!(matches!(&e.document().objects[1].kind,
                    jiffshot_doc::object::Kind::Line { a, b, .. }
                        if *a == Pt::new(20.0, 20.0) && *b == Pt::new(65.0, 40.0)));
            }).unwrap();
            test.line("selection: Select-to-Arrow switches draw over annotations and existing arrows");
            0
        })
        .step(|test| {
            use jiffshot_doc::object::{Kind, ShapeKind, Style};
            use jiffshot_doc::Box2;
            use jiffshot_capture::clipboard::Pasted;

            crate::app::act(|app| {
                app.load(Document::blank(80, 60, Rgba::WHITE), None, None);
                let mut copied_image = None;
                crate::canvas::with_editor(|e| {
                    let first = e.add_object(
                        "First",
                        Kind::Shape {
                            rect: Box2::new(10.0, 10.0, 20.0, 20.0),
                            shape: ShapeKind::Rectangle,
                        },
                        Style {
                            width: 0.0,
                            fill: Rgba::RED,
                            ..Style::default()
                        },
                    );
                    let second = e.add_object(
                        "Second",
                        Kind::Shape {
                            rect: Box2::new(30.0, 10.0, 40.0, 20.0),
                            shape: ShapeKind::Ellipse,
                        },
                        Style {
                            width: 0.0,
                            fill: Rgba::rgb(20, 40, 200),
                            ..Style::default()
                        },
                    );
                    e.set_tool(Tool::Move);
                    e.set_selection(vec![first, second]);
                    assert_eq!(e.selected_ids(), vec![first, second]);
                }).unwrap();
                assert!(app.copy_with(|frame, _| {
                    let rgba = frame
                        .pixels
                        .chunks_exact(4)
                        .flat_map(|pixel| [
                            pixel[2],
                            pixel[1],
                            pixel[0],
                            if frame.alpha { pixel[3] } else { 255 },
                        ])
                        .collect();
                    copied_image = Some((frame.width, frame.height, rgba));
                    Ok(())
                }));
                let (width, height, rgba) = copied_image.expect("annotation clipboard image");
                app.paste_from_clipboard(Ok(Some(Pasted::Image { width, height, rgba })));

                crate::canvas::with_editor(|e| {
                    assert_eq!(e.document().objects.len(), 4);
                    let pasted_ids = e.selected_ids();
                    assert_eq!(pasted_ids.len(), 2, "paste selects every copied annotation");
                    assert_eq!(
                        e.selected().and_then(|object| object.rect()),
                        Some(Box2::new(26.0, 26.0, 36.0, 36.0))
                    );
                    let pasted = e.selected_objects();
                    assert_eq!(pasted.len(), 2);
                    assert_eq!(pasted[0].rect(), Some(Box2::new(26.0, 26.0, 36.0, 36.0)));
                    assert_eq!(pasted[1].rect(), Some(Box2::new(46.0, 26.0, 56.0, 36.0)));
                    assert!(matches!(&pasted[0].kind, Kind::Shape { shape: ShapeKind::Rectangle, .. }));
                    assert!(matches!(&pasted[1].kind, Kind::Shape { shape: ShapeKind::Ellipse, .. }));
                    assert_eq!(e.undo_label(), Some("Paste"));
                    assert!(e.undo(), "one undo removes the complete pasted annotation group");
                    assert_eq!(e.document().objects.len(), 2);
                    assert!(pasted_ids.iter().all(|id| e.document().get(*id).is_none()));
                }).unwrap();
                app.sync();
            }).unwrap();
            assert!(sink().status.get_untracked().contains("Pasted 2 annotation"));
            test.line("selection: all selected annotations paste ahead of matching system-image contents and undo together");
            100
        })
        .step(|test| {
            use jiffshot_capture::clipboard::Pasted;
            use jiffshot_doc::object::Kind;

            crate::app::act(|app| {
                app.paste_from_clipboard(Ok(Some(Pasted::Image {
                    width: 2,
                    height: 1,
                    rgba: vec![30, 200, 80, 255, 90, 40, 220, 255],
                })));
            }).unwrap();
            crate::canvas::with_editor(|e| {
                assert_eq!(e.document().objects.len(), 3);
                assert!(matches!(e.selected().map(|object| &object.kind),
                    Some(Kind::Image { image, .. })
                        if image.pixmap.as_ref().is_some_and(|pixels| {
                            pixels.width() == 2 && pixels.height() == 1
                        })));
            }).unwrap();
            test.line("selection: a different system image takes precedence over stale copied annotations");
            100
        })
        .step(|test| {
            use jiffshot_capture::clipboard::Pasted;
            use jiffshot_doc::object::Kind;

            crate::app::act(|app| {
                for empty_clipboard in [false, true] {
                    let before = crate::canvas::with_editor(|e| {
                        let ids = e.document().objects.iter().take(2).map(|object| object.id).collect();
                        e.set_tool(Tool::Move);
                        e.set_selection(ids);
                        e.document().objects.len()
                    }).unwrap();
                    let mut copied_image = None;
                    assert!(app.copy_with(|frame, _| {
                        let rgba = frame.pixels.chunks_exact(4).flat_map(|pixel| [
                            pixel[2], pixel[1], pixel[0],
                            if frame.alpha { pixel[3] } else { 255 },
                        ]).collect();
                        copied_image = Some(Pasted::Image { width: frame.width, height: frame.height, rgba });
                        Ok(())
                    }));
                    if empty_clipboard {
                        app.paste_from_clipboard(Ok(None));
                    } else {
                        app.paste_from_clipboard(Err(std::io::Error::other("fixture read failure")));
                    }
                    app.sync();
                    let status = sink().status.get_untracked();
                    if empty_clipboard {
                        assert_eq!(status, "Nothing to paste");
                    } else {
                        assert!(status.contains("Paste failed: fixture read failure"), "{status}");
                    }
                    assert_eq!(crate::canvas::with_editor(|e| e.document().objects.len()), Some(before));
                    app.paste_from_clipboard(Ok(Some(copied_image.expect("copied annotation image"))));
                    crate::canvas::with_editor(|e| {
                        assert_eq!(e.document().objects.len(), before + 1);
                        assert!(matches!(e.selected().map(|object| &object.kind), Some(Kind::Image { .. })),
                            "a later image must not revive stale editable annotations");
                    }).unwrap();
                }
            }).unwrap();
            test.line("selection: empty and failed clipboard reads clear stale editable annotations");
            0
        });
    s
}

#[cfg(target_os = "macos")]
fn native_menu_script() -> Script {
    use objc2_app_kit::NSEventModifierFlags;
    let widget_item = Rc::new(RefCell::new(None::<objc2::rc::Retained<objc2_app_kit::NSMenuItem>>));
    let save_widget_item = widget_item.clone();
    let check_widget_item = widget_item.clone();
    let mut script = Script(VecDeque::new());
    script.wait(500).step(|_| {
        let handle = super::main_window_handle().expect("the editor is unavailable");
        crate::mac_window::activate(handle).expect("activate native menu fixture");
        500
    }).step(|test| {
        let scope = super::scope().expect("the editor scope is unavailable");
        assert!(scope.is_native_menu_exported(&scope.main_window().expect("the editor is unavailable")).expect("query native menu export"));
        for title in ["File", "Edit", "Image", "Share", "Tools", "View", "Video", "Help"] {
            platform::native_menu_item(&[title]).expect("the editor menu was not exported");
        }
        for path in [
            &["Jiffshot", "About Jiffshot"][..],
            &["Jiffshot", "Settings…"],
            &["Jiffshot", "Quit"],
            &["Image", "Canvas color", "Transparent"],
            &["Image", "Effects"],
        ] {
            platform::native_menu_item(path).expect("native submenu is missing");
        }
        assert!(platform::native_menu_item(&["Jiffshot", "About Avalonia"]).is_err());
        assert!(platform::native_menu_item(&["File", "Exit"]).is_err());
        assert!(platform::native_menu_item(&["Edit", "Preferences…"]).is_err());
        for (path, key, modifiers) in [
            (&["File", "Open…"][..], "o", NSEventModifierFlags::Command),
            (&["Edit", "Redo"][..], "z", NSEventModifierFlags::Command | NSEventModifierFlags::Shift),
            (&["Jiffshot", "Settings…"][..], ",", NSEventModifierFlags::Command),
        ] {
            let (_, item) = platform::native_menu_item(path).expect("shortcut menu item is missing");
            assert_eq!(item.keyEquivalent().to_string(), key);
            assert_eq!(item.keyEquivalentModifierMask(), modifiers);
        }
        test.note = sink().show_side_bar.get_untracked().to_string();
        platform::click_native_menu(&["View", "Side bar"]).expect("click native check item");
        test.line("native menu: exported editor menus, application items, and Command shortcuts");
        200
    }).step(|test| {
        let original: bool = test.note.parse().expect("saved side bar state");
        assert_eq!(sink().show_side_bar.get_untracked(), !original, "native click must run once");
        let (_, item) = platform::native_menu_item(&["View", "Side bar"]).expect("native side bar item");
        assert_eq!(item.state() != 0, !original, "native checkmark must follow its signal");
        sink().show_side_bar.set(original);
        sink().undo_enabled.set(false);
        200
    }).step(|_| {
        assert!(!platform::native_menu_item(&["Edit", "Undo"]).expect("native Undo item").1.isEnabled());
        sink().undo_enabled.set(true);
        sink().shares.set(vec!["Native menu fixture".into()]);
        sink().recent_files.set(vec!["file:///tmp/native_menu_fixture.png".into()]);
        200
    }).step(|test| {
        assert!(platform::native_menu_item(&["Edit", "Undo"]).expect("native Undo item").1.isEnabled());
        platform::native_menu_item(&["Share", "Native menu fixture"]).expect("dynamic share destination");
        platform::native_menu_item(&["File", "Open recent", "native_menu_fixture.png"]).expect("dynamic recent file");
        let grid = super::canvas().expect("the canvas is unavailable").show_pixel_grid();
        test.note = grid.to_string();
        platform::press_native_key("g", 5, objc2_core_graphics::CGEventFlags::MaskCommand).expect("send Command+G to the fixture");
        200
    }).step(|test| {
        let original: bool = test.note.parse().expect("saved pixel grid state");
        assert_eq!(super::canvas().expect("the canvas is unavailable").show_pixel_grid(), !original, "native shortcut must run once");
        let (_, item) = platform::native_menu_item(&["View", "Pixel grid"]).expect("native pixel grid item");
        assert_eq!(item.state() != 0, !original);
        platform::click_native_menu(&["View", "Pixel grid"]).expect("restore pixel grid");
        sink().shares.set(Vec::new());
        sink().recent_files.set(Vec::new());
        200
    }).step(|test| {
        assert!(platform::native_menu_item(&["Share", "Native menu fixture"]).is_err());
        let (_, empty) = platform::native_menu_item(&["File", "Open recent", "(no recent files)"]).expect("empty recent files placeholder");
        assert!(!empty.isEnabled());
        test.line("native menu: click and shortcut each execute once; enabled states, checkmarks, recent files, and share destinations refresh");
        super::main_window().expect("the editor is unavailable").hide().expect("hide the editor");
        platform::click_native_menu(&["Jiffshot", "Settings…"]).expect("open Settings with the editor hidden");
        200
    }).step(|_| {
        assert!(super::prefs_window::showing_for_selftest(), "application Settings did not open");
        platform::close_named_dialog("Jiffshot Preferences").expect("close Settings");
        platform::click_native_menu(&["Jiffshot", "About Jiffshot"]).expect("open About with the editor hidden");
        200
    }).step(|test| {
        platform::close_named_dialog("About Jiffshot").expect("application About did not open");
        test.line("native menu: Settings and About work while the editor is hidden");
        crate::capture_window::show(&super::scope().expect("the editor scope is unavailable"));
        500
    }).step(|test| {
        let scope = super::scope().expect("the editor scope is unavailable");
        let window = crate::capture_window::window().expect("the Capture window is unavailable");
        crate::mac_window::activate(scope.platform_handle(&window).expect("the Capture window has no native handle")).expect("activate the Capture window");
        assert!(scope.is_native_menu_exported(&window).expect("query Capture native menu export"));
        assert_eq!(window.title().expect("Capture window title").as_deref(), Some("Jiffshot Capture"));
        assert!(!window.extend_client_area_to_decorations_hint().expect("Capture title bar mode"),
            "the Capture window must use the native macOS title bar");
        assert_eq!(super::capture_view::native_menu_layout_for_selftest().expect("Capture menu layout"), (0, 0.0),
            "the Capture window must not contain an in-window menu bar or reserve space for one");
        test.line("native menu: Capture uses the native macOS title bar without an in-window menu bar");
        for path in [&["File", "Open Jiffshot Editor"][..], &["File", "Close Window"], &["Edit", "Reset image and video options"], &["View", "Keep on Top"], &["Help", "Keyboard Shortcuts"]] {
            platform::native_menu_item(path).expect("the Capture menu was not exported");
        }
        for path in [&["File", "Exit Jiffshot"][..], &["File", "Preferences…"], &["Help", "About Jiffshot"], &["Image"]] {
            assert!(platform::native_menu_item(path).is_err(), "unexpected Capture menu item {path:?}");
        }
        platform::native_menu_item(&["View", "Show Capture Widget"]).expect("the Capture widget item");
        assert!(!capture_topmost(), "the Capture window started on top");
        platform::click_native_menu(&["View", "Keep on Top"]).expect("click Keep on Top");
        assert!(super::capture_view::native_menu_anchor_for_selftest().expect("check Capture menu anchor"),
            "native menu panels must use the top of the Capture content as their anchor");
        200
    }).step(|test| {
        assert!(capture_topmost(), "the Capture menu click did not run");
        platform::click_native_menu(&["View", "Keep on Top"]).expect("restore Keep on Top");
        assert!(!capture_topmost(), "Keep on Top did not toggle back");
        test.line("native menu: the Capture window exports its own menus and runs their picks");
        200
    }).step(move |test| {
        let (_, item) = platform::native_menu_item(&["View", "Show Capture Widget"]).expect("the Capture widget item");
        test.note = super::capture().sink.view.get_untracked();
        let mut view: serde_json::Value = serde_json::from_str(&test.note).expect("the Capture view JSON");
        let entry = capture_widget_menu_entry(&mut view);
        let checked = entry["checked"].as_bool().expect("widget checked state");
        assert_eq!(item.state() != 0, checked);
        entry["checked"] = serde_json::Value::Bool(!checked);
        entry["enabled"] = serde_json::Value::Bool(false);
        *save_widget_item.borrow_mut() = Some(item);
        super::capture().sink.view.set(view.to_string());
        200
    }).step(move |test| {
        let mut original: serde_json::Value = serde_json::from_str(&test.note).expect("saved Capture view");
        let checked = capture_widget_menu_entry(&mut original)["checked"].as_bool().expect("saved widget state");
        let (_, item) = platform::native_menu_item(&["View", "Show Capture Widget"]).expect("updated Capture widget item");
        let saved = check_widget_item.borrow();
        assert!(std::ptr::eq(&**saved.as_ref().expect("saved native item"), &*item), "Capture state update rebuilt the menu");
        assert_eq!(item.state() != 0, !checked, "Capture menu checkmark did not update");
        assert!(!item.isEnabled(), "Capture menu enabled state did not update");
        drop(saved);
        super::capture().sink.view.set(test.note.clone());
        200
    }).step(move |test| {
        let mut original: serde_json::Value = serde_json::from_str(&test.note).expect("saved Capture view");
        let entry = capture_widget_menu_entry(&mut original);
        let checked = entry["checked"].as_bool().expect("saved widget state");
        let enabled = entry["enabled"].as_bool().expect("saved widget enabled state");
        let (_, item) = platform::native_menu_item(&["View", "Show Capture Widget"]).expect("restored Capture widget item");
        let saved = widget_item.borrow();
        assert!(std::ptr::eq(&**saved.as_ref().expect("saved native item"), &*item), "restoring Capture state rebuilt the menu");
        assert_eq!(item.state() != 0, checked);
        assert_eq!(item.isEnabled(), enabled);
        test.line("native menu: Capture checkmarks and enabled states update without rebuilding the menu");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn capture_widget_menu_entry(view: &mut serde_json::Value) -> &mut serde_json::Value {
    view["menus"].as_array_mut().expect("Capture menus").iter_mut()
        .find(|menu| menu["label"] == "View").expect("Capture View menu")["items"]
        .as_array_mut().expect("Capture View items").iter_mut()
        .find(|item| item["id"] == "widget").expect("Capture widget menu item")
}

#[cfg(target_os = "macos")]
fn capture_topmost() -> bool {
    let scope = super::scope().expect("the editor scope is unavailable");
    let window = crate::capture_window::window().expect("the Capture window is unavailable");
    let handle = scope.platform_handle(&window).expect("the Capture window has no native handle");
    crate::mac_window::window(handle).expect("the Capture NSWindow").level() > 0
}

#[cfg(target_os = "macos")]
fn application_name_script() -> Script {
    let mut script = Script(VecDeque::new());
    script.wait(500).step(|test| {
        let handle = super::main_window_handle().expect("the editor window is unavailable");
        crate::mac_window::activate(handle).expect("activate the editor");
        test.application_name_check = Some((handle, Instant::now() + Duration::from_secs(10)));
        0
    }).step(|test| {
        test.line("application name: Jiffshot in the menu bar and running application");
        crate::capture_window::show(&super::scope().expect("the editor scope is unavailable"));
        500
    }).step(|test| {
        let scope = super::scope().expect("the editor scope is unavailable");
        let window = crate::capture_window::window().expect("the Capture window is unavailable");
        let handle = scope.platform_handle(&window).expect("the Capture window has no native handle");
        test.application_name_check = Some((handle, Instant::now() + Duration::from_secs(10)));
        0
    }).step(|test| {
        test.line("application name: retained in the Capture window");
        let handle = super::main_window_handle().expect("the editor window is unavailable");
        crate::mac_window::activate(handle).expect("reactivate the editor");
        500
    }).step(|test| {
        let handle = super::main_window_handle().expect("the editor window is unavailable");
        test.application_name_check = Some((handle, Instant::now() + Duration::from_secs(10)));
        0
    }).step(|test| {
        test.line("application name: retained after returning to the editor");
        0
    });
    script
}

fn grab_text_script() -> Script {
    use jiffshot_capture::clipboard::{self, Pasted};

    let area = Rc::new(std::cell::Cell::new(None::<Rect>));
    let before = Rc::new(RefCell::new(None::<(u32, u32, Vec<u8>)>));
    let selected = Rc::new(std::cell::Cell::new(false));
    #[cfg(windows)]
    let session = Rc::new(std::cell::Cell::new(None::<u64>));
    let shown = Rc::new(std::cell::Cell::new(false));
    let displayed = Rc::new(RefCell::new(None::<String>));
    let clipboard_result = Rc::new(RefCell::new(None::<std::result::Result<String, String>>));
    let (send, receive) = std::sync::mpsc::channel();
    let receive = Rc::new(receive);
    let mut script = Script(VecDeque::new());

    script.wait(800).step(|test| {
        empty_scratch_library(test);
        crate::app::act(|app| {
            app.load(jiffshot_doc::Document::blank(61, 37, jiffshot_doc::Rgba::WHITE), None, None);
            for rgba in [[255, 0, 0, 255], [0, 0, 255, 255]] {
                app.paste_from_clipboard(Ok(Some(Pasted::Image { width: 1, height: 1, rgba: rgba.to_vec() })));
            }
        }).expect("prepare the edited document");
        150
    });
    script.step(|_| {
        call(|model| model.undo());
        150
    });
    let prepared_area = area.clone();
    let original = before.clone();
    script.step(move |test| {
        crate::canvas::with_editor(|editor| {
            assert_eq!(editor.document().objects.len(), 1, "the document must have an undo and a redo");
            let frame = crate::winutil::frame_from_pixmap(&editor.document().flatten());
            *original.borrow_mut() = Some((frame.width, frame.height, frame.pixels));
        }).expect("read the edited document");
        #[cfg(target_os = "macos")]
        let (_, number) = platform::start_control_capture_fixture().expect("show the screen text fixture");
        #[cfg(target_os = "macos")]
        let rect = window_rect(number as isize);
        #[cfg(windows)]
        let rect = {
            let bounds = env("JIFFSHOT_UITEST_GRAB_TEXT_FIXTURE").expect("the fixture bounds are missing");
            let values = bounds.split(',').map(|value| value.parse::<i32>().expect("invalid fixture bounds")).collect::<Vec<_>>();
            let [x, y, width, height] = values.as_slice() else { panic!("expected four fixture bounds: {bounds}") };
            let rect = Rect::new(*x, *y, *width, *height);
            assert_eq!(rect.intersect(jiffshot_capture::screen::virtual_screen()), Some(rect), "the fixture is outside the desktop");
            rect
        };
        assert!(rect.width > 4 && rect.height > 4, "the text fixture has invalid bounds: {rect:?}");
        #[cfg(windows)]
        {
            let height = rect.height.checked_add(120).expect("the fixture height overflowed");
            let full = Rect::new(rect.x, rect.y, rect.width, height);
            assert_eq!(full.intersect(jiffshot_capture::screen::virtual_screen()), Some(full), "the full fixture is outside the desktop");
            let frame = jiffshot_capture::screen::grab(full).expect("capture the full text fixture");
            let text = jiffshot_capture::ocr::recognize(frame.width, frame.height, &frame.pixels)
                .expect("recognize the full text fixture")
                .into_iter().map(|line| line.text).collect::<Vec<_>>().join(" ").to_ascii_lowercase();
            assert!(text.contains("jiffshot") && text.contains("fixture") && text.contains("outside"),
                "the full screen fixture did not contain both labels: {text:?}");
            test.line("grab text: both fixture labels were visible to native OCR");
        }
        prepared_area.set(Some(rect));
        test.line("grab text: displayed the screen fixture");
        500
    });
    script.step(|test| {
        run("widget:text");
        test.line("grab text: requested a live-screen selection from the widget");
        100
    });
    for _ in 0..150 {
        #[cfg(target_os = "macos")]
        let area = area.clone();
        let selected = selected.clone();
        #[cfg(windows)]
        let session = session.clone();
        script.step(move |_test| {
            if selected.get() {
                return 0;
            }
            #[cfg(target_os = "macos")]
            {
                let Some(id) = super::overlay::session_for_selftest() else { return 100 };
                if !api::pending(id) {
                    return 100;
                }
                let rect = area.get().expect("the fixture bounds are unavailable");
                let (left, top) = (f64::from(rect.x + 2), f64::from(rect.y + 2));
                let (right, bottom) = (f64::from(rect.right() - 2), f64::from(rect.bottom() - 2));
                api::input(id, api::PRESS, left, top, 0, 0);
                api::input(id, api::MOVE, right, bottom, 0, 0);
                assert!(api::input(id, api::RELEASE, right, bottom, 0, 0).has(api::FLAG_DONE), "the selection did not finish");
                selected.set(true);
                0
            }
            #[cfg(windows)]
            {
                let id = match session.get() {
                    Some(id) => id,
                    None => {
                        let Some(id) = super::overlay::session_for_selftest() else { return 100 };
                        if !api::pending(id) {
                            return 100;
                        }
                        session.set(Some(id));
                        std::fs::write(_test.path("grab-text-ready"), id.to_string()).expect("publish overlay readiness");
                        return 100;
                    }
                };
                if api::pending(id) {
                    100
                } else {
                    selected.set(true);
                    0
                }
            }
        });
    }
    let selection = selected.clone();
    script.step(move |test| {
        assert!(selection.get(), "the selection overlay did not open: {}", sink().toast.get_untracked());
        test.line("grab text: selected the visible fixture in the real overlay");
        100
    });
    for _ in 0..300 {
        let shown = shown.clone();
        script.step(move |_| {
            if shown.get() {
                return 0;
            }
            if let Some((window, _)) = super::extras::grab_text_for_selftest() {
                if window.is_visible().expect("inspect the result window") {
                    shown.set(true);
                    return 0;
                }
            }
            100
        });
    }
    let result_shown = shown.clone();
    let result_text = displayed.clone();
    script.step(move |test| {
        assert!(result_shown.get(), "the Grab Text result window did not appear: {}", sink().toast.get_untracked());
        let (window, text) = super::extras::grab_text_for_selftest().expect("the result window is unavailable");
        assert!(window.is_visible().expect("inspect the result window"));
        let text = text.text().expect("read the result window").expect("the result has no text");
        let recognized = text.to_ascii_lowercase();
        assert!(recognized.contains("jiffshot") && recognized.contains("fixture"), "the screen text was not recognized: {text:?}");
        #[cfg(windows)]
        assert!(!recognized.contains("outside"), "OCR included text outside the selection: {text:?}");
        *result_text.borrow_mut() = Some(text);
        jiffshot_workflow::on_capture_thread(move || {
            let read = || match clipboard::read(0) {
                Ok(Some(Pasted::Text(text))) => Ok(text),
                Ok(_) => Err("Grab Text did not copy text to the clipboard".to_owned()),
                Err(error) => Err(format!("could not read the clipboard: {error}")),
            };
            #[cfg(target_os = "macos")]
            let result = objc2::rc::autoreleasepool(|_| read());
            #[cfg(windows)]
            let result = read();
            if send.send(result).is_err() {
                eprintln!("ui self-test: the Grab Text clipboard check stopped waiting");
            }
        });
        test.line("grab text: the native result window displays the recognized screen text");
        100
    });
    for _ in 0..100 {
        let receive = receive.clone();
        let result = clipboard_result.clone();
        script.step(move |_| {
            if result.borrow().is_some() {
                return 0;
            }
            match receive.try_recv() {
                Ok(value) => {
                    *result.borrow_mut() = Some(value);
                    0
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => 100,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => panic!("the clipboard check stopped unexpectedly"),
            }
        });
    }
    let copied = clipboard_result.clone();
    let result_text = displayed.clone();
    let original = before.clone();
    script.step(move |test| {
        let copied = copied.borrow_mut().take().expect("the clipboard check timed out").expect("read the copied text");
        assert_eq!(Some(&copied), result_text.borrow().as_ref(), "the result and copied text differ");
        crate::canvas::with_editor(|editor| {
            let frame = crate::winutil::frame_from_pixmap(&editor.document().flatten());
            assert_eq!(Some(&(frame.width, frame.height, frame.pixels)), original.borrow().as_ref(), "Grab Text changed the editor image");
            assert_eq!(editor.document().objects.len(), 1, "Grab Text changed the annotations");
        }).expect("read the edited document");
        empty_scratch_library(test);
        call(|model| model.undo());
        test.line("grab text: copied text without changing or saving the editor image");
        150
    });
    script.step(|_| {
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(0), "Grab Text lost undo history");
        call(|model| model.redo());
        150
    });
    script.step(|_| {
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(1), "Grab Text changed the first redo");
        call(|model| model.redo());
        150
    });
    script.step(|test| {
        assert_eq!(crate::canvas::with_editor(|editor| editor.document().objects.len()), Some(2), "Grab Text lost redo history");
        // Discard the unsaved fixture only after verifying its history.
        crate::canvas::with_editor(|editor| {
            editor.load(jiffshot_doc::Document::blank(61, 37, jiffshot_doc::Rgba::WHITE));
        }).expect("discard the self-test document");
        empty_scratch_library(test);
        #[cfg(target_os = "macos")]
        platform::close_recording_shutdown_fixture();
        test.line("grab text: editor undo and redo history remained intact");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn capture_visibility_pixel_steps(script: &mut Script) {
    use rustolonia::{Color, Window};
    let marker = Rc::new(RefCell::new(None::<Window>));
    let shown = marker.clone();
    script.step(move |_| {
        let scope = super::scope().unwrap();
        let window = Window::el().title("Screenshot visibility marker")
            .width(240.0).height(160.0).background(Color::rgb(255, 0, 255))
            .build(&scope).expect("build the screenshot marker");
        scope.mount(window.clone()).expect("show the screenshot marker");
        *shown.borrow_mut() = Some(window);
        500
    });
    let shown = marker.clone();
    let (send, receive) = std::sync::mpsc::channel();
    script.step(move |test| {
        let scope = super::scope().unwrap();
        let window = shown.borrow().clone().unwrap();
        let handle = scope.platform_handle(&window).unwrap();
        let number = crate::mac_window::number(handle).unwrap() as isize;
        let (x, y) = window_rect(number).center();
        let baseline = probe(x, y, number);
        let color = u32::from_str_radix(&baseline[1..7], 16).expect("read the marker pixel");
        assert!(((color >> 16) & 255) >= 180 && ((color >> 8) & 255) <= 40
            && (color & 255) >= 180 && baseline.ends_with("hits: yes"),
            "the screenshot marker is not visibly magenta: {baseline}");
        test.line(format!("capture visibility baseline: {baseline}"));
        std::thread::spawn(move || {
            let result = (|| -> std::io::Result<_> {
                let expected = {
                    let _hidden = jiffshot_capture::visibility::hide()?;
                    std::thread::sleep(Duration::from_millis(500));
                    jiffshot_capture::screen::grab(Rect::new(x, y, 4, 4))?.rgb(0, 0)
                };
                std::thread::sleep(Duration::from_millis(500));
                let actual = jiffshot_capture::screen::grab(Rect::new(x, y, 4, 4))?.rgb(0, 0);
                Ok((expected, actual))
            })();
            let _ = send.send(result);
        });
        5000
    });
    script.step(move |test| {
        let (expected, pixel) = receive.try_recv().expect("the real screenshot did not finish")
            .expect("the real screenshot failed");
        let expected = expected.expect("the reference screenshot is empty");
        let pixel = pixel.expect("the screenshot is empty");
        assert!(pixel.0.abs_diff(expected.0) <= 4 && pixel.1.abs_diff(expected.1) <= 4
            && pixel.2.abs_diff(expected.2) <= 4,
            "capture contains a fade remnant: expected {expected:?}, got {pixel:?}");
        assert!(!(pixel.0 >= 180 && pixel.1 <= 40 && pixel.2 >= 180),
            "Jiffshot appeared in its own screenshot: {pixel:?}");
        let window = marker.borrow_mut().take().unwrap();
        assert!(window.is_visible().unwrap(), "the screenshot did not restore its marker");
        window.close().expect("close the screenshot marker");
        test.line(format!("capture visibility: real screenshot excluded the visible magenta window (pixel {pixel:?}) and restored it"));
        0
    });
}

fn empty_scratch_library(test: &Test) -> PathBuf {
    let ui_dir = test.dir.canonicalize().expect("resolve the test directory");
    let library = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").expect("scratch JIFFSHOT_LIBRARY"));
    let resolved = library.canonicalize().expect("resolve the scratch library");
    assert!(resolved.starts_with(&ui_dir) && resolved != ui_dir, "the library must be inside the test directory");
    assert!(std::fs::read_dir(&resolved).expect("read the scratch library").next().is_none(), "the test library must be empty");
    library
}

#[cfg(target_os = "macos")]
fn capture_editor_script() -> Script {
    use jiffshot_doc::{Document, Rgba};

    /// What the editor is doing when the capture is saved.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Case {
        /// Preview in Editor is on and the editor is hidden: it reopens on the capture.
        Reopens,
        /// Preview in Editor is off and the editor is showing without an image, as
        /// it does when opened from the menu bar: the new capture is selected.
        Fresh,
        /// Preview in Editor is off and the editor has a modified capture open: the
        /// edits are saved and the new capture is selected.
        Selects,
        /// A schedule's or a time-lapse's capture only joins Recent Captures.
        Background,
        /// Edits that cannot be saved stay open, and the editor says why.
        Protected,
        /// A hidden editor stays hidden and unchanged.
        Hidden,
    }

    struct Started {
        receive: std::sync::mpsc::Receiver<Result<PathBuf, String>>,
        pending: Option<u64>,
        at: Instant,
        title: String,
        size: (u32, u32),
    }

    let mut script = Script(VecDeque::new());
    let finished = Rc::new(RefCell::new(None));
    let saved = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
    script.wait(800).step(|test| {
        empty_scratch_library(test);
        crate::app::act(|app| app.layout(|layout| layout.tray = false)).unwrap();
        crate::capture_window::window().unwrap().hide().unwrap();
        300
    });
    for (index, width, height, color, case) in [
        (0, 640, 360, Rgba::rgb(255, 0, 0), Case::Reopens),
        (1, 640, 360, Rgba::rgb(0, 0, 255), Case::Reopens),
        (2, 320, 240, Rgba::rgb(0, 255, 0), Case::Reopens),
        (3, 280, 210, Rgba::rgb(255, 255, 0), Case::Fresh),
        (4, 240, 180, Rgba::rgb(255, 0, 0), Case::Selects),
        (5, 200, 150, Rgba::rgb(0, 0, 255), Case::Background),
        (6, 160, 120, Rgba::rgb(255, 255, 0), Case::Protected),
        (7, 120, 90, Rgba::rgb(0, 255, 255), Case::Hidden),
    ] {
        script.step(move |_| {
            match case {
                Case::Reopens | Case::Hidden => super::scope().unwrap().main_window().unwrap().hide().unwrap(),
                Case::Fresh => {
                    crate::app::act(|app| app.load(Document::blank(1280, 720, Rgba::WHITE), None, None)).unwrap();
                    assert!(super::scope().unwrap().main_window().unwrap().is_visible().unwrap(),
                        "the editor is not showing");
                }
                // Selecting another capture must keep the edits of the one that is open.
                Case::Selects => crate::app::act(|app| app.resize_to(330, 250)).unwrap(),
                Case::Protected => crate::app::act(|app| {
                    app.load(Document::blank(3, 2, Rgba::WHITE), None, None);
                    app.resize_to(4, 3);
                }).unwrap(),
                Case::Background => {}
            }
            // Let the editor's title and size reach the view before they are snapshotted.
            300
        });
        let completion = finished.clone();
        script.step(move |test| {
            let frame = jiffshot_workflow::frame_from_pixmap(Document::blank(width, height, color).background());
            let open = case == Case::Reopens;
            let pending = (!open).then(|| super::capture_view::starting_capture(true).unwrap());
            let (send, receive) = std::sync::mpsc::channel();
            *completion.borrow_mut() = Some(Started {
                receive,
                pending,
                at: Instant::now(),
                title: sink().title.get_untracked(),
                size: super::canvas().unwrap().document_size(),
            });
            let background = case == Case::Background;
            std::thread::spawn(move || {
                send.send(jiffshot_workflow::finish_capture_editor_selftest(frame, open, background)).unwrap();
            });
            test.line(format!("started capture {index}: {case:?}"));
            600
        });
        let completion = finished.clone();
        let paths = saved.clone();
        script.step(move |test| {
            let Started { receive, pending, at, title, size } = completion.borrow_mut().take().unwrap();
            let path = receive.try_recv()
                .expect("the capture did not finish promptly").expect("save the fixture capture");
            let current = |capture: &Path| sink().library.get_untracked().iter().any(|item| {
                let fields = item.fields.get_untracked();
                fields.path_identity == capture && fields.is_current
            });
            assert!(sink().library.get_untracked().iter().any(|item| item.fields.get_untracked().path_identity == path),
                "the saved capture did not appear in Recent Captures without a manual refresh");
            assert!(at.elapsed() < Duration::from_secs(2), "capture delivery stalled the UI");
            let scope = super::scope().unwrap();
            let window = scope.main_window().unwrap();
            if let Some(pending) = pending {
                assert!(!crate::capture_window::window().unwrap().is_visible().unwrap(),
                    "a background completion reopened Capture");
                assert!(super::capture_view::workflow_state_for_selftest().unwrap().1.is_empty(),
                    "a background completion replaced the foreground confirmation");
                assert!(super::capture_view::image_finished(pending, None, false, true),
                    "a background completion consumed the foreground request");
            }
            let previous = paths.borrow().last().cloned();
            paths.borrow_mut().push(path.clone());
            if !matches!(case, Case::Reopens | Case::Fresh | Case::Selects) {
                assert_eq!(window.is_visible().unwrap(), case != Case::Hidden, "saving changed the editor visibility");
                assert_eq!(sink().title.get_untracked(), title, "saving replaced the editor document");
                assert_eq!(super::canvas().unwrap().document_size(), size, "saving resized the editor document");
                assert!(!current(&path), "saving selected the capture in the editor");
                if case == Case::Background {
                    assert!(current(previous.as_ref().unwrap()), "saving moved the editor's selection");
                }
                if case == Case::Protected {
                    assert!(sink().status.get_untracked().contains("Capture saved, but not opened"),
                        "the editor did not say why the capture was not opened");
                    assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true),
                        "the unsaved edits were replaced");
                }
                test.line(format!("capture {index} appeared in Recent Captures without opening or replacing the editor"));
                return 200;
            }
            assert!(window.is_visible().unwrap(), "the editor is not showing the new capture");
            assert!(sink().title.get_untracked().contains(path.file_name().unwrap().to_str().unwrap()));
            assert_eq!(super::canvas().unwrap().document_size(), (width, height));
            assert_eq!(
                crate::canvas::with_display(|image| jiffshot_doc::raster::pixel(image, (width / 2) as i32, (height / 2) as i32)),
                Some(color),
                "the canvas retained the previous screenshot"
            );
            assert!(current(&path), "the new capture is not selected in Recent Captures");
            if case == Case::Selects {
                let previous = previous.unwrap();
                assert!(!current(&previous), "the previous capture is still selected in Recent Captures");
                let edits = previous.with_extension(jiffshot_capture::library::EDITS_EXT);
                let kept = jiffshot_doc::io::load_document(&edits).expect("selecting lost the open capture's edits");
                assert_eq!(kept.size(), (330, 250));
            }
            let number = crate::mac_window::number(scope.platform_handle(&window).unwrap()).unwrap();
            let frame = jiffshot_capture::screen::grab_window(number).expect("capture the fixture editor");
            frame.save_png(&test.path(&format!("incoming-{index}.png"))).unwrap();
            let matches = frame.pixels.chunks_exact(4).filter(|pixel| {
                pixel[2].abs_diff(color.r) <= 4
                    && pixel[1].abs_diff(color.g) <= 4
                    && pixel[0].abs_diff(color.b) <= 4
            }).count();
            assert!(matches > 10_000, "the new capture is missing from the visible canvas: {matches} matching pixels");
            test.line(format!("capture {index} appeared in the editor ({matches} pixels)"));
            200
        });
    }
    script
}

#[cfg(windows)]
fn library_navigation_script() -> Script {
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardState, SetKeyboardState, VK_CONTROL, VK_LEFT, VK_RIGHT, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetSystemMetrics, SendMessageW, SM_CXDRAG, WM_KEYDOWN, WM_KEYUP,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    };

    // DIPs in the client area; negative y is relative to the bottom of the editor.
    fn click(x: i32, y: i32, modifiers: usize, at_drag_threshold: bool) {
        let hwnd = crate::winutil::main_hwnd() as HWND;
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: this targets the fixture's HWND and changes only its UI thread's
        // keyboard state. The saved and modified state arrays each have 256 entries.
        unsafe {
            assert_ne!(GetClientRect(hwnd, &mut rect), 0);
            let mut saved = [0; 256];
            assert_ne!(GetKeyboardState(saved.as_mut_ptr()), 0);
            let mut state = saved;
            state[VK_CONTROL as usize] = if modifiers & 8 != 0 { 0x80 } else { 0 };
            state[VK_SHIFT as usize] = if modifiers & 4 != 0 { 0x80 } else { 0 };
            assert_ne!(SetKeyboardState(state.as_ptr()), 0);
            let dpi = GetDpiForWindow(hwnd) as i32;
            let x = x * dpi / 96;
            let y = y * dpi / 96 + if y < 0 { rect.bottom } else { 0 };
            let point = |x| (y << 16 | x) as LPARAM;
            SendMessageW(hwnd, WM_MOUSEMOVE, modifiers, point(x));
            SendMessageW(hwnd, WM_LBUTTONDOWN, modifiers | 1, point(x));
            let end = if at_drag_threshold {
                // A tile still activates here: a drag starts only past this threshold.
                let end = point(x + GetSystemMetrics(SM_CXDRAG));
                SendMessageW(hwnd, WM_MOUSEMOVE, modifiers | 1, end);
                end
            } else {
                point(x)
            };
            SendMessageW(hwnd, WM_LBUTTONUP, modifiers, end);
            assert_ne!(SetKeyboardState(saved.as_ptr()), 0);
        }
    }

    fn arrow(key: u16) {
        let hwnd = crate::winutil::main_hwnd() as HWND;
        // SAFETY: input is posted only to the fixture's editor, not the desktop.
        unsafe {
            assert_ne!(PostMessageW(hwnd, WM_KEYDOWN, key as usize, 1), 0);
            assert_ne!(PostMessageW(hwnd, WM_KEYUP, key as usize, 0xc0000001u32 as isize), 0);
        }
    }

    fn expect_image(id: u8) {
        assert_eq!(crate::canvas::with_display(|p| p.pixels()[0].red()), Some(id));
        let current = sink().library.with_untracked(|items| {
            items.iter()
                .filter(|item| item.fields.with_untracked(|f| f.is_current))
                .map(|item| item.fields.with_untracked(|f| f.label.clone()))
                .collect::<Vec<_>>()
        });
        assert_eq!(current, [format!("image-{id}")]);
    }

    let mut script = Script(VecDeque::new());
    script.wait(500).step(|test| {
        let folder = empty_scratch_library(test).join("2026-01");
        std::fs::create_dir(&folder).expect("create synthetic capture folder");
        for id in [41, 42, 43] {
            let image = jiffshot_doc::Document::blank(50, 40, jiffshot_doc::Rgba::new(id, 0, 0, 255));
            let capture = folder.join(format!("image-{id}.png"));
            image.background().save_png(&capture).expect("save fixture image");
            crate::library::write_thumbnail(&image, &capture);
        }
        crate::app::act(|app| {
            app.library_view(|view| view.sort = "Name".into());
            app.refresh_library();
            app.open_path(&folder.join("image-43.png"));
        }).expect("initialize tray");
        300
    });
    script.step(|_| { expect_image(43); click(60, -350, 0, false); 100 });
    script.step(|_| { arrow(VK_LEFT); 100 });
    script.step(|_| { expect_image(43); click(60, -80, 0, true); 250 });
    for (id, key) in [(41, VK_RIGHT), (42, VK_LEFT), (41, VK_LEFT), (41, VK_RIGHT)] {
        script.step(move |_| {
            expect_image(id);
            arrow(key);
            250
        });
    }
    script.step(|_| { expect_image(42); arrow(VK_RIGHT); 250 });
    // Empty space uses a tap, whose motion threshold excludes the boundary.
    script.step(|_| { expect_image(43); click(580, -80, 0, false); 250 });
    script.step(|_| {
        assert_eq!(sink().library_selected.get_untracked(), 0, "empty space must clear the current pick");
        click(60, -80, 4, false);
        250
    });
    script.step(|_| {
        expect_image(43);
        assert_eq!(sink().library_selected.get_untracked(), 3);
        click(580, -80, 0, false);
        250
    });
    script.step(|_| {
        assert_eq!(sink().library_selected.get_untracked(), 0, "empty space must clear the Shift-selected range");
        click(60, -80, 8, false);
        250
    });
    script.step(|_| {
        expect_image(43);
        assert_eq!(sink().library_selected.get_untracked(), 2);
        set(sink().library_expanded.local(), true);
        250
    });
    script.step(|_| {
        assert!(sink().library_expanded.get_untracked());
        click(60, 195, 0, false);
        250
    });
    script.step(|test| {
        expect_image(41);
        assert!(!sink().library_expanded.get_untracked(), "opening a capture must reveal the editor");
        test.line("One click opened the capture, arrows compared adjacent captures, empty space cleared picks, and Ctrl/Shift clicks selected without opening.");
        0
    });
    script
}

fn library_selection_script() -> Script {
    use crate::library::Selection;
    use rustolonia::KeyModifiers;

    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        let library = empty_scratch_library(test);
        let image = jiffshot_capture::Frame::new(32, 20);
        for index in 1..=5 {
            image.save_png(&library.join(format!("Selection {index}.png"))).unwrap();
        }
        crate::app::act(|app| app.library_view(|view| view.sort = "Name".into())).unwrap();
        crate::app::act(|app| app.refresh_library()).unwrap();
        200
    });
    for expanded in [false, true] {
        script.step(move |test| {
            crate::app::act(|app| app.library_view(|view| view.expanded = expanded)).unwrap();
            let items = sink().library.get_untracked();
            assert_eq!(items.len(), 5);
            let click = |index: usize, modifiers| {
                let path = items[index].fields.get_untracked().path_identity;
                crate::app::act(|app| {
                    app.select_library_item(&path, Selection::from_modifiers(modifiers));
                }).unwrap();
            };
            let selected = |expected: &[usize]| {
                let actual: Vec<_> = items.iter().enumerate().filter_map(|(index, item)| {
                    item.fields.get_untracked().is_selected.then_some(index)
                }).collect();
                assert_eq!(actual, expected);
                assert_eq!(sink().library_selected.get_untracked(), expected.len() as i64);
            };
            let toggle = crate::ui::COMMAND_MODIFIER;
            let shift = KeyModifiers::SHIFT;

            click(0, KeyModifiers::from_bits_retain(0));
            selected(&[0]);
            click(2, toggle);
            selected(&[0, 2]);
            click(0, toggle);
            selected(&[2]);
            click(4, shift);
            selected(&[0, 1, 2, 3, 4]);
            click(1, shift);
            selected(&[0, 1]);
            crate::app::act(|app| app.clear_library_selection()).unwrap();
            selected(&[]);
            assert!(items[0].fields.get_untracked().is_current);
            click(2, shift);
            selected(&[0, 1, 2]);
            crate::app::act(|app| app.clear_library_selection()).unwrap();
            selected(&[]);
            click(4, toggle);
            selected(&[0, 4]);
            click(2, toggle | shift);
            selected(&[0, 2, 3, 4]);
            crate::app::act(|app| app.clear_library_selection()).unwrap();
            selected(&[]);
            test.line(format!("library selection passed (expanded={expanded})"));
            200
        });
    }
    script
}

thread_local! {
    /// Between the steps of [`library_latency_script`]: the tiles before the
    /// incoming capture, and that capture.
    static LIBRARY_KEYS: RefCell<std::collections::HashSet<u64>> = RefCell::default();
    static LIBRARY_LATENCY_CAPTURE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn library_latency_script() -> Script {
    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        let library = empty_scratch_library(test);
        let folder = library.join("2026-01");
        std::fs::create_dir(&folder).expect("create synthetic capture folder");
        let image = jiffshot_doc::Document::blank(54, 34, jiffshot_doc::Rgba::WHITE);
        for index in 0..600 {
            let capture = folder.join(format!("capture-{index:04}.png"));
            image
                .background()
                .save_png(&capture)
                .expect("save synthetic capture");
            crate::library::write_thumbnail(&image, &capture);
        }
        crate::app::act(|app| {
            assert_eq!(
                app.library.root, library,
                "the app must use the scratch library"
            );
            app.refresh_library();
        })
        .expect("refresh synthetic library");
        800
    });
    for expanded in [false, true] {
        script.step(move |_| {
            crate::app::act(|app| app.library_view(|view| view.expanded = expanded))
                .expect("set library view");
            800
        });
        script.step(move |test| {
            let items = sink().library.get_untracked();
            let expected = if expanded { 600 } else { 120 };
            assert_eq!(items.len(), expected);
            let started = Instant::now();
            for _ in 0..10 {
                crate::app::act(|app| app.refresh_library()).expect("refresh unchanged library");
                let refreshed = sink().library.get_untracked();
                assert!(items.iter().zip(&refreshed).all(|(old, new)| Rc::ptr_eq(old, new)),
                    "unchanged {expected}-item refresh rebuilt tiles");
            }
            test.line(format!("library latency: {expected} visible tiles, 10 unchanged refreshes in {:.1} ms, no rebuilt tiles",
                started.elapsed().as_secs_f64() * 1000.0));
            300
        });
    }
    script.step(|test| {
        let items = sink().library.get_untracked();
        let capture = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").unwrap())
            .join("2026-01")
            .join("000-incoming.png");
        let image = jiffshot_doc::Document::blank(63, 39, jiffshot_doc::Rgba::WHITE);
        image
            .background()
            .save_png(&capture)
            .expect("save incoming capture");
        crate::library::write_thumbnail(&image, &capture);
        crate::app::act(|app| app.library_view(|view| view.sort = "Name".into()))
            .expect("sort synthetic library");
        let started = Instant::now();
        crate::app::act(|app| app.incoming(capture.clone())).expect("deliver incoming capture");
        // The capture shows at once; the library follows after a paint.
        assert_eq!(super::canvas().unwrap().document_size(), (63, 39));
        test.line(format!(
            "library latency: incoming capture opened at 63x39 in {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        ));
        let old_keys: std::collections::HashSet<_> = items.iter().map(|item| item.key).collect();
        LIBRARY_KEYS.with(|keys| *keys.borrow_mut() = old_keys);
        LIBRARY_LATENCY_CAPTURE.with(|path| *path.borrow_mut() = Some(capture));
        800
    });
    script.step(|test| {
        let capture = LIBRARY_LATENCY_CAPTURE
            .with(|path| path.borrow_mut().take())
            .expect("the incoming capture");
        let old_keys = LIBRARY_KEYS.with(|keys| std::mem::take(&mut *keys.borrow_mut()));
        let refreshed = sink().library.get_untracked();
        assert_eq!(refreshed.len(), 600);
        assert!(
            refreshed.iter().any(|item| {
                let fields = item.fields.get_untracked();
                fields.path_identity == capture && fields.is_current
            }),
            "the incoming capture must be current"
        );
        assert_eq!(
            refreshed
                .iter()
                .filter(|item| !old_keys.contains(&item.key))
                .count(),
            1,
            "an incoming capture must create only one tile"
        );
        test.line("library latency: the incoming capture added one new tile");
        300
    });
    script.step(|_| {
        crate::app::act(|app| app.hidden()).expect("hide editor to tray");
        assert!(
            sink().library.get_untracked().is_empty(),
            "hiding the editor must clear library tiles"
        );
        assert!(
            sink().quick_styles.get_untracked().is_empty(),
            "hiding the editor must clear quick styles"
        );
        assert!(
            crate::canvas::with_editor(|editor| editor.display_released()).unwrap_or(false),
            "hiding the editor must release the canvas display"
        );
        crate::app::act(|app| app.refresh_library()).expect("refresh library while hidden");
        assert!(
            sink().library.get_untracked().is_empty(),
            "refreshing while hidden must not rebuild library tiles"
        );
        crate::app::act(|app| app.show_editor()).expect("reopen editor");
        assert!(
            !crate::canvas::with_editor(|editor| editor.display_released()).unwrap_or(true),
            "showing the editor must restore the canvas display"
        );
        800
    });
    script.step(|test| {
        assert_eq!(
            sink().library.get_untracked().len(),
            600,
            "showing the editor must restore all library tiles"
        );
        test.line("library idle: hiding clears all 600 tiles and quick styles and showing restores them");
        200
    });
    script.step(|test| {
        assert!(
            !sink().quick_styles.get_untracked().is_empty(),
            "showing the editor must restore quick styles after sync"
        );
        test.line("library idle: quick styles restored after editor reopen");
        100
    });
    script
}

/// Verifies lazy hidden startup (neither Editor nor Capture window built),
/// active use across Editor/Capture/Preferences/GrabText/Toast/fonts, and
/// complete idle release + reopen.
fn idle_memory_script() -> Script {
    let mut script = Script(VecDeque::new());
    script.wait(900).step(|test| {
        assert!(
            super::main_window().is_none(),
            "background startup must not eagerly build the Editor window"
        );
        assert!(
            crate::capture_window::window().is_none(),
            "background startup must not eagerly build the Capture window"
        );
        assert!(
            crate::canvas::with_editor(|editor| editor.display_released()).unwrap_or(false),
            "background startup must start with a released 1x1 display"
        );
        assert!(
            sink().library.get_untracked().is_empty(),
            "background startup must not build library tiles"
        );
        assert!(
            sink().quick_styles.get_untracked().is_empty(),
            "background startup must not build quick styles"
        );
        test.line("idle phase 1: background startup verified (0 windows, released editor)");
        400
    });
    script.step(|test| {
        // Lazily open Editor and Capture windows, plus Grab Text, Preferences, and CJK text layout.
        crate::app::act(|app| app.show_editor()).expect("lazily open editor");
        crate::app::act(|app| app.show_capture_window()).expect("lazily open capture window");
        let _ = jiffshot_doc::text::layout(
            "Hello A中",
            &jiffshot_doc::text::TextStyle {
                family: jiffshot_doc::text::DEFAULT_FAMILY,
                size: 20.0,
                bold: false,
                italic: false,
            },
            None,
        );
        crate::app::act(|app| {
            app.show_grab_text("Recognized idle test text");
            app.toast("Capture saved", "Saved in library", false);
        })
        .expect("show grab text and toast");
        test.line("idle phase 2: opened Editor, Capture, GrabText, Toast, and CJK font layout");
        600
    });
    script.step(|test| {
        assert!(
            super::main_window().is_some(),
            "show_editor must lazily build the Editor window"
        );
        assert!(
            crate::capture_window::window().is_some(),
            "show_capture_window must lazily build the Capture window"
        );
        assert!(
            !crate::canvas::with_editor(|editor| editor.display_released()).unwrap_or(true),
            "show_editor must restore the Editor display"
        );
        assert!(
            !sink().quick_styles.get_untracked().is_empty(),
            "show_editor must populate quick styles"
        );
        let (grab_window, _) =
            super::extras::grab_text_for_selftest().expect("GrabText must be open");
        grab_window.close().expect("close GrabText window");
        if let Some(capture) = crate::capture_window::window() {
            let _ = capture.hide();
        }
        if let Some(editor) = super::main_window() {
            let _ = editor.hide();
        }
        crate::app::act(|app| app.hidden()).expect("hide editor to tray");
        test.line("idle phase 3: closed GrabText and hid Editor + Capture to tray");
        700
    });
    script.step(|test| {
        assert!(
            super::extras::grab_text_for_selftest().is_none(),
            "closing GrabText must dispose its window and text buffer"
        );
        assert!(
            crate::canvas::with_editor(|editor| editor.display_released()).unwrap_or(false),
            "hiding editor must release canvas display"
        );
        assert!(
            sink().quick_styles.get_untracked().is_empty(),
            "hiding editor must clear quick styles"
        );
        let _ = super::toast::close_idle_for_selftest();
        test.line("idle phase 4: verified idle releases after hiding to tray");
        400
    });
    script.step(|test| {
        crate::app::act(|app| app.show_editor()).expect("reopen editor after idle");
        assert!(
            !crate::canvas::with_editor(|editor| editor.display_released()).unwrap_or(true),
            "reopening editor must restore canvas display"
        );
        test.line("idle phase 5: reopened editor cleanly after full idle teardown");
        100
    });
    script
}

#[cfg(target_os = "macos")]
fn create_fixture_video(path: &Path) -> Result<(), String> {
    use jiffshot_capture::media::{Reader, VideoSpec, Writer, HNS_PER_SECOND};

    let spec = VideoSpec::for_size(64, 48, 10);
    let mut writer = Writer::create(path, spec, None)?;
    let frame = [20, 40, 60, 255].repeat((spec.width * spec.height) as usize);
    let step = HNS_PER_SECOND / i64::from(spec.fps);
    for index in 0..5 {
        writer.write_frame(&frame, index * step, step)?;
    }
    writer.finish()?;
    let mut reader = Reader::open(path)?;
    if (reader.width, reader.height) != (spec.width, spec.height) || reader.frame_at(0)?.is_none() {
        return Err("the synthetic recording could not be decoded".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn share_program_script() -> Script {
    const NAME: &str = "Fixture Share";
    fn share_initial(app: &crate::app::App) -> serde_json::Value {
        let dialog: serde_json::Value = serde_json::from_str(&crate::prefs::dialog(app, "share")).expect("parse the Preferences dialog");
        dialog["share_initial"].clone()
    }

    fn share_request(app: &crate::app::App, mut request: serde_json::Value) -> String {
        request["_share_initial"] = share_initial(app);
        request.to_string()
    }

    fn saved_images(library: &Path) -> Vec<PathBuf> {
        let mut images = Vec::new();
        for folder in std::fs::read_dir(library).expect("read the scratch library") {
            let folder = folder.expect("read a scratch library entry").path();
            if folder.is_dir() {
                for entry in std::fs::read_dir(folder).expect("read a scratch capture folder") {
                    let path = entry.expect("read a scratch capture entry").path();
                    if path.extension().is_some_and(|ext| ext == "png")
                        && !path.file_name().unwrap_or_default().to_string_lossy().ends_with(".cursor.png")
                    {
                        images.push(path);
                    }
                }
            }
        }
        images
    }

    let mut script = Script(VecDeque::new());
    let release = Rc::new(RefCell::new(None::<std::sync::mpsc::Sender<()>>));
    let started = Arc::new(AtomicBool::new(false));
    let expected_share = Rc::new(RefCell::new(None::<(PathBuf, image::RgbaImage)>));
    let expected_video = Rc::new(RefCell::new(None::<Vec<u8>>));
    script.wait(800).step(|test| {
        empty_scratch_library(test);
        let config = PathBuf::from(std::env::var_os("JIFFSHOT_CONFIG_DIR").expect("scratch JIFFSHOT_CONFIG_DIR"));
        let ui_dir = test.dir.canonicalize().expect("resolve the test directory");
        let config = config.canonicalize().expect("resolve the scratch config");
        assert!(config.starts_with(&ui_dir) && config != ui_dir, "the config must be inside the test directory");
        let folder = test.path("applications");
        assert!(folder.join(format!("{NAME}.app")).is_dir(), "the disposable application bundle is missing");
        crate::app::act(|app| app.pick_program_in(Some(&folder))).expect("open the application picker");
        test.line("custom application picker opened");
        30_000
    });
    script.step(|test| {
        let program = test.path("applications").join(format!("{NAME}.app"));
        let saved = crate::settings::Settings::load().programs;
        test.line(format!("picker result: {}", sink().status.get_untracked()));
        assert_eq!(saved, [(NAME.to_owned(), program)]);
        assert!(sink().shares.get_untracked().iter().any(|name| name == NAME));
        crate::app::act(|app| app.share(NAME)).expect("share to the selected application");
        test.line("selected application was saved and published");
        5_000
    });
    let first_share = expected_share.clone();
    script.step(move |test| {
        let received = std::fs::read_to_string(test.path("applications/received.txt"))
            .expect("the disposable application did not receive the image");
        let image_path = PathBuf::from(received.trim());
        let tmp = test.path("tmp").canonicalize().expect("resolve the scratch temporary folder");
        assert!(image_path.canonicalize().expect("resolve the shared image").starts_with(tmp));
        let image = image::open(&image_path).expect("read the shared image").to_rgba8();
        assert!(image.width() > 0 && image.height() > 0);
        *first_share.borrow_mut() = Some((image_path, image));
        std::fs::remove_file(test.path("applications/received.txt")).expect("clear the received-image marker");
        let folder = test.path("applications");
        crate::app::act(|app| app.share_dialog_destination("Open with…", Some(folder)))
            .expect("open the application chooser");
        test.line("the selected application received the exported image");
        20_000
    });
    script.step(move |test| {
        assert_eq!(sink().status.get_untracked(), "Opened in the selected program");
        let received = std::fs::read_to_string(test.path("applications/received.txt"))
            .expect("Open With did not deliver the image");
        let image = PathBuf::from(received.trim());
        let tmp = test.path("tmp").canonicalize().expect("resolve the scratch temporary folder");
        assert!(image.canonicalize().expect("resolve the shared image").starts_with(tmp));
        let delivered = image::open(&image).expect("Open With delivered an unreadable image").to_rgba8();
        let first = expected_share.borrow();
        let (first_path, first_image) = first.as_ref().expect("the first shared image is missing");
        assert_ne!(&image, first_path, "Open With reused another share's temporary file");
        assert_eq!(&delivered, first_image, "Open With changed the exported image");
        std::fs::remove_file(test.path("applications/received.txt")).expect("clear the received-image marker");
        let folder = test.path("applications");
        crate::app::act(|app| app.share_dialog_destination("Open with…", Some(folder)))
            .expect("reopen the application chooser");
        test.line("Open With delivered the capture to the selected application");
        20_000
    });
    script.step(|test| {
        assert_eq!(sink().status.get_untracked(), "Open with… cancelled");
        assert!(!test.path("applications/received.txt").exists(), "cancellation delivered the image");
        crate::app::act(|app| app.share("Open with…")).expect("open the default application chooser");
        test.line("Open With cancellation was reported");
        20_000
    });
    script.step(|test| {
        assert_eq!(sink().status.get_untracked(), "Open with… cancelled");
        assert!(!test.path("applications/received.txt").exists(), "default chooser cancellation delivered the image");
        crate::app::act(|app| app.share_work("Sharing the automatic capture…", || {
            jiffshot_workflow::finish_program_share_selftest(None)
        })).expect("start the automatic image share");
        test.line("default Open With cancellation was reported");
        20_000
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains("opened in the selected program"), "{status}");
        let received = std::fs::read_to_string(test.path("applications/received.txt"))
            .expect("automatic image sharing did not deliver the image");
        let path = PathBuf::from(received.trim());
        let tmp = test.path("tmp").canonicalize().expect("resolve the scratch temporary folder");
        assert!(path.canonicalize().expect("resolve the shared capture").starts_with(tmp));
        let image = image::open(&path).expect("read the automatic image share").to_rgba8();
        assert_eq!(image.dimensions(), (8, 8));
        assert_eq!(image.get_pixel(0, 0).0, [60, 40, 20, 255]);
        assert_eq!(image.get_pixel(2, 3).0, [200, 100, 50, 255], "the editable pointer was not included");
        let originals = saved_images(&test.path("library"));
        assert_eq!(originals.len(), 1, "the capture was not saved once");
        let original = image::open(&originals[0]).expect("read the saved capture").to_rgba8();
        assert_eq!(original.get_pixel(2, 3).0, [60, 40, 20, 255], "the saved capture flattened its editable pointer");
        let (cursor, placement) = jiffshot_capture::library::cursor_paths(&originals[0]);
        let cursor = image::open(cursor).expect("read the saved editable pointer").to_rgba8();
        assert_eq!(cursor.get_pixel(0, 0).0, [200, 100, 50, 255]);
        let placement: jiffshot_capture::library::CursorPlacement =
            serde_json::from_slice(&std::fs::read(placement).expect("read the pointer placement"))
                .expect("parse the pointer placement");
        assert_eq!((placement.x, placement.y), (2.0, 3.0));
        std::fs::remove_file(test.path("applications/received.txt")).expect("clear the received-image marker");
        let video = test.path("automatic-share.mp4");
        crate::app::act(|app| app.share_work("Sharing the automatic recording…", move || {
            create_fixture_video(&video)?;
            jiffshot_workflow::finish_program_share_selftest(Some(&video))
        })).expect("start the automatic recording share");
        test.line("automatic image sharing delivered the editable pointer");
        20_000
    });
    let successful_video = expected_video.clone();
    script.step(move |test| {
        let status = sink().status.get_untracked();
        assert!(status.contains("opened in the selected program"), "{status}");
        let received = std::fs::read_to_string(test.path("applications/received.txt"))
            .expect("automatic recording sharing did not deliver the video");
        assert_eq!(
            PathBuf::from(received.trim()).canonicalize().expect("resolve the shared recording"),
            test.path("automatic-share.mp4").canonicalize().expect("resolve the synthetic recording"),
        );
        *successful_video.borrow_mut() = Some(std::fs::read(test.path("automatic-share.mp4")).expect("read the synthetic recording"));
        std::fs::remove_file(test.path("applications/received.txt")).expect("clear the received-video marker");
        crate::app::act(|app| app.share_work("Sharing the automatic capture…", || {
            jiffshot_workflow::finish_program_share_selftest(None)
        })).expect("start a cancellable automatic image share");
        test.line("automatic recording sharing delivered the recording");
        20_000
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains("saved as") && !status.contains("selected program") && !status.starts_with("Share failed:"), "{status}");
        assert!(!test.path("applications/received.txt").exists(), "cancelled automatic image sharing delivered a file");
        assert_eq!(saved_images(&test.path("library")).len(), 2, "cancellation did not preserve the saved image");
        let video = test.path("automatic-share.mp4");
        crate::app::act(|app| app.share_work("Sharing the automatic recording…", move || {
            jiffshot_workflow::finish_program_share_selftest(Some(&video))
        })).expect("start a cancellable automatic recording share");
        test.line("automatic image sharing cancellation preserved the capture");
        20_000
    });
    script.step(move |test| {
        let status = sink().status.get_untracked();
        assert!(status.contains("Recording saved as") && !status.contains("selected program") && !status.starts_with("Share failed:"), "{status}");
        assert!(!test.path("applications/received.txt").exists(), "cancelled automatic recording sharing delivered a file");
        let video = std::fs::read(test.path("automatic-share.mp4")).expect("read the recording after cancellation");
        assert_eq!(&video, expected_video.borrow().as_ref().expect("the original recording is missing"));
        crate::app::act(|app| {
            app.settings.programs.push(("Missing Fixture".into(), test.path("applications/Missing Fixture.app")));
            app.share("Missing Fixture");
        }).expect("share to a missing application");
        test.line("automatic recording sharing cancellation preserved the recording");
        3_000
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.starts_with("Share failed:") && status.contains("could not start:"), "{status}");
        let folder = test.path("applications");
        crate::app::act(|app| {
            app.settings.programs.retain(|(name, _)| name != "Missing Fixture");
            app.pick_program_in(Some(&folder));
        }).expect("reopen the application picker");
        test.line("missing application errors were reported");
        20_000
    });
    script.step(|test| {
        assert_eq!(sink().status.get_untracked(), "Application selection cancelled");
        assert_eq!(crate::settings::Settings::load().programs.len(), 1);
        crate::app::act(|app| app.add_share_program(test.path("Preview.app"))).expect("try a reserved name");
        test.line("application picker cancellation left the destination unchanged");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().contains("already used by a built-in share destination"));
        let config = PathBuf::from(std::env::var_os("JIFFSHOT_CONFIG_DIR").unwrap()).join(jiffshot_capture::config::FILE);
        let backup = config.with_extension("json.fixture-backup");
        std::fs::rename(&config, &backup).expect("save the scratch settings");
        std::fs::create_dir(&config).expect("block the scratch settings file");
        crate::app::act(|app| {
            let previous = app.settings.programs.clone();
            app.add_share_program(test.path("Unsaveable.app"));
            assert_eq!(app.settings.programs, previous, "a failed save changed the destination list");
        }).expect("attempt to add the application");
        std::fs::remove_dir(&config).expect("unblock the scratch settings file");
        std::fs::rename(&backup, &config).expect("restore the scratch settings");
        test.line("reserved destination names were rejected");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().starts_with("Could not add Unsaveable:"));
        assert_eq!(crate::settings::Settings::load().programs.len(), 1);
        let second = test.path("applications/Second Fixture.app");
        std::fs::create_dir(&second).expect("create the second scratch bundle");
        crate::app::act(|app| app.add_share_program(second)).expect("add a second destination");
        test.line("settings failures were reported without changing saved destinations");
        150
    });
    script.step(|test| {
        crate::app::act(|app| {
            let initial = share_initial(app);
            let third = test.path("applications/Concurrent Fixture.app");
            std::fs::create_dir(&third).expect("create the concurrent scratch bundle");
            app.add_share_program(third);
            let current = app.settings.programs.clone();
            assert_eq!(current.len(), 3);

            let unchanged = serde_json::json!({
                "_share_initial": initial,
                "share": [null, true, true, true]
            });
            crate::prefs::apply(app, &unchanged.to_string());
            assert_eq!(app.settings.programs, current);

            let stale = serde_json::json!({
                "_share_initial": unchanged["_share_initial"],
                "share": [null, false, true, true]
            });
            crate::prefs::apply(app, &stale.to_string());
            assert_eq!(app.settings.programs, current);
        }).expect("apply stale Share preferences");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().contains("Share destinations changed while Preferences was open"));
        let saved = crate::settings::Settings::load();
        assert_eq!(saved.programs.len(), 3);
        crate::app::act(|app| assert!(app.save_share_preferences(&["Concurrent Fixture".into()])))
            .expect("remove the concurrent scratch destination");
        test.line("stale Share preferences preserved concurrent destination changes");
        150
    });
    script.step(|_| {
        assert_eq!(crate::settings::Settings::load().programs.len(), 2);
        let config = PathBuf::from(std::env::var_os("JIFFSHOT_CONFIG_DIR").unwrap()).join(jiffshot_capture::config::FILE);
        let backup = config.with_extension("json.fixture-backup");
        std::fs::rename(&config, &backup).expect("save the scratch settings");
        std::fs::create_dir(&config).expect("block the scratch settings file");
        crate::app::act(|app| {
            let previous = app.settings.programs.clone();
            let request = share_request(app, serde_json::json!({
                "capture": [0], "editor": [2, true, true, true, 0],
                "share": [null, false, false]
            }));
            crate::prefs::apply(app, &request);
            assert_eq!(app.settings.programs, previous, "a failed save changed Share preferences");
        }).expect("attempt to remove both destinations");
        std::fs::remove_dir(&config).expect("unblock the scratch settings file");
        std::fs::rename(&backup, &config).expect("restore the scratch settings");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().starts_with("Could not save Share preferences:"));
        assert_eq!(crate::settings::Settings::load().programs.len(), 2);
        for name in [NAME, "Second Fixture"] {
            assert!(sink().shares.get_untracked().iter().any(|item| item == name));
        }
        test.line("failed removal preserved all destinations");
        let config = PathBuf::from(std::env::var_os("JIFFSHOT_CONFIG_DIR").unwrap()).join(jiffshot_capture::config::FILE);
        let backup = config.with_extension("json.fixture-backup");
        std::fs::rename(&config, &backup).expect("save the scratch settings");
        std::fs::write(&config, b"{invalid").expect("write malformed scratch settings");
        crate::app::act(|app| {
            let previous = app.settings.programs.clone();
            let request = share_request(app, serde_json::json!({
                "capture": [0], "editor": [2, true, true, true, 0],
                "share": [null, false, false]
            }));
            crate::prefs::apply(app, &request);
            assert_eq!(app.settings.programs, previous);
        }).expect("attempt Preferences with malformed settings");
        assert_eq!(std::fs::read(&config).expect("read malformed settings"), b"{invalid");
        std::fs::remove_file(&config).expect("remove malformed scratch settings");
        std::fs::rename(&backup, &config).expect("restore the scratch settings");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().starts_with("Could not save Share preferences:"));
        let saved = crate::settings::Settings::load();
        assert_eq!(saved.programs.len(), 2);
        test.line("malformed settings were not overwritten by changed Share preferences");
        let config = PathBuf::from(std::env::var_os("JIFFSHOT_CONFIG_DIR").unwrap()).join(jiffshot_capture::config::FILE);
        let backup = config.with_extension("json.fixture-backup");
        std::fs::rename(&config, &backup).expect("save the scratch settings");
        std::fs::write(&config, b"{invalid").expect("write malformed scratch settings");
        crate::app::act(|app| {
            let previous = (app.settings.theme.clone(), app.settings.layout.labels, app.settings.layout.side_bar, app.settings.layout.tray);
            let request = share_request(app, serde_json::json!({
                "editor": [1, false, false, false, 2],
                "share": [null, true, true]
            }));
            crate::prefs::apply(app, &request);
            assert_eq!((app.settings.theme.clone(), app.settings.layout.labels, app.settings.layout.side_bar, app.settings.layout.tray), previous);
        }).expect("attempt unrelated Preferences with malformed settings");
        assert_eq!(std::fs::read(&config).expect("read malformed settings"), b"{invalid");
        std::fs::remove_file(&config).expect("remove malformed scratch settings");
        std::fs::rename(&backup, &config).expect("restore the scratch settings");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().starts_with("Could not apply Preferences:"));
        test.line("malformed settings were not overwritten by unrelated preferences");
        let config = PathBuf::from(std::env::var_os("JIFFSHOT_CONFIG_DIR").unwrap()).join(jiffshot_capture::config::FILE);
        let before = std::fs::read(&config).expect("read the scratch settings");
        let blocked = config.with_file_name(format!("{}.tmp", jiffshot_capture::config::FILE));
        std::fs::create_dir(&blocked).expect("block the scratch settings temporary file");
        crate::app::act(|app| {
            let previous = (app.settings.theme.clone(), app.settings.layout.labels, app.settings.layout.side_bar, app.settings.layout.tray, app.settings.export_format.clone());
            let request = share_request(app, serde_json::json!({
                "editor": [1, false, false, false, 2],
                "share": [null, true, true]
            }));
            crate::prefs::apply(app, &request);
            assert_eq!((app.settings.theme.clone(), app.settings.layout.labels, app.settings.layout.side_bar, app.settings.layout.tray, app.settings.export_format.clone()), previous);
        }).expect("attempt to save Editor preferences");
        std::fs::remove_dir(&blocked).expect("unblock the scratch settings temporary file");
        assert_eq!(std::fs::read(&config).expect("read the scratch settings"), before);
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().starts_with("Could not save Editor preferences:"));
        let saved = crate::settings::Settings::load();
        assert_eq!(saved.programs.len(), 2);
        test.line("failed Editor preferences preserved the previous settings");
        crate::app::act(|app| {
            let request = share_request(app, serde_json::json!({
                "editor": [1, false, true, false, 2],
                "share": [null, true, true]
            }));
            crate::prefs::apply(app, &request);
        }).expect("save Editor preferences");
        150
    });
    script.step(|test| {
        let saved = crate::settings::Settings::load();
        assert_eq!(saved.theme.as_deref(), Some("Light"));
        assert!(!saved.layout.labels && saved.layout.side_bar && !saved.layout.tray);
        assert_eq!(saved.export_format.as_deref(), Some("jpg"));
        assert_eq!(saved.programs.len(), 2);
        test.line("Editor preferences saved together without changing Share");
        crate::app::act(|app| {
            let request = share_request(app, serde_json::json!({
                "share": [null, false, false]
            }));
            crate::prefs::apply(app, &request);
        }).expect("remove both destinations");
        150
    });
    let release_sender = release.clone();
    let worker_started = started.clone();
    script.step(move |test| {
        assert_eq!(sink().status.get_untracked(), "Share preferences saved");
        let saved = crate::settings::Settings::load();
        assert!(saved.programs.is_empty());
        for name in [NAME, "Second Fixture"] {
            assert!(!sink().shares.get_untracked().iter().any(|item| item == name));
        }
        test.line("multiple destination removals were saved together");
        let (sender, receiver) = std::sync::mpsc::channel();
        *release_sender.borrow_mut() = Some(sender);
        crate::app::act(|app| app.share_work("Waiting for the synthetic share…", move || {
            worker_started.store(true, Ordering::Release);
            receiver.recv_timeout(Duration::from_secs(10)).map_err(|error| error.to_string())?;
            Ok("Synthetic share completed".into())
        })).expect("start the synthetic share");
        500
    });
    script.step(move |test| {
        assert!(started.load(Ordering::Acquire), "the sharing worker did not start");
        assert_eq!(sink().status.get_untracked(), "Waiting for the synthetic share…");
        release.borrow_mut().take().expect("the share release sender is missing").send(()).expect("release the share worker");
        test.line("the UI remained responsive while a share was blocked");
        500
    });
    script.step(|test| {
        assert_eq!(sink().status.get_untracked(), "Synthetic share completed");
        test.line("the sharing worker reported completion");
        crate::app::act(|app| app.share("Folder…")).expect("open the folder picker");
        20_000
    });
    script.step(|test| {
        assert_eq!(sink().status.get_untracked(), "Folder sharing cancelled");
        test.line("folder picker cancellation was reported");
        crate::app::act(|app| app.share("Folder…")).expect("reopen the folder picker");
        20_000
    });
    script.step(|test| {
        let name = std::env::var("JIFFSHOT_UITEST_SHARE_FOLDER").expect("the fixture folder name is missing");
        let folder = test.path("applications").join(name);
        assert_eq!(std::fs::read(folder.join("Untitled.png")).expect("read the existing fixture"), b"existing fixture");
        let copied = folder.join("Untitled (2).png");
        let image = image::open(&copied).expect("read the shared image");
        assert!(image.width() > 0 && image.height() > 0);
        assert_eq!(sink().status.get_untracked(), format!("Copied to {}", copied.display()));
        test.line("folder sharing copied the image without replacing an existing file");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn share_preferences_window_script() -> Script {
    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        empty_scratch_library(test);
        let applications = test.path("applications");
        std::fs::create_dir(&applications).expect("create the scratch applications folder");
        for name in ["First Fixture", "Second Fixture", "Concurrent Fixture"] {
            std::fs::create_dir(applications.join(format!("{name}.app"))).expect("create a scratch application bundle");
        }
        crate::app::act(|app| {
            app.add_share_program(applications.join("First Fixture.app"));
            app.add_share_program(applications.join("Second Fixture.app"));
            app.open_prefs("share");
        }).expect("open Share preferences");
        1_000
    });
    script.step(|test| {
        assert!(super::prefs_window::showing_for_selftest(), "Preferences did not open");
        crate::app::act(|app| app.add_share_program(test.path("applications/Concurrent Fixture.app")))
            .expect("change Share destinations while Preferences is open");
        test.line("ready to submit stale Share preferences");
        15_000
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().contains("Share destinations changed while Preferences was open"));
        let saved = crate::settings::Settings::load();
        assert_eq!(saved.programs.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
            ["First Fixture", "Second Fixture", "Concurrent Fixture"]);
        assert!(!super::prefs_window::showing_for_selftest(), "Preferences did not close");
        test.line("the Preferences window rejected a stale Share removal");
        crate::app::act(|app| app.open_prefs("share")).expect("reopen Share preferences");
        1_000
    });
    script.step(|test| {
        assert!(super::prefs_window::showing_for_selftest(), "Preferences did not reopen");
        test.line("ready to submit current Share preferences");
        15_000
    });
    script.step(|test| {
        let saved = crate::settings::Settings::load();
        assert_eq!(saved.programs.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
            ["Second Fixture", "Concurrent Fixture"]);
        assert!(!super::prefs_window::showing_for_selftest(), "Preferences did not close");
        test.line("the Preferences window removed only the selected destination");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn library_copy_script() -> Script {
    use image::GenericImageView;
    use jiffshot_capture::clipboard::{self, Pasted};

    const POINTER: &str = "pointer 雪.png";
    const SAVED: &str = "saved.png";
    const CURRENT: &str = "current.png";
    const VIDEO: &str = "recording.mp4";
    let copied_files = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
    let selected_order = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
    let original_video = Rc::new(RefCell::new(Vec::<u8>::new()));
    let mut script = Script(VecDeque::new());

    let video_bytes = original_video.clone();
    script.wait(800).step(move |test| {
        let folder = empty_scratch_library(test).join("2026-01");
        std::fs::create_dir(&folder).expect("create the scratch capture folder");
        for (name, width, height) in [(POINTER, 5, 4), (SAVED, 5, 4), (CURRENT, 3, 2)] {
            let mut frame = jiffshot_capture::Frame::new(width, height);
            for pixel in frame.pixels.chunks_exact_mut(4) {
                pixel.copy_from_slice(&[30, 40, 50, 255]);
            }
            frame.save_png(&folder.join(name)).expect("save the synthetic capture");
        }
        let mut pointer = jiffshot_capture::Frame::new(1, 1);
        pointer.pixels.copy_from_slice(&[0, 0, 255, 255]);
        jiffshot_capture::library::write_cursor(&folder.join(POINTER), &pointer, (1, 1)).expect("save the editable pointer");
        let edits = jiffshot_doc::Document::blank(7, 6, jiffshot_doc::Rgba::WHITE);
        jiffshot_doc::io::save_document(&edits, &folder.join(SAVED).with_extension("jsd")).expect("save the synthetic edits");
        create_fixture_video(&folder.join(VIDEO)).expect("create a decodable synthetic recording");
        *video_bytes.borrow_mut() = std::fs::read(folder.join(VIDEO)).expect("read the synthetic recording");
        crate::app::act(|app| {
            app.refresh_library();
            app.open_path(&folder.join(CURRENT));
            app.resize_to(9, 8);
        }).expect("open and edit the current capture");
        500
    });
    script.step(|_| {
        assert_eq!(sink().library.get_untracked().len(), 4);
        library_fixture_item(&library_fixture_path(CURRENT)).model.run(|model| model.copy());
        1_000
    });
    script.step(|test| {
        let Some(Pasted::Image { width, height, .. }) = clipboard::read(0).expect("read the private pasteboard") else {
            panic!("the current image was not copied as pixels");
        };
        assert_eq!((width, height), (9, 8));
        assert_eq!(image::open(library_fixture_path(CURRENT)).unwrap().dimensions(), (3, 2));
        assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true));
        library_fixture_item(&library_fixture_path(SAVED)).model.run(|model| model.copy());
        test.line("library Copy included the current unsaved edits");
        1_000
    });
    script.step(|test| {
        let Some(Pasted::Image { width, height, rgba }) = clipboard::read(0).expect("read the saved image") else {
            panic!("the saved image was not copied as pixels");
        };
        assert_eq!((width, height), (7, 6));
        assert_eq!(&rgba[..4], &[255, 255, 255, 255]);
        library_fixture_item(&library_fixture_path(POINTER)).model.run(|model| model.copy());
        test.line("library Copy included saved document edits");
        1_000
    });
    script.step(|test| {
        let Some(Pasted::Image { width, height, rgba }) = clipboard::read(0).expect("read the pointer image") else {
            panic!("the pointer capture was not copied as pixels");
        };
        assert_eq!((width, height), (5, 4));
        assert_eq!(&rgba[(5 + 1) * 4..(5 + 2) * 4], &[255, 0, 0, 255]);
        library_fixture_item(&library_fixture_path(VIDEO)).model.run(|model| model.copy());
        test.line("library Copy included the separate editable pointer");
        1_000
    });
    let video_bytes = original_video.clone();
    let saved_order = selected_order.clone();
    script.step(move |test| {
        let Some(Pasted::Files(files)) = clipboard::read(0).expect("read the video file URL") else {
            panic!("the recording was not copied as a file");
        };
        assert_eq!(files, [std::fs::canonicalize(library_fixture_path(VIDEO)).unwrap()]);
        assert_eq!(std::fs::read(&files[0]).unwrap(), *video_bytes.borrow());
        let visible_order = sink()
            .library
            .get_untracked()
            .into_iter()
            .map(|item| item.fields.get_untracked().path_identity)
            .filter(|path| {
                [POINTER, SAVED, VIDEO]
                    .iter()
                    .any(|name| path == &library_fixture_path(name))
            })
            .collect::<Vec<_>>();
        assert_eq!(visible_order.len(), 3, "the three copy fixtures must be visible");
        let mut pick_order = visible_order;
        pick_order.reverse();
        for path in &pick_order {
            library_fixture_item(path)
                .model
                .run(|model| model.toggle_select());
        }
        let reselected = pick_order.remove(0);
        library_fixture_item(&reselected)
            .model
            .run(|model| model.toggle_select());
        assert_eq!(
            sink().library_selected.get_untracked(),
            2,
            "deselecting a capture must remove only that capture"
        );
        for (index, path) in pick_order.iter().enumerate() {
            let fields = library_fixture_item(path).fields.get_untracked();
            assert!(
                fields.is_selected,
                "still-picked capture {path:?} lost its selection"
            );
            assert_eq!(
                fields.selection_order,
                index + 1,
                "deselecting must close the selection-order gap"
            );
        }
        library_fixture_item(&reselected)
            .model
            .run(|model| model.toggle_select());
        pick_order.push(reselected);
        for (index, path) in pick_order.iter().enumerate() {
            let fields = library_fixture_item(path).fields.get_untracked();
            assert!(
                fields.is_selected,
                "reselected capture {path:?} is not selected"
            );
            assert_eq!(
                fields.selection_order,
                index + 1,
                "reselection must append the capture to pick order"
            );
        }
        *saved_order.borrow_mut() = pick_order;
        test.line("library Copy represented a recording as a file");
        500
    });
    let order_for_copy = selected_order.clone();
    script.step(move |_| {
        assert_eq!(sink().library_selected.get_untracked(), 3);
        let first = order_for_copy.borrow()[0].clone();
        library_fixture_item(&first).model.run(|model| model.copy());
        1_000
    });
    let saved_files = copied_files.clone();
    let video_bytes = original_video.clone();
    script.step(move |test| {
        let Some(Pasted::Files(files)) = clipboard::read(0).expect("read selected file URLs") else {
            panic!("the selected captures were not copied as files");
        };
        assert_eq!(files.len(), 3);
        let actual_order = files
            .iter()
            .map(|path| {
                path.file_stem()
                    .expect("copied capture has a filename")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>();
        let expected_order = selected_order
            .borrow()
            .iter()
            .map(|path| {
                path.file_stem()
                    .expect("selected capture has a filename")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            actual_order, expected_order,
            "bulk copy must preserve pick order after deselect/reselect"
        );
        let tmp = test.path("tmp").canonicalize().unwrap();
        let pointer = files.iter().find(|path| path.file_name().is_some_and(|name| name == POINTER)).expect("copied pointer image");
        let saved = files.iter().find(|path| path.file_name().is_some_and(|name| name == SAVED)).expect("copied saved image");
        for path in [pointer, saved] {
            assert!(path.canonicalize().unwrap().starts_with(&tmp));
        }
        let pointer_image = image::open(pointer).unwrap().to_rgba8();
        assert_eq!(pointer_image.dimensions(), (5, 4));
        assert_eq!(pointer_image.get_pixel(1, 1).0, [255, 0, 0, 255]);
        assert_eq!(image::open(saved).unwrap().dimensions(), (7, 6));
        let video = std::fs::canonicalize(library_fixture_path(VIDEO)).unwrap();
        assert!(files.contains(&video));
        assert_eq!(std::fs::read(&video).unwrap(), *video_bytes.borrow());
        assert_eq!(image::open(library_fixture_path(POINTER)).unwrap().to_rgba8().get_pixel(1, 1).0, [50, 40, 30, 255]);
        assert!(library_fixture_path(POINTER).with_extension("cursor.png").exists());
        assert!(library_fixture_path(POINTER).with_extension("cursor.json").exists());
        *saved_files.borrow_mut() = files;
        std::fs::write(library_fixture_path(SAVED).with_extension("jsd"), b"invalid edits").unwrap();
        library_fixture_item(&library_fixture_path(SAVED)).model.run(|model| model.copy());
        test.line("multi-selection copied flattened snapshots and retained the original files");
        1_000
    });
    script.step(move |test| {
        assert!(sink().status.get_untracked().starts_with("Copy failed:"), "{}", sink().status.get_untracked());
        let Some(Pasted::Files(files)) = clipboard::read(0).expect("read the previous file URLs") else {
            panic!("a failed copy replaced the previous clipboard");
        };
        assert_eq!(files, *copied_files.borrow());
        let edits = jiffshot_doc::Document::blank(7, 6, jiffshot_doc::Rgba::WHITE);
        jiffshot_doc::io::save_document(&edits, &library_fixture_path(SAVED).with_extension("jsd")).unwrap();
        crate::app::act(|app| {
            app.clear_library_selection();
            app.library_action(&library_fixture_path(POINTER), "copy", None);
            clipboard::copy_text("newer clipboard content", 0).unwrap();
        }).unwrap();
        test.line("failed preparation left the previous clipboard intact");
        1_000
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().starts_with("Copy cancelled because the clipboard changed"), "{}", sink().status.get_untracked());
        assert!(matches!(clipboard::read(0).unwrap(), Some(Pasted::Text(text)) if text == "newer clipboard content"));
        crate::app::act(|app| {
            app.retry_library_copy_for_selftest(library_fixture_path(POINTER)).expect("queue a copy while the editor is busy");
        }).unwrap();
        test.line("a newer clipboard change was not overwritten");
        500
    });
    script.step(|test| {
        let Some(Pasted::Image { width, height, rgba }) = clipboard::read(0).expect("read the retried copy") else {
            panic!("the busy copy was not delivered");
        };
        assert_eq!((width, height), (5, 4));
        assert_eq!(&rgba[(5 + 1) * 4..(5 + 2) * 4], &[255, 0, 0, 255]);
        assert!(sink().status.get_untracked().starts_with("Copied the image"), "{}", sink().status.get_untracked());
        crate::app::act(|app| {
            app.library_action(&library_fixture_path(POINTER), "copy", None);
            app.library_action(&library_fixture_path(SAVED), "copy", None);
        }).unwrap();
        test.line("library Copy retried while the editor was busy");
        1_000
    });
    script.step(|test| {
        let Some(Pasted::Image { width, height, .. }) = clipboard::read(0).expect("read the latest copy") else {
            panic!("the latest request did not copy an image");
        };
        assert_eq!((width, height), (7, 6), "an earlier request overwrote the latest copy");
        let edits = library_fixture_path(SAVED).with_extension("jsd");
        crate::app::act(|app| {
            app.open_path(&edits);
            app.resize_to(11, 10);
        }).unwrap();
        library_fixture_item(&library_fixture_path(SAVED)).model.run(|model| model.copy());
        test.line("the latest library Copy request won");
        1_000
    });
    script.step(|test| {
        let Some(Pasted::Image { width, height, .. }) = clipboard::read(0).expect("read the directly opened edits") else {
            panic!("the directly opened edits were not copied");
        };
        assert_eq!((width, height), (11, 10));
        let edits = library_fixture_path(SAVED).with_extension("jsd");
        assert_eq!(jiffshot_doc::io::load_document(&edits).unwrap().size(), (7, 6));
        if env("JIFFSHOT_UITEST_LIBRARY_COPY_AUTOSAVE_FAILURE").is_some() {
            std::fs::rename(&edits, edits.with_extension("jsd.saved")).expect("preserve the previous edits");
            std::fs::create_dir(&edits).expect("block the final autosave");
            test.line("blocked the final autosave without changing the prior document");
        }
        test.line("library Copy included unsaved edits opened directly as a document");
        0
    });
    script
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct LibraryDragFixture {
    window: Option<rustolonia::Window>,
    number: isize,
    gate: Option<std::sync::mpsc::Sender<()>>,
    receiver: Option<std::process::Child>,
    receiver_error: Option<String>,
    global_drag: Option<platform::GlobalDrag>,
    previous_events: usize,
    token: i64,
}

#[cfg(target_os = "macos")]
impl LibraryDragFixture {
    fn mount(&mut self, path: &Path) {
        let scope = super::scope().expect("the application scope is unavailable");
        let key = library_fixture_item(path).key;
        let window = super::main_window::library_tile_for_selftest(&scope, key).expect("mount the library drag tile");
        let handle = scope.platform_handle(&window).expect("get the fixture window handle");
        self.number = crate::mac_window::number(handle).expect("get the fixture window number") as isize;
        crate::mac_window::activate(handle).expect("activate the fixture window");
        self.window = Some(window);
    }

    fn mouse(&self, kind: objc2_app_kit::NSEventType, x: f64, y: f64) {
        platform::post_drag_mouse(self.number, kind, x, y).expect("send a mouse event to the fixture window");
    }

    fn click(&self, move_distance: f64) {
        use objc2_app_kit::NSEventType;
        self.mouse(NSEventType::LeftMouseDown, 50.0, 50.0);
        if move_distance != 0.0 {
            self.mouse(NSEventType::LeftMouseDragged, 50.0 + move_distance, 50.0);
        }
        self.mouse(NSEventType::LeftMouseUp, 50.0 + move_distance, 50.0);
    }

    fn start_pending(&mut self, path: &Path) {
        use crate::file_drag_macos::TestEvent;
        use objc2_app_kit::NSEventType;
        assert!(self.gate.is_none(), "a previous fixture preparation is still held");
        let previous = crate::file_drag_macos::events_for_selftest().len();
        self.gate = Some(crate::file_drag_macos::hold_preparation_for_selftest());
        self.mouse(NSEventType::LeftMouseDown, 50.0, 50.0);
        self.mouse(NSEventType::LeftMouseDragged, 70.0, 50.0);
        let events = crate::file_drag_macos::events_for_selftest();
        let preparing = events.get(previous..).unwrap_or_default().iter().filter_map(|event| match event {
            TestEvent::Preparing { token, path: actual } => Some((*token, actual)),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(preparing.len(), 1, "the tile did not begin exactly one drag: {events:?}");
        assert_eq!(preparing[0].1, path);
        self.token = preparing[0].0;
    }

    fn release_preparation(&mut self) {
        self.gate.take().expect("the fixture preparation was not held").send(()).expect("release the fixture preparation");
    }

    fn start_global_pending(&mut self) {
        assert!(self.gate.is_none(), "a previous fixture preparation is still held");
        self.previous_events = crate::file_drag_macos::events_for_selftest().len();
        self.gate = Some(crate::file_drag_macos::hold_preparation_for_selftest());
        self.global_drag = Some(platform::GlobalDrag::begin(self.number).expect("start the controlled global drag"));
    }

    fn check_global_pending(&mut self, path: &Path) {
        use crate::file_drag_macos::TestEvent;
        let events = crate::file_drag_macos::events_for_selftest();
        let preparing = events.get(self.previous_events..).unwrap_or_default().iter().filter_map(|event| match event {
            TestEvent::Preparing { token, path: actual } => Some((*token, actual)),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(preparing.len(), 1, "the native gesture did not begin exactly one drag: {events:?}");
        assert_eq!(preparing[0].1, path);
        self.token = preparing[0].0;
    }
}

#[cfg(target_os = "macos")]
fn assert_drag_completed(token: i64) {
    use crate::file_drag_macos::TestEvent;
    let events = crate::file_drag_macos::events_for_selftest();
    let completions = events.iter().filter_map(|event| match event {
        TestEvent::Completed { token: actual, effect, status } if *actual == token => Some((*effect, *status)),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(completions, [(0, 0)], "expected one successful no-drop completion: {events:?}");
}

#[cfg(target_os = "macos")]
fn assert_stale_drag_discarded(token: i64) {
    use crate::file_drag_macos::TestEvent;
    let events = crate::file_drag_macos::events_for_selftest();
    assert!(!events.iter().any(|event| matches!(event, TestEvent::Submitted { token: actual, .. } if *actual == token)),
        "a cancelled preparation was submitted: {events:?}");
    let discarded = events.iter().filter_map(|event| match event {
        TestEvent::Discarded { token: actual, files } if *actual == token => Some(files),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(discarded.len(), 1, "the stale preparation was not discarded: {events:?}");
    assert!(!discarded[0].is_empty());
    assert!(discarded[0].iter().all(|path| !path.exists()), "cancelled exports were retained: {:?}", discarded[0]);
}

#[cfg(target_os = "macos")]
fn library_drag_script() -> Script {
    use crate::file_drag_macos::TestEvent;
    use objc2_app_kit::NSEventType;

    const FIRST: &str = "first.png";
    const SECOND: &str = "second 雪.png";
    let fixture = Rc::new(RefCell::new(LibraryDragFixture::default()));
    let selected_order = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
    let mut script = Script(VecDeque::new());

    let state = fixture.clone();
    script.wait(800).step(move |test| {
        let folder = empty_scratch_library(test).join("2026-01");
        std::fs::create_dir(&folder).expect("create the scratch capture folder");
        for (name, width, height) in [(FIRST, 3, 2), (SECOND, 5, 4)] {
            jiffshot_capture::Frame::new(width, height).save_png(&folder.join(name)).expect("save the synthetic capture");
        }
        crate::app::act(|app| {
            app.refresh_library();
            app.open_path(&folder.join(FIRST));
        }).expect("open the first capture");
        platform::observe_native_file_drag().expect("install the native drag observer");
        state.borrow_mut().mount(&folder.join(SECOND));
        test.line("mounted the production library tile in an isolated window");
        1_000
    });
    let state = fixture.clone();
    script.step(move |_| {
        assert!(crate::file_drag_macos::registered_for_selftest(&library_fixture_path(SECOND)) > 0);
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (3, 2));
        state.borrow().click(2.0);
        500
    });
    let state = fixture.clone();
    script.step(move |test| {
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (5, 4), "a below-threshold gesture did not open the tile");
        assert!(crate::file_drag_macos::events_for_selftest().is_empty(), "a below-threshold gesture began a drag");
        crate::app::act(|app| app.open_path(&library_fixture_path(FIRST))).expect("reopen the first capture");
        state.borrow_mut().start_pending(&library_fixture_path(SECOND));
        test.line("a below-threshold gesture preserved the normal tile click");
        1_000
    });
    let state = fixture.clone();
    script.step(move |test| {
        assert!(crate::file_drag_macos::preparation_waiting_for_selftest(), "the preparation worker did not reach the fixture gate");
        assert!(crate::file_drag_macos::has_pending().expect("inspect pending drags"));
        crate::app::act(|app| app.exit()).expect("request quit during preparation");
        let toast = sink().toast.get_untracked();
        assert!(toast.contains("Could not quit Jiffshot") && toast.contains("library drag"), "{toast}");
        {
            let fixture = state.borrow();
            fixture.mouse(NSEventType::LeftMouseDragged, 51.0, 50.0);
            fixture.mouse(NSEventType::LeftMouseUp, 51.0, 50.0);
            assert_eq!(super::canvas().expect("editor canvas").document_size(), (3, 2), "a completed drag gesture also opened the tile");
            assert_drag_completed(fixture.token);
        }
        state.borrow_mut().release_preparation();
        test.line("pending drag vetoed quit and suppressed a return-inside tap");
        1_500
    });
    let state = fixture.clone();
    script.step(move |test| {
        let state = state.borrow();
        assert_stale_drag_discarded(state.token);
        assert!(!crate::file_drag_macos::has_pending().expect("inspect finished drags"));
        state.click(0.0);
        test.line("late preparation was discarded after button release");
        500
    });
    let saved_order = selected_order.clone();
    script.step(move |test| {
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (5, 4), "the next normal click did not recover");
        assert!(library_fixture_item(&library_fixture_path(SECOND)).fields.get_untracked().is_selected);
        crate::app::act(|app| {
            app.open_path(&library_fixture_path(FIRST));
            app.resize_to(9, 8);
            app.clear_library_selection();
        }).expect("edit the first capture");
        let mut pick_order = sink()
            .library
            .get_untracked()
            .into_iter()
            .map(|item| item.fields.get_untracked().path_identity)
            .filter(|path| {
                [FIRST, SECOND]
                    .iter()
                    .any(|name| path == &library_fixture_path(name))
            })
            .collect::<Vec<_>>();
        assert_eq!(pick_order.len(), 2, "both drag fixtures must be visible");
        pick_order.reverse();
        for path in &pick_order {
            library_fixture_item(path)
                .model
                .run(|model| model.toggle_select());
        }
        for (index, path) in pick_order.iter().enumerate() {
            let fields = library_fixture_item(path).fields.get_untracked();
            assert!(
                fields.is_selected,
                "picked drag capture {path:?} is not selected"
            );
            assert_eq!(
                fields.selection_order,
                index + 1,
                "drag selection ordinal must follow pick order"
            );
        }
        *saved_order.borrow_mut() = pick_order;
        test.line("normal clicks recovered after cancellation");
        500
    });
    let state = fixture.clone();
    script.step(move |_| {
        assert_eq!(sink().library_selected.get_untracked(), 2);
        state.borrow_mut().start_pending(&library_fixture_path(SECOND));
        1_000
    });
    let state = fixture.clone();
    script.step(move |_| {
        assert!(crate::file_drag_macos::preparation_waiting_for_selftest(), "the multi-file worker did not reach the gate");
        platform::cancel_next_native_file_drag();
        state.borrow_mut().release_preparation();
        2_500
    });
    let state = fixture.clone();
    script.step(move |test| {
        let token = state.borrow().token;
        assert_drag_completed(token);
        let events = crate::file_drag_macos::events_for_selftest();
        let submissions = events.iter().filter_map(|event| match event {
            TestEvent::Submitted { token: actual, files } if *actual == token => Some(files),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(submissions.len(), 1, "the multi-file drag was not submitted exactly once: {events:?}");
        let submitted_order = submissions[0]
            .iter()
            .map(|path| {
                path.file_stem()
                    .expect("dragged capture has a filename")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>();
        let expected_order = selected_order
            .borrow()
            .iter()
            .map(|path| {
                path.file_stem()
                    .expect("selected capture has a filename")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            submitted_order, expected_order,
            "multi-file drag must preserve pick order"
        );
        let observations = platform::native_file_drags();
        assert_eq!(observations.len(), 1, "expected one native drag session: {observations:?}");
        let observed = observations[0].as_ref().expect("the isolated receiver could not read the native drag");
        assert!(observed.retained_mouse_down, "the native drag did not retain the originating mouse-down");
        assert!(observed.copy_only, "the native drag exposed a non-copy operation");
        assert_eq!(observed.files, *submissions[0], "the native receiver saw different file URLs");
        assert_eq!(observed.files.len(), 2);
        for (file, size) in observed.files.iter().zip(&observed.image_sizes) {
            let name = file.file_name().unwrap().to_string_lossy();
            let expected = if name == FIRST { (9, 8) } else if name == SECOND { (5, 4) } else { panic!("unexpected drag file: {file:?}") };
            assert_eq!(*size, Some(expected), "the drag did not include the expected snapshot");
            assert!(!file.exists(), "a cancelled drag retained an export: {file:?}");
        }
        assert_eq!(image::image_dimensions(library_fixture_path(FIRST)).unwrap(), (3, 2));
        assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true));
        assert!(!crate::file_drag_macos::has_pending().expect("inspect finished drags"));
        if env("JIFFSHOT_UITEST_DRAG_DROP").is_some() {
            platform::GlobalDrag::raise_global_drag_window(state.borrow().number).expect("raise the global drag fixture");
        } else {
            state.borrow_mut().start_pending(&library_fixture_path(SECOND));
        }
        test.line("AppKit received two Copy-only URLs, including the current unsaved edits; Escape cancelled once");
        1_000
    });
    if env("JIFFSHOT_UITEST_DRAG_DROP").is_some() {
        let state = fixture.clone();
        script.step(move |_| {
            state.borrow_mut().start_global_pending();
            1_000
        });
        let state = fixture.clone();
        script.step(move |_| {
            state.borrow_mut().global_drag.as_mut().expect("the global drag fixture is unavailable")
                .move_to_threshold().expect("move the controlled drag past its threshold");
            1_000
        });
        let state = fixture.clone();
        script.step(move |_| {
            state.borrow_mut().check_global_pending(&library_fixture_path(SECOND));
            500
        });
    }
    let state = fixture.clone();
    script.step(move |_| {
        assert!(crate::file_drag_macos::preparation_waiting_for_selftest(), "the active-drag worker did not reach the gate");
        state.borrow_mut().release_preparation();
        1_500
    });
    let state = fixture.clone();
    script.step(move |test| {
        let mut state = state.borrow_mut();
        let observations = platform::native_file_drags();
        assert_eq!(observations.len(), 2, "the second native drag did not start: {observations:?}");
        let observed = observations[1].as_ref().expect("the active drag receiver could not read its file URLs");
        assert_eq!(observed.files.len(), 2, "the active drag did not contain both images");
        for (file, size) in observed.files.iter().zip(&observed.image_sizes) {
            let name = file.file_name().unwrap().to_string_lossy();
            let expected = if name == FIRST { (9, 8) } else if name == SECOND { (5, 4) } else { panic!("unexpected drag file: {file:?}") };
            assert_eq!(*size, Some(expected), "the active drag did not contain the expected snapshot");
        }
        assert!(observed.files.iter().all(|path| path.exists()), "active drag exports were removed prematurely");
        assert!(crate::file_drag_macos::has_pending().expect("inspect active drag"));
        assert!(!crate::file_drag_macos::events_for_selftest().iter().any(|event| matches!(event,
            TestEvent::Completed { token, .. } if *token == state.token)), "the active drag completed prematurely");
        crate::app::act(|app| app.exit()).expect("request quit during the native drag");
        let toast = sink().toast.get_untracked();
        assert!(
            toast.contains("Could not quit Jiffshot") && toast.contains("library drag"),
            "{toast}"
        );
        crate::app::act(|app| app.library_view(|view| view.thumb += 1.0))
            .expect("rebuild the library during a native drag");
        assert!(crate::file_drag_macos::has_pending().expect("inspect the retained native drag"));
        if let Some(receiver) = std::env::var_os("JIFFSHOT_UITEST_DRAG_RECEIVER") {
            let mut command = std::process::Command::new(receiver);
            for (file, size) in observed.files.iter().zip(&observed.image_sizes) {
                let (width, height) = size.expect("the active drag image has no size");
                command.arg(file).arg(width.to_string()).arg(height.to_string());
            }
            if env("JIFFSHOT_UITEST_DRAG_DROP").is_some() {
                let path = std::env::var_os("JIFFSHOT_UITEST_DRAG_RECEIVER_STARTED_FILE")
                    .expect("the receiver-started marker is unavailable");
                std::fs::write(path, b"started").expect("record the fixture receiver start");
                command.env("JIFFSHOT_UITEST_DRAG_SOURCE_PID", std::process::id().to_string());
            }
            state.receiver = Some(command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
                .spawn().expect("start the external drag pasteboard receiver"));
        }
        test.line("active drag retained its exports while quit and library rebuild were requested");
        if env("JIFFSHOT_UITEST_DRAG_DROP").is_some() { 8_000 } else { 5_000 }
    });
    let state = fixture.clone();
    script.step(move |test| {
        let mut state = state.borrow_mut();
        if let Some(mut receiver) = state.receiver.take() {
            if receiver.try_wait().expect("inspect the drag receiver").is_none() {
                receiver.kill().expect("stop the stalled drag receiver");
                receiver.wait().expect("reap the stalled drag receiver");
                state.receiver_error = Some("the external drag receiver did not finish".into());
            }
            let result = receiver.wait_with_output().expect("collect the drag receiver output");
            if env("JIFFSHOT_UITEST_DRAG_DROP").is_some() {
                let path = std::env::var_os("JIFFSHOT_UITEST_DRAG_RECEIVER_FINISHED_FILE")
                    .expect("the receiver-finished marker is unavailable");
                std::fs::write(path, b"finished").expect("record the fixture receiver completion");
            }
            if let Some(mut drag) = state.global_drag.take() {
                if let Err(error) = drag.finish() {
                    platform::post_drag_escape(state.number).expect("cancel the interrupted external drag");
                    state.receiver_error = Some(error);
                }
            }
            if !result.status.success() {
                platform::post_drag_escape(state.number).expect("cancel the failed external drag");
                if state.receiver_error.is_none() {
                    state.receiver_error = Some(format!("external drag receiver failed: {}", String::from_utf8_lossy(&result.stderr)));
                }
            } else if state.receiver_error.is_none() {
                if env("JIFFSHOT_UITEST_DRAG_DROP").is_some() {
                    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "external AppKit receiver accepted both dragged images");
                    test.line("an external AppKit application accepted both dragged snapshots");
                } else {
                    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "external process read both active drag URLs and their images");
                    test.line("an external process read the active AppKit drag pasteboard");
                }
            }
        }
        if state.receiver_error.is_none() && env("JIFFSHOT_UITEST_DRAG_DROP").is_none() {
            assert!(platform::close_owned_window(state.number), "could not close the active drag owner");
            platform::post_drag_escape(state.number).expect("cancel the active drag");
            state.window.take();
        }
        2_500
    });
    let state = fixture.clone();
    script.step(move |test| {
        let mut state = state.borrow_mut();
        assert!(!crate::file_drag_macos::has_pending().expect("inspect the finished native drag"));
        if let Some(error) = state.receiver_error.take() {
            let completed = crate::file_drag_macos::events_for_selftest().into_iter()
                .filter(|event| matches!(event, TestEvent::Completed { token, .. } if *token == state.token))
                .count();
            assert_eq!(completed, 1, "the failed fixture drag did not complete exactly once");
            if env("JIFFSHOT_UITEST_DRAG_RECEIVER_EXIT_AFTER_WARP").is_some() {
                assert_drag_completed(state.token);
                let observations = platform::native_file_drags();
                let observed = observations[1].as_ref().expect("the failed drag's native session");
                assert!(observed.files.iter().all(|path| !path.exists()), "failed-drag exports were retained");
            }
            assert!(platform::close_owned_window(state.number), "could not close the failed drag owner");
            state.window.take();
            test.line(format!("failed external drag cleaned up: {error}"));
            panic!("{error}");
        }
        let observations = platform::native_file_drags();
        let observed = observations[1].as_ref().expect("the active drag receiver");
        if env("JIFFSHOT_UITEST_DRAG_DROP").is_some() {
            let completions = crate::file_drag_macos::events_for_selftest().into_iter().filter_map(|event| match event {
                TestEvent::Completed { token, effect, status } if token == state.token => Some((effect, status)),
                _ => None,
            }).collect::<Vec<_>>();
            assert_eq!(completions, [(1, 0)], "expected one successful copied-drag completion");
            assert!(observed.files.iter().all(|path| path.exists()), "copied drag exports were removed prematurely");
            assert!(platform::close_owned_window(state.number), "could not close the copied drag owner");
            state.window.take();
            test.line("a copied drag retained its snapshots after native completion");
        } else {
            assert_drag_completed(state.token);
            assert!(observed.files.iter().all(|path| !path.exists()), "finished no-drop exports were not removed");
            test.line("active owner closure waited for one native completion before removing exports");
        }
        state.mount(&library_fixture_path(SECOND));
        1_000
    });
    let state = fixture.clone();
    script.step(move |_| {
        state.borrow_mut().start_pending(&library_fixture_path(SECOND));
        1_000
    });
    let state = fixture.clone();
    script.step(move |test| {
        assert!(crate::file_drag_macos::preparation_waiting_for_selftest(), "the close-race worker did not reach the gate");
        let mut state = state.borrow_mut();
        assert!(platform::close_owned_window(state.number), "could not close the drag fixture window");
        assert_drag_completed(state.token);
        state.window.take();
        state.release_preparation();
        test.line("closing the owner cancelled the pending gesture");
        1_500
    });
    let state = fixture.clone();
    script.step(move |test| {
        let mut state = state.borrow_mut();
        assert_stale_drag_discarded(state.token);
        assert!(!crate::file_drag_macos::has_pending().expect("inspect closed-owner drags"));
        state.mount(&library_fixture_path(SECOND));
        test.line("closing the owner discarded the late snapshots");
        1_000
    });
    let state = fixture.clone();
    script.step(move |_| {
        state.borrow_mut().start_pending(&library_fixture_path(SECOND));
        1_000
    });
    let state = fixture.clone();
    script.step(move |test| {
        assert!(
            crate::file_drag_macos::preparation_waiting_for_selftest(),
            "the rebuild-race worker did not reach the gate"
        );
        crate::app::act(|app| app.library_view(|view| view.thumb += 1.0))
            .expect("rebuild the library");
        let mut state = state.borrow_mut();
        assert_drag_completed(state.token);
        state.release_preparation();
        test.line("rebuilding the library cancelled the pending gesture");
        1_500
    });
    let state = fixture.clone();
    script.step(move |test| {
        let mut state = state.borrow_mut();
        assert_stale_drag_discarded(state.token);
        assert!(!crate::file_drag_macos::has_pending().expect("inspect rebuilt drags"));
        assert!(crate::file_drag_macos::registered_for_selftest(&library_fixture_path(SECOND)) > 0, "rebuilt library tiles did not re-register");
        assert!(platform::close_owned_window(state.number), "could not close the rebuilt fixture window");
        state.window.take();
        platform::stop_observing_native_file_drag().expect("restore the native drag method");
        test.line("rebuilt tiles re-registered and stale snapshots were removed");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn permissions_script() -> Script {
    use jiffshot_capture::macos::permissions::Permission;
    use super::permissions_macos::windows_for_selftest;

    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        assert!(windows_for_selftest().is_empty(), "startup must not show permission guidance");
        super::main_window().expect("editor window").hide().expect("hide the editor");
        test.line("startup did not request or warn about permissions");
        150
    });
    for (index, permission) in [
        Permission::ScreenRecording, Permission::Accessibility, Permission::Camera,
        Permission::Microphone, Permission::Automation,
    ].into_iter().enumerate() {
        script.step(move |_| {
            std::thread::spawn(move || {
                for _ in 0..10 {
                    assert_eq!(permission.denied().kind(), std::io::ErrorKind::PermissionDenied);
                }
            }).join().expect("report a synthetic denial from a worker");
            300
        });
        script.step(move |test| {
            let windows = windows_for_selftest();
            assert_eq!(windows.len(), index + 1, "duplicate denials must reuse the guidance window");
            let window = &windows.iter().find(|(kind, _)| *kind == permission).expect("guidance window").1;
            assert!(window.is_visible().unwrap(), "guidance must show with the editor hidden");
            assert_eq!(window.title().unwrap().unwrap(), format!("Jiffshot needs {} access", permission.name()));
            window.close().expect("dismiss guidance using its close control");
            test.line(format!("{} denial showed one guidance window with the editor hidden", permission.name()));
            150
        });
        script.step(move |_| {
            let windows = windows_for_selftest();
            let window = &windows.iter().find(|(kind, _)| *kind == permission).unwrap().1;
            assert!(!window.is_visible().unwrap(), "dismissal must not keep the guidance visible");
            let _ = permission.denied();
            150
        });
        script.step(move |test| {
            let windows = windows_for_selftest();
            assert_eq!(windows.len(), index + 1, "retry must not leak windows or subscriptions");
            let window = &windows.iter().find(|(kind, _)| *kind == permission).unwrap().1;
            assert!(window.is_visible().unwrap(), "a later denial must reopen guidance");
            window.close().unwrap();
            test.line(format!("{} guidance dismissed and reopened on a later denied attempt", permission.name()));
            150
        });
    }
    script
}

#[cfg(target_os = "macos")]
fn fonts_script() -> Script {
    use jiffshot_doc::object::{Kind, Style};
    use jiffshot_doc::{Box2, Document, Rgba};

    const FAMILY: &str = "Jiffshot missing\u{1f}family 621be9";
    const SHOWN_FAMILY: &str = "Jiffshot missing family 621be9";
    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        empty_scratch_library(test);
        let mut document = Document::blank(180, 90, Rgba::WHITE);
        document.add(
            Kind::Text { rect: Box2::new(4.0, 4.0, 170.0, 70.0), text: "Visible text".into() },
            Style { font: FAMILY.into(), italic: true, ..Style::default() },
        );
        for name in ["font-fixture.jsd", "font-fixture-copy.jsd"] {
            jiffshot_doc::io::save_document(&document, &test.path(name)).expect("save the synthetic document");
        }
        crate::app::act(|app| app.open_path(&test.path("font-fixture.jsd"))).unwrap();
        150
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains(SHOWN_FAMILY) && status.contains("Opened"), "{status}");
        let toast = sink().toast.get_untracked();
        let fields: Vec<_> = toast.split('\u{1f}').collect();
        assert_eq!(fields.len(), 4, "{toast:?}");
        assert_eq!(fields[1], "Font substitution");
        assert!(fields[2].contains(SHOWN_FAMILY));
        crate::app::act(|app| assert!(app.copy_image_with(|frame, _| {
            assert!(frame.pixels.chunks_exact(4).any(|pixel| pixel[..3] != [255, 255, 255]), "the substitute text was not drawn");
            Ok(())
        }))).unwrap();
        test.line("opening the document reported a sanitized substitution");
        150
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains(SHOWN_FAMILY) && status.contains("Copied the image"), "{status}");
        crate::app::act(|app| assert!(!app.copy_image_with(|_, _| Err(std::io::Error::other("fixture copy failure"))))).unwrap();
        test.line("copying the flattened image reported the substitution");
        150
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains("Copy failed: fixture copy failure"), "{status}");
        let path = test.path("font-export.png");
        crate::app::act(|app| app.run(&format!("export-to:{}", path.display()))).unwrap();
        test.line("a copy failure remained visible");
        150
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains(SHOWN_FAMILY) && status.contains("Exported"), "{status}");
        assert!(test.path("font-export.png").is_file());
        crate::canvas::with_editor(|editor| editor.select(Some(editor.document().objects[0].id))).unwrap();
        crate::app::act(|app| app.flatten_selected()).unwrap();
        test.line("export reported the substitution");
        150
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains(SHOWN_FAMILY) && status.contains("Flattened the selected objects"), "{status}");
        assert!(crate::canvas::with_editor(|editor| editor.document().objects.is_empty()).unwrap());
        crate::app::act(|app| app.open_path(&test.path("font-fixture-copy.jsd"))).unwrap();
        test.line("flattening selected text reported the face before rasterization");
        150
    });
    script.step(|_| {
        crate::app::act(|app| app.flatten_document()).unwrap();
        150
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains(SHOWN_FAMILY) && status.contains("Flattened the document"), "{status}");
        assert!(crate::canvas::with_editor(|editor| editor.document().objects.is_empty()).unwrap());
        crate::app::act(|app| {
            app.set_tool(jiffshot_doc::editor::Tool::Text);
            app.style_edit("font", |style| style.font = FAMILY.into());
        }).unwrap();
        test.line("flattening the document reported the face before rasterization");
        150
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains(SHOWN_FAMILY), "{status}");
        crate::app::act(|app| app.style_edit("font", |style| {
            style.font = "Helvetica Neue".into();
            style.bold = false;
            style.italic = false;
        })).unwrap();
        test.line("changing the text font reported the substitution");
        150
    });
    script.step(|test| {
        assert_eq!(sink().status.get_untracked(), "Font available");
        test.line("choosing an available face cleared the font warning");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn clipboard_script() -> Script {
    use jiffshot_capture::clipboard::Pasted;

    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        empty_scratch_library(test);
        let rgba = image::RgbaImage::from_raw(2, 2, vec![
            255, 0, 0, 128, 0, 0, 255, 255,
            0, 0, 0, 0, 0, 255, 0, 64,
        ]).unwrap();
        let pixmap = jiffshot_doc::io::from_rgba_image(&rgba).unwrap();
        crate::app::act(|app| {
            app.load(jiffshot_doc::Document::new(pixmap), None, None);
            app.copy_image_with(|frame, _| {
                assert_eq!((frame.width, frame.height, frame.alpha), (2, 2, true));
                assert_eq!(frame.pixels, [
                    0, 0, 255, 128, 255, 0, 0, 255,
                    0, 0, 0, 0, 0, 255, 0, 64,
                ]);
                Ok(())
            });
        }).unwrap();
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().starts_with("Copied the image"));
        crate::app::act(|app| {
            app.copy_image_with(|_, _| Err(std::io::Error::other("fixture TIFF refusal")));
        }).unwrap();
        test.line("editor Copy Image delivered the transparent flattened document");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().contains("Copy failed: fixture TIFF refusal"));
        crate::app::act(|app| {
            app.paste_from_clipboard(Ok(Some(Pasted::Image {
                width: 1, height: 1, rgba: vec![0, 255, 0, 128],
            })));
        }).unwrap();
        test.line("editor reported a clipboard write failure");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().starts_with("Pasted a 1 × 1 image"));
        crate::canvas::with_editor(|editor| {
            assert_eq!(editor.document().objects.len(), 1);
            let jiffshot_doc::object::Kind::Image { image, .. } = &editor.document().objects[0].kind else {
                panic!("clipboard image was not pasted as an image object");
            };
            assert_eq!(jiffshot_doc::io::to_rgba_image(image.pixmap.as_ref().unwrap()).as_raw(), &[0, 255, 0, 128]);
        }).expect("editor");
        crate::app::act(|app| {
            assert!(app.copy_with(|_, _| Ok(())));
            app.paste_from_clipboard(Err(std::io::Error::other("fixture read failure")));
        }).unwrap();
        test.line("editor pasted a transparent clipboard image as an editable object");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().contains("Paste failed: fixture read failure"));
        assert_eq!(crate::canvas::with_editor(|e| e.document().objects.len()), Some(1));
        crate::app::act(|app| app.paste_from_clipboard(Ok(None))).unwrap();
        test.line("clipboard read failure did not paste a stale internal object");
        150
    });
    script.step(|test| {
        assert_eq!(sink().status.get_untracked(), "Nothing to paste");
        assert_eq!(crate::canvas::with_editor(|e| e.document().objects.len()), Some(1));
        crate::app::act(|app| {
            app.paste_from_clipboard(Ok(Some(Pasted::Image { width: 2, height: 1, rgba: vec![0; 4] })));
        }).unwrap();
        test.line("an empty clipboard did not paste a stale internal object");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().contains("Paste failed: the clipboard image has invalid"));
        assert_eq!(crate::canvas::with_editor(|e| e.document().objects.len()), Some(1));
        let path = test.path("clipboard-fixture.png");
        let mut frame = jiffshot_capture::Frame::new(1, 1);
        frame.pixels.copy_from_slice(&[0, 0, 255, 255]);
        frame.save_png(&path).unwrap();
        let missing = test.path("missing-clipboard-fixture.png");
        crate::app::act(|app| {
            app.paste_from_clipboard(Ok(Some(Pasted::Files(vec![path, missing]))));
        }).unwrap();
        test.line("invalid clipboard pixels were reported without modifying the document");
        150
    });
    script.step(|test| {
        let status = sink().status.get_untracked();
        assert!(status.contains("Pasted 1 image file(s); could not open") && status.contains("missing-clipboard-fixture.png"), "{status}");
        assert_eq!(crate::canvas::with_editor(|e| e.document().objects.len()), Some(2));
        std::fs::remove_file(test.path("clipboard-fixture.png")).unwrap();
        crate::app::act(|app| {
            app.new_from_clipboard_data(Err(std::io::Error::other("fixture read failure")));
        }).unwrap();
        test.line("partial clipboard file paste reported the missing file");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().contains("New from clipboard failed: fixture read failure"));
        assert_eq!(crate::canvas::with_editor(|e| e.document().objects.len()), Some(2));
        crate::app::act(|app| {
            app.new_from_clipboard_data(Ok(Some(Pasted::Image { width: 2, height: 1, rgba: vec![0; 4] })));
        }).unwrap();
        test.line("new from clipboard reported read failure without replacing the document");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().contains("New from clipboard failed: the image has invalid"));
        assert_eq!(crate::canvas::with_editor(|e| e.document().objects.len()), Some(2));
        crate::canvas::with_editor(|editor| editor.mark_saved()).expect("finish the preceding paste fixture");
        crate::app::act(|app| {
            app.new_from_clipboard_data(Ok(Some(Pasted::Image {
                width: 2, height: 1, rgba: vec![255, 0, 0, 128, 0, 0, 255, 255],
            })));
        }).unwrap();
        test.line("new from clipboard rejected invalid pixels without replacing the document");
        150
    });
    script.step(|test| {
        assert!(sink().status.get_untracked().starts_with("New image from the clipboard (2 × 1)"));
        crate::canvas::with_editor(|editor| {
            let frame = crate::winutil::frame_from_pixmap(&editor.document().flatten());
            assert_eq!((frame.width, frame.height, frame.alpha), (2, 1, true));
            assert_eq!(frame.pixels, [0, 0, 255, 128, 255, 0, 0, 255]);
        }).expect("editor");
        test.line("new from clipboard preserved transparent pixels");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn recent_files_script() -> Script {
    const NAME: &str = "report 雪 \\ # 100%?.png";
    let path = Rc::new(RefCell::new(None::<PathBuf>));
    let uri = Rc::new(RefCell::new(None::<String>));
    let tray = Rc::new(RefCell::new(None::<crate::vm::TrayBinding>));
    let mut script = Script(VecDeque::new());
    let created = path.clone();
    script.wait(800).step(move |test| {
        let library = empty_scratch_library(test);
        let folder = library.join("2026-01");
        std::fs::create_dir(&folder).expect("create the scratch capture folder");
        let image = folder.join(NAME);
        let mut picture = jiffshot_doc::Pixmap::new(54, 34).expect("create a synthetic image");
        picture.fill(tiny_skia::Color::from_rgba8(30, 90, 160, 255));
        picture.save_png(&image).expect("save the synthetic image");
        crate::app::act(|app| {
            app.refresh_library();
            app.open_path(&image);
        }).expect("open the synthetic image");
        *created.borrow_mut() = Some(image);
        500
    });
    let opened = path.clone();
    let remembered = uri.clone();
    let attached = tray.clone();
    script.step(move |test| {
        let image = opened.borrow().clone().expect("synthetic image");
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (54, 34));
        let files = sink().recent_files.get_untracked();
        let recent = files.first().expect("editor recent file").clone();
        assert!(recent.starts_with("file:///") && recent.contains("%5C") && recent.contains("%25"), "{recent}");
        assert_eq!(super::recent_file_name(&recent), NAME);
        assert_eq!(crate::settings::Settings::load().recent.first(), Some(&image), "the recent path was not persisted");
        let binding = crate::vm::TrayBinding::new(crate::tray::TrayModel).expect("attach the tray model");
        assert_eq!(binding.sink.recent_captures.get_untracked().first(), Some(&recent));
        *remembered.borrow_mut() = Some(recent);
        *attached.borrow_mut() = Some(binding);
        call(|model| model.new_image());
        test.line("recent file stored and shown in editor and tray");
        400
    });
    let editor_uri = uri.clone();
    script.step(move |_| {
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (1280, 720));
        let recent = editor_uri.borrow().clone().expect("editor recent URI");
        call(move |model| model.open_recent_file(recent));
        500
    });
    script.step(|test| {
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (54, 34), "editor recent command did not reopen the image");
        assert!(sink().status.get_untracked().contains(NAME), "editor recent command did not report the opened path");
        call(|model| model.new_image());
        test.line("editor recent command reopened the synthetic image");
        400
    });
    let menu = tray;
    script.step(move |_| {
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (1280, 720));
        let tray = menu.borrow();
        super::tray::select_recent_for_selftest(tray.as_ref().expect("tray model"), 0);
        500
    });
    let unchanged = uri.clone();
    script.step(move |test| {
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (54, 34), "tray recent command did not reopen the image");
        assert!(sink().status.get_untracked().contains(NAME), "tray recent command did not report the opened path");
        test.line("tray recent command reopened the synthetic image");
        call(|model| model.open_recent_file("file:///tmp/%ZZ".into()));
        300
    });
    script.step(move |test| {
        assert!(sink().status.get_untracked().contains("invalid percent escape"), "the invalid URI was not reported");
        assert_eq!(sink().recent_files.get_untracked().first(), unchanged.borrow().as_ref(), "the invalid URI changed recent files");
        test.line("invalid recent URI reported without changing recent files");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn library_fixture_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").expect("scratch JIFFSHOT_LIBRARY")).join("2026-01").join(name)
}

#[cfg(target_os = "macos")]
fn library_fixture_item(path: &Path) -> Rc<crate::vm::LibraryItemItem> {
    let path = path.to_str().expect("fixture path is UTF-8");
    sink().library.get_untracked().into_iter()
        .find(|item| item.fields.get_untracked().path == path)
        .expect("fixture capture is not visible in the library")
}

#[cfg(target_os = "macos")]
fn library_script() -> Script {
    const FIRST: &str = "notes-for-review 雪雪.png";
    const SECOND: &str = "slide \\ # 100%?.png";
    const RENAMED: &str = "Renamed 雪 100%.png";
    const RENAMED_CLOSED: &str = "Renamed again 雪.png";
    const DIRECT_RENAMED: &str = "Document source 雪.png";
    let combine_order = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        let library = empty_scratch_library(test);
        let folder = library.join("2026-01");
        std::fs::create_dir(&folder).expect("create the scratch capture folder");
        for (name, width, height) in [(FIRST, 54, 34), (SECOND, 63, 39)] {
            let mut image = jiffshot_doc::Pixmap::new(width, height).expect("create a synthetic image");
            image.fill(tiny_skia::Color::from_rgba8(30, 90, 160, 255));
            image.save_png(&folder.join(name)).expect("save the synthetic image");
        }
        let second = folder.join(SECOND);
        let edits = jiffshot_doc::Document::blank(57, 31, jiffshot_doc::Rgba::WHITE);
        jiffshot_doc::io::save_document(&edits, &second.with_extension("jsd")).expect("save synthetic edits");
        std::fs::write(second.with_extension("cursor.png"), b"synthetic pointer").expect("save synthetic cursor image");
        std::fs::write(second.with_extension("cursor.json"), b"synthetic pointer metadata").expect("save synthetic cursor metadata");
        crate::app::act(|app| {
            assert_eq!(app.library.root, library, "the app is not using the scratch library");
            app.refresh_library();
        }).expect("refresh the scratch library");
        500
    });
    script.step(|test| {
        assert_eq!(sink().library.get_untracked().len(), 2, "the cursor companion must not appear as a capture");
        let first = library_fixture_item(&library_fixture_path(FIRST));
        assert_eq!(first.fields.get_untracked().label, "notes-for-review 雪雪");
        first.model.run(|model| model.set_tags("docs, DOCS; ui test".into()));
        test.line("synthetic captures and Unicode labels are visible");
        400
    });
    script.step(|_| {
        let first = library_fixture_path(FIRST);
        let meta = jiffshot_capture::library::read_meta(&first).expect("new metadata was not saved");
        assert_eq!(meta.tags, ["docs", "ui test"]);
        assert_eq!((meta.width, meta.height), (54, 34));
        assert!(sink().library_filters.get_untracked().contains(&"Tag: docs".to_owned()));
        library_fixture_item(&library_fixture_path(SECOND)).model.run(|model| model.toggle_pin());
        400
    });
    script.step(|test| {
        let second = library_fixture_path(SECOND);
        let meta = jiffshot_capture::library::read_meta(&second).expect("pin metadata was not saved");
        assert!(meta.pinned);
        let items = sink().library.get_untracked();
        assert_eq!(items.first().expect("pinned item").fields.get_untracked().path, second.to_str().unwrap());
        assert!(items.first().unwrap().fields.get_untracked().is_pinned);
        set(sink().library_filter.local(), "Tag: docs".into());
        test.line("tags and pins persisted; pinned item sorted first");
        400
    });
    script.step(|_| {
        let items = sink().library.get_untracked();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].fields.get_untracked().path, library_fixture_path(FIRST).to_str().unwrap());
        assert_eq!(crate::settings::Settings::load().library_view.filter, "Tag: docs");
        set(sink().library_filter.local(), "All".into());
        set(sink().library_search.local(), "100%".into());
        400
    });
    script.step(|test| {
        let items = sink().library.get_untracked();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].fields.get_untracked().path, library_fixture_path(SECOND).to_str().unwrap());
        set(sink().library_search.local(), String::new());
        set(sink().library_sort.local(), "Name".into());
        test.line("tag filtering, persisted filter and filename search worked");
        400
    });
    let saved_combine_order = combine_order.clone();
    script.step(move |_| {
        let mut pick_order = sink()
            .library
            .get_untracked()
            .into_iter()
            .map(|item| item.fields.get_untracked().path_identity)
            .filter(|path| {
                [FIRST, SECOND]
                    .iter()
                    .any(|name| path == &library_fixture_path(name))
            })
            .collect::<Vec<_>>();
        assert_eq!(pick_order.len(), 2, "both combine fixtures must be visible");
        pick_order.reverse();
        for path in &pick_order {
            library_fixture_item(path)
                .model
                .run(|model| model.toggle_select());
        }
        for (index, path) in pick_order.iter().enumerate() {
            let fields = library_fixture_item(path).fields.get_untracked();
            assert!(
                fields.is_selected,
                "picked combine capture {path:?} is not selected"
            );
            assert_eq!(
                fields.selection_order,
                index + 1,
                "combine selection ordinal must follow pick order"
            );
        }
        *saved_combine_order.borrow_mut() = pick_order;
        400
    });
    script.step(|_| {
        assert_eq!(sink().library_selected.get_untracked(), 2);
        for name in [FIRST, SECOND] {
            assert!(library_fixture_item(&library_fixture_path(name)).fields.get_untracked().is_selected);
        }
        library_fixture_item(&library_fixture_path(FIRST)).model.run(|model| model.set_tags("Shared, shared; macOS".into()));
        400
    });
    script.step(|test| {
        for name in [FIRST, SECOND] {
            let meta = jiffshot_capture::library::read_meta(&library_fixture_path(name)).expect("bulk tag metadata");
            assert_eq!(meta.tags, ["Shared", "macOS"]);
        }
        assert_eq!(sink().library_selected.get_untracked(), 2);
        call(|model| model.combine_selected());
        test.line("multi-selection and bulk tagging persisted");
        500
    });
    let expected_combine_order = combine_order.clone();
    script.step(move |test| {
        assert_eq!(
            super::canvas().expect("editor canvas").document_size(),
            (189, 87)
        );
        let combined_sizes = crate::canvas::with_editor(|editor| {
            assert_eq!(
                editor.tool(),
                jiffshot_doc::editor::Tool::Move,
                "Combine must immediately allow dragging image objects"
            );
            assert!(
                editor.document().background().pixels().iter().all(|pixel| pixel.alpha() == 0),
                "combined captures must have a transparent canvas"
            );
            editor
                .document()
                .objects
                .iter()
                .map(|object| {
                    let rect = object.rect().expect("combined image object has bounds");
                    (rect.width() as u32, rect.height() as u32)
                })
                .collect::<Vec<_>>()
        })
        .expect("combined document should be open");
        let expected_sizes = expected_combine_order
            .borrow()
            .iter()
            .map(|path| {
                if path == &library_fixture_path(SECOND) {
                    (57, 31)
                } else {
                    (54, 34)
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(
            combined_sizes, expected_sizes,
            "combine must place image objects in pick order"
        );
        crate::canvas::with_editor(|e| e.mark_saved()).expect("finish the untitled combine fixture");
        library_fixture_item(&library_fixture_path(SECOND))
            .model
            .run(|model| model.open());
        test.line("selected captures combined into two editable objects");
        500
    });
    script.step(|_| {
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (57, 31), "saved edits did not open");
        library_fixture_item(&library_fixture_path(SECOND)).model.run(|model| model.rename("Renamed 雪 100%".into()));
        500
    });
    script.step(|test| {
        let old = library_fixture_path(SECOND);
        let renamed = library_fixture_path(RENAMED);
        for extension in ["png", "json", "jsd", "cursor.png", "cursor.json"] {
            assert!(!old.with_extension(extension).exists(), "old {extension} remained");
            assert!(renamed.with_extension(extension).exists(), "renamed {extension} is missing");
        }
        assert_eq!(std::fs::read(renamed.with_extension("cursor.png")).unwrap(), b"synthetic pointer");
        assert_eq!(std::fs::read(renamed.with_extension("cursor.json")).unwrap(), b"synthetic pointer metadata");
        assert_eq!(jiffshot_doc::io::load_document(&renamed.with_extension("jsd")).unwrap().size(), (57, 31));
        let meta = jiffshot_capture::library::read_meta(&renamed).expect("renamed metadata");
        assert!(meta.pinned);
        assert_eq!(meta.tags, ["Shared", "macOS"]);
        let item = library_fixture_item(&renamed);
        assert!(item.fields.get_untracked().is_current, "renamed capture is not current");
        assert!(item.fields.get_untracked().is_selected, "renamed capture lost its selection");
        assert_eq!(sink().library_selected.get_untracked(), 2);
        assert_eq!(crate::settings::Settings::load().recent.first(), Some(&renamed), "renamed recent path was not persisted");
        assert_eq!(super::recent_file_name(sink().recent_files.get_untracked().first().unwrap()), RENAMED);
        crate::app::act(|app| app.resize_to(58, 32)).expect("resize the open synthetic document");
        call(|model| model.save());
        call(|model| model.clear_library_selection());
        test.line("rename preserved edits, metadata, pointer files, selection and recent path");
        400
    });
    script.step(|_| {
        let renamed = library_fixture_path(RENAMED);
        assert_eq!(jiffshot_doc::io::load_document(&renamed.with_extension("jsd")).unwrap().size(), (58, 32));
        assert!(!library_fixture_path(SECOND).with_extension("jsd").exists(), "saving recreated the old edits file");
        assert_eq!(sink().library_selected.get_untracked(), 0);
        library_fixture_item(&renamed).model.run(|model| model.close());
        400
    });
    script.step(|_| {
        let renamed = library_fixture_path(RENAMED);
        assert_eq!(sink().library.get_untracked().len(), 1);
        assert!(crate::settings::Settings::load().library_view.closed.contains(&renamed));
        set(sink().library_expanded.local(), true);
        400
    });
    script.step(|test| {
        assert_eq!(sink().library.get_untracked().len(), 2, "closed capture is missing from the expanded library");
        assert!(library_fixture_item(&library_fixture_path(RENAMED)).fields.get_untracked().is_pinned);
        library_fixture_item(&library_fixture_path(RENAMED)).model.run(|model| model.rename("Renamed again 雪".into()));
        test.line("saving after rename used the renamed edits file");
        400
    });
    script.step(|_| {
        let old = library_fixture_path(RENAMED);
        let renamed = library_fixture_path(RENAMED_CLOSED);
        let settings = crate::settings::Settings::load();
        assert!(!old.exists() && renamed.exists());
        assert!(!settings.library_view.closed.contains(&old) && settings.library_view.closed.contains(&renamed));
        assert_eq!(settings.recent.first(), Some(&renamed));
        set(sink().library_expanded.local(), false);
        400
    });
    script.step(|_| {
        assert_eq!(sink().library.get_untracked().len(), 1, "the renamed closed capture returned to the tray");
        call(|model| model.show_closed());
        400
    });
    script.step(|test| {
        assert_eq!(sink().library.get_untracked().len(), 2);
        assert!(crate::settings::Settings::load().library_view.closed.is_empty());
        let edits = library_fixture_path(RENAMED_CLOSED).with_extension("jsd");
        crate::app::act(|app| app.open_path(&edits)).expect("open edits directly");
        test.line("renaming a closed capture preserved its tray state and recent path");
        400
    });
    script.step(|_| {
        assert_eq!(super::canvas().expect("editor canvas").document_size(), (58, 32));
        assert_eq!(crate::settings::Settings::load().recent.first(), Some(&library_fixture_path(RENAMED_CLOSED).with_extension("jsd")));
        library_fixture_item(&library_fixture_path(RENAMED_CLOSED)).model.run(|model| model.rename("Document source 雪".into()));
        400
    });
    script.step(|_| {
        let old_edits = library_fixture_path(RENAMED_CLOSED).with_extension("jsd");
        let new_edits = library_fixture_path(DIRECT_RENAMED).with_extension("jsd");
        let recent = crate::settings::Settings::load().recent;
        assert_eq!(recent.first(), Some(&new_edits));
        assert!(recent.contains(&library_fixture_path(DIRECT_RENAMED)));
        assert!(!recent.contains(&old_edits));
        assert!(!old_edits.exists() && new_edits.exists());
        crate::app::act(|app| app.resize_to(59, 33)).expect("resize the directly opened edits");
        call(|model| model.save());
        400
    });
    script.step(|test| {
        let new_edits = library_fixture_path(DIRECT_RENAMED).with_extension("jsd");
        assert_eq!(jiffshot_doc::io::load_document(&new_edits).unwrap().size(), (59, 33));
        assert!(!library_fixture_path(RENAMED_CLOSED).with_extension("jsd").exists());
        std::fs::write(library_fixture_path("Conflicting.json"), b"unrelated metadata").expect("create a companion conflict");
        library_fixture_item(&library_fixture_path(DIRECT_RENAMED)).model.run(|model| model.rename("Conflicting".into()));
        test.line("directly opened edits followed the renamed capture");
        400
    });
    script.step(|test| {
        let conflict = library_fixture_path("Conflicting.json");
        let current = library_fixture_path(DIRECT_RENAMED);
        assert!(sink().status.get_untracked().starts_with("Could not rename:"));
        assert_eq!(std::fs::read(&conflict).unwrap(), b"unrelated metadata");
        assert!(current.exists() && current.with_extension("jsd").exists());
        assert_eq!(crate::settings::Settings::load().recent.first(), Some(&current.with_extension("jsd")));
        std::fs::remove_file(conflict).expect("remove the synthetic conflict");
        for name in [FIRST, DIRECT_RENAMED] {
            library_fixture_item(&library_fixture_path(name)).model.run(|model| model.toggle_select());
        }
        test.line("rename conflicts preserved unrelated files and existing capture state");
        400
    });
    script.step(|_| {
        assert_eq!(sink().library_selected.get_untracked(), 2);
        let first = library_fixture_path(FIRST);
        std::fs::rename(first.with_extension("json"), first.with_extension("json.test-backup")).expect("save fixture metadata");
        std::fs::create_dir(first.with_extension("json")).expect("block metadata write");
        library_fixture_item(&first).model.run(|model| model.set_tags("partly saved".into()));
        400
    });
    script.step(|test| {
        let first = library_fixture_path(FIRST);
        let status = sink().status.get_untracked();
        std::fs::remove_dir(first.with_extension("json")).expect("unblock metadata write");
        std::fs::rename(first.with_extension("json.test-backup"), first.with_extension("json")).expect("restore fixture metadata");
        assert!(status.starts_with("Could not save the capture's details:"), "metadata failure was not reported: {status}");
        assert!(status.contains("1 of 2 updated"), "partial metadata success was not reported: {status}");
        assert_eq!(jiffshot_capture::library::read_meta(&first).unwrap().tags, ["Shared", "macOS"]);
        assert_eq!(jiffshot_capture::library::read_meta(&library_fixture_path(DIRECT_RENAMED)).unwrap().tags, ["partly saved"]);
        test.line("partial metadata write failures are reported");
        std::fs::rename(first.with_extension("json"), first.with_extension("json.test-backup")).expect("save fixture metadata");
        std::fs::write(first.with_extension("json"), b"{invalid").expect("create invalid metadata");
        library_fixture_item(&first).model.run(|model| model.toggle_pin());
        400
    });
    script.step(|test| {
        let first = library_fixture_path(FIRST);
        let status = sink().status.get_untracked();
        let invalid = std::fs::read(first.with_extension("json")).expect("read invalid fixture metadata");
        std::fs::remove_file(first.with_extension("json")).expect("remove invalid fixture metadata");
        std::fs::rename(first.with_extension("json.test-backup"), first.with_extension("json")).expect("restore fixture metadata");
        assert!(status.starts_with("Could not read the capture's details"), "invalid metadata was not reported: {status}");
        assert!(status.contains("invalid capture metadata"), "the metadata error was not described: {status}");
        assert_eq!(invalid, b"{invalid", "invalid metadata was overwritten");
        let other = jiffshot_capture::library::read_meta(&library_fixture_path(DIRECT_RENAMED)).unwrap();
        assert!(other.pinned && other.tags == ["partly saved"], "the failed pin changed another selection");
        test.line("invalid metadata was preserved and did not trigger a bulk pin");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn startup_script() -> Script {
    use super::capture_view::parts::{self, Form, Row, Subscriptions};
    use jiffshot_workflow::{capture, StartupNotice, StartupStatus};
    use rustolonia::{NodeRef, Window};
    use serde_json::{json, Value};

    let original = Rc::new(RefCell::new(None::<StartupStatus>));
    let loaded = original.clone();
    let mut script = Script(VecDeque::new());
    script.wait(1500).step(move |test| {
        let status = capture::startup_status();
        assert_ne!(status.notice, StartupNotice::Unavailable, "production login-item status: {:?}", status.detail);
        if env("JIFFSHOT_UITEST_STARTUP_LEGACY").is_some() {
            assert_eq!(status.notice, StartupNotice::Legacy, "the isolated legacy item was not detected");
        } else {
            assert_ne!(status.notice, StartupNotice::Legacy, "the test HOME must not contain a legacy item");
        }
        let tray = saved_area_tray();
        assert_eq!(tray.sink.run_at_startup.get_untracked(), status.requested);
        assert_eq!(tray.sink.startup_notice.get_untracked(), status.notice);
        *loaded.borrow_mut() = Some(status.clone());
        test.line(format!("packaged login-item status: {:?}, requested {}", status.notice, status.requested));
        run("prefs:capture");
        500
    });
    let for_preferences = original.clone();
    script.step(move |test| {
        let status = for_preferences.borrow().clone().expect("initial login-item status");
        assert!(super::prefs_window::showing_for_selftest(), "Preferences did not open");
        let encoded = sink().prefs.get_untracked();
        let dialog: Value = serde_json::from_str(parts::payload(&encoded).expect("Preferences payload")).expect("Preferences JSON");
        assert_eq!(dialog["startup_initial"], json!(status.requested));
        let tabs = dialog["tabs"].as_array().expect("Preferences tabs");
        let capture_tab = tabs.iter().find(|tab| tab["id"] == "capture").expect("Capture preferences");
        let rows_json = capture_tab["rows"].clone();
        assert_eq!(rows_json[0]["label"], "Run Jiffshot at login");
        assert_eq!(rows_json[0]["value"], json!(status.requested));
        if let Some(detail) = &status.detail {
            assert!(rows_json.as_array().unwrap().iter().any(|row| row["text"] == *detail), "login-item guidance is missing");
        }
        let rows: Vec<Row> = serde_json::from_value(rows_json).expect("Capture preference rows");
        let scope = super::scope().expect("editor scope");
        let mut inputs = Vec::new();
        let owner = NodeRef::<Window>::new();
        let subscriptions = Subscriptions::default();
        let _controls: Vec<_> = rows.iter().map(|row| {
            parts::row(&scope, Form::Prefs, row, owner, &mut inputs, &subscriptions).expect("build a Capture preference")
        }).collect();
        let mut values = parts::values(&inputs).as_array().expect("Capture preference values").clone();
        assert_eq!(values[0], json!(status.requested));
        let delay = values[5].as_i64().expect("capture delay");
        let changed_delay = if delay == 60 { 59 } else { delay + 1 };
        values[5] = json!(changed_delay);
        run(format!("prefs-apply:{}", json!({"capture": values, "_startup_initial": status.requested})));
        test.note = changed_delay.to_string();
        test.line("Preferences shows the login status and submitted an unrelated capture delay");
        700
    });
    let for_refresh = original.clone();
    script.step(move |test| {
        let status = for_refresh.borrow().clone().expect("initial login-item status");
        assert_eq!(jiffshot_workflow::settings_snapshot().delay_seconds.to_string(), test.note, "the capture delay was not saved");
        assert_eq!(capture::startup_status(), status, "saving unrelated preferences changed the login item");
        let capture_view = super::capture().sink.view.get_untracked();
        let simulated = StartupStatus {
            requested: !status.requested,
            notice: StartupNotice::Legacy,
            detail: Some("simulated external change".into()),
        };
        crate::tray::publish_startup(simulated.clone());
        let tray = saved_area_tray();
        assert_eq!(tray.sink.run_at_startup.get_untracked(), simulated.requested);
        assert_eq!(tray.sink.startup_notice.get_untracked(), simulated.notice);
        assert_eq!(super::capture().sink.view.get_untracked(), capture_view, "login status refresh changed the Capture view");
        crate::tray::publish_startup(status);
        test.line("simulated login status refresh updated only tray status");
        0
    });
    if env("JIFFSHOT_UITEST_STARTUP_WATCH").is_some() {
        struct LegacyFixture(PathBuf);
        impl Drop for LegacyFixture {
            fn drop(&mut self) {
                if let Err(error) = std::fs::remove_file(&self.0) {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        FAILED.store(true, Ordering::Release);
                        eprintln!("could not remove the scratch login-item fixture: {error}");
                    }
                }
            }
        }

        let fixture = Rc::new(RefCell::new(None::<LegacyFixture>));
        let view = Rc::new(RefCell::new(None::<String>));
        let create = fixture.clone();
        let before = view.clone();
        script.step(move |test| {
            use std::io::Write as _;
            assert!(env("JIFFSHOT_UITEST_STARTUP_LEGACY").is_none(), "the status watcher requires an initially empty scratch home");
            let ui_dir = test.dir.canonicalize().expect("resolve the test directory");
            let home = PathBuf::from(env("HOME").expect("scratch HOME")).canonicalize().expect("resolve scratch HOME");
            let expected = ui_dir.parent().expect("test parent").join("home").canonicalize().expect("resolve expected scratch home");
            assert_eq!(home, expected, "HOME must be the test directory's sibling named home");
            let agents = home.join("Library/LaunchAgents");
            std::fs::create_dir_all(&agents).expect("create scratch LaunchAgents directory");
            assert!(agents.canonicalize().expect("resolve scratch LaunchAgents").starts_with(&home), "scratch LaunchAgents escaped HOME");
            let path = agents.join("com.devolutions.jiffshot.plist");
            let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).expect("create a new scratch legacy item");
            *create.borrow_mut() = Some(LegacyFixture(path));
            file.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Label</key><string>com.devolutions.jiffshot</string>
<key>ProgramArguments</key><array><string>/usr/bin/true</string></array><key>RunAtLoad</key><true/></dict></plist>"#)
                .expect("write scratch legacy item");
            *before.borrow_mut() = Some(super::capture().sink.view.get_untracked());
            crate::app::hold_capture_state_for_selftest(true);
            test.line("created an unregistered legacy plist under scratch HOME and held the editor busy");
            11_000
        });
        script.step(move |test| {
            let status = capture::startup_status();
            let (_, state) = jiffshot_workflow::capture_state_snapshot().expect("the capture state is unavailable");
            assert_eq!(status.notice, StartupNotice::Legacy);
            assert_eq!(state.startup_notice, status.notice, "the login-item timer did not retain the legacy warning");
            assert_ne!(saved_area_tray().sink.startup_notice.get_untracked(), status.notice,
                "the busy editor published the login-item warning prematurely");
            assert!(crate::app::capture_state_busy_attempts_for_selftest() > 0, "the login-item refresh was not retried");
            super::capture().model.run(|model| model.run("switch:clipboard".into()));
            super::capture().model.run(|model| model.run("switch:clipboard".into()));
            test.line("held the login-item update while newer Capture settings were published");
            700
        });
        script.step(move |test| {
            let (_, state) = jiffshot_workflow::capture_state_snapshot().expect("the capture state is unavailable");
            assert_eq!(state.startup_notice, StartupNotice::Legacy);
            crate::app::hold_capture_state_for_selftest(false);
            test.line("released the busy editor after the login-item and Capture updates");
            700
        });
        let remove = fixture.clone();
        let during = view.clone();
        script.step(move |test| {
            let status = capture::startup_status();
            let tray = saved_area_tray();
            assert_eq!(status.notice, StartupNotice::Legacy);
            assert_eq!(tray.sink.run_at_startup.get_untracked(), status.requested);
            assert_eq!(tray.sink.startup_notice.get_untracked(), status.notice, "the login-item timer did not publish the legacy warning");
            assert_eq!(Some(super::capture().sink.view.get_untracked()), *during.borrow(), "the login-item timer changed the Capture view");
            let fixture = remove.borrow_mut().take().expect("scratch legacy item");
            let path = fixture.0.clone();
            drop(fixture);
            assert!(!path.exists(), "the scratch legacy item was not removed");
            test.line("login-item timer detected the scratch legacy item without changing the Capture view");
            11_000
        });
        let after = view;
        script.step(move |test| {
            let status = original.borrow().clone().expect("initial login-item status");
            let tray = saved_area_tray();
            assert_eq!(capture::startup_status(), status);
            assert_eq!(tray.sink.run_at_startup.get_untracked(), status.requested);
            assert_eq!(tray.sink.startup_notice.get_untracked(), status.notice, "the login-item timer did not clear the legacy warning");
            assert_eq!(Some(super::capture().sink.view.get_untracked()), *after.borrow(), "the login-item timer changed the Capture view");
            test.line("login-item timer cleared the scratch legacy warning");
            0
        });
    }
    script
}

#[cfg(target_os = "macos")]
fn saved_areas_script() -> Script {
    use super::capture_view::parts::{self, Form, Row, Subscriptions};
    use jiffshot_workflow::{panel, settings::Settings};
    use rustolonia::{NodeRef, Window};

    fn values(scope: &AppScope, panel: &panel::Panel) -> Vec<serde_json::Value> {
        let json = serde_json::to_string(&panel.rows).expect("could not serialize the saved-area panel");
        let rows: Vec<Row> = serde_json::from_str(&json).expect("could not read the saved-area panel");
        let mut inputs = Vec::new();
        let owner = NodeRef::<Window>::new();
        let subscriptions = Subscriptions::default();
        let _controls: Vec<_> = rows.iter().map(|row| {
            parts::row(scope, Form::Panel, row, owner, &mut inputs, &subscriptions).expect("could not build a saved-area row")
        }).collect();
        parts::values(&inputs).as_array().expect("panel values are not an array").clone()
    }

    let panel_view = Rc::new(RefCell::new(None));
    let opened = panel_view.clone();
    let mut script = Script(VecDeque::new());
    script.step(move |test| {
        let scope = super::scope().expect("the editor scope is unavailable");
        let mut settings = Settings::default();
        settings.capture_window.fixed_at = Some((-50000, 0));
        settings.fixed_size = (40000, 50000);
        let panel = panel::panel(&settings, "selection", false, "Capture").unwrap();
        let inputs = values(&scope, &panel);
        assert_eq!(inputs.len(), 8);
        assert_eq!((inputs[1].as_i64(), inputs[2].as_i64(), inputs[4].as_i64()), (Some(40000), Some(50000), Some(-50000)));
        assert_eq!(panel::apply(&mut settings, "selection", &inputs, false), panel::Applied::Changed);
        assert_eq!((settings.capture_window.fixed_at, settings.fixed_size), (Some((-50000, 0)), (40000, 50000)));

        settings.schedule_area = Some((-50000, 0, 40000, 50000));
        let panel = panel::panel(&settings, "delay", false, "Capture").unwrap();
        let inputs = values(&scope, &panel);
        assert_eq!(inputs.len(), 11);
        assert_eq!((inputs[6].as_i64(), inputs[8].as_i64(), inputs[9].as_i64()), (Some(-50000), Some(40000), Some(50000)));
        assert_eq!(panel::apply(&mut settings, "delay", &inputs, false), panel::Applied::Changed);
        assert_eq!(settings.schedule_area, Some((-50000, 0, 40000, 50000)));

        let monitor = jiffshot_capture::screen::monitors().into_iter().find(|monitor| monitor.primary).expect("no primary display");
        settings.capture_window.fixed = true;
        settings.capture_window.fixed_at = Some((monitor.rect.x, monitor.rect.y));
        settings.fixed_size = (100, 80);
        let mut panel = panel::panel(&settings, "selection", false, "Capture").unwrap();
        match panel.rows.last_mut() {
            Some(panel::Row::Check { value, .. }) => *value = true,
            _ => panic!("the fixed-position confirmation is missing"),
        }
        let inputs = values(&scope, &panel);
        assert_eq!(panel::apply(&mut settings, "selection", &inputs, false), panel::Applied::Changed);
        assert!(settings.macos_fixed_area.is_some());
        test.line("saved-area controls preserve legacy values and submit explicit confirmation");

        settings.macos_fixed_area.as_mut().unwrap().session_only = true;
        let fixed = panel::panel(&settings, "selection", false, "Capture").unwrap();
        assert!(fixed.rows.iter().any(|row| matches!(row, panel::Row::Note { text, .. } if text.contains("review it again after restarting"))));
        assert_eq!(values(&scope, &fixed).len(), 7);
        let mut scheduled = settings.clone();
        scheduled.schedule_area = Some((monitor.rect.x, monitor.rect.y, 100, 80));
        let mut delay = panel::panel(&scheduled, "delay", false, "Capture").unwrap();
        match delay.rows.last_mut() {
            Some(panel::Row::Check { value, .. }) => *value = true,
            _ => panic!("the scheduled-area confirmation is missing"),
        }
        let inputs = values(&scope, &delay);
        assert_eq!(panel::apply(&mut scheduled, "delay", &inputs, false), panel::Applied::Changed);
        scheduled.macos_schedule_area.as_mut().unwrap().session_only = true;
        let mut delay = panel::panel(&scheduled, "delay", false, "Capture").unwrap();
        assert!(delay.rows.iter().any(|row| matches!(row, panel::Row::Note { text, .. } if text.contains("review it again after restarting"))));
        assert_eq!(values(&scope, &delay).len(), 10);
        test.line("session-only notices build in both saved-area panels");
        assert_eq!(delay.action.as_ref().map(|action| action.id), Some("select-scheduled-area"));
        delay.id = "image:delay".into();
        let json = serde_json::to_string(&delay).unwrap();
        crate::capture_window::show(&scope);
        test.remember_windows();
        *opened.borrow_mut() = Some(super::capture_view::show_delay_for_selftest(&json, 300.0)
            .expect("could not open the Time delay panel").expect("the panel is not scrollable"));
        500
    });
    let scrolled = panel_view.clone();
    script.step(move |test| {
        let view = scrolled.borrow();
        let (scroll, _, _) = view.as_ref().expect("the Time delay panel is unavailable");
        let extent = scroll.extent().expect("could not read the panel extent");
        let viewport = scroll.viewport().expect("could not read the panel viewport");
        let maximum = scroll.scroll_bar_maximum().expect("could not read the panel scroll range");
        assert!(viewport.height > 0.0 && viewport.height <= 301.0, "unexpected panel viewport: {viewport:?}");
        assert!(extent.height > viewport.height && maximum.y > 0.0, "the small panel must scroll: {extent:?}, {viewport:?}");
        scroll.set_offset((0.0, maximum.y)).expect("could not scroll the Time delay panel");
        test.line(format!("Time delay panel extent {:.1}, viewport {:.1}", extent.height, viewport.height));
        250
    });
    script.step(move |test| {
        let (scroll, flyout, _) = panel_view.borrow_mut().take().expect("the Time delay panel is unavailable");
        assert!(scroll.offset().expect("could not read the panel offset").y > 0.0, "the Time delay panel did not scroll");
        let popup = test.new_windows().into_iter().find(|number| !window_rect(*number).is_empty())
            .expect("the Time delay flyout has no visible native window");
        let bounds = window_rect(popup);
        let monitor = jiffshot_capture::screen::monitors().into_iter()
            .find(|monitor| monitor.rect.contains(bounds.center().0, bounds.center().1))
            .expect("the Time delay flyout is not on a display");
        let tolerance = (2.0 * jiffshot_capture::screen::scale_factor()).ceil() as i32;
        assert!(bounds.height <= ((300.0 + 180.0) * jiffshot_capture::screen::scale_factor()).ceil() as i32,
            "the small-display flyout is too tall: {bounds:?}");
        assert!(bounds.x >= monitor.work.x - tolerance && bounds.y >= monitor.work.y - tolerance
            && bounds.right() <= monitor.work.right() + tolerance && bounds.bottom() <= monitor.work.bottom() + tolerance,
            "the Time delay flyout is outside the visible work area: {bounds:?}, {:?}", monitor.work);
        if env("JIFFSHOT_UITEST_SAVED_AREAS_PIXELS").is_some() {
            let frame = jiffshot_capture::screen::grab_window(popup as u32).expect("could not capture the Time delay flyout");
            frame.save_png(&test.path("saved-area-panel.png")).expect("could not save the Time delay flyout");
        }
        flyout.hide().expect("could not close the Time delay panel");
        test.line(format!("small-display Time delay flyout fits and scrolls: {bounds:?}"));
        0
    });
    if env("JIFFSHOT_UITEST_SAVED_AREAS_ENGINE").is_some() {
        add_saved_area_engine_steps(&mut script);
    }
    script
}

/// The editor must come back maximized, or snapped where it was, after a capture and
/// after reopening it: Avalonia re-shows a hidden window in the state it last applied
/// itself, so a maximize from the title bar was lost, and a stale maximize returned.
#[cfg(windows)]
fn editor_placement_steps(s: &mut Script) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsZoomed, ShowWindow, SW_MAXIMIZE, SW_RESTORE};
    fn editor_hwnd() -> HWND {
        main_window().expect("the editor has no native window") as HWND
    }
    s.step(|_| {
        // SAFETY: the editor's live window belongs to this UI thread.
        unsafe { ShowWindow(editor_hwnd(), SW_MAXIMIZE) };
        300
    });
    s.step(|test| {
        let scope = super::scope().expect("the application scope is unavailable");
        let editor = scope.main_window().expect("the editor is unavailable");
        // SAFETY: querying the editor's live window does not retain it.
        let zoomed = || unsafe { IsZoomed(editor_hwnd()) } != 0;
        assert!(zoomed(), "the editor did not maximize");
        drop(jiffshot_capture::visibility::hide().expect("hide application windows"));
        assert!(editor.is_visible().unwrap(), "capture did not restore the maximized editor");
        assert!(zoomed(), "capture restored a maximized editor un-maximized");
        editor.hide().expect("hide the editor to the tray");
        super::before_show(&scope, &editor);
        editor.show().expect("reopen the editor");
        assert!(zoomed(), "reopening restored a maximized editor un-maximized");
        // SAFETY: the editor's live window belongs to this UI thread.
        unsafe { ShowWindow(editor_hwnd(), SW_RESTORE) };
        test.line("editor placement: a maximized editor stays maximized after a capture and after reopening");
        100
    });
    snapped_editor_keeps_its_place(s);
}

/// Sends key presses (and releases, in reverse) as a person would type them.
#[cfg(windows)]
fn send_chord(keys: &[u16]) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    };
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: KEYEVENTF_EXTENDEDKEY | if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&vk| key(vk, false))
        .chain(keys.iter().rev().map(|&vk| key(vk, true)))
        .collect();
    // SAFETY: the inputs are fully initialized and outlive the call.
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    assert_eq!(sent as usize, inputs.len(), "could not send the key presses");
}

/// Brings the editor to the foreground, so keyboard shortcuts reach it.
#[cfg(windows)]
fn focus_editor() {
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_MENU;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, SetForegroundWindow,
    };
    let hwnd = main_window().expect("the editor has no native window") as HWND;
    // SAFETY: plain queries and foreground requests for this process's live window;
    // the input queues are detached again before returning.
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground == hwnd {
            return;
        }
        // A key press, and sharing the foreground window's input queue, let a
        // background process take the foreground.
        send_chord(&[VK_MENU]);
        let theirs = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
        let ours = GetCurrentThreadId();
        let attached = theirs != 0 && theirs != ours && AttachThreadInput(ours, theirs, 1) != 0;
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if attached {
            AttachThreadInput(ours, theirs, 0);
        }
    }
}

/// Snaps the editor to half of its monitor the way a person does, with Win+Left or Win+Right.
#[cfg(windows)]
fn snap_editor(arrow: u16) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_LWIN;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowTextW};
    let hwnd = main_window().expect("the editor has no native window") as HWND;
    for _ in 0..20 {
        // SAFETY: a plain query.
        if unsafe { GetForegroundWindow() } == hwnd {
            break;
        }
        focus_editor();
        std::thread::sleep(Duration::from_millis(100));
    }
    // SAFETY: plain queries into buffers that outlive the calls.
    let foreground = unsafe { GetForegroundWindow() };
    if foreground != hwnd {
        let mut class = [0u16; 128];
        let mut title = [0u16; 128];
        // SAFETY: the buffers are writable for their whole length.
        let (c, t) = unsafe {
            (GetClassNameW(foreground, class.as_mut_ptr(), 128), GetWindowTextW(foreground, title.as_mut_ptr(), 128))
        };
        panic!(
            "the editor is not in the foreground to snap it: {} {:?}",
            String::from_utf16_lossy(&class[..c.max(0) as usize]),
            String::from_utf16_lossy(&title[..t.max(0) as usize])
        );
    }
    send_chord(&[VK_LWIN, arrow]);
}

/// A snapped editor (half of a wide monitor) must come back exactly where it was after a
/// capture, after the Capture button minimized it, and after reopening it from the tray,
/// also when Avalonia itself last maximized it (a maximized startup placement).
#[cfg(windows)]
fn snapped_editor_keeps_its_place(s: &mut Script) {
    use std::cell::Cell;
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed, ShowWindow, SW_SHOWNORMAL};
    fn hwnd() -> isize {
        main_window().expect("the editor has no native window")
    }
    // SAFETY: querying the editor's live window does not retain it.
    let zoomed = || unsafe { IsZoomed(hwnd() as HWND) } != 0;
    let snapped = Rc::new(Cell::new(Rect::new(0, 0, 0, 0)));
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LEFT, VK_RIGHT};
    for maximized_by_avalonia in [false, true] {
        let (label, arrow) = if maximized_by_avalonia {
            ("snapped right after a maximized startup", VK_RIGHT)
        } else {
            ("snapped left from a restored editor", VK_LEFT)
        };
        s.step(move |_| {
            if maximized_by_avalonia {
                let scope = super::scope().expect("the application scope is unavailable");
                let editor = scope.main_window().expect("the editor is unavailable");
                editor.set_window_state(rustolonia::WindowState::Maximized).expect("maximize the editor");
            }
            400
        });
        s.step(|_| {
            focus_editor();
            300
        });
        s.step(move |_| {
            snap_editor(arrow);
            800
        });
        let place = snapped.clone();
        s.step(move |_| {
            let rect = window_rect(hwnd());
            let monitor = jiffshot_capture::screen::monitors()
                .into_iter()
                .find(|monitor| monitor.rect.contains(rect.x + rect.width / 2, rect.y + rect.height / 2))
                .expect("the snapped editor is on no monitor");
            assert!(!zoomed(), "snapping left the editor maximized ({label})");
            assert!(rect.width < monitor.work.width * 3 / 4, "Win+arrow did not snap the editor ({label}): {rect:?} on {:?}", monitor.work);
            place.set(rect);
            let scope = super::scope().expect("the application scope is unavailable");
            let editor = scope.main_window().expect("the editor is unavailable");
            drop(jiffshot_capture::visibility::hide().expect("hide application windows"));
            assert!(editor.is_visible().unwrap(), "capture did not restore the snapped editor");
            assert!(!zoomed(), "capture maximized a snapped editor ({label})");
            assert_eq!(window_rect(hwnd()), rect, "capture moved or resized a snapped editor ({label})");
            // A capture that opens the editor with the new screenshot.
            crate::app::act(|app| app.show_editor()).expect("show the editor after the capture");
            assert!(!zoomed(), "showing the capture maximized a snapped editor ({label})");
            assert_eq!(window_rect(hwnd()), rect, "showing the capture moved a snapped editor ({label})");
            // The editor's Capture button minimizes it out of the way.
            editor.set_window_state(rustolonia::WindowState::Minimized).expect("minimize the editor");
            300
        });
        s.step(|_| {
            // SAFETY: querying the editor's live window does not retain it.
            assert!(unsafe { IsIconic(hwnd() as HWND) } != 0, "the editor did not minimize");
            crate::app::act(|app| app.show_editor()).expect("show the editor after the capture");
            300
        });
        let place = snapped.clone();
        s.step(move |_| {
            let rect = place.get();
            assert!(!zoomed(), "a capture from the Capture button maximized a snapped editor ({label})");
            assert_eq!(window_rect(hwnd()), rect, "a capture from the Capture button moved a snapped editor ({label})");
            let scope = super::scope().expect("the application scope is unavailable");
            let editor = scope.main_window().expect("the editor is unavailable");
            editor.hide().expect("hide the editor to the tray");
            crate::app::act(|app| app.show_editor()).expect("reopen the editor");
            300
        });
        let place = snapped.clone();
        s.step(move |test| {
            let rect = place.get();
            assert!(!zoomed(), "reopening maximized a snapped editor ({label})");
            assert_eq!(window_rect(hwnd()), rect, "reopening moved a snapped editor ({label})");
            // SAFETY: the editor's live window belongs to this UI thread.
            unsafe { ShowWindow(hwnd() as HWND, SW_SHOWNORMAL) };
            test.line(format!("editor placement: an editor {label} keeps its size and position after captures and reopening"));
            300
        });
    }
}

fn capture_widget_script() -> Script {
    struct WidgetTray {
        sink: Option<crate::vm::TrayViewModelSink>,
    }
    macro_rules! unexpected {
        ($($name:ident $(($ty:ty))?),* $(,)?) => {
            $(fn $name(&mut self $(, _: $ty)?) -> rustolonia::Result<()> {
                panic!("unexpected widget test tray action: {}", stringify!($name));
            })*
        };
    }
    impl crate::vm::TrayViewModel for WidgetTray {
        fn attach(&mut self, sink: crate::vm::TrayViewModelSink) -> rustolonia::Result<()> {
            self.sink = Some(sink);
            Ok(())
        }
        fn detach(&mut self) -> rustolonia::Result<()> { Ok(()) }
        fn set_show_widget(&mut self, value: bool) -> rustolonia::Result<()> {
            let mut settings = jiffshot_workflow::settings::Settings::load();
            settings.show_widget = value;
            settings.save();
            self.sink.expect("the test tray is attached").set_show_widget(value)?;
            super::main().sink.set_widget(value)
        }
        fn show_capture_window(&mut self) -> rustolonia::Result<()> {
            crate::vm::TrayViewModel::show_capture_window(&mut crate::tray::TrayModel)
        }
        fn show_editor(&mut self) -> rustolonia::Result<()> {
            crate::vm::TrayViewModel::show_editor(&mut crate::tray::TrayModel)
        }
        fn preferences(&mut self) -> rustolonia::Result<()> {
            crate::vm::TrayViewModel::preferences(&mut crate::tray::TrayModel)
        }
        unexpected!(
            set_copy_to_clipboard(bool), set_open_in_editor(bool), set_include_cursor(bool), set_run_at_startup(bool),
            set_time_lapse(bool), set_schedule(bool), capture, capture_delayed, capture_screen, repeat_last,
            capture_window, scrolling, scrolling_horizontal, scrolling_both,
            panoramic, freehand, multiple_areas, fixed_size, menu_capture, grab_text, step_capture, from_clipboard,
            from_file, record_video, open_library_folder, exit, open_recent_capture(String),
        );
    }
    fn saved_widget() -> bool {
        let path = jiffshot_capture::paths::config_dir().expect("the scratch config directory").join(jiffshot_capture::config::FILE);
        let bytes = std::fs::read(path).expect("read the saved widget preference");
        let root: serde_json::Value = serde_json::from_slice(&bytes).expect("parse the saved widget preference");
        root["capture"]["show_widget"].as_bool().expect("the saved widget preference is a boolean")
    }
    #[cfg(windows)]
    fn assert_widget_pixels(path: &Path, window: isize) -> bool {
        let image = image::open(path).expect("read the floating bar screenshot").to_rgb8();
        let dark = image.get_pixel(1, image.height() / 2)[0] < 128;
        let ink = |pixel: &image::Rgb<u8>| {
            if dark { pixel.0.iter().all(|channel| *channel > 180) } else { pixel.0.iter().all(|channel| *channel < 90) }
        };
        let count = |left: u32, right: u32| {
            (0..image.height() * 3 / 4).flat_map(|y| (left..right).map(move |x| (x, y)))
                .filter(|&(x, y)| ink(image.get_pixel(x, y))).count()
        };
        let scale = super::capture_view::parts::scale(window);
        assert!(count((126.0 * scale) as u32, (154.0 * scale) as u32) > 40, "the Grab Text icon is missing");
        assert!(count(image.width() * 3 / 4, image.width()) > 40, "the More label is missing or clipped at the display's DPI");
        dark
    }
    let mut script = Script(VecDeque::new());
    script.step(|test| {
        let dir = test.dir.canonicalize().expect("resolve the test directory");
        let config = jiffshot_capture::paths::config_dir().expect("the scratch config directory")
            .canonicalize().expect("resolve the scratch config directory");
        assert!(config.starts_with(&dir) && config != dir, "the config must be inside the test directory");
        assert!(super::TRAY.with(|tray| tray.borrow().is_none()), "the widget fixture must not use the real capture engine");
        super::mount_tray(&super::scope().expect("the editor scope"), WidgetTray { sink: None }).expect("mount the isolated widget tray");
        test.remember_windows();
        super::tray_binding().expect("the test tray").model.run(|model| model.set_show_widget(true));
        500
    }).step(|_| {
        assert!(super::extras::widget_visible_for_selftest().expect("inspect the widget"), "the widget did not appear");
        assert!(saved_widget(), "showing the widget did not save its preference");
        super::extras::expand_widget_for_selftest().expect("expand the widget");
        300
    }).step(|test| {
        let windows = test.new_windows();
        assert_eq!(windows.len(), 1, "expected just the floating bar");
        test.shot_of(windows[0], "capture-widget.png");
        #[cfg(windows)]
        {
            assert_widget_pixels(&test.path("capture-widget.png"), windows[0]);
            test.line("capture_widget_script: Grab Text and More both have visible pixels at the display's DPI");
        }
        test.line("capture_widget_script: expanded Grab Text icon and visible More action");
        test.note = sink().theme.get_untracked();
        let was_dark = super::capture_view::parts::dark_theme(&super::scope().expect("the editor scope"));
        run(if was_dark { "theme:Light" } else { "theme:Dark" });
        350
    }).step(|test| {
        let windows = test.new_windows();
        assert_eq!(windows.len(), 1, "expected just the floating bar after a theme change");
        test.shot_of(windows[0], "capture-widget-theme.png");
        #[cfg(windows)]
        {
            let expected_dark = super::capture_view::parts::dark_theme(&super::scope().expect("the editor scope"));
            assert_eq!(assert_widget_pixels(&test.path("capture-widget-theme.png"), windows[0]), expected_dark,
                "the floating bar did not follow the changed theme");
        }
        test.line("capture_widget_script: Grab Text stays visible after changing the theme");
        run(format!("theme:{}", test.note));
        350
    }).step(|test| {
        test.remember_windows();
        super::extras::widget_menu_for_selftest(true).expect("open the widget options");
        700
    }).step(|test| {
        assert!(super::extras::widget_menu_open_for_selftest().expect("inspect the widget menu"),
            "the floating bar collapsed while its options menu was open");
        let menus = test.new_windows();
        assert_eq!(menus.len(), 1, "expected the vertical widget options menu");
        test.shot_of(menus[0], "capture-widget-menu.png");
        test.line("capture_widget_script: vertical menu stays open after the pointer leaves the bar");
        if env("JIFFSHOT_UITEST_KEEP").is_none() {
            super::extras::hide_widget_for_selftest().expect("invoke Hide Capture Widget");
        }
        500
    }).step(|test| {
        if env("JIFFSHOT_UITEST_KEEP").is_none() {
            assert!(!super::extras::widget_visible_for_selftest().expect("inspect the hidden widget"), "Hide left the floating bar visible");
            assert!(test.new_windows().is_empty(), "Hide left the options popup visible");
            assert!(!saved_widget(), "Hide did not persist the disabled preference");
            super::extras::hide_widget_for_selftest().expect("invoke Hide Capture Widget again");
            test.line("capture_widget_script: Hide disabled the saved preference and removed the floating bar");
        }
        500
    }).step(|test| {
        if env("JIFFSHOT_UITEST_KEEP").is_none() {
            assert!(!saved_widget(), "repeated Hide re-enabled the widget");
            test.line("capture_widget_script: repeated Hide stays disabled");
            super::tray_binding().expect("the test tray").model.run(|model| model.set_show_widget(true));
        }
        500
    }).step(|test| {
        if env("JIFFSHOT_UITEST_KEEP").is_none() {
            assert!(super::extras::widget_visible_for_selftest().expect("inspect the restored widget"), "the tray could not restore the widget");
            assert!(saved_widget(), "restoring the widget did not persist its preference");
            super::extras::hide_widget_for_selftest().expect("hide the restored widget");
            test.line("capture_widget_script: the tray restores the widget after Hide");
        }
        500
    }).step(|_| {
        if env("JIFFSHOT_UITEST_KEEP").is_none() {
            assert!(!super::extras::widget_visible_for_selftest().expect("inspect the hidden widget"), "the restored widget could not be hidden again");
            assert!(!saved_widget(), "hiding the restored widget did not persist");
        }
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn saved_area_tray() -> crate::vm::TrayBinding {
    super::tray_binding().expect("the test tray is unavailable")
}

#[cfg(target_os = "macos")]
fn open_saved_area_action() {
    let scope = super::scope().expect("the editor scope is unavailable");
    crate::capture_window::show(&scope);
    let settings = jiffshot_workflow::settings_snapshot();
    let mut panel = jiffshot_workflow::panel::panel(&settings, "delay", false, "Capture").expect("the Time delay panel is unavailable");
    panel.id = "image:delay".into();
    let json = serde_json::to_string(&panel).expect("could not encode the Time delay panel");
    let (_, _, action) = super::capture_view::show_delay_for_selftest(&json, 300.0)
        .expect("could not open the Time delay panel").expect("the Time delay panel is not scrollable");
    action.expect("the scheduled-area action is unavailable")();
}

#[cfg(target_os = "macos")]
fn assert_saved_area_overlay() {
    let windows = super::overlay::windows_for_selftest().expect("could not inspect the scheduled-area overlay");
    assert!(!windows.is_empty(), "the scheduled-area overlay has no windows");
    for window in windows {
        assert_eq!(platform::exclusion_window_visible(window.number), Some(true), "the selection window is not visible");
        assert!(platform::exclusion_window_alpha(window.number as isize).is_some_and(|alpha| alpha > 0.0),
            "the selection window is still cloaked");
        let actual = platform::window_bounds(window.number as isize).expect("could not read the selection window frame");
        assert_mapped_window(actual, window.bounds, window.viewport);
        let [left, top, right, bottom] = window.viewport.0;
        let expected = ((right - left) / window.scale, (bottom - top) / window.scale);
        assert!((window.surface.0 - expected.0).abs() < 0.01 && (window.surface.1 - expected.1).abs() < 0.01,
            "selection input surface {:?} does not fill the window {expected:?}", window.surface);
        let x = window.bounds[0] + (window.bounds[2] - window.bounds[0]) / 3.0;
        for y in [window.bounds[1] + 8.0 * window.scale, window.bounds[3] - 8.0 * window.scale] {
            assert!(platform::window_hits(window.number as isize, x, y),
                "the selection window cannot receive input near the display edge ({x}, {y})");
        }
    }
}

#[cfg(target_os = "macos")]
fn assert_screen_draw_window(id: u64, number: isize, rect: Rect) {
    assert!(api::draw_pending(id), "the Screen Draw session ended");
    assert_eq!(affinity(number), 0x11, "the Screen Draw window is not excluded from capture");
    assert!(platform::exclusion_window_alpha(number).is_some_and(|alpha| alpha > 0.0), "the Screen Draw window is still cloaked");
    let bounds = [f64::from(rect.x), f64::from(rect.y), f64::from(rect.right()), f64::from(rect.bottom())];
    let actual = platform::window_bounds(number).expect("could not read the Screen Draw window frame");
    let viewport = super::overlay::draw_viewport_for_selftest(id).expect("could not read the Screen Draw viewport");
    assert_mapped_window(actual, bounds, viewport);
    let (width, height, scale) = super::overlay::draw_surface_for_selftest(id).expect("could not inspect the Screen Draw surface");
    let expected = ((viewport.0[2] - viewport.0[0]) / scale, (viewport.0[3] - viewport.0[1]) / scale);
    assert!((width - expected.0).abs() < 0.01 && (height - expected.1).abs() < 0.01,
        "Screen Draw input surface ({width}, {height}) does not fill the window {expected:?}");
    let x = bounds[0] + (bounds[2] - bounds[0]) / 3.0;
    for y in [bounds[1] + 8.0 * scale, bounds[3] - 8.0 * scale] {
        assert!(platform::window_hits(number, x, y), "Screen Draw cannot receive input near the display edge ({x}, {y})");
    }
}

#[cfg(target_os = "macos")]
fn primary_screen_draw_area(small: bool) -> Rect {
    let monitor = jiffshot_capture::screen::monitors().into_iter().find(|monitor| monitor.primary).expect("no primary display");
    let rect = monitor.rect;
    if small { Rect::new(rect.x, rect.y, rect.width.min(1280), rect.height.min(720)) } else { rect }
}

#[cfg(target_os = "macos")]
fn capture_settings_handoff_script() -> Script {
    struct SettingsWriteBlock(PathBuf);
    impl Drop for SettingsWriteBlock {
        fn drop(&mut self) {
            if let Err(error) = std::fs::remove_dir(&self.0) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    FAILED.store(true, Ordering::Release);
                    eprintln!("could not remove the scratch settings blocker: {error}");
                }
            }
        }
    }

    let initial = Rc::new(RefCell::new(None));
    let recorded = initial.clone();
    type DelayedView = Box<dyn FnOnce() -> rustolonia::Result<()>>;
    let delayed_view = Rc::new(RefCell::new(None::<DelayedView>));
    let delayed_widget = Rc::new(RefCell::new(None::<DelayedView>));
    let old_view = delayed_view.clone();
    let old_widget = delayed_widget.clone();
    let mut script = Script(VecDeque::new());
    script.wait(1000);
    script.step(move |test| {
        let (_, state) = jiffshot_workflow::capture_state_snapshot().expect("the initial capture state was not published");
        let tray = saved_area_tray();
        assert_eq!(tray.sink.copy_to_clipboard.get_untracked(), state.copy_to_clipboard);
        assert_eq!(tray.sink.show_widget.get_untracked(), state.show_widget);
        assert!(!state.show_widget, "the isolated fixture must start with the widget hidden");
        *recorded.borrow_mut() = Some(state);
        *old_view.borrow_mut() = Some(Box::new(super::capture_view::delayed_view_for_selftest()));
        *old_widget.borrow_mut() = Some(Box::new(super::extras::delayed_widget_for_selftest()));
        crate::app::hold_capture_state_for_selftest(true);
        crate::app::request_capture_state_refresh();
        test.line("held the editor state busy while capture notifications arrive");
        100
    });
    add_capture_settings_steps(&mut script);
    let old = initial;
    script.step(move |test| {
        let (_, current) = jiffshot_workflow::capture_state_snapshot().expect("the edited capture state was not published");
        let previous = old.borrow().clone().expect("the initial tray state is missing");
        assert_ne!(current.copy_to_clipboard, previous.copy_to_clipboard);
        assert_eq!(saved_area_tray().sink.copy_to_clipboard.get_untracked(), previous.copy_to_clipboard,
            "a busy editor unexpectedly published the new tray state");
        assert!(crate::app::capture_state_busy_attempts_for_selftest() > 0, "the busy refresh was not retried");
        super::capture().model.run(|model| model.run("tab:2".into()));
        super::capture().model.run(|model| model.run("pick:widget".into()));
        test.line("the busy refresh retained the latest Capture and Preferences changes");
        600
    });
    script.step(move |test| {
        let (_, current) = jiffshot_workflow::capture_state_snapshot().expect("the widget change was not published");
        assert!(current.show_widget, "the widget change did not reach the capture service");
        assert!(!saved_area_tray().sink.show_widget.get_untracked(), "the busy refresh updated the tray prematurely");
        assert!(!sink().widget.get_untracked(), "the busy refresh updated the widget prematurely");
        crate::app::hold_capture_state_for_selftest(false);
        test.line("released the busy editor after a newer widget update");
        1000
    });
    let late_view = delayed_view;
    let late_widget = delayed_widget;
    script.step(move |test| {
        let (settings, state) = jiffshot_workflow::capture_state_snapshot().expect("the capture state is unavailable");
        let tray = saved_area_tray();
        assert_eq!(tray.sink.copy_to_clipboard.get_untracked(), state.copy_to_clipboard);
        assert_eq!(tray.sink.open_in_editor.get_untracked(), state.open_in_editor);
        assert_eq!(tray.sink.show_widget.get_untracked(), state.show_widget);
        assert_eq!(tray.sink.run_at_startup.get_untracked(), state.run_at_startup);
        assert_eq!(tray.sink.startup_notice.get_untracked(), state.startup_notice);
        assert!(sink().widget.get_untracked(), "the latest widget state was lost");
        assert!(super::extras::widget_visible_for_selftest().expect("could not inspect the Capture Widget"));
        assert_eq!(settings.capture_window.tab, 2);
        assert_eq!(super::capture_view::view_tab_for_selftest(), Some(2));
        let view = serde_json::to_string(&jiffshot_workflow::panel::unified_view(
            &settings,
            &state.capture_key,
            state.time_lapse,
            false,
        ))
        .unwrap();
        assert_eq!(super::capture().sink.view.get_untracked(), view, "the Capture window did not show the latest settings");
        late_view.borrow_mut().take().expect("the delayed Capture callback is missing")()
            .expect("could not apply the delayed Capture callback");
        late_widget.borrow_mut().take().expect("the delayed widget callback is missing")()
            .expect("could not apply the delayed widget callback");
        assert_eq!(super::capture_view::view_tab_for_selftest(), Some(2), "a delayed callback restored the old Capture tab");
        assert!(super::extras::widget_visible_for_selftest().expect("could not inspect the Capture Widget"),
            "a delayed callback hid the new widget");
        super::capture().model.run(|model| model.run("pick:widget".into()));
        test.line("tray, Capture window and widget retained their latest state after older callbacks ran");
        1000
    });
    script.step(move |test| {
        assert!(!sink().widget.get_untracked(), "the widget did not turn off");
        assert!(!super::extras::widget_visible_for_selftest().expect("could not inspect the Capture Widget"));
        assert!(!saved_area_tray().sink.show_widget.get_untracked());
        crate::app::hold_cancelled_token_for_selftest(912_345).expect("could not start the cancelled-quit fixture");
        super::capture().model.run(|model| model.run("switch:clipboard".into()));
        test.line("held an update during a simulated pending quit");
        700
    });
    script.step(move |test| {
        let (_, current) = jiffshot_workflow::capture_state_snapshot().expect("the pending-quit update is unavailable");
        assert_ne!(saved_area_tray().sink.copy_to_clipboard.get_untracked(), current.copy_to_clipboard,
            "the tray updated while quitting");
        crate::app::finish_cancelled_token_for_selftest(912_345);
        test.line("cancelled the pending quit with a capture update retained");
        1000
    });
    script.step(move |test| {
        let (_, current) = jiffshot_workflow::capture_state_snapshot().expect("the resumed capture state is unavailable");
        assert_eq!(saved_area_tray().sink.copy_to_clipboard.get_untracked(), current.copy_to_clipboard,
            "cancelling quit lost the pending capture update");
        test.line("the pending capture update was published after quit was cancelled");
        100
    });
    let blocked = Rc::new(RefCell::new(None::<SettingsWriteBlock>));
    let before_presets = Rc::new(RefCell::new(None));
    let install_block = blocked.clone();
    let remember_presets = before_presets.clone();
    script.step(move |test| {
        let config = PathBuf::from(env("JIFFSHOT_CONFIG_DIR").expect("scratch settings directory"))
            .canonicalize().expect("resolve the scratch settings directory");
        let root = test.dir.canonicalize().expect("resolve the self-test directory");
        assert!(config.starts_with(&root) && config != root, "settings must be inside the self-test directory");
        let temporary = config.join(format!("{}.tmp", jiffshot_capture::config::FILE));
        std::fs::create_dir(&temporary).expect("block the scratch settings write");
        *install_block.borrow_mut() = Some(SettingsWriteBlock(temporary));
        let settings = jiffshot_workflow::settings_snapshot();
        assert!(settings.presets.len() >= 2 && settings.capture_hotkey.is_none());
        *remember_presets.borrow_mut() = Some(settings.presets);
        super::capture().model.run(|model| model.run("pick:preset-delete:0".into()));
        test.line("blocked scratch settings while deleting a preset");
        700
    });
    let old_presets = before_presets;
    script.step(move |test| {
        let settings = jiffshot_workflow::settings_snapshot();
        let previous = old_presets.borrow().clone().expect("the original presets are missing");
        assert_eq!(settings.presets, previous[1..]);
        assert_eq!(jiffshot_workflow::settings::Settings::load().presets, previous, "a failed save changed the saved presets");
        let problem = super::capture().sink.problem.get_untracked();
        assert!(problem.contains("Hotkeys were not saved") && problem.contains("only until Jiffshot quits"), "{problem}");
        let mut hotkeys = vec![serde_json::Value::Null; 7 + settings.presets.len()];
        hotkeys[1] = serde_json::json!(settings.capture_key());
        crate::app::hold_cancelled_token_for_selftest(912_346).expect("could not hold the Preferences warning during quit");
        crate::capture_window::apply_preferences(Vec::new(), hotkeys, jiffshot_workflow::capture::runs_at_startup());
        test.line("preset save failure was reported; a Preferences warning is held during quit");
        700
    });
    script.step(move |test| {
        let settings = jiffshot_workflow::settings_snapshot();
        assert_eq!(settings.capture_hotkey.as_deref(), Some(settings.capture_key()));
        assert!(jiffshot_workflow::settings::Settings::load().capture_hotkey.is_none(), "a failed save changed the saved hotkey");
        assert!(!sink().toast.get_untracked().contains("Hotkeys were not saved"), "the Preferences warning appeared while quitting");
        crate::app::finish_cancelled_token_for_selftest(912_346);
        test.line("cancelled quit after the session-only hotkey change");
        700
    });
    let remove_block = blocked;
    script.step(move |test| {
        let toast = sink().toast.get_untracked();
        assert!(toast.contains("Capture preferences not fully applied") && toast.contains("Hotkeys were not saved")
            && toast.contains("only until Jiffshot quits"), "{toast}");
        drop(remove_block.borrow_mut().take().expect("the settings blocker is missing"));
        super::capture().model.run(|model| model.run("tab:1".into()));
        test.line("Preferences reported its retained session-only hotkey warning after quit was cancelled");
        700
    });
    script.step(move |test| {
        let settings = jiffshot_workflow::settings_snapshot();
        let saved = jiffshot_workflow::settings::Settings::load();
        assert_eq!(saved.presets, settings.presets);
        assert_eq!(saved.capture_hotkey, settings.capture_hotkey);
        test.line("a later successful settings write persisted the session-only hotkey and preset changes");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn add_capture_settings_steps(script: &mut Script) {
    let panel_fixed = Rc::new(RefCell::new(None));
    let requested = panel_fixed.clone();
    script.step(move |test| {
        let monitor = jiffshot_capture::screen::monitors().into_iter().find(|monitor| monitor.primary).expect("no primary display");
        let fixed = Rect::new(monitor.rect.x + 14, monitor.rect.y + 14, 100, 80);
        *requested.borrow_mut() = Some(fixed);
        let capture = super::capture();
        capture.model.run(|model| model.run("tab:1".into()));
        capture.model.run(|model| model.run(format!(
            "apply:selection:{}",
            serde_json::json!([true, fixed.width, fixed.height, true, fixed.x, fixed.y, false])
        )));
        capture.model.run(|model| model.run("switch:clipboard".into()));
        let startup = jiffshot_workflow::capture::runs_at_startup();
        crate::capture_window::apply_preferences(
            serde_json::json!([startup, false, false, true, false, 7, 2, 2, 3, true, false, 4])
                .as_array().unwrap().clone(),
            Vec::new(),
            startup,
        );
        capture.model.run(|model| model.run("apply:video:selection:[3,7]".into()));
        capture.model.run(|model| model.run("switch:preview".into()));
        capture.model.run(|model| model.run("tab:2".into()));
        capture.model.run(|model| model.run("tab:1".into()));
        test.line("queued a fixed-area confirmation, scoped video settings, Preferences and tab changes");
        2000
    });
    let confirmed = panel_fixed;
    script.step(move |test| {
        let fixed = confirmed.borrow().expect("the fixed-area request is missing");
        let settings = jiffshot_workflow::settings_snapshot();
        assert_eq!(settings.capture_window.fixed_at, Some((fixed.x, fixed.y)));
        assert_eq!(settings.fixed_size, (fixed.width, fixed.height));
        assert_eq!(settings.macos_fixed_area.as_ref().map(|proof| proof.rect), Some(fixed));
        assert!(!settings.copy_to_clipboard && !settings.open_in_editor);
        assert_eq!((settings.delay_seconds, settings.capture_window.tab), (7, 1));
        assert_eq!((settings.record_fps, settings.countdown), (60, 7));
        let persisted = jiffshot_workflow::settings::Settings::load();
        assert_eq!(persisted.macos_fixed_area, settings.macos_fixed_area);
        assert_eq!(persisted.capture_window.fixed_at, settings.capture_window.fixed_at);
        assert_eq!((persisted.copy_to_clipboard, persisted.open_in_editor, persisted.delay_seconds, persisted.capture_window.tab), (false, false, 7, 1));
        assert_eq!((persisted.record_fps, persisted.countdown), (60, 7));
        test.line("queued Capture and Preferences edits retained their order and persisted the fixed-area confirmation");
        0
    });
}

#[cfg(target_os = "macos")]
fn add_saved_area_engine_steps(script: &mut Script) {
    let old_area = Rc::new(RefCell::new(None));
    let prepared = old_area.clone();
    script.step(move |test| {
        let monitor = jiffshot_capture::screen::monitors().into_iter().find(|monitor| monitor.primary).expect("no primary display");
        let old = Rect::new(monitor.rect.x + 12, monitor.rect.y + 12, 100, 80);
        let (_, _, _, hour, minute, _) = jiffshot_capture::os::local_time();
        let later = (u32::from(hour) * 60 + u32::from(minute) + 5) % (24 * 60);
        let at = format!("{:02}:{:02}", later / 60, later % 60);
        let mut settings = jiffshot_workflow::settings::Settings::default();
        settings.schedule = Some(at.clone());
        settings.schedule_default = Some(at);
        settings.schedule_area = Some((old.x, old.y, old.width, old.height));
        settings.capture_window.timing = "schedule".into();
        settings.capture_window.timer = true;
        *prepared.borrow_mut() = Some(old);
        jiffshot_workflow::capture::apply(settings);
        test.line("scheduled-area picker: installed an unconfirmed saved area");
        1000
    });
    add_capture_settings_steps(script);
    script.step(move |test| {
        let tray = saved_area_tray();
        assert!(tray.sink.schedule.get_untracked() && tray.sink.schedule_paused.get_untracked(), "the legacy schedule must be visibly paused");
        open_saved_area_action();
        test.line("scheduled-area picker: opened from the Time delay action");
        2000
    });
    script.step(move |test| {
        let id = super::overlay::session_for_selftest().expect("the scheduled-area overlay did not open");
        assert!(api::pending(id), "the scheduled-area overlay is not pending");
        assert_saved_area_overlay();
        assert!(api::input(id, api::CANCEL, 0.0, 0.0, 0, 0).has(api::FLAG_DONE), "the scheduled-area overlay did not cancel");
        test.line("scheduled-area picker: cancelled without moving the pointer");
        1000
    });
    let cancelled = old_area.clone();
    script.step(move |test| {
        let old = cancelled.borrow().expect("the initial area is missing");
        let settings = jiffshot_workflow::settings_snapshot();
        assert_eq!(settings.schedule_area, Some((old.x, old.y, old.width, old.height)));
        assert!(settings.macos_schedule_area.is_none());
        assert!(saved_area_tray().sink.schedule_paused.get_untracked(), "cancelling must leave the schedule paused");
        open_saved_area_action();
        test.line("scheduled-area picker: cancellation preserved the previous area");
        2000
    });
    let selected = Rc::new(RefCell::new(None));
    let selection = selected.clone();
    script.step(move |test| {
        let id = super::overlay::session_for_selftest().expect("the scheduled-area overlay did not reopen");
        assert!(api::pending(id), "the reopened scheduled-area overlay is not pending");
        assert_saved_area_overlay();
        let monitor = api::input(id, api::REFRESH, 0.0, 0.0, 0, 0).monitor();
        assert!(!monitor.is_empty(), "the current monitor is unavailable");
        let before = jiffshot_capture::screen::cursor_pos();
        assert!(api::input(id, api::KEY, 0.0, 0.0, i32::from(b'F'), 0).has(api::FLAG_DONE), "the monitor was not selected");
        assert_eq!(jiffshot_capture::screen::cursor_pos(), before, "the selector moved the pointer");
        *selection.borrow_mut() = Some(monitor);
        test.line("scheduled-area picker: selected the current monitor with the keyboard");
        1000
    });
    let saved = selected.clone();
    script.step(move |test| {
        let area = saved.borrow().expect("the selected area is missing");
        let settings = jiffshot_workflow::settings_snapshot();
        assert_eq!(settings.schedule_area, Some((area.x, area.y, area.width, area.height)));
        assert_eq!(settings.macos_schedule_area.as_ref().map(|proof| proof.rect), Some(area));
        let persisted = jiffshot_workflow::settings::Settings::load();
        assert_eq!(persisted.schedule_area, settings.schedule_area);
        assert_eq!(persisted.macos_schedule_area, settings.macos_schedule_area);
        let tray = saved_area_tray();
        assert!(tray.sink.schedule.get_untracked() && !tray.sink.schedule_paused.get_untracked(), "the reviewed schedule must rearm");
        tray.model.run(|model| model.set_schedule(false));
        test.line("scheduled-area picker: saved the selected area and rearmed the schedule");
        500
    });
    script.step(move |test| {
        let tray = saved_area_tray();
        assert!(!tray.sink.schedule.get_untracked(), "the tray did not disable the schedule");
        assert!(jiffshot_workflow::settings_snapshot().schedule.is_none());
        tray.model.run(|model| model.set_schedule(true));
        test.line("scheduled-area picker: disabled the schedule from the tray");
        500
    });
    script.step(move |test| {
        let tray = saved_area_tray();
        assert!(tray.sink.schedule.get_untracked() && !tray.sink.schedule_paused.get_untracked(), "the tray did not restore the confirmed schedule");
        assert!(jiffshot_workflow::settings_snapshot().schedule.is_some());
        test.line("scheduled-area picker: the tray restored the confirmed schedule");
        500
    });
    script.step(move |test| {
        let json = api::draw_demo_sized(primary_screen_draw_area(false), 320, 200);
        assert!(!json.is_empty(), "could not start the full-display Screen Draw fixture");
        test.note = json.clone();
        test.remember_windows();
        set(sink().screen_draw.local(), json);
        1000
    });
    script.step(move |test| {
        let id = session_of(&test.note);
        let windows = test.new_windows();
        assert_eq!(windows.len(), 1, "the full-display Screen Draw window was not shown");
        assert_screen_draw_window(id, windows[0], primary_screen_draw_area(false));
        api::draw_end();
        set(sink().screen_draw.local(), String::new());
        test.line("full-display Screen Draw: protected frame and input surface cover the display");
        250
    });
    script.step(move |test| {
        assert!(test.new_windows().is_empty(), "the full-display Screen Draw window remained visible");
        test.line("full-display Screen Draw: window closed");
        let json = api::draw_demo_sized(primary_screen_draw_area(true), 320, 200);
        assert!(!json.is_empty(), "could not start the menu-bar-edge Screen Draw fixture");
        test.note = json.clone();
        test.remember_windows();
        set(sink().screen_draw.local(), json);
        1000
    });
    script.step(move |test| {
        let id = session_of(&test.note);
        let windows = test.new_windows();
        assert_eq!(windows.len(), 1, "the menu-bar-edge Screen Draw window was not shown");
        assert_screen_draw_window(id, windows[0], primary_screen_draw_area(true));
        api::draw_end();
        set(sink().screen_draw.local(), String::new());
        test.line("menu-bar-edge Screen Draw: protected frame and input surface match the selection");
        250
    });
    script.step(move |test| {
        assert!(test.new_windows().is_empty(), "the menu-bar-edge Screen Draw window remained visible");
        test.line("menu-bar-edge Screen Draw: window closed");
        0
    });
}

#[cfg(target_os = "macos")]
fn narration_script() -> Script {
    let mut s = Script(VecDeque::new());
    let harness = Rc::new(RefCell::new(None));
    let first = harness.clone();
    s.step(move |t| {
        let test = crate::video::narration_selftest::Harness::start(&t.dir).expect("start synthetic narration");
        *first.borrow_mut() = Some(test);
        t.line("narration: pending source started");
        400
    });
    let second = harness.clone();
    s.step(move |t| {
        second.borrow_mut().as_mut().expect("narration fixture").cancel_and_replace().expect("cancel and replace narration");
        t.line("narration: cancelled pending source and started replacement");
        400
    });
    let third = harness.clone();
    s.step(move |t| {
        third.borrow_mut().as_mut().expect("narration fixture").interrupt().expect("interrupt synthetic narration");
        t.line("narration: replacement started; interruption delivered");
        400
    });
    s.step(move |t| {
        harness.borrow_mut().as_mut().expect("narration fixture").check_stopped().expect("narration failure was reported");
        let status = sink().status.get_untracked();
        assert!(status.contains("synthetic microphone interruption") && status.contains("No narration audio"), "{status}");
        t.line(format!("narration: stopped and reported failure: {status}"));
        100
    });
    let finishing = Rc::new(RefCell::new(None));
    let first = finishing.clone();
    s.step(move |t| {
        *first.borrow_mut() = Some(crate::video::narration_selftest::FinishHarness::start(&t.dir).expect("start finish fixture"));
        t.line("narration: finish fixture started");
        400
    });
    let second = finishing.clone();
    s.step(move |t| {
        second.borrow_mut().as_mut().expect("finish fixture").finish_and_replace().expect("finish and replace narration");
        t.line("narration: finish was nonblocking and replacement started");
        400
    });
    let third = finishing.clone();
    s.step(move |t| {
        third.borrow_mut().as_mut().expect("finish fixture").finish_replacement().expect("finish replacement narration");
        t.line("narration: replacement survived stale completion");
        800
    });
    s.step(move |t| {
        finishing.borrow().as_ref().expect("finish fixture").check_finished().expect("finish narration");
        let status = sink().status.get_untracked();
        assert!(status.contains("No microphone samples were recorded"), "{status}");
        t.line(format!("narration: finished without a false silent export: {status}"));
        0
    });
    s
}

/// Image tools on a fresh copy of the image (coordinates assume the
/// synthetic screenshot from the doc crate's example).
fn image_tools(s: &mut Script, fresh: String) {
    let k = sink();
    let (f1, f2, f3) = (fresh.clone(), fresh.clone(), fresh);
    s.step(move |_| {
        run(format!("open:{f1}"));
        600
    })
    .step(|_| {
        run("zoom:fit");
        120
    })
    .drag("Text Replace", (0.26, 0.15), (0.84, 0.205), 12)
    .log(move |_| format!("text replace: selection={} text={}", k.selection.get_untracked(), k.text.get_untracked()))
    .step(move |_| {
        set(k.text.local(), "Text Replace made this line editable.".into());
        300
    })
    .drag("Smart Move", (0.58, 0.54), (0.745, 0.88), 12)
    .log(move |_| format!("smart move: selection={} status={}", k.selection.get_untracked(), k.status.get_untracked()))
    .step(|t| {
        // Select drags in document pixels past fractions: 230 right, 40 up.
        run("tool:Select");
        let (x0, y0) = (t.w * 0.66, t.h * 0.71);
        canvas_feed(POINTER_PRESSED, x0, y0);
        for i in 1..=12 {
            let f = f64::from(i) / 12.0;
            canvas_feed(POINTER_MOVED, x0 + 230.0 * f, y0 - 40.0 * f);
        }
        canvas_feed(POINTER_RELEASED, x0 + 230.0, y0 - 40.0);
        120
    })
    .click("Fill", (0.02, 0.5))
    .drag("Spotlight", (0.25, 0.40), (0.50, 0.50), 12)
    .shot("ui-4-image-tools.png")
    .step(|_| {
        call(|m| m.undo());
        run("tool:Cut Out");
        set(sink().variant.local(), "Horizontal".into());
        0
    })
    .drag("Cut Out", (0.3, 0.33), (0.3, 0.40), 12)
    .log(move |_| format!("after cut out: {}", k.document_info.get_untracked()))
    .shot("ui-5-cut-out.png")
    .step(move |_| {
        run(format!("open:{f2}"));
        600
    })
    .step(|_| {
        call(|m| m.smart_redact());
        1200
    })
    .log(move |_| format!("smart redact: {}", k.status.get_untracked()))
    .click("Magic Wand", (0.30, 0.38))
    .log(move |_| format!("magic wand: selection={}", k.selection.get_untracked()))
    .drag("Eraser", (0.05, 0.95), (0.20, 0.95), 12)
    .step(|_| {
        call(|m| m.invert_selection());
        120
    })
    .log(move |_| format!("select annotations: {} count={}", k.selection.get_untracked(), k.selection_count.get_untracked()))
    .step(|_| {
        call(|m| m.group());
        120
    })
    .log(move |_| format!("group: {}; {}", k.selection.get_untracked(), k.document_info.get_untracked()))
    .step(|_| {
        call(|m| m.ungroup());
        120
    })
    .log(move |_| format!("ungroup: {}; {}", k.selection.get_untracked(), k.document_info.get_untracked()))
    .shot("ui-5b-redact-wand.png")
    .step(move |_| {
        run(format!("open:{f3}"));
        600
    })
    .step(|_| {
        call(|m| m.simplify());
        1500
    })
    .log(move |_| format!("simplify: {}; {}", k.status.get_untracked(), k.document_info.get_untracked()))
    .shot("ui-6-simplified.png");
}

fn video_edit_steps(s: &mut Script) {
    let safe = env("JIFFSHOT_LIBRARY").zip(env("JIFFSHOT_UITEST"))
        .is_some_and(|(library, output)| isolated_library(Path::new(&library), Path::new(&output)));
    let video = env("JIFFSHOT_UITEST_VIDEO");
    if !safe || video.is_none() {
        s.log(|_| {
            FAILED.store(true, Ordering::Release);
            "FAILED: video editing needs JIFFSHOT_UITEST_VIDEO and a scratch library inside JIFFSHOT_UITEST".into()
        });
        return;
    }
    let k = sink();
    s.step(move |_| {
        run(format!("open:{}", video.expect("the video fixture was checked")));
        800
    })
    .step(move |t| {
        t.note = k.video_duration.get_untracked().to_string();
        crate::app::post(|app| {
            let duration = app.video.as_ref().map_or(0.0, crate::video::Session::duration);
            crate::video::select(app, duration * 0.2, duration * 0.3);
            app.video_action("cut");
        });
        300
    })
    .step(move |t| {
        let original: f64 = t.note.parse().expect("the original duration was recorded");
        if original <= 1.0 || (k.video_duration.get_untracked() - original * 0.9).abs() > 0.01
            || k.video_joins.get_untracked().len() != 1 || !k.undo_enabled.get_untracked() {
            FAILED.store(true, Ordering::Release);
            t.line(format!("FAILED: first ripple cut: {}", k.status.get_untracked()));
        }
        call(|m| m.undo());
        200
    })
    .step(move |t| {
        let original: f64 = t.note.parse().expect("the original duration was recorded");
        if (k.video_duration.get_untracked() - original).abs() > 0.01 || !k.redo_enabled.get_untracked() {
            FAILED.store(true, Ordering::Release);
            t.line("FAILED: undo must restore the source timeline");
        }
        call(|m| m.redo());
        200
    })
    .step(|_| {
        crate::app::post(|app| {
            let duration = app.video.as_ref().map_or(0.0, crate::video::Session::duration);
            crate::video::select(app, duration * 0.6, duration * 0.7);
            app.video_action("cut");
            crate::video::seek(app, 0.0);
            app.video_action("play");
        });
        500
    })
    .shot("video-multiple-cuts.png")
    .step(move |t| {
        let original: f64 = t.note.parse().expect("the original duration was recorded");
        if (k.video_duration.get_untracked() - original * 0.81).abs() > 0.01
            || k.video_joins.get_untracked().len() != 2 {
            FAILED.store(true, Ordering::Release);
            t.line("FAILED: repeated cuts must use edited time and retain both joins");
        }
        (original * 1000.0).ceil() as u64 + 500
    })
    .step(move |t| {
        if k.playing.get_untracked() || (k.video_position.get_untracked() - k.video_duration.get_untracked()).abs() > 0.05 {
            FAILED.store(true, Ordering::Release);
            t.line("FAILED: preview must play the complete edited timeline");
        }
        call(|m| m.save());
        200
    });
    video_save_wait(s);
    s.step(move |t| {
        if k.video_saving.get_untracked() || !k.status.get_untracked().starts_with("Saved edited video") {
            FAILED.store(true, Ordering::Release);
            t.line(format!("FAILED: automatic edited-copy save: {}", k.status.get_untracked()));
        }
        crate::app::post(|app| {
            let duration = app.video.as_ref().map_or(0.0, crate::video::Session::duration);
            crate::video::select(app, 0.0, duration * 0.1);
            app.video_action("cut");
            app.save();
        });
        200
    });
    video_save_wait(s);
    s.step(move |t| {
        let original: f64 = t.note.parse().expect("the original duration was recorded");
        let library = PathBuf::from(env("JIFFSHOT_LIBRARY").expect("the scratch library was checked"));
        let videos = jiffshot_capture::library::Library::new(library).recent(2000)
            .into_iter().filter(|path| path.extension().is_some_and(|ext| ext == "mp4"))
            .collect::<Vec<_>>();
        let duration = videos.first().and_then(|path| jiffshot_capture::media::Reader::open(path).ok())
            .map(|reader| reader.duration as f64 / jiffshot_capture::media::HNS_PER_SECOND as f64);
        if videos.len() != 1 || duration.is_none_or(|duration| (duration - original * 0.729).abs() > 0.15)
            || k.video_saving.get_untracked() || !k.status.get_untracked().starts_with("Saved edited video") {
            FAILED.store(true, Ordering::Release);
            t.line(format!("FAILED: subsequent save must update one playable edited copy: {}", k.status.get_untracked()));
        } else {
            t.line("PASS: multiple cuts, undo/redo, continuous preview, automatic edited copy and repeated saves");
        }
        200
    })
    .shot("video-saved.png")
    .step(|_| {
        run("theme:Light");
        300
    })
    .shot("video-light.png")
    .step(|_| {
        run("theme:Dark");
        200
    });
}

fn video_save_wait(s: &mut Script) {
    let k = sink();
    for _ in 0..300 {
        s.step(move |_| if k.video_saving.get_untracked() { 100 } else { 1 });
    }
}

fn video_steps(s: &mut Script, video: String) {
    let k = sink();
    s.step(move |_| {
        run(format!("open:{video}"));
        800
    })
    .log(move |_| format!("video: mode={} duration={:.2} info={}", k.mode.get_untracked(), k.video_duration.get_untracked(), k.video_info.get_untracked()))
    .step(move |_| {
        set(k.video_position.local(), k.video_duration.get_untracked() * 0.25);
        400
    })
    .step(move |_| {
        call(|m| m.set_trim_start());
        set(k.video_position.local(), k.video_duration.get_untracked() * 0.75);
        400
    })
    .step(|_| {
        call(|m| m.set_trim_end());
        120
    })
    .log(move |_| format!("trim {:.2}..{:.2}; status {}", k.trim_start.get_untracked(), k.trim_end.get_untracked(), k.status.get_untracked()))
    .step(move |_| {
        set(k.video_position.local(), k.video_duration.get_untracked() * 0.3);
        300
    })
    .step(|_| {
        call(|m| m.play_pause());
        800
    })
    .log(move |_| format!("playing={} position={:.2}", k.playing.get_untracked(), k.video_position.get_untracked()))
    .shot("ui-8-video.png")
    .step(move |t| {
        t.note = format!("{:.3}", k.video_position.get_untracked());
        call(|m| m.prev_frame());
        300
    })
    .step(|_| {
        call(|m| m.next_frame());
        call(|m| m.next_frame());
        300
    })
    .log(move |t| format!("frame step: {} -> {:.3}", t.note, k.video_position.get_untracked()))
    .step(move |_| {
        set(k.gif_preset.local(), "High motion".into());
        set(k.gif_fade.local(), true);
        call(|m| m.toggle_mute());
        200
    })
    .log(move |_| format!("gif {} fade={} muted={}", k.gif_preset.get_untracked(), k.gif_fade.get_untracked(), k.muted.get_untracked()))
    .step(move |_| {
        call(|m| m.toggle_mute());
        set(k.gif_preset.local(), "Screen recording".into());
        set(k.gif_fade.local(), false);
        200
    })
    .shot("ui-8b-video-options.png")
    .step(|_| {
        call(|m| m.play_pause());
        300
    })
    .step(|_| {
        call(|m| m.frame_to_image());
        500
    })
    .log(move |_| format!("frame to image: mode={} {}", k.mode.get_untracked(), k.document_info.get_untracked()));
}

/// The library item `index`'s model, if there is one.
fn library_item(index: usize) -> Option<Rc<crate::vm::LibraryItemItem>> {
    sink().library.get_untracked().get(index).cloned()
}

fn isolated_library(library: &Path, output: &Path) -> bool {
    match (std::fs::canonicalize(library), std::fs::canonicalize(output)) {
        (Ok(library), Ok(output)) => library != output && library.starts_with(output),
        _ => false,
    }
}

fn library_steps(s: &mut Script) {
    let safe = env("JIFFSHOT_LIBRARY")
        .zip(env("JIFFSHOT_UITEST"))
        .is_some_and(|(library, output)| isolated_library(Path::new(&library), Path::new(&output)));
    if !safe {
        s.log(|_| "library edits skipped: JIFFSHOT_LIBRARY must be an existing folder inside JIFFSHOT_UITEST".to_owned());
        return;
    }

    let k = sink();
    s.step(move |_| {
        if let Some(first) = library_item(0) {
            first.model.run(|m| m.copy());
        }
        300
    })
    .log(move |_| {
        use jiffshot_capture::clipboard::{read, Pasted};
        let pasted = match read(crate::winutil::main_hwnd()) {
            Ok(Some(Pasted::Image { width, height, .. })) => format!("image {width}x{height}"),
            Ok(Some(_)) => "something else".to_owned(),
            Ok(None) => "nothing".to_owned(),
            Err(error) => format!("error {error}"),
        };
        format!("library copy: {pasted}; status: {}", k.status.get_untracked())
    });
    let original = Rc::new(RefCell::new(HashMap::<String, (bool, String)>::new()));
    let saved = original.clone();
    let restore_pins = original.clone();
    s.step(move |t| {
        let items = k.library.get_untracked();
        let count = items.len();
        for item in &items {
            let fields = item.fields.get_untracked();
            saved.borrow_mut().insert(fields.path, (fields.is_pinned, fields.tags));
        }
        t.note = count.to_string();
        if count > 1 {
            if let Some(first) = library_item(0) {
                first.model.run(|m| m.set_tags("uitest, docs".into()));
            }
        }
        300
    })
    .step(move |t| {
        if t.note != "0" && t.note != "1" {
            if let Some(last) = library_item(k.library.get_untracked().len().saturating_sub(1)) {
                last.model.run(|m| m.toggle_pin());
            }
        }
        300
    })
    .step(move |t| {
        if t.note == "0" || t.note == "1" {
            t.line("library: fewer than two captures, skipped");
            return 0;
        }
        let items = k.library.get_untracked();
        let f = |i: usize| items.get(i).map(|e| e.fields.get_untracked()).unwrap_or_default();
        let (first, second) = (f(0), f(1));
        t.line(format!("library: {}; first={} pinned={} tags=[{}{}]", k.library_info.get_untracked(), first.label, first.is_pinned, second.tags, first.tags));
        set(k.library_filter.local(), "Tag: uitest".into());
        300
    })
    .step(move |t| {
        if t.note == "0" || t.note == "1" {
            return 0;
        }
        t.line(format!("filter Tag: uitest -> {} item(s); filters: {}", k.library.get_untracked().len(), k.library_filters.get_untracked().join(" | ")));
        set(k.library_filter.local(), "All".into());
        set(k.library_search.local(), "zzz-nothing".into());
        300
    })
    .step(move |t| {
        if t.note == "0" || t.note == "1" {
            return 0;
        }
        t.line(format!("search zzz -> {}", k.library.get_untracked().len()));
        set(k.library_search.local(), String::new());
        200
    })
    .step(move |t| {
        if t.note == "0" || t.note == "1" {
            return 0;
        }
        for i in [0, 1] {
            if let Some(item) = library_item(i) {
                item.model.run(|m| m.toggle_select());
            }
        }
        200
    })
    .step(move |t| {
        if t.note == "0" || t.note == "1" {
            return 0;
        }
        t.line(format!("picked {}", k.library_selected.get_untracked()));
        set(k.library_expanded.local(), true);
        set(k.thumb_size.local(), 180.0);
        600
    })
    .step(move |t| {
        if t.note != "0" && t.note != "1" {
            t.shot("ui-9-library.png");
            call(|m| m.clear_library_selection());
            let original = restore_pins.borrow();
            for item in k.library.get_untracked() {
                let fields = item.fields.get_untracked();
                if original.get(&fields.path).is_some_and(|(pinned, _)| *pinned != fields.is_pinned) {
                    item.model.run(|m| m.toggle_pin());
                }
            }
        }
        300
    })
    .step(move |t| {
        if t.note == "0" || t.note == "1" {
            return 0;
        }
        for item in k.library.get_untracked() {
            let fields = item.fields.get_untracked();
            let tags = original.borrow().get(&fields.path).map(|(_, tags)| tags.clone());
            if let Some(tags) = tags {
                if tags != fields.tags {
                    item.model.run(move |m| m.set_tags(tags));
                }
            }
        }
        set(k.thumb_size.local(), 120.0);
        set(k.library_expanded.local(), false);
        300
    })
    .log(move |t| if t.note == "0" || t.note == "1" { String::new() } else { format!("library restored: {}", k.library_info.get_untracked()) });
}

/// Templates, the toolbar and layout switches, Image's commands, and the
/// other windows: dialogs, Preferences, toasts, the HUD, the overlay, Screen
/// Draw and the Capture window.
fn windows_steps(s: &mut Script, drop: String) {
    let k = sink();
    s.step(move |_| {
        set(k.template_theme.local(), "Ocean".into());
        set(k.template_numbers.local(), true);
        set(k.template_captions.local(), true);
        set(k.template_footer.local(), "Made with Jiffshot".into());
        200
    })
    .step(|_| {
        run("template:Two sections");
        500
    })
    .log(move |_| format!("template: {}; status {}", k.document_info.get_untracked(), k.status.get_untracked()))
    .step(move |_| {
        // The test image on the first zone, and twice more for the next ones.
        let paths = serde_json::to_string(&[
            crate::app::App::encode_drop_path(Path::new(&drop)),
            crate::app::App::encode_drop_path(Path::new(&drop)),
        ])
        .expect("test paths serialize");
        run(format!("drop:200,200|{paths}"));
        500
    })
    .log(move |_| format!("dropped: {}; selection={} panel={}", k.status.get_untracked(), k.selection.get_untracked(), k.panel.get_untracked()))
    .step(|_| {
        run("zone-fit:1");
        300
    })
    .log(move |_| format!("zone fit={}", k.zone_fit.get_untracked()))
    .step(|_| {
        call(|m| m.zoom_fit());
        400
    })
    .shot("ui-10-template.png")
    .step(|_| {
        run("toolbar:hide:Line");
        run("toolbar:up:Text");
        300
    })
    .log(move |_| format!("toolbar: {}", k.tool_order.get_untracked()))
    .shot("ui-11-toolbar.png")
    // The layout switches: the Effects panel, an icon-only toolbar, and the
    // side bar and tray hidden.
    .step(move |_| {
        set(k.show_effects.local(), true);
        300
    })
    .shot("ui-12-effects-panel.png")
    .step(move |_| {
        set(k.show_effects.local(), false);
        set(k.tool_labels.local(), false);
        set(k.show_side_bar.local(), false);
        set(k.show_tray.local(), false);
        300
    })
    .log(move |_| format!("layout: labels={} side={} tray={}", k.tool_labels.get_untracked(), k.show_side_bar.get_untracked(), k.show_tray.get_untracked()))
    .shot("ui-13-compact.png")
    .step(move |t| {
        set(k.tool_labels.local(), true);
        set(k.show_side_bar.local(), true);
        set(k.show_tray.local(), true);
        t.note = k.document_info.get_untracked();
        run("resize:800,500");
        300
    })
    .log(move |t| format!("resize: {} -> {}", t.note, k.document_info.get_untracked()))
    .step(|_| {
        call(|m| m.undo());
        run("trim-image:10,20,30,40");
        300
    })
    .log(move |_| format!("trim: -> {}", k.document_info.get_untracked()))
    .step(|_| {
        call(|m| m.undo());
        200
    })
    .step(|_| {
        call(|m| m.auto_trim());
        300
    })
    .log(move |_| format!("auto trim: -> {}; {}", k.document_info.get_untracked(), k.status.get_untracked()))
    .log(move |_| format!("recent files: {}", k.recent_files.get_untracked().len()))
    .shot_new_windows("ui-14-resize.png", |_| {
        if let (Some(owner), Some(scope)) = (super::main_window(), super::scope()) {
            let _ = super::dialogs::resize_image(&scope, &owner, 1600, 1000, |_, _| {});
        }
    })
    // Preferences: Cancelled (closed), so nothing is applied.
    .shot_new_windows("ui-15-preferences.png", |_| run("prefs:capture"))
    .shot_new_windows("ui-16-shortcuts.png", |_| {
        if let (Some(owner), Some(scope)) = (super::main_window(), super::scope()) {
            let _ = super::dialogs::keyboard_shortcuts(&scope, &owner);
        }
    })
    .shot_new_windows("ui-17-toast.png", move |_| set(k.toast.local(), "9001\u{1f}Capture saved\u{1f}Copied to the clipboard; opened in the editor\u{1f}0".into()))
    .shot_new_windows("ui-17b-toast-problem.png", move |_| set(k.toast.local(), "9002\u{1f}Recording failed\u{1f}The microphone is in use by another app\u{1f}1".into()))
    .step(|t| {
        // Closing an idle hidden toast releases its window and is idempotent.
        let closed = super::toast::close_idle_for_selftest();
        assert!(!super::toast::close_idle_for_selftest(), "closing idle toast must be idempotent");
        t.line(format!("toast idle close: closed={closed}"));
        50
    });
    hud_steps(s);
    overlay_steps(s);
    capture_window_steps(s);
    s.step(|_| {
        run("toolbar:reset");
        run("tool:Arrow");
        run("style-theme:Warm");
        300
    })
    .log(move |_| {
        let styles = k.quick_styles.get_untracked();
        format!("arrow quick styles themed: {}, first stroke {}", styles.len(), styles.first().map(|q| q.fields.get_untracked().stroke).unwrap_or_else(|| "-".into()))
    })
    .step(move |_| {
        if let Some(second) = k.quick_styles.get_untracked().get(1) {
            second.model.run(|m| m.toggle_favorite());
        }
        300
    })
    .step(move |t| {
        let styles = k.quick_styles.get_untracked();
        let favorite = styles.first().is_some_and(|q| q.fields.get_untracked().is_favorite);
        t.line(format!("favorite first: {favorite}"));
        if favorite {
            styles[0].model.run(|m| m.toggle_favorite());
        }
        run("style-theme:reset");
        300
    })
    .log(move |_| format!("toolbar reset: [{}], styles reset: {}", k.tool_order.get_untracked(), k.quick_styles.get_untracked().len()))
    .step(move |_| {
        set(k.template_theme.local(), "Light".into());
        set(k.template_numbers.local(), false);
        set(k.template_captions.local(), false);
        set(k.template_footer.local(), String::new());
        200
    });
}

const HUD_PANEL: &str = r#"{"panels":[{"id":9001,"area":[200,200,640,360],"status":"● Recording 0:07 · 210 frames\nShift+F9 pause · Shift+F10 stop · Esc cancels","buttons":["Stop","Pause","Draw","Cancel"]}],"borders":[{"id":9002,"area":[200,200,640,360]}]}"#;
const HUD_RECORDING: &str = r#"{"id":9003,"area":[200,200,640,360],"status":"","buttons":[],"toolbar":{"millis":29000,"frames":870,"paused":false,"cursor":true,"highlight":false,"clicks":true,"webcam":false,"webcam_corner":"bottom-right","webcam_circle":true,"system":false,"microphone":true,"draw":false,"draw_offered":true,"note":null}}"#;

fn show_capture_tab_fixture(t: &mut Test, tab: usize, timing: &str, running: bool, schedule: Option<&str>) {
    let mut settings = jiffshot_workflow::settings::Settings::default();
    settings.capture_window.tab = tab;
    settings.capture_window.timer = timing != "delay";
    settings.capture_window.timing = timing.into();
    settings.delay_seconds = 0;
    settings.schedule_area = Some((10, 20, 640, 360));
    settings.schedule = schedule.map(str::to_owned);
    let view = jiffshot_workflow::panel::unified_view(&settings, "PrtScn", running, false);
    match serde_json::to_string(&view) {
        Ok(json) => set(super::capture().sink.view.local(), json),
        Err(error) => t.line(format!("capture fixture: {error}")),
    }
}

fn show_capture_fixture(t: &mut Test, timing: &str, running: bool) {
    show_capture_tab_fixture(t, 0, timing, running, None);
}

fn show_capture_scheduled_fixture(t: &mut Test, timing: &str, running: bool) {
    show_capture_tab_fixture(t, 0, timing, running, Some("12:45"));
}

#[cfg(windows)]
fn capture_menus_script() -> Script {
    #[cfg(windows)]
    fn solid_color(paint: rustolonia::Paint) -> rustolonia::Color {
        match paint {
            rustolonia::Paint::Solid(brush) => brush.color,
            _ => panic!("expected a solid menu brush"),
        }
    }
    use super::capture_view::{menu_for_selftest, request_menu_for_selftest};
    use rustolonia::TemplatedControl;

    let mut script = Script(VecDeque::new());
    let previous = Rc::new(RefCell::new(None::<rustolonia::MenuFlyout>));
    script.step(|_| {
        run("theme:Dark");
        let window = crate::capture_window::window().expect("the Capture window is mounted");
        window.set_show_activated(false).expect("avoid activating the fixture");
        window.show().expect("show the Capture fixture");
        500
    });
    script.step(|test| {
        test.remember_windows();
        request_menu_for_selftest("edit", true);
        200
    });
    script.step(|_| {
        assert!(menu_for_selftest().is_none(), "hover alone opened a menu");
        request_menu_for_selftest("file", false);
        request_menu_for_selftest("file", false);
        200
    });
    script.step(|test| {
        assert!(menu_for_selftest().is_none(), "a cancelled pending click reopened the menu");
        test.line("capture_menu_pending_click_cancellation: no stale popup");
        request_menu_for_selftest("file", false);
        400
    });
    for (which, next) in [("file", "edit"), ("edit", "view"), ("view", "help"), ("help", "file")] {
        let previous = previous.clone();
        script.step(move |test| {
            if let Some(previous) = previous.borrow().as_ref() {
                assert!(!previous.is_open().expect("read the previous menu state"), "hover left two menus open");
            }
            let (active, menu) = menu_for_selftest().expect("a Capture menu is open");
            assert_eq!(active, which, "hover did not switch the active heading");
            assert!(menu.is_open().expect("read the menu state"));
            let presenter = menu.popup().expect("the menu popup").child().expect("the menu presenter")
                .expect("the menu presenter exists").cast::<TemplatedControl>().expect("a templated presenter");
            assert_eq!(solid_color(presenter.background().expect("read menu background").expect("menu background")),
                rustolonia::Color::from(0xFF161B26), "the menu is not RDM DarkBlue");
            assert_eq!(solid_color(presenter.border_brush().expect("read menu border").expect("menu border")),
                rustolonia::Color::from(0xFF2F3441), "the menu border is not RDM DarkBlue");
            assert!(menu.overlay_input_pass_through_element().expect("read overlay pass-through").is_some(),
                "the popup overlay blocks the adjacent headings");
            for (index, hwnd) in test.new_windows().iter().enumerate() {
                test.shot_of(*hwnd, &format!("capture-menu-{which}-{index}.png"));
            }
            if let (Some(scope), Some(window)) = (super::scope(), crate::capture_window::window()) {
                test.shot_of(scope.platform_handle(&window).expect("the Capture window handle"), &format!("capture-menu-bar-{which}.png"));
            }
            test.line(format!("capture_menu_hover_switching_and_dark_blue: {which}"));
            *previous.borrow_mut() = Some(menu);
            request_menu_for_selftest(next, true);
            300
        });
    }
    script.step(|_| {
        assert_eq!(menu_for_selftest().expect("the File menu is open").0, "file");
        request_menu_for_selftest("file", false);
        200
    });
    script.step(|test| {
        assert!(menu_for_selftest().is_none(), "clicking the active heading did not dismiss its menu");
        request_menu_for_selftest("help", true);
        test.line("capture_menu_toggle_and_idle_hover: dismissed");
        200
    });
    script.step(|_| {
        assert!(menu_for_selftest().is_none(), "hover reopened a dismissed menu");
        request_menu_for_selftest("edit", false);
        200
    });
    script.step(|test| {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
        use windows_sys::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
        let popup = *test.new_windows().first().expect("the Edit popup is visible");
        // SAFETY: popup belongs to this fixture; the key message has no borrowed data.
        assert_ne!(unsafe { PostMessageW(popup as HWND, WM_KEYDOWN, VK_ESCAPE as usize, 0) }, 0, "could not post Escape");
        200
    });
    script.step(|_| {
        assert!(menu_for_selftest().is_none(), "dismissal left a stale active heading");
        assert!(crate::capture_window::window().expect("the Capture fixture").is_visible().expect("read Capture visibility"),
            "Escape closed the owner instead of its menu");
        request_menu_for_selftest("file", false);
        200
    });
    script.step(|_| {
        run("theme:Light");
        300
    });
    script.step(|_| {
        assert!(menu_for_selftest().is_none(), "a theme change retained the old popup palette");
        request_menu_for_selftest("file", false);
        300
    });
    script.step(|test| {
        let (_, menu) = menu_for_selftest().expect("the light File menu is open");
        let presenter = menu.popup().expect("the menu popup").child().expect("the menu presenter")
            .expect("the menu presenter exists").cast::<TemplatedControl>().expect("a templated presenter");
        assert_ne!(solid_color(presenter.background().expect("read light menu background").expect("light menu background")),
            rustolonia::Color::from(0xFF161B26), "DarkBlue leaked into the light theme");
        menu.hide().expect("dismiss the light menu");
        test.line("capture_menu_dismissal_and_theme_switch: light palette preserved");
        0
    });
    script
}

/// Checks the Capture window's normal and automatic states and its chooser.
fn capture_ux_steps(s: &mut Script) {
    let k = sink();
    s.step(|t| {
        run("theme:Dark");
        match crate::capture_window::window() {
            Some(window) => {
                if let Err(error) = window.set_show_activated(false).and_then(|_| window.show()) {
                    t.line(format!("capture window: {error:?}"));
                }
            }
            None => t.line("capture window: not mounted"),
        }
        500
    })
    .step(|_| {
        crate::app::act(|app| app.open_capture_window()).expect("open Capture from the editor");
        400
    })
    .step(|t| {
        let scope = super::scope().expect("the editor scope is available");
        let editor = scope.main_window().expect("the editor is mounted");
        assert_eq!(
            editor.window_state().expect("read the editor window state"),
            rustolonia::WindowState::Minimized,
            "opening Capture must minimize the editor"
        );
        assert!(
            crate::capture_window::window()
                .expect("the Capture window is mounted")
                .is_visible()
                .expect("read Capture visibility"),
            "the Capture window must remain visible while the editor is minimized"
        );
        t.line("capture_button_minimizes_editor: Capture stays visible with the editor minimized");
        crate::app::act(|app| app.show_editor()).expect("restore the editor after the Capture check");
        400
    })
    .step(|t| {
        match (super::scope(), crate::capture_window::window()) {
            (Some(scope), Some(window)) => match scope.platform_handle(&window) {
                Ok(hwnd) => t.note = hwnd.to_string(),
                Err(error) => t.line(format!("capture window handle: {error:?}")),
            },
            _ => t.line("capture window: not mounted"),
        }
        show_capture_fixture(t, "delay", false);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-manual.png");
        } else {
            t.line("capture window: not shown");
        }
        t.shot("editor-dark.png");
        show_capture_fixture(t, "interval", false);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-interval.png");
        }
        show_capture_fixture(t, "interval", true);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-interval-running.png");
        }
        show_capture_fixture(t, "delay", true);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-manual-interval-running.png");
        }
        show_capture_scheduled_fixture(t, "delay", false);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-manual-schedule-running.png");
        }
        show_capture_scheduled_fixture(t, "delay", true);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-manual-both-running.png");
        }
        show_capture_scheduled_fixture(t, "interval", true);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-interval-schedule-running.png");
        }
        show_capture_scheduled_fixture(t, "schedule", true);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-schedule-both-running.png");
        }
        show_capture_fixture(t, "schedule", false);
        500
    })
    .step(move |t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-schedule.png");
        }
        show_capture_fixture(t, "schedule", true);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-schedule-interval-running.png");
        }
        show_capture_tab_fixture(t, 1, "interval", true, None);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-image-interval-running.png");
        }
        show_capture_tab_fixture(t, 1, "delay", false, None);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-image-manual.png");
        }
        show_capture_tab_fixture(t, 2, "delay", false, None);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-video.png");
        }
        show_capture_scheduled_fixture(t, "delay", true);
        run("theme:Light");
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-manual-both-running-light.png");
        }
        t.shot("editor-light.png");
        show_capture_fixture(t, "delay", false);
        500
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-manual-light.png");
        }
        show_capture_fixture(t, "interval", false);
        500
    })
    .step(move |t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "capture-interval-light.png");
        }
        if let Some(window) = crate::capture_window::window() {
            if let Err(error) = window.hide() {
                t.line(format!("capture window: {error:?}"));
            }
        }
        t.remember_windows();
        let chooser = serde_json::json!({
            "panels": [{
                "id": 9004,
                "area": [200, 200, 640, 360],
                "status": jiffshot_workflow::panel::SELECT_CREATE_PROMPT,
                "buttons": jiffshot_workflow::panel::SELECT_CREATE_CHOICES,
            }],
            "borders": [],
        });
        set(k.hud.local(), chooser.to_string());
        500
    })
    .step(move |t| {
        let windows = t.new_windows();
        if windows.is_empty() {
            t.line("capture chooser: not shown");
        }
        for hwnd in windows {
            t.shot_of(hwnd, "capture-chooser.png");
        }
        set(k.hud.local(), r#"{"panels":[],"borders":[]}"#.into());
        200
    })
    .step(move |t| {
        t.remember_windows();
        let countdown = serde_json::json!({
            "panels": [],
            "borders": [],
            "countdowns": [{ "id": 9005, "area": [200, 200, 640, 360], "title": "Get ready to capture", "seconds": 3, "progress": 0.72 }],
        });
        set(k.hud.local(), countdown.to_string());
        500
    })
    .step(move |t| {
        let windows = t.new_windows();
        if windows.is_empty() {
            t.line("capture countdown: not shown");
        }
        for hwnd in windows {
            t.shot_of(hwnd, "capture-countdown.png");
        }
        set(k.hud.local(), r#"{"panels":[],"borders":[],"countdowns":[]}"#.into());
        200
    })
    .step(|t| {
        if env("JIFFSHOT_UITEST_KEEP").is_some() {
            run("theme:Dark");
            show_capture_fixture(t, "delay", false);
            match crate::capture_window::window() {
                Some(window) => {
                    if let Err(error) = window.set_show_activated(false).and_then(|_| window.show()) {
                        t.line(format!("capture window: {error:?}"));
                    }
                }
                None => t.line("capture window: not mounted"),
            }
        }
        200
    });
}

/// A capture panel and outline from the capture side's JSON, then the
/// recording toolbar: recording, then paused with the webcam on and the
/// microphone off.
fn hud_steps(s: &mut Script) {
    let k = sink();
    s.step(move |t| {
        t.remember_windows();
        set(k.hud.local(), HUD_PANEL.into());
        400
    })
    .step(|t| {
        for hwnd in t.new_windows() {
            let r = window_rect(hwnd);
            let name = if r.width > 600 { "ui-19-hud-border.png" } else { "ui-19-hud-panel.png" };
            t.shot_of(hwnd, name);
            let line = format!(
                "hud window at {},{} size {}x{} affinity 0x{:X}; on the frame: {}; inside: {}",
                r.x,
                r.y,
                r.width,
                r.height,
                affinity(hwnd),
                probe(r.x + 1, r.y + r.height / 2, hwnd),
                probe(r.x + r.width / 2, r.y + r.height / 2, hwnd)
            );
            t.line(line);
        }
        0
    })
    .step(move |t| {
        t.remember_windows();
        set(k.hud.local(), format!(r#"{{"panels":[{HUD_RECORDING}],"borders":[]}}"#));
        500
    })
    .step(|t| {
        for hwnd in t.new_windows() {
            t.shot_of(hwnd, "ui-19b-recording-toolbar.png");
            let r = window_rect(hwnd);
            let line = format!("recording toolbar at {},{} size {}x{} affinity 0x{:X}", r.x, r.y, r.width, r.height, affinity(hwnd));
            t.line(line);
        }
        0
    })
    .step(move |_| {
        let paused = HUD_RECORDING
            .replace("\"paused\":false", "\"paused\":true")
            .replace("\"webcam\":false", "\"webcam\":true")
            .replace("\"microphone\":true", "\"microphone\":false")
            .replace("\"millis\":29000", "\"millis\":3725000")
            .replace("\"note\":null", "\"note\":\"no microphone: the device is in use\"");
        set(k.hud.local(), format!(r#"{{"panels":[{paused}],"borders":[]}}"#));
        400
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the recording toolbar disappeared after its audio warning resized it");
        for hwnd in windows {
            t.shot_of(hwnd, "ui-19c-recording-toolbar-paused.png");
        }
        0
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the recording toolbar must be present before hiding it");
        super::hud::native::hide(windows[0]);
        200
    })
    .step(|t| {
        assert!(t.new_windows().is_empty(), "the recording toolbar was not hidden");
        super::restore_recording_controls().expect("restore recording controls");
        400
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the hidden recording toolbar was not restored");
        t.shot_of(windows[0], "ui-19d-recording-toolbar-restored.png");
        0
    })
    .step(|_| {
        let mut settings = jiffshot_workflow::settings::Settings::default();
        settings.capture_window.tab = 2;
        let view = jiffshot_workflow::panel::unified_view(&settings, "PrtScn", false, true);
        set(super::capture().sink.view.local(), serde_json::to_string(&view).expect("recording Capture view"));
        let window = crate::capture_window::window().expect("Capture window");
        window.set_show_activated(false).expect("non-activating Capture fixture");
        window.show().expect("show recording Capture fixture");
        500
    })
    .step(|t| {
        let window = crate::capture_window::window().expect("Capture window");
        let scope = super::scope().expect("UI scope");
        let hwnd = scope.platform_handle(&window).expect("Capture window handle");
        t.shot_of(hwnd, "capture-recording-controls.png");
        window.hide().expect("hide recording Capture fixture");
        200
    })
    .step(move |_| {
        set(k.hud.local(), r#"{"panels":[],"borders":[]}"#.into());
        200
    })
    .log(|t| format!("hud after clear: {} new windows still shown", t.new_windows().len()))
    .step(|t| {
        assert!(t.new_windows().is_empty(), "recording controls remained after the recording ended");
        assert!(super::restore_recording_controls().is_err(), "restoring controls must not start a new recording");
        0
    });
}

/// Input for the overlay showing, through its windows (so they redraw).
fn overlay_input(session: u64, kind: i32, x: f64, y: f64, value: i32, mods: i32) -> api::OverlayState {
    super::overlay::feed(kind, x, y, value, mods).unwrap_or_else(|| api::input(session, kind, x, y, value, mods))
}

fn session_of(json: &str) -> u64 {
    serde_json::from_str::<serde_json::Value>(json).ok().and_then(|v| v["id"].as_u64()).unwrap_or(0)
}

fn describe_overlay(session: u64, st: &api::OverlayState) -> String {
    let lit = st.lit();
    let monitor = st.monitor();
    format!(
        "lit {},{} {}x{} kind {} '{}' {} on {},{} {}x{} at {}x",
        lit.x,
        lit.y,
        lit.width,
        lit.height,
        st.lit_kind,
        api::text(session, api::TEXT_TITLE).expect("selection title"),
        api::text(session, api::TEXT_SIZE).expect("selection size"),
        monitor.x,
        monitor.y,
        monitor.width,
        monitor.height,
        st.scale
    )
}

/// The selection overlay over the capture side's generated desktop (two
/// screens, the second at 150%, two windows): hover, wheel, a Shift drag,
/// help, the second screen, freehand, multi-area and video guides, each shown
/// for real and saved, then input timings.
fn overlay_steps(s: &mut Script) {
    let k = sink();
    let start = move |t: &mut Test, mode: i32| -> u64 {
        let json = api::demo(mode);
        t.note = session_of(&json).to_string();
        t.remember_windows();
        set(k.overlay.local(), json);
        600
    };
    let session = |t: &Test| t.note.parse::<u64>().unwrap_or(0);
    let shoot = |t: &mut Test, names: &[&str]| {
        let mut shown = t.new_windows();
        shown.sort_by_key(|w| window_rect(*w).x);
        for (hwnd, name) in shown.iter().zip(names) {
            if !name.is_empty() {
                t.shot_of(*hwnd, name);
            }
        }
    };
    let end = move |t: &mut Test| -> u64 {
        set(k.overlay.local(), String::new());
        api::end_demo(t.note.parse().unwrap_or(0));
        200
    };
    s.step(move |t| start(t, 0))
        .step(move |t| {
            let id = session(t);
            let st = overlay_input(id, api::MOVE, 400.0, 300.0, 0, 0);
            t.line(format!("overlay hover: {}", describe_overlay(id, &st)));
            300
        })
        .step(move |t| {
            shoot(t, &["ui-20-overlay-hover.png", "ui-20b-overlay-other-screen.png"]);
            let id = session(t);
            let st = overlay_input(id, api::WHEEL, 400.0, 300.0, 120, 0);
            t.line(format!("overlay wheel up: {}", describe_overlay(id, &st)));
            overlay_input(id, api::PRESS, 200.0, 200.0, 0, 0);
            overlay_input(id, api::MOVE, 500.0, 400.0, 0, 0);
            let st = overlay_input(id, api::MOVE, 760.0, 460.0, 0, 1);
            t.line(format!("overlay shift drag: {}", describe_overlay(id, &st)));
            300
        })
        .step(move |t| {
            shoot(t, &["ui-21-overlay-drag.png"]);
            let st = overlay_input(session(t), api::RELEASE, 760.0, 460.0, 0, 1);
            t.line(format!("overlay released: done {}", st.has(api::FLAG_DONE)));
            end(t)
        })
        .step(move |t| start(t, 0))
        .step(move |t| {
            let id = session(t);
            overlay_input(id, api::KEY, 400.0, 300.0, 0x70, 0);
            let st = overlay_input(id, api::MOVE, 1900.0, 500.0, 0, 0);
            t.line(format!("overlay second screen: {}", describe_overlay(id, &st)));
            300
        })
        .step(move |t| {
            shoot(t, &["", "ui-22-overlay-help-150.png"]);
            // Timing: the pointer sweeping the first screen.
            let id = session(t);
            let mut times = Vec::with_capacity(240);
            for i in 0..240 {
                let f = f64::from(i) / 239.0;
                let begin = Instant::now();
                api::input(id, api::MOVE, 40.0 + 1200.0 * f, 360.0 + 300.0 * (f * 12.0).sin(), 0, 0);
                times.push(begin.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            let avg = times.iter().sum::<f64>() / times.len() as f64;
            t.line(format!("overlay timing (240 moves): input avg {avg:.2} ms, p95 {:.2} ms, max {:.2} ms", times[228], times[239]));
            let st = overlay_input(id, api::CANCEL, 0.0, 0.0, 0, 0);
            t.line(format!("overlay cancelled: done {}", st.has(api::FLAG_DONE)));
            end(t)
        })
        .step(move |t| start(t, 1))
        .step(move |t| {
            let id = session(t);
            overlay_input(id, api::PRESS, 840.0, 360.0, 0, 0);
            let mut st = api::OverlayState::default();
            for i in 1..=60 {
                let a = f64::from(i) / 60.0 * std::f64::consts::PI * 1.7;
                st = overlay_input(id, api::MOVE, 640.0 + 200.0 * a.cos(), 360.0 + 200.0 * a.sin(), 0, 0);
            }
            let points = api::points(id, api::POINTS_PATH, 4096).len() / 2;
            t.line(format!("overlay freehand: {points} points, {}", describe_overlay(id, &st)));
            300
        })
        .step(move |t| {
            shoot(t, &["ui-23-overlay-freehand.png"]);
            end(t)
        })
        .step(move |t| start(t, 2))
        .step(move |t| {
            let id = session(t);
            for ((ax, ay), (bx, by)) in [((180.0, 150.0), (520.0, 330.0)), ((640.0, 400.0), (1000.0, 620.0))] {
                overlay_input(id, api::PRESS, ax, ay, 0, 0);
                overlay_input(id, api::MOVE, (ax + bx) / 2.0, (ay + by) / 2.0, 0, 0);
                overlay_input(id, api::MOVE, bx, by, 0, 0);
                overlay_input(id, api::RELEASE, bx, by, 0, 0);
            }
            overlay_input(id, api::MOVE, 1100.0, 200.0, 0, 0);
            t.line(format!("overlay multi-area: {} regions", api::points(id, api::POINTS_REGIONS, 4096).len() / 4));
            300
        })
        .step(move |t| {
            shoot(t, &["ui-24-overlay-multi.png"]);
            let st = overlay_input(session(t), api::KEY, 1100.0, 200.0, 0x0D, 0);
            t.line(format!("overlay multi-area Enter: done {}", st.has(api::FLAG_DONE)));
            end(t)
        })
        .step(move |t| start(t, 3))
        .step(move |t| {
            let id = session(t);
            overlay_input(id, api::KEY, 640.0, 360.0, i32::from(b'G'), 0);
            let st = overlay_input(id, api::MOVE, 640.0, 360.0, 0, 0);
            t.line(format!("overlay video guides: {}", st.has(api::FLAG_GUIDES)));
            300
        })
        .step(move |t| {
            shoot(t, &["ui-25-overlay-video-guides.png"]);
            end(t)
        })
        .step(|t| {
            let closed = super::overlay::close_idle_for_selftest();
            assert!(
                closed >= 1,
                "expected idle overlay windows to close after capture ended"
            );
            assert_eq!(
                super::overlay::close_idle_for_selftest(),
                0,
                "closing idle overlay windows must be idempotent"
            );
            t.line(format!("overlay idle close: closed {closed} cached window(s)"));
            100
        })
        // Screen Draw over a small area: a box and an arrow, then the window.
        .step(move |t| {
            let json = api::draw_demo(Rect::new(120, 120, 420, 260));
            t.note = serde_json::from_str::<serde_json::Value>(&json).ok().and_then(|v| v["id"].as_u64()).unwrap_or(0).to_string();
            t.remember_windows();
            set(k.screen_draw.local(), json);
            400
        })
        .step(move |_| {
            for (kind, x, y, value) in [
                (api::KEY, 0.0, 0.0, i32::from(b'S')),
                (api::PRESS, 60.0, 50.0, 0),
                (api::MOVE, 300.0, 200.0, 0),
                (api::RELEASE, 300.0, 200.0, 0),
                (api::KEY, 0.0, 0.0, i32::from(b'A')),
                (api::PRESS, 340.0, 40.0, 0),
                (api::MOVE, 220.0, 120.0, 0),
                (api::RELEASE, 220.0, 120.0, 0),
            ] {
                super::overlay::feed_draw(kind, x, y, value);
            }
            300
        })
        .step(move |t| {
            for hwnd in t.new_windows() {
                let r = window_rect(hwnd);
                let line = format!("screen draw window at {},{} size {}x{} affinity 0x{:X}", r.x, r.y, r.width, r.height, affinity(hwnd));
                t.line(line);
                t.shot_of(hwnd, "ui-26-screen-draw.png");
            }
            api::draw_end();
            set(k.screen_draw.local(), String::new());
            200
        });
}

#[cfg(target_os = "macos")]
fn native_lifetime_steps(s: &mut Script) {
    s.step(|t| {
        t.note = platform::window_lifetime().expect("native window lifetime").to_string();
        300
    })
    .step(|t| {
        let number = t.note.parse::<u32>().expect("native window number");
        platform::finish_window_lifetime(number).expect("native window exclusion ownership");
        t.line("native window lifetime: close retired only its own exclusion and cleared cloak state");
        0
    });
}

#[cfg(target_os = "macos")]
fn assert_rendered_guide(rect: Rect, label: &str) {
    let guides = super::overlay::rendered_guides_for_selftest(2).expect("could not inspect the rendered video guides");
    assert_eq!(guides.len(), 2, "each synthetic monitor must draw the guide");
    for guide in guides {
        let d = |value: i32| f64::from(value) / guide.scale;
        assert_eq!(guide.bounds, [
            d(rect.x - 1 - guide.monitor.x),
            d(rect.y - 1 - guide.monitor.y),
            d(rect.width + 2),
            d(rect.height + 2),
        ]);
        assert_eq!(guide.label.as_deref(), Some(label));
        assert!(guide.visible, "the guide controls are hidden: {guide:?}");
    }
}

#[cfg(target_os = "macos")]
fn video_guides_script() -> Script {
    let mut s = Script(VecDeque::new());
    let k = sink();
    s.step(move |t| {
        let json = api::demo(3);
        t.note = session_of(&json).to_string();
        t.remember_windows();
        set(k.overlay.local(), json);
        500
    })
    .step(|t| {
        assert!(t.new_windows().len() >= 2, "the synthetic selection windows were not shown");
        let state = super::overlay::feed(api::KEY, 0.0, 0.0, i32::from(b'G'), 0).expect("the overlay is not active");
        assert!(state.has(api::FLAG_GUIDES), "video guides did not turn on");
        let guides = super::overlay::guides_for_selftest().expect("the guide scene is unavailable");
        assert_eq!(guides[2], (Rect::new(80, 60, 640, 480), (640, 480)));
        250
    })
    .step(|_| {
        assert_rendered_guide(Rect::new(80, 60, 640, 480), "640 × 480");
        let state = super::overlay::feed(api::MOVE, 1600.0, 300.0, 0, 0).expect("the overlay is not active");
        assert!(state.has(api::FLAG_GUIDES));
        let guides = super::overlay::guides_for_selftest().expect("the guide scene is unavailable");
        assert_eq!(guides[2], (Rect::new(1280, 60, 640, 480), (640, 480)));
        250
    })
    .step(|t| {
        assert_rendered_guide(Rect::new(1280, 60, 640, 480), "640 × 480");
        let id = t.note.parse::<u64>().expect("overlay session ID");
        assert!(super::overlay::feed(api::MOVE, f64::from(i32::MIN), 300.0, 0, 0).is_none());
        assert!(!api::pending(id), "a guide geometry error did not fail the selection");
        assert!(super::overlay::guides_for_selftest().is_none(), "a failed overlay stayed active");
        api::end_demo(id);
        t.line("video guides: rendered and moved across synthetic monitors without pointer events; invalid geometry failed the selection");
        200
    })
    .step(|t| {
        assert!(t.new_windows().is_empty(), "selection windows remained visible");
        t.line("video guides: selection windows are hidden");
        0
    });
    s
}

#[cfg(target_os = "macos")]
fn assert_mapped_window(actual: [f64; 4], bounds: [f64; 4], viewport: ([f64; 4], [f64; 4])) {
    let scale = jiffshot_capture::screen::scale_factor();
    let padding = [bounds[0] - actual[0], bounds[1] - actual[1], actual[2] - bounds[2], actual[3] - bounds[3]];
    assert!(padding.iter().all(|value| *value >= -0.000_001 && *value < scale + 0.000_001), "window {actual:?} does not tightly enclose {bounds:?}");
    assert!(actual.iter().zip(viewport.0).all(|(a, b)| (a - b).abs() < 0.000_001), "surface frame {:?} differs from window {actual:?}", viewport.0);
    let content = [
        (bounds[0] - actual[0]) / scale,
        (bounds[1] - actual[1]) / scale,
        (bounds[2] - bounds[0]) / scale,
        (bounds[3] - bounds[1]) / scale,
    ];
    assert!(viewport.1.iter().zip(content).all(|(a, b)| (a - b).abs() < 0.000_001), "surface placement {:?} differs from {content:?}", viewport.1);
}

#[cfg(target_os = "macos")]
fn relative_in_window(frame: [f64; 4], x: f64, y: f64) -> (f64, f64) {
    ((x - frame[0]) / (frame[2] - frame[0]), (y - frame[1]) / (frame[3] - frame[1]))
}

#[cfg(target_os = "macos")]
fn assert_overlay_magnifier_center(grid: bool) {
    let scale = jiffshot_capture::screen::scale_factor();
    let zoom = ((8.0 * scale).round() as i32).max(6);
    let gap = (22.0 * scale).round() as i32;
    let x = 64 + gap + 7 * zoom + zoom / 2;
    let y = 300 + gap + 7 * zoom + zoom / 2;
    let pixels = platform::raw_desktop_pixels(Rect::new(x - 2, y - 2, 5, 5)).expect("magnifier pixels");
    let pixel = &pixels[(2 * 5 + 2) * 4..][..3];
    if grid {
        assert!(pixel.iter().all(|value| (40..=90).contains(value)), "the magnifier did not sample the grid pixel: {pixel:?}");
    } else {
        assert!(pixel[0] > 100 && pixel[1] > 170 && pixel[2] > 180, "the magnifier did not sample the adjacent pixel: {pixel:?}");
    }
}

#[cfg(target_os = "macos")]
fn overlay_script() -> Script {
    let mut s = Script(VecDeque::new());
    let k = sink();
    native_lifetime_steps(&mut s);
    s.step(move |t| {
        let mut announcement: serde_json::Value = serde_json::from_str(&api::demo(0)).expect("selection announcement");
        announcement["monitors"][0]["bounds"] = serde_json::json!([0.25, 0.25, 1280.25, 720.25]);
        let json = announcement.to_string();
        t.note = json.clone();
        t.remember_windows();
        set(k.overlay.local(), json);
        600
    })
    .step(move |t| {
        let windows = t.new_windows();
        assert!(windows.len() >= 2, "the synthetic selection windows were not shown");
        let measured: Vec<_> = windows.iter().map(|number| (*number, window_rect(*number), platform::window_bounds(*number))).collect();
        let first = measured.iter().find(|(_, rect, _)| rect.x == 0 && rect.width >= 1280).map(|(number, _, _)| *number)
            .unwrap_or_else(|| panic!("the first selection window is unavailable: {measured:?}"));
        let actual = platform::window_bounds(first).expect("selection window bounds");
        let bounds = [0.25, 0.25, 1280.25, 720.25];
        let viewport = super::overlay::viewport_for_selftest(Rect::new(0, 0, 1280, 720)).expect("selection viewport");
        assert_mapped_window(actual, bounds, viewport);
        assert!(platform::window_hits(first, 401.0, 301.0), "the transparent selection window does not receive pointer hits");
        if env("JIFFSHOT_UITEST_OVERLAY_PIXELS").is_some() {
            let pixels = platform::raw_desktop_pixels(Rect::new(76, 62, 8, 8)).expect("selection pixels");
            let sample = |row: usize| &pixels[(row * 8 + 4) * 4..][..3];
            let grid = sample(2);
            let above = sample(1);
            let below = sample(3);
            assert!(grid.iter().zip(above).all(|(a, b)| u16::from(*a) + 10 < u16::from(*b))
                && grid.iter().zip(below).all(|(a, b)| u16::from(*a) + 10 < u16::from(*b)),
                "selection screenshot grid is misplaced: above {above:?}, grid {grid:?}, below {below:?}");
            t.line("overlay pixels: fractional screenshot placement matches the native display");
        }
        platform::move_in_window(first, relative_in_window(actual, 401.0, 301.0)).expect("could not deliver selection mouse movement");
        assert_eq!(super::overlay::cursor_for_selftest(), Some([401, 301]), "selection pointer did not use the enclosing window origin");
        let state = super::overlay::feed(api::MOVE, 63.75, 300.25, 0, 0).expect("the overlay is not active");
        assert_eq!(state.cursor, [64, 300]);
        assert_eq!(state.cursor_precise, [63.75, 300.25]);
        250
    })
    .step(|_| {
        if env("JIFFSHOT_UITEST_OVERLAY_PIXELS").is_some() {
            assert_overlay_magnifier_center(false);
        }
        let state = super::overlay::feed(api::MOVE, 64.25, 300.25, 0, 0).expect("the overlay is not active");
        assert_eq!(state.cursor, [64, 300]);
        assert_eq!(state.cursor_precise, [64.25, 300.25]);
        250
    })
    .step(move |t| {
        if env("JIFFSHOT_UITEST_OVERLAY_PIXELS").is_some() {
            assert_overlay_magnifier_center(true);
            t.line("overlay magnifier: fractional pointer positions select adjacent native pixels");
        }
        let id = session_of(&t.note);
        let windows = t.new_windows();
        let state = super::overlay::feed(api::WHEEL, 400.25, 300.125, 120, 0).expect("the overlay is not active");
        assert_eq!(state.cursor_precise, [400.25, 300.125]);
        assert_eq!(state.lit_kind, 1, "wheel input did not use its own pointer position");
        t.line("overlay wheel: input updates the fractional pointer and target");
        let state = super::overlay::feed(api::MOVE, 400.0, 300.0, 0, 0).expect("the overlay is not active");
        assert!(!state.has(api::FLAG_DONE));
        assert_eq!(state.cursor, [400, 300]);
        assert_eq!(state.lit_kind, 1);
        assert!(platform::close_owned_window(windows[0]), "could not close the synthetic selection window");
        set(k.overlay.local(), String::new());
        t.line(format!("overlay {id}: selection windows shown; closed one native window"));
        200
    })
    .step(move |t| {
        set(k.overlay.local(), t.note.clone());
        600
    })
    .step(move |t| {
        let id = session_of(&t.note);
        assert!(t.new_windows().len() >= 2, "the closed selection window was not recreated");
        super::overlay::feed(api::PRESS, 200.0, 200.0, 0, 0).expect("the restored overlay is not active");
        let state = super::overlay::feed(api::MOVE, 760.0, 460.0, 0, api::MOD_SHIFT).expect("the restored overlay stopped");
        assert_eq!((state.lit().width, state.lit().height), (520, 520), "a constrained selection must remain square at the desktop edge");
        let state = super::overlay::feed(api::RELEASE, 760.0, 460.0, 0, api::MOD_SHIFT).expect("the restored overlay stopped");
        assert!(state.has(api::FLAG_DONE), "the restored overlay did not finish selection");
        set(k.overlay.local(), String::new());
        api::end_demo(id);
        t.line("overlay recovery: recreated the closed window and completed a selection");
        200
    })
    .step(|t| {
        assert!(t.new_windows().is_empty(), "selection windows remained visible after capture");
        t.line("overlay cleanup: selection windows are hidden");
        0
    })
    .step(move |t| {
        let json = api::draw_demo_sized(Rect::new(120, 120, 420, 260), 210, 130);
        let mut root: serde_json::Value = serde_json::from_str(&json).expect("Screen Draw demo announcement");
        assert_eq!(root["pixels"], serde_json::json!([210, 130]));
        root["bounds"] = serde_json::json!([120.25, 120.25, 540.25, 380.25]);
        t.note = root["id"].as_u64().expect("Screen Draw session ID").to_string();
        t.remember_windows();
        set(k.screen_draw.local(), root.to_string());
        400
    })
    .step(move |t| {
        let id = t.note.parse::<u64>().expect("Screen Draw session ID");
        assert!(api::draw_pending(id));
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the Screen Draw window was not shown");
        let actual = platform::window_bounds(windows[0]).expect("Screen Draw window bounds");
        let bounds = [120.25, 120.25, 540.25, 380.25];
        let viewport = super::overlay::draw_viewport_for_selftest(id).expect("Screen Draw viewport");
        assert_mapped_window(actual, bounds, viewport);
        assert!(platform::window_hits(windows[0], 330.0, 250.0), "the transparent Screen Draw window does not receive pointer hits");
        super::overlay::feed_draw(api::KEY, 0.0, 0.0, i32::from(b'S'));
        let point = |fraction: f64| relative_in_window(
            actual,
            bounds[0] + (bounds[2] - bounds[0]) * fraction,
            bounds[1] + (bounds[3] - bounds[1]) * fraction,
        );
        platform::drag_window(windows[0], point(0.25), point(0.75)).expect("could not deliver Screen Draw mouse events");
        let mut pixels = vec![0; 210 * 130 * 4];
        assert_eq!(api::draw_copy(id, &mut pixels, 210, 130), Ok(true));
        let at = (32 * 210 + 105) * 4;
        let pixel = &pixels[at..at + 4];
        assert!(pixel[2] > 200 && pixel[1] < 80 && pixel[0] < 80 && pixel[3] > 200, "expected the box at its mapped position: {pixel:?}");
        t.line("screen draw: native preview and pointer map to recording pixels");
        200
    })
    .step(move |t| {
        if env("JIFFSHOT_UITEST_OVERLAY_PIXELS").is_some() {
            let pixels = platform::raw_desktop_pixels(Rect::new(324, 180, 12, 12)).expect("Screen Draw pixels");
            assert!(pixels.chunks_exact(4).any(|pixel| pixel[2] > 180 && u16::from(pixel[2]) > u16::from(pixel[0].max(pixel[1])) + 80),
                "the Screen Draw mark was not visible at the mapped position");
            t.line("screen draw pixels: the mapped mark is visible on the desktop");
        }
        api::draw_end();
        set(k.screen_draw.local(), String::new());
        200
    })
    .step(|t| {
        assert!(t.new_windows().is_empty(), "the Screen Draw window remained visible");
        t.line("screen draw cleanup: window is hidden");
        0
    });
    s
}

#[cfg(target_os = "macos")]
fn prepare_popup(open: impl FnOnce() -> std::result::Result<(), String>) -> (i64, u32) {
    let before = super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations");
    open().expect("could not open the test popup");
    let after = super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations");
    let added: Vec<_> = after.into_iter().filter(|entry| !before.contains(entry)).collect();
    assert_eq!(added.len(), 1, "opening a popup did not create exactly one new gate token");
    let (token, number) = added[0];
    assert_eq!(platform::exclusion_window_visible(number), Some(false), "the native popup was shown before recording acknowledged it");
    assert!(jiffshot_capture::screen::is_excluded_window(number), "the native popup was not registered for exclusion");
    assert!(!jiffshot_capture::screen::exclusion_ready(number), "the popup bypassed the active recording");
    (token, number)
}

#[cfg(target_os = "macos")]
fn assert_popup_visible(popup: (i64, u32)) {
    let (token, number) = popup;
    let pending = super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations");
    assert_eq!(platform::exclusion_window_visible(number), Some(true), "popup {token}/{number} did not appear; pending: {pending:?}");
    assert!(jiffshot_capture::screen::is_excluded_window(number), "the visible popup is not registered for exclusion");
    assert_eq!(
        super::hud::native_popup_macos::acknowledge_for_selftest(token).expect("could not test duplicate acknowledgment"),
        rustolonia_sys::E_INVALIDARG,
        "the host accepted a duplicate popup acknowledgment"
    );
}

#[cfg(target_os = "macos")]
fn popup_visible_samples(area: Rect, popup_rect: Rect, raw: &[u8]) -> Vec<usize> {
    let intersection = popup_rect.intersect(area)
        .unwrap_or_else(|| panic!("the test popup {popup_rect:?} does not overlap the recording probe {area:?}"));
    let mut samples = Vec::new();
    for y in 0..130 {
        for x in 0..210 {
            let desktop_x = area.x + ((2 * x + 1) * area.width / 420);
            let desktop_y = area.y + ((2 * y + 1) * area.height / 260);
            if desktop_x >= intersection.x + 2 && desktop_x < intersection.right() - 2
                && desktop_y >= intersection.y + 2 && desktop_y < intersection.bottom() - 2
            {
                let offset = ((y * 210 + x) * 4) as usize;
                if !green_pixel(raw, offset) {
                    samples.push(offset);
                }
            }
        }
    }
    assert!(samples.len() >= 10, "the native popup was not visible over the test background: {popup_rect:?}");
    samples
}

#[cfg(target_os = "macos")]
fn green_pixel(pixels: &[u8], offset: usize) -> bool {
    let pixel = pixels.get(offset..offset + 3).expect("the popup probe frame is too small");
    pixel[1] > 160 && u16::from(pixel[1]) > u16::from(pixel[0].max(pixel[2])) + 100
}

#[cfg(target_os = "macos")]
fn assert_popup_pixels(test: &mut Test, popup: (i64, u32)) {
    let reply = platform::exclusion_reply().expect("the popup recording probe did not finish");
    let platform::ProbeReply::PopupFrames { frames, before_capture_frames, visible_frames, raw, still, frozen } = reply
        else { panic!("unexpected popup probe reply: {reply:?}") };
    assert_popup_visible(popup);
    let area = test.probe_area.expect("the popup probe area is unavailable");
    let samples = popup_visible_samples(area, window_rect(popup.1 as isize), &raw);
    assert!(frames.len() >= 10, "the popup probe recorded only {} frames", frames.len());
    assert!(before_capture_frames.len() >= 5, "the pre-capture popup probe recorded only {} frames", before_capture_frames.len());
    assert!(visible_frames.len() >= 5, "the visible-popup probe recorded only {} frames", visible_frames.len());
    for (phase, frames) in [("opening", &frames), ("before still capture", &before_capture_frames), ("after still capture", &visible_frames)] {
        for (index, frame) in frames.iter().enumerate() {
            let leaked = samples.iter().filter(|&&offset| !green_pixel(frame, offset)).count();
            assert_eq!(leaked, 0, "popup pixels leaked into {phase} frame {index}: {leaked} of {} samples", samples.len());
        }
    }
    for (name, pixels) in [("still", still), ("frozen desktop", frozen)] {
        let leaked = samples.iter().filter(|&&offset| !green_pixel(&pixels, offset)).count();
        assert_eq!(leaked, 0, "popup pixels leaked into the {name}: {leaked} of {} samples", samples.len());
    }
    test.line(format!("popup excluded from {} opening, {} pre-capture and {} post-capture recording frames, a still capture and a frozen desktop ({} visible samples)",
        frames.len(), before_capture_frames.len(), visible_frames.len(), samples.len()));
    test.popup_samples = samples;
}

#[cfg(target_os = "macos")]
fn editor_menu_for_selftest(open: bool) -> rustolonia::Result<()> {
    if open {
        let owner = super::main_window().ok_or(rustolonia::Error::NoUiContext)?;
        let menu = {
            let control = rustolonia::MenuFlyout::new()?;
            control.set_placement(rustolonia::PlacementMode::Center)?;
            control
        };
        menu.items()?.add({
            let control = rustolonia::MenuItem::new()?;
            control.set_header_text("Normal editor menu")?;
            control
        })?;
        menu.show_at_with_control(&owner)?;
        EDITOR_TEST_MENU.with(|slot| *slot.borrow_mut() = Some(menu));
    } else {
        let menu = EDITOR_TEST_MENU.with(|slot| slot.borrow_mut().take()).ok_or(rustolonia::Error::NoUiContext)?;
        menu.hide()?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn editor_number_for_selftest() -> isize {
    let handle = super::main_window_handle().expect("the editor window is unavailable");
    crate::mac_window::number(handle).expect("the editor window has no number") as isize
}

#[cfg(target_os = "macos")]
fn open_editor_popup_for_selftest(test: &mut Test) {
    test.remember_windows();
    let pending = super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations");
    editor_menu_for_selftest(true).expect("could not open a normal editor menu");
    let windows = test.new_windows();
    assert_eq!(windows.len(), 1, "the normal editor menu did not appear immediately");
    let number = u32::try_from(windows[0]).expect("the editor popup has no window number");
    assert_eq!(platform::exclusion_window_visible(number), Some(true), "the normal editor menu was gated");
    assert_eq!(affinity(windows[0]), 0, "the normal editor menu was incorrectly excluded");
    assert_eq!(super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations"), pending,
        "the normal editor menu registered with the capture popup gate");
    test.popup = Some((0, number));
}

#[cfg(target_os = "macos")]
fn assert_editor_popup_pixels(test: &mut Test, number: u32) {
    let reply = platform::exclusion_reply().expect("the editor popup recording probe did not finish");
    let platform::ProbeReply::PopupFrames { before_capture_frames: visible_frames, raw, still, .. } = reply
        else { panic!("unexpected editor popup probe reply: {reply:?}") };
    assert!(!jiffshot_capture::screen::is_excluded_window(number), "the editor popup was incorrectly excluded");
    let popup_rect = test.editor_popup_rect.take().expect("the editor popup bounds are unavailable");
    let samples = popup_visible_samples(test.probe_area.expect("the popup probe area is unavailable"), popup_rect, &raw);
    assert!(visible_frames.len() >= 5, "too few editor popup frames were captured");
    for pixels in &visible_frames {
        let visible = samples.iter().filter(|&&offset| !green_pixel(pixels, offset)).count();
        assert!(visible >= samples.len() / 4, "the normal editor popup was missing from the recording: {visible} of {} samples", samples.len());
    }
    let visible = samples.iter().filter(|&&offset| !green_pixel(&still, offset)).count();
    assert_eq!(visible, 0, "the normal editor popup remained in the still capture: {visible} of {} samples", samples.len());
    assert!(super::main_window().expect("the editor window is unavailable").is_visible().expect("could not inspect the editor"),
        "the editor was not restored after still capture");
    test.line(format!("normal editor popup captured in {} recording frames ({} visible samples) and hidden with its editor for still captures",
        visible_frames.len(), samples.len()));
}

#[cfg(target_os = "macos")]
fn assert_popup_closed(popup: (i64, u32)) {
    let (token, _) = popup;
    assert!(!super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations")
        .iter().any(|entry| entry.0 == token), "the closed popup retained its gate token");
    assert_eq!(
        super::hud::native_popup_macos::acknowledge_for_selftest(token).expect("could not test stale acknowledgment"),
        rustolonia_sys::E_INVALIDARG,
        "the host accepted a closed popup acknowledgment"
    );
}

#[cfg(target_os = "macos")]
fn multistream_exclusion_script() -> Script {
    let mut s = Script(VecDeque::new());
    let k = sink();
    s.step(|t| {
        t.probe_area = Some(platform::start_exclusion_probe().expect("could not start the recording exclusion probe"));
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(move |t| {
        let reply = platform::exclusion_reply().expect("the first recording did not start");
        assert!(matches!(reply, platform::ProbeReply::Ready), "unexpected first recording reply: {reply:?}");
        t.remember_windows();
        set(k.widget.local(), true);
        500
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the Capture Widget was not created");
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(0.0), "the Capture Widget bypassed the first recording");
        t.note = windows[0].to_string();
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("could not update the first recording filter");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|_| {
        let reply = platform::exclusion_reply().expect("the first recording did not acknowledge the widget");
        assert!(matches!(reply, platform::ProbeReply::Refreshed), "unexpected first recording reply: {reply:?}");
        500
    })
    .step(|t| {
        let widget = t.note.parse::<isize>().expect("the Capture Widget number is invalid");
        assert_eq!(platform::exclusion_window_alpha(widget), Some(1.0), "the Capture Widget was not revealed");
        super::extras::expand_widget_for_selftest().expect("could not expand the Capture Widget");
        500
    })
    .step(|t| {
        let widget = t.note.parse::<isize>().expect("the Capture Widget number is invalid");
        let area = t.probe_area.expect("the popup probe area is unavailable");
        platform::place_for_exclusion_probe(widget, area.x + 80, area.y + 80).expect("could not position the test Capture Widget");
        platform::exclusion_command(platform::ProbeCommand::StartSecond).expect("could not start the second recording");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        let reply = platform::exclusion_reply().expect("the second recording did not start");
        assert!(matches!(reply, platform::ProbeReply::SecondReady), "unexpected second recording reply: {reply:?}");
        t.popup = Some(prepare_popup(|| super::extras::widget_tooltip_for_selftest(true)));
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("could not update the first popup filter");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        let reply = platform::exclusion_reply().expect("the first recording did not update its popup filter");
        assert!(matches!(reply, platform::ProbeReply::Refreshed), "unexpected first recording reply: {reply:?}");
        let (token, number) = t.popup.expect("the widget tooltip was not recorded");
        assert_eq!(platform::exclusion_window_visible(number), Some(false), "popup {token} was revealed while the second recording was stale");
        assert!(!jiffshot_capture::screen::exclusion_ready(number), "one recording acknowledged the popup for both streams");
        t.line("popup remains hidden after the first recording acknowledges it");
        1000
    })
    .step(|t| {
        let (_, number) = t.popup.expect("the widget tooltip was not recorded");
        assert_eq!(platform::exclusion_window_visible(number), Some(false), "the popup became visible while the second recording was stale");
        assert!(!jiffshot_capture::screen::exclusion_ready(number), "the stale recording was unexpectedly acknowledged");
        jiffshot_capture::screen::exclude_window(u32::MAX, true);
        platform::exclusion_command(platform::ProbeCommand::RefreshSecond).expect("could not exercise the second recording's resolution failure");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        let error = platform::exclusion_reply().expect_err("the invalid exclusion unexpectedly succeeded");
        assert!(error.contains("could not apply capture exclusions") && error.contains(&u32::MAX.to_string()),
            "unexpected second-filter failure: {error}");
        let (_, number) = t.popup.expect("the widget tooltip was not recorded");
        assert_eq!(platform::exclusion_window_visible(number), Some(false), "the popup was revealed after an exclusion-resolution failure");
        assert!(!jiffshot_capture::screen::exclusion_ready(number), "the failed resolution acknowledged the popup");
        t.line("popup remains hidden after the second recording cannot resolve an exclusion");
        500
    })
    .step(|t| {
        let (_, number) = t.popup.expect("the widget tooltip was not recorded");
        assert_eq!(platform::exclusion_window_visible(number), Some(false), "the popup became visible after an exclusion-resolution failure");
        jiffshot_capture::screen::exclude_window(u32::MAX, false);
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("could not restore the first popup filter");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        let reply = platform::exclusion_reply().expect("the first recording did not restore its popup filter");
        assert!(matches!(reply, platform::ProbeReply::Refreshed), "unexpected first recording reply: {reply:?}");
        let (_, number) = t.popup.expect("the widget tooltip was not recorded");
        assert_eq!(platform::exclusion_window_visible(number), Some(false), "the popup was revealed before the second filter recovered");
        assert!(!jiffshot_capture::screen::exclusion_ready(number), "the stale second recording was unexpectedly acknowledged");
        platform::exclusion_command(platform::ProbeCommand::RefreshSecond).expect("could not restore the second popup filter");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|_| {
        let reply = platform::exclusion_reply().expect("the second recording did not update its popup filter");
        assert!(matches!(reply, platform::ProbeReply::Refreshed), "unexpected second recording reply: {reply:?}");
        500
    })
    .step(|t| {
        assert_popup_visible(t.popup.expect("the widget tooltip was not recorded"));
        platform::exclusion_command(platform::ProbeCommand::DualFlow).expect("could not capture both recording streams");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(move |t| {
        let reply = platform::exclusion_reply().expect("the dual recording probe did not finish");
        let platform::ProbeReply::DualFrames { first, second, raw } = reply
            else { panic!("unexpected dual recording probe reply: {reply:?}") };
        let popup = t.popup.take().expect("the widget tooltip was not recorded");
        let samples = popup_visible_samples(t.probe_area.expect("the popup probe area is unavailable"), window_rect(popup.1 as isize), &raw);
        for (name, frames) in [("first", &first), ("second", &second)] {
            assert!(frames.len() >= 5, "the {name} recording captured only {} frames", frames.len());
            for (index, frame) in frames.iter().enumerate() {
                let leaked = samples.iter().filter(|&&offset| !green_pixel(frame, offset)).count();
                assert_eq!(leaked, 0, "popup pixels leaked into the {name} recording frame {index}: {leaked} of {} samples", samples.len());
            }
        }
        super::extras::widget_tooltip_for_selftest(false).expect("could not close the Capture Widget tooltip");
        assert_popup_closed(popup);
        set(k.widget.local(), false);
        t.note = popup.1.to_string();
        t.line(format!("popup remained hidden until both recordings acknowledged it and stayed excluded in {} and {} frames ({} visible samples)",
            first.len(), second.len(), samples.len()));
        platform::finish_exclusion_probe().expect("could not stop both recordings");
        500
    })
    .step(|t| {
        platform::join_exclusion_probe().expect("could not join both recording probes");
        let number = t.note.parse::<u32>().expect("the closed tooltip number is invalid");
        assert!(!jiffshot_capture::screen::is_excluded_window(number), "the retired tooltip remained excluded after both recordings stopped");
        t.line("both recording exclusion probes cleaned up");
        0
    });
    s
}

#[cfg(target_os = "macos")]
fn assert_transparency_pixels(test: &mut Test, label: &str, blank: (usize, usize)) {
    let reply = platform::exclusion_reply().expect("the transparency probe did not finish");
    let platform::ProbeReply::PixelFrames { raw, filtered } = reply
        else { panic!("unexpected transparency probe reply: {reply:?}") };
    assert_eq!(raw.len(), 210 * 130 * 4, "the desktop probe has an invalid size");
    assert_eq!(filtered.len(), raw.len(), "the recording probe has an invalid size");
    let offset = (blank.1 * 210 + blank.0) * 4;
    assert!(green_pixel(&raw, offset), "{label} obscured its background: {:?}", &raw[offset..offset + 4]);
    let red = |pixel: &[u8]| pixel[2] > 140 && u16::from(pixel[2]) > u16::from(pixel[0].max(pixel[1])) + 40;
    let samples: Vec<usize> = raw.chunks_exact(4).enumerate()
        .filter_map(|(index, pixel)| red(pixel).then_some(index * 4)).collect();
    assert!(samples.len() >= 30, "{label} did not render enough red pixels: {}", samples.len());
    if super::hud::native::capturable() {
        let visible = samples.iter().filter(|&&at| red(&filtered[at..at + 4])).count();
        assert!(visible >= samples.len() / 4, "{label} was not captured in debug mode: {visible} of {}", samples.len());
    } else {
        let leaked = samples.iter().filter(|&&at| !green_pixel(&filtered, at)).count();
        assert_eq!(leaked, 0, "{label} leaked into the recording: {leaked} of {} pixels", samples.len());
    }
    test.line(format!("{label}: transparent background and {} red pixels; capture behavior verified", samples.len()));
}

#[cfg(target_os = "macos")]
fn assert_card_transparency(test: &mut Test, label: &str) {
    let reply = platform::exclusion_reply().expect("the card transparency probe did not finish");
    let platform::ProbeReply::PixelFrames { raw, filtered } = reply
        else { panic!("unexpected card transparency probe reply: {reply:?}") };
    assert_eq!(raw.len(), 210 * 130 * 4, "the desktop probe has an invalid size");
    assert_eq!(filtered.len(), raw.len(), "the recording probe has an invalid size");
    let area = test.probe_area.expect("the probe area is unavailable");
    let window = test.note.parse::<isize>().expect("the card window number");
    let rect = window_rect(window);
    assert!(rect.x >= area.x && rect.y >= area.y, "{label} is outside the probe: {rect:?}");
    let x = ((rect.x - area.x) * 210 / area.width) as usize;
    let y = ((rect.y - area.y) * 130 / area.height) as usize;
    assert!(x + 12 < 210 && y + 12 < 130, "{label} does not overlap the probe");
    assert!(green_pixel(&raw, ((y + 1) * 210 + x + 1) * 4), "{label} has an opaque corner");
    assert!(!green_pixel(&raw, ((y + 12) * 210 + x + 12) * 4), "{label} did not render");
    let samples = popup_visible_samples(area, rect, &raw);
    let visible = samples.iter().filter(|&&at| !green_pixel(&filtered, at)).count();
    if super::hud::native::capturable() {
        assert!(visible >= samples.len() / 4, "{label} was not captured in debug mode");
    } else {
        assert_eq!(visible, 0, "{label} leaked into the recording");
    }
    test.line(format!("{label}: transparent corner and capture behavior verified"));
}

#[cfg(target_os = "macos")]
fn transparency_script() -> Script {
    let mut s = Script(VecDeque::new());
    let k = sink();
    s.step(|t| {
        t.probe_area = Some(platform::start_exclusion_probe().expect("start the recording exclusion probe"));
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(move |t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Ready)));
        let area = t.probe_area.expect("the probe area is unavailable");
        let background = platform::raw_desktop_pixels(area).expect("capture the transparency background");
        let center = (((area.height / 2) * area.width + area.width / 2) * 4) as usize;
        assert!(green_pixel(&background, center), "the transparency background is not green");
        let outline = Rect::new(area.x + 20, area.y + 20, area.width - 40, area.height - 40);
        t.remember_windows();
        set(k.hud.local(), serde_json::json!({
            "panels": [],
            "borders": [{ "id": 9002, "area": [outline.x, outline.y, outline.width, outline.height] }]
        }).to_string());
        500
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the capture outline was not created");
        let window = windows[0];
        assert_eq!(platform::exclusion_window_ignores_input(window), Some(true));
        if super::hud::native::capturable() {
            assert_eq!(affinity(window), 0);
        } else {
            assert_eq!(platform::exclusion_window_alpha(window), Some(0.0), "the outline appeared before exclusion");
            assert_eq!(affinity(window), 0x11);
        }
        t.note = window.to_string();
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("refresh the outline exclusion");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)));
        let window = t.note.parse::<isize>().expect("the outline window number");
        t.window_reveal = Some((window, Instant::now() + Duration::from_secs(15)));
        0
    })
    .wait(500)
    .step(|t| {
        platform::exclusion_command(platform::ProbeCommand::PixelFrames).expect("capture the outline pixels");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(move |t| {
        assert_transparency_pixels(t, "capture outline", (105, 65));
        set(k.hud.local(), r#"{"panels":[],"borders":[]}"#.to_owned());
        500
    })
    .step(move |t| {
        assert!(t.new_windows().is_empty(), "the capture outline did not close");
        let area = t.probe_area.expect("the probe area is unavailable");
        let json = api::draw_demo_sized(area, 210, 130);
        assert!(!json.is_empty(), "could not start Screen Draw");
        t.remember_windows();
        set(k.screen_draw.local(), json);
        500
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the Screen Draw window was not created");
        let window = windows[0];
        if super::hud::native::capturable() {
            assert_eq!(affinity(window), 0);
        } else {
            assert_eq!(platform::exclusion_window_alpha(window), Some(0.0), "Screen Draw appeared before exclusion");
            assert_eq!(platform::exclusion_window_ignores_input(window), Some(true));
            assert_eq!(affinity(window), 0x11);
        }
        t.note = window.to_string();
        super::overlay::feed_draw(api::KEY, 0.0, 0.0, i32::from(b'S'));
        super::overlay::feed_draw(api::PRESS, 52.0, 32.0, 0);
        super::overlay::feed_draw(api::MOVE, 157.0, 97.0, 0);
        super::overlay::feed_draw(api::RELEASE, 157.0, 97.0, 0);
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("refresh the Screen Draw exclusion");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)));
        let window = t.note.parse::<isize>().expect("the Screen Draw window number");
        t.window_reveal = Some((window, Instant::now() + Duration::from_secs(15)));
        0
    })
    .step(|t| {
        let window = t.note.parse::<isize>().expect("the Screen Draw window number");
        assert_eq!(platform::exclusion_window_ignores_input(window), Some(false));
        500
    })
    .step(|t| {
        platform::exclusion_command(platform::ProbeCommand::PixelFrames).expect("capture the Screen Draw pixels");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(move |t| {
        assert_transparency_pixels(t, "Screen Draw", (12, 112));
        api::draw_end();
        set(k.screen_draw.local(), String::new());
        500
    })
    .step(move |t| {
        assert!(t.new_windows().is_empty(), "the Screen Draw window did not close");
        let area = t.probe_area.expect("the probe area is unavailable");
        t.remember_windows();
        set(k.hud.local(), serde_json::json!({
            "panels": [],
            "borders": [],
            "countdowns": [{
                "id": 9005, "area": [area.x, area.y, area.width, area.height],
                "title": "Get ready to capture", "seconds": 3, "progress": 0.72
            }]
        }).to_string());
        500
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the capture countdown was not created");
        let window = windows[0];
        assert_eq!(platform::exclusion_window_ignores_input(window), Some(true));
        if super::hud::native::capturable() {
            assert_eq!(affinity(window), 0);
        } else {
            assert_eq!(platform::exclusion_window_alpha(window), Some(0.0), "the countdown appeared before exclusion");
            assert_eq!(affinity(window), 0x11);
        }
        t.note = window.to_string();
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("refresh the countdown exclusion");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)));
        let window = t.note.parse::<isize>().expect("the countdown window number");
        t.window_reveal = Some((window, Instant::now() + Duration::from_secs(15)));
        0
    })
    .step(|t| {
        let window = t.note.parse::<isize>().expect("the countdown window number");
        let area = t.probe_area.expect("the probe area is unavailable");
        platform::place_for_exclusion_probe(window, area.x + 20, area.y + 20).expect("position the test countdown");
        500
    })
    .step(|t| {
        platform::exclusion_command(platform::ProbeCommand::PixelFrames).expect("capture the countdown pixels");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(move |t| {
        assert_card_transparency(t, "capture countdown");
        set(k.hud.local(), r#"{"panels":[],"borders":[],"countdowns":[]}"#.to_owned());
        500
    })
    .step(|t| {
        assert!(t.new_windows().is_empty(), "the capture countdown did not close");
        t.remember_windows();
        0
    });
    let first_notice = Rc::new(RefCell::new(None));
    for attempt in 1..=2 {
        let first_notice = first_notice.clone();
        s.step(move |_| {
            set(k.toast.local(), format!("{attempt}\u{1f}Recording notice\u{1f}Synthetic notification\u{1f}0"));
            500
        })
        .step(move |t| {
            let windows = t.new_windows();
            assert_eq!(windows.len(), 1, "notification {attempt} was not created");
            let window = windows[0];
            if attempt == 1 {
                *first_notice.borrow_mut() = Some(window);
            } else {
                assert_eq!(Some(window), *first_notice.borrow(), "the notification window was not reused");
            }
            if super::hud::native::capturable() {
                assert_eq!(affinity(window), 0);
            } else {
                assert_eq!(platform::exclusion_window_alpha(window), Some(0.0), "notification {attempt} appeared before exclusion");
                assert_eq!(affinity(window), 0x11);
            }
            t.note = window.to_string();
            platform::exclusion_command(platform::ProbeCommand::Refresh).expect("refresh the notification exclusion");
            t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
            0
        })
        .step(|t| {
            assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)));
            let window = t.note.parse::<isize>().expect("the notification window number");
            t.window_reveal = Some((window, Instant::now() + Duration::from_secs(15)));
            0
        })
        .step(|t| {
            let window = t.note.parse::<isize>().expect("the notification window number");
            let area = t.probe_area.expect("the probe area is unavailable");
            platform::place_for_exclusion_probe(window, area.x + 30, area.y + 30).expect("position the test notification");
            500
        })
        .step(|t| {
            platform::exclusion_command(platform::ProbeCommand::PixelFrames).expect("capture the notification pixels");
            t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
            0
        })
        .step(move |t| {
            assert_card_transparency(t, &format!("notification {attempt}"));
            5500
        })
        .step(|t| {
            assert!(t.new_windows().is_empty(), "the notification did not hide");
            0
        });
    }
    s.step(|_| {
        platform::finish_exclusion_probe().expect("stop the recording exclusion probe");
        500
    })
    .step(|t| {
        platform::join_exclusion_probe().expect("join the recording exclusion probe");
        t.line("transparency probe cleaned up");
        0
    });
    s
}

#[cfg(target_os = "macos")]
fn exclusion_script() -> Script {
    let mut s = Script(VecDeque::new());
    let k = sink();
    s.step(|t| {
        let area = platform::start_exclusion_probe().expect("could not start the recording exclusion probe");
        t.probe_area = Some(area);
        t.note = serde_json::json!([area.x, area.y, area.width, area.height]).to_string();
        1500
    })
    .step(move |t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Ready)), "recording exclusion probe did not start");
        let area: [i32; 4] = serde_json::from_str(&t.note).expect("exclusion probe area");
        let json = api::draw_demo_sized(Rect::new(area[0], area[1], area[2], area[3]), 210, 130);
        assert!(!json.is_empty(), "could not start Screen Draw");
        t.note = json.clone();
        t.remember_windows();
        set(k.screen_draw.local(), json);
        400
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the protected Screen Draw window was not created");
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(0.0), "Screen Draw was revealed before recording acknowledged it");
        assert_eq!(platform::exclusion_window_ignores_input(windows[0]), Some(true), "hidden Screen Draw accepted input");
        assert!(jiffshot_capture::screen::virtual_screen().intersect(window_rect(windows[0])).is_none(), "hidden Screen Draw was placed on a display");
        super::overlay::feed_draw(api::KEY, 0.0, 0.0, i32::from(b'S'));
        super::overlay::feed_draw(api::PRESS, 52.0, 32.0, 0);
        super::overlay::feed_draw(api::MOVE, 157.0, 97.0, 0);
        super::overlay::feed_draw(api::RELEASE, 157.0, 97.0, 0);
        platform::exclusion_command(platform::ProbeCommand::Raw).expect("could not inspect the hidden window");
        1000
    })
    .step(|t| {
        let reply = platform::exclusion_reply().expect("could not inspect the hidden window");
        let platform::ProbeReply::Pixel(pixel) = reply else { panic!("unexpected hidden-window probe reply: {reply:?}") };
        assert!(pixel[1] > 160 && u16::from(pixel[1]) > u16::from(pixel[0].max(pixel[2])) + 100, "hidden Screen Draw leaked into capture: {pixel:?}");
        t.line("screen draw remains invisible before exclusion acknowledgment");
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("could not update the recording filter");
        1500
    })
    .step(|t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)), "recording did not acknowledge the exclusion");
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1);
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(1.0), "Screen Draw was not revealed after acknowledgment");
        assert_eq!(platform::exclusion_window_ignores_input(windows[0]), Some(false), "revealed Screen Draw did not accept input");
        platform::exclusion_command(platform::ProbeCommand::Raw).expect("could not inspect the revealed window");
        1000
    })
    .step(|t| {
        let reply = platform::exclusion_reply().expect("could not inspect the revealed window");
        let platform::ProbeReply::Pixel(pixel) = reply else { panic!("unexpected visible-window probe reply: {reply:?}") };
        assert!(pixel[2] > 160 && u16::from(pixel[2]) > u16::from(pixel[0].max(pixel[1])) + 80, "the revealed Screen Draw mark was not visible: {pixel:?}");
        platform::exclusion_command(platform::ProbeCommand::Filtered).expect("could not inspect the filtered recording");
        t.line("screen draw becomes visible after exclusion acknowledgment");
        1000
    })
    .step(move |t| {
        let reply = platform::exclusion_reply().expect("could not inspect the filtered recording");
        let platform::ProbeReply::Pixel(pixel) = reply else { panic!("unexpected recording probe reply: {reply:?}") };
        assert!(pixel[1] > 160 && u16::from(pixel[1]) > u16::from(pixel[0].max(pixel[2])) + 100, "Screen Draw leaked into the filtered recording: {pixel:?}");
        platform::exclusion_command(platform::ProbeCommand::Still).expect("could not inspect a still capture");
        t.line("screen draw is excluded from recording after being revealed");
        1500
    })
    .step(|_| {
        let platform::ProbeReply::Pixel(pixel) = platform::exclusion_reply().expect("could not inspect the still capture")
            else { panic!("unexpected still-capture probe reply") };
        assert!(pixel[1] > 160 && u16::from(pixel[1]) > u16::from(pixel[0].max(pixel[2])) + 100, "Screen Draw leaked into a still capture: {pixel:?}");
        platform::exclusion_command(platform::ProbeCommand::Frozen).expect("could not inspect a frozen desktop");
        1500
    })
    .step(|t| {
        let platform::ProbeReply::Pixel(pixel) = platform::exclusion_reply().expect("could not inspect the frozen desktop")
            else { panic!("unexpected frozen-desktop probe reply") };
        assert!(pixel[1] > 160 && u16::from(pixel[1]) > u16::from(pixel[0].max(pixel[2])) + 100, "Screen Draw leaked into a frozen desktop: {pixel:?}");
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1);
        platform::stall_window_close(windows[0]).expect("could not observe the close notification");
        platform::exclusion_command(platform::ProbeCommand::WatchClose(windows[0] as u32)).expect("could not watch the recording while closing");
        t.line("screen draw is excluded from still captures and frozen desktops");
        300
    })
    .step(move |_| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Watching)), "the close probe did not start");
        api::draw_end();
        set(k.screen_draw.local(), String::new());
        1500
    })
    .step(|t| {
        platform::exclusion_command(platform::ProbeCommand::StopWatching).expect("could not finish the close probe");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        let platform::ProbeReply::CloseFrames { frames, leaked, first, registered } = platform::exclusion_reply().expect("the close probe did not finish")
            else { panic!("unexpected close probe reply") };
        assert!(platform::finish_window_close_stall().expect("the close observer is unavailable"), "the close notification was not observed");
        assert!(frames >= 10, "the close probe captured only {frames} frames");
        assert_eq!(leaked, 0, "Screen Draw leaked into {leaked} of {frames} frames while closing (first {first:?}, registered {registered})");
        t.line(format!("screen draw stayed excluded in {frames} frames while closing"));
        0
    })
    .step(move |t| {
        assert!(t.new_windows().is_empty(), "the Screen Draw window did not close");
        t.remember_windows();
        set(k.toast.local(), "9101\u{1f}Recording notice\u{1f}Synthetic notification\u{1f}0".into());
        500
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the notification window was not created");
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(0.0), "the notification was revealed before exclusion acknowledgment");
        assert_eq!(platform::exclusion_window_ignores_input(windows[0]), Some(true), "the hidden notification accepted input");
        assert!(jiffshot_capture::screen::virtual_screen().intersect(window_rect(windows[0])).is_none(), "the hidden notification was placed on a display");
        assert_eq!(affinity(windows[0]), 0x11, "the notification was not registered for exclusion");
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("could not update the notification filter");
        1500
    })
    .step(move |t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)), "recording did not acknowledge the notification");
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1);
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(1.0), "the notification was not revealed");
        assert!(jiffshot_capture::screen::virtual_screen().intersect(window_rect(windows[0])).is_some(), "the notification was not placed on a display");
        set(k.toast.local(), "9102\u{1f}Replacement notice\u{1f}Still excluded\u{1f}0".into());
        500
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "replacing a notification created another window");
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(1.0), "the replacement notification disappeared");
        t.line("notifications wait for exclusion acknowledgment and can be replaced while visible");
        5500
    })
    .step(|t| {
        assert!(t.new_windows().is_empty(), "the notification did not time out");
        platform::exclusion_command(platform::ProbeCommand::Fresh).expect("could not start a recording with the notification hidden");
        1500
    })
    .step(move |t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Fresh)), "a hidden notification prevented a new recording");
        t.remember_windows();
        set(k.widget.local(), true);
        500
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the Capture Widget was not created");
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(0.0), "the Capture Widget was revealed before exclusion acknowledgment");
        assert_eq!(platform::exclusion_window_ignores_input(windows[0]), Some(true), "the hidden Capture Widget accepted input");
        assert!(jiffshot_capture::screen::virtual_screen().intersect(window_rect(windows[0])).is_none(), "the hidden Capture Widget was placed on a display");
        assert_eq!(affinity(windows[0]), 0x11, "the Capture Widget was not registered for exclusion");
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("could not update the Capture Widget filter");
        1500
    })
    .step(move |t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)), "recording did not acknowledge the Capture Widget");
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1);
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(1.0), "the Capture Widget was not revealed");
        assert!(jiffshot_capture::screen::virtual_screen().intersect(window_rect(windows[0])).is_some(), "the Capture Widget was not placed on a display");
        super::extras::expand_widget_for_selftest().expect("could not expand the Capture Widget");
        500
    })
    .step(|t| {
        let area = t.probe_area.expect("the popup probe area is unavailable");
        let widget = *t.new_windows().first().expect("the Capture Widget is unavailable");
        platform::place_for_exclusion_probe(widget, area.x + 80, area.y + 80).expect("could not position the test Capture Widget");
        t.line(format!("widget probe owner: {}", platform::describe_window(widget)));
        let popup = prepare_popup(|| super::extras::widget_tooltip_for_selftest(true));
        super::extras::widget_tooltip_for_selftest(false).expect("could not close the pending Capture Widget tooltip");
        assert_popup_closed(popup);
        t.popup = Some(popup);
        300
    })
    .step(|t| {
        let old = t.popup.take().expect("the pending widget tooltip was not recorded");
        for window in t.new_windows() {
            t.line(format!("widget before reopening tooltip: {}", platform::describe_window(window)));
        }
        let popup = prepare_popup(|| super::extras::widget_tooltip_for_selftest(true));
        assert_ne!(popup.0, old.0, "a recreated Capture Widget tooltip reused a gate token");
        t.popup = Some(popup);
        platform::exclusion_command(platform::ProbeCommand::Flow).expect("could not update the Capture Widget tooltip filter");
        5000
    })
    .step(move |t| {
        let popup = t.popup.take().expect("the Capture Widget tooltip was not recorded");
        assert_popup_pixels(t, popup);
        super::extras::widget_tooltip_for_selftest(false).expect("could not close the Capture Widget tooltip");
        assert_popup_closed(popup);
        set(k.widget.local(), false);
        t.line("Capture Widget tooltip stays hidden until exclusion and safely closes and recreates");
        300
    })
    .step(move |t| {
        assert!(t.new_windows().is_empty(), "the Capture Widget did not hide");
        set(k.widget.local(), true);
        500
    })
    .step(|t| {
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1, "the Capture Widget did not reopen");
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(0.0), "the reopened Capture Widget bypassed exclusion acknowledgment");
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("could not update the reopened Capture Widget filter");
        1500
    })
    .step(move |t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)), "recording did not acknowledge the reopened Capture Widget");
        let windows = t.new_windows();
        assert_eq!(windows.len(), 1);
        assert_eq!(platform::exclusion_window_alpha(windows[0]), Some(1.0), "the reopened Capture Widget was not revealed");
        assert_eq!(super::hud::native_popup_macos::state_for_selftest(), (1, true), "the reopened Capture Widget lost its popup gate");
        super::extras::expand_widget_for_selftest().expect("could not expand the reopened Capture Widget");
        300
    })
    .step(|t| {
        let popup = prepare_popup(|| super::extras::widget_tooltip_for_selftest(true));
        t.popup = Some(popup);
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("could not update the reopened tooltip filter");
        1500
    })
    .step(move |t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)), "recording did not acknowledge the reopened tooltip");
        let popup = t.popup.take().expect("the reopened Capture Widget tooltip was not recorded");
        assert_popup_visible(popup);
        super::extras::widget_tooltip_for_selftest(false).expect("could not close the reopened Capture Widget tooltip");
        assert_popup_closed(popup);
        set(k.widget.local(), false);
        t.line("Capture Widget and its reopened tooltip wait for exclusion acknowledgment");
        300
    })
    .step(|t| {
        assert!(t.new_windows().is_empty(), "the Capture Widget remained visible");
        platform::exclusion_command(platform::ProbeCommand::Fresh).expect("could not start a recording with the Capture Widget hidden");
        1500
    })
    .step(|_| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Fresh)), "a hidden Capture Widget prevented a new recording");
        0
    })
    .step(move |t| {
        assert!(t.new_windows().is_empty(), "the Screen Draw window did not close");
        let announcement: serde_json::Value = serde_json::from_str(&t.note).expect("Screen Draw announcement");
        let mut toolbar: serde_json::Value = serde_json::from_str(HUD_RECORDING).expect("recording toolbar fixture");
        toolbar["area"] = announcement["area"].clone();
        let mut hud: serde_json::Value = serde_json::from_str(HUD_PANEL).expect("capture controls fixture");
        hud["panels"].as_array_mut().expect("capture panels").push(toolbar);
        t.remember_windows();
        set(k.hud.local(), hud.to_string());
        500
    })
    .step(|t| {
        let windows = t.new_windows();
        for &window in &windows {
            t.line(platform::describe_window(window));
        }
        assert_eq!(windows.len(), 3, "the capture panel, outline and toolbar were not created");
        for &window in &windows {
            assert_eq!(platform::exclusion_window_alpha(window), Some(0.0), "capture controls were revealed before exclusion acknowledgment");
            assert_eq!(affinity(window), 0x11, "capture controls were not registered for exclusion");
            assert_eq!(platform::exclusion_window_ignores_input(window), Some(true), "hidden capture controls accepted input");
            assert!(jiffshot_capture::screen::virtual_screen().intersect(window_rect(window)).is_none(), "hidden capture controls were placed on a display");
        }
        t.note = serde_json::to_string(&windows).expect("capture control window numbers");
        platform::exclusion_command(platform::ProbeCommand::Refresh).expect("could not update the capture controls filter");
        1500
    })
    .step(move |t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Refreshed)), "recording did not acknowledge the capture controls");
        let windows = t.new_windows();
        for &window in &windows {
            t.line(platform::describe_window(window));
        }
        let controls: Vec<isize> = serde_json::from_str(&t.note).expect("capture control window numbers");
        for &window in &controls {
            assert!(windows.contains(&window), "a capture control window disappeared");
            assert_eq!(platform::exclusion_window_alpha(window), Some(1.0), "capture controls were not revealed after exclusion acknowledgment");
            let rect = window_rect(window);
            assert!(!rect.is_empty() && jiffshot_capture::screen::virtual_screen().intersect(rect).is_some(),
                "capture controls were not placed on a display: {rect:?}");
        }
        for &window in windows.iter().filter(|window| !controls.contains(window)) {
            assert_eq!(affinity(window), 0x11, "visible capture-control popup {window} is not registered for exclusion");
            assert!(jiffshot_capture::screen::exclusion_ready(window as u32), "capture-control popup {window} was revealed before exclusion acknowledgment");
        }
        super::hud::toolbar_tooltip_for_selftest(9003, false).expect("could not reset the toolbar tooltip");
        let area = t.probe_area.expect("the popup probe area is unavailable");
        let toolbar = *controls.iter().max_by_key(|&&window| window_rect(window).width).expect("the recording toolbar is unavailable");
        platform::place_for_exclusion_probe(toolbar, area.x + 30, area.y + 130).expect("could not position the test toolbar");
        300
    })
    .step(|t| {
        let popup = prepare_popup(|| super::hud::toolbar_tooltip_for_selftest(9003, true));
        t.popup = Some(popup);
        platform::exclusion_command(platform::ProbeCommand::Flow).expect("could not update the toolbar tooltip filter");
        5000
    })
    .step(|t| {
        let popup = t.popup.take().expect("the toolbar tooltip was not recorded");
        assert_popup_pixels(t, popup);
        super::hud::toolbar_tooltip_for_selftest(9003, false).expect("could not close the toolbar tooltip");
        assert_popup_closed(popup);
        let controls: Vec<isize> = serde_json::from_str(&t.note).expect("capture control window numbers");
        let area = t.probe_area.expect("the popup probe area is unavailable");
        let toolbar = *controls.iter().max_by_key(|&&window| window_rect(window).width).expect("the recording toolbar is unavailable");
        platform::place_for_exclusion_probe(toolbar, area.x - 350, area.y + 150).expect("could not position the test toolbar menu");
        t.line("recording toolbar tooltip waits for exclusion acknowledgment");
        300
    })
    .step(|t| {
        let popup = prepare_popup(|| super::hud::toolbar_menu_for_selftest(9003, true));
        super::hud::toolbar_menu_for_selftest(9003, false).expect("could not close the pending toolbar menu");
        assert_popup_closed(popup);
        t.popup = Some(popup);
        300
    })
    .step(|t| {
        let old = t.popup.take().expect("the pending toolbar menu was not recorded");
        let popup = prepare_popup(|| super::hud::toolbar_menu_for_selftest(9003, true));
        assert_ne!(popup.0, old.0, "a recreated toolbar menu reused a gate token");
        t.popup = Some(popup);
        platform::exclusion_command(platform::ProbeCommand::Flow).expect("could not update the toolbar menu filter");
        5000
    })
    .step(move |t| {
        let popup = t.popup.take().expect("the toolbar menu was not recorded");
        assert_popup_pixels(t, popup);
        platform::stall_window_close(popup.1 as isize).expect("could not observe the menu close notification");
        platform::exclusion_command(platform::ProbeCommand::WatchPopupClose(popup.1, t.popup_samples.clone()))
            .expect("could not watch the recording while closing the menu");
        t.popup = Some(popup);
        300
    })
    .step(|t| {
        assert!(matches!(platform::exclusion_reply(), Ok(platform::ProbeReply::Watching)), "the popup close probe did not start");
        let popup = t.popup.take().expect("the toolbar menu was not recorded");
        super::hud::toolbar_menu_for_selftest(9003, false).expect("could not close the toolbar menu");
        assert_popup_closed(popup);
        t.note = popup.1.to_string();
        1500
    })
    .step(|t| {
        platform::exclusion_command(platform::ProbeCommand::StopWatching).expect("could not finish the popup close probe");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(move |t| {
        let platform::ProbeReply::CloseFrames { frames, leaked, first, registered } = platform::exclusion_reply().expect("the popup close probe did not finish")
            else { panic!("unexpected popup close probe reply") };
        assert!(platform::finish_window_close_stall().expect("the popup close observer is unavailable"), "the popup close notification was not observed");
        assert!(frames >= 10, "the popup close probe captured only {frames} frames");
        assert_eq!(leaked, 0, "the toolbar menu leaked into {leaked} of {frames} frames while closing (first {first:?}, registered {registered})");
        let number = t.note.parse::<u32>().expect("the closed toolbar menu number");
        assert!(jiffshot_capture::screen::is_excluded_window(number), "the closed popup was not retained while recording");
        assert!(!jiffshot_capture::screen::exclusion_ready(number), "the closed popup still has a live exclusion owner");
        set(k.hud.local(), r#"{"panels":[],"borders":[]}"#.to_owned());
        t.line(format!("toolbar menu stayed excluded in {frames} frames while closing"));
        t.line("capture panel, outline, toolbar tooltip and native menu wait for exclusion acknowledgment");
        500
    })
    .step(|t| {
        assert!(t.new_windows().is_empty(), "the capture controls did not close");
        let editor_handle = super::main_window_handle().expect("the editor window is unavailable");
        let editor = crate::mac_window::number(editor_handle).expect("the editor window has no number") as isize;
        assert_eq!(affinity(editor), 0, "the editor was incorrectly registered for exclusion");
        let area = t.probe_area.expect("the popup probe area is unavailable");
        let rect = window_rect(editor);
        platform::place_for_exclusion_probe(editor, area.x + (area.width - rect.width) / 2, area.y + (area.height - rect.height) / 2)
            .expect("could not position the test editor");
        crate::mac_window::activate(editor_handle).expect("could not focus the test editor");
        300
    })
    .step(|t| {
        open_editor_popup_for_selftest(t);
        300
    })
    .step(|t| {
        let (_, number) = t.popup.expect("the editor popup was not recorded");
        assert_eq!(platform::exclusion_window_visible(number), Some(true), "the editor popup disappeared before recording");
        t.editor_popup_rect = Some(window_rect(number as isize));
        platform::exclusion_command(platform::ProbeCommand::Flow).expect("could not capture the normal editor menu");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        let (_, number) = t.popup.take().expect("the editor popup was not recorded");
        assert_editor_popup_pixels(t, number);
        editor_menu_for_selftest(false).expect("could not close the normal editor menu");
        let handle = super::main_window_handle().expect("the editor window is unavailable");
        crate::mac_window::activate(handle).expect("could not refocus the test editor");
        300
    })
    .step(|t| {
        open_editor_popup_for_selftest(t);
        300
    })
    .step(|t| {
        let (_, number) = t.popup.expect("the editor popup was not recorded");
        assert_eq!(platform::exclusion_window_visible(number), Some(true), "the reopened editor popup disappeared");
        t.editor_popup_rect = Some(window_rect(number as isize));
        platform::exclusion_command(platform::ProbeCommand::PixelFrames).expect("could not capture the reopened editor menu");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        let platform::ProbeReply::PixelFrames { raw, filtered } = platform::exclusion_reply().expect("the reopened editor menu probe did not finish")
            else { panic!("unexpected reopened editor menu probe reply") };
        let (_, number) = t.popup.expect("the editor popup was not recorded");
        assert_eq!(platform::exclusion_window_visible(number), Some(true), "the reopened editor popup disappeared before freezing");
        assert!(!jiffshot_capture::screen::is_excluded_window(number), "the reopened editor popup was incorrectly excluded");
        let rect = t.editor_popup_rect.take().expect("the editor popup bounds are unavailable");
        let samples = popup_visible_samples(t.probe_area.expect("the popup probe area is unavailable"), rect, &raw);
        let visible = samples.iter().filter(|&&offset| !green_pixel(&filtered, offset)).count();
        assert!(visible >= samples.len() / 4, "the reopened editor popup was missing from the recording: {visible} of {} samples", samples.len());
        t.popup_samples = samples;
        platform::exclusion_command(platform::ProbeCommand::FrozenFrame).expect("could not freeze the reopened editor menu");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        let platform::ProbeReply::Frame(frozen) = platform::exclusion_reply().expect("the editor frozen desktop probe did not finish")
            else { panic!("unexpected editor frozen desktop probe reply") };
        let visible = t.popup_samples.iter().filter(|&&offset| !green_pixel(&frozen, offset)).count();
        assert_eq!(visible, 0, "the normal editor popup remained in the frozen desktop: {visible} of {} samples", t.popup_samples.len());
        assert!(super::main_window().expect("the editor window is unavailable").is_visible().expect("could not inspect the editor"),
            "the editor was not restored after freezing");
        editor_menu_for_selftest(false).expect("could not close the reopened editor menu");
        t.popup = None;
        t.line("the reopened editor popup is hidden with its editor for frozen captures");
        platform::front_for_exclusion_probe(editor_number_for_selftest())
            .expect("could not bring the test editor forward");
        500
    })
    .step(|t| {
        let area = t.probe_area.expect("the popup probe area is unavailable");
        let editor = editor_number_for_selftest();
        assert_eq!(platform::window_at(area.x + area.width / 2, area.y + area.height / 4), Some(editor),
            "the editor is not under the recording probe");
        platform::exclusion_command(platform::ProbeCommand::PixelFrames).expect("could not capture the editor");
        t.probe_deadline = Some(Instant::now() + Duration::from_secs(15));
        0
    })
    .step(|t| {
        let platform::ProbeReply::PixelFrames { raw, filtered } = platform::exclusion_reply().expect("the editor recording probe did not finish")
            else { panic!("unexpected editor recording probe reply") };
        let offset = (32 * 210 + 105) * 4;
        assert!(!green_pixel(&raw, offset), "the editor was not visible over the test background");
        assert!(!green_pixel(&filtered, offset), "the editor was missing from the recording");
        t.line("the normal editor window remains capturable");
        platform::finish_exclusion_probe().expect("could not stop the exclusion probe");
        500
    })
    .step(|t| {
        platform::join_exclusion_probe().expect("could not join the exclusion probe");
        let number = t.note.parse::<u32>().expect("the closed toolbar menu number");
        assert!(!jiffshot_capture::screen::is_excluded_window(number), "the retired popup remained excluded after recording");
        t.line("recording exclusion probe cleaned up");
        0
    });
    s
}

#[cfg(target_os = "macos")]
fn image_shutdown_script() -> Script {
    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        super::scope().expect("the application scope is unavailable")
            .set_shutdown_mode(rustolonia::ShutdownMode::OnExplicitShutdown).expect("set explicit shutdown");
        let library = empty_scratch_library(test);
        if env("JIFFSHOT_UITEST_IMAGE_PUBLICATION_FAILURE").is_some() {
            deny_image_publication(library).expect("block publication of the synthetic capture");
        }
        let (ready, release) = jiffshot_workflow::start_image_shutdown_selftest()
            .expect("start the image shutdown fixture");
        *IMAGE_JOB_READY.lock().expect("image ready lock") = Some(ready);
        *IMAGE_JOB_RELEASE.lock().expect("image release lock") = Some(release);
        test.line("started an in-flight synthetic image capture");
        100
    });
    for attempt in 0..80 {
        script.step(move |test| {
            if !IMAGE_QUIT_REQUESTED.load(Ordering::Acquire) {
                let ready = IMAGE_JOB_READY.lock().expect("image ready lock");
                match ready.as_ref().expect("image ready receiver").try_recv() {
                    Ok(Ok(())) => {
                        platform::watch_application_termination().expect("observe AppKit termination");
                        IMAGE_QUIT_REQUESTED.store(true, Ordering::Release);
                        if env("JIFFSHOT_UITEST_IMAGE_EXIT_OVERLAP_NATIVE").is_some() {
                            crate::app::act(|app| app.exit()).expect("request explicit exit before native termination");
                            test.line("requested explicit exit before the native termination request");
                        }
                        test.line("requested AppKit termination while image publication was blocked");
                        test.flush();
                        FINAL_NATIVE_REQUESTED.store(true, Ordering::Release);
                        schedule_image_shutdown_probe(0).expect("schedule the image shutdown probe");
                        platform::request_application_termination().expect("request AppKit termination");
                    }
                    Ok(Err(error)) => panic!("the image shutdown fixture failed to start: {error}"),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => panic!("the image shutdown fixture disconnected"),
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            } else if IMAGE_JOB_RELEASED.load(Ordering::Acquire)
                && env("JIFFSHOT_UITEST_IMAGE_PUBLICATION_FAILURE").is_some()
                && !IMAGE_FAILURE_VERIFIED.load(Ordering::Acquire)
                && matches!(crate::capture_engine_macos::result(), Ok(Some(Err(_))))
                && crate::termination_macos::pending_for_selftest().ok() == Some(None)
            {
                verify_image_publication_failure().expect("verify the capture publication failure");
                test.log = std::fs::read_to_string(test.path("ui-log.txt")).expect("read the image shutdown log");
                test.line("image publication failure cancelled native termination and was reported to the user");
                test.flush();
                if env("JIFFSHOT_UITEST_EXPECT_CANCEL_DURING_POST_RETRY").is_some() {
                    let log = std::fs::read_to_string(jiffshot_capture::paths::local_dir().join("capture.log"))
                        .expect("read shutdown dispatch diagnostics");
                    assert!(log.contains("could not post the native termination request; retrying: injected UI dispatcher failure"),
                        "the native request post did not fail");
                    assert!(!log.contains("queued the native termination request after retrying the UI dispatcher"),
                        "the native request callback was delivered before cancellation");
                    test.line("cancelled native termination while its request callback was still retrying");
                    test.flush();
                }
                if env("JIFFSHOT_UITEST_IMAGE_EXIT_OVERLAP_NATIVE").is_some() {
                    let token = crate::termination_macos::requests_for_selftest()
                        .first().expect("the original termination request").0;
                    crate::app::native_exit_requested(token);
                    assert_eq!(crate::termination_macos::pending_for_selftest().unwrap(), None,
                        "a stale termination callback must not create another request");
                    test.line("ignored a stale termination callback after cancellation");
                    test.flush();
                    if env("JIFFSHOT_UITEST_DELAY_CANCEL_STATE").is_some() {
                        crate::app::hold_cancelled_token_for_selftest(token).expect("hold the previous cancellation state");
                        let scope = super::scope().expect("the application scope is unavailable");
                        let delay = scope.delay(Duration::from_millis(300)).expect("schedule delayed cancellation state");
                        let poster = scope.clone();
                        scope.spawn(async move {
                            if let Err(error) = delay.await {
                                FAILED.store(true, Ordering::Release);
                                let message = format!("FAILED: could not delay cancellation state: {error}");
                                if let Err(log_error) = append_shutdown_log(&message) {
                                    eprintln!("ui self-test: {message}; could not write log: {log_error}");
                                }
                                return;
                            }
                            if let Err(error) = poster.post(move || crate::app::finish_cancelled_token_for_selftest(token)) {
                                FAILED.store(true, Ordering::Release);
                                let message = format!("FAILED: could not finish cancellation state: {error}");
                                if let Err(log_error) = append_shutdown_log(&message) {
                                    eprintln!("ui self-test: {message}; could not write log: {log_error}");
                                }
                            }
                        }).expect("start the delayed cancellation fixture");
                        test.line("delayed the previous cancellation state while requesting a new native quit");
                        test.flush();
                    }
                }
                IMAGE_FAILURE_VERIFIED.store(true, Ordering::Release);
                platform::request_application_termination().expect("retry AppKit termination");
            }
            if attempt == 79 {
                panic!("the image shutdown fixture did not reach its expected state");
            }
            100
        });
    }
    script
}

#[cfg(target_os = "macos")]
fn schedule_image_shutdown_probe(attempt: u32) -> std::result::Result<(), String> {
    let scope = super::scope().ok_or("the application scope is unavailable")?;
    let delay = scope.delay(Duration::from_millis(100)).map_err(|error| error.to_string())?;
    let poster = scope.clone();
    scope.spawn(async move {
        if let Err(error) = delay.await {
            release_image_shutdown_probe(Err(format!("could not wait for the image shutdown probe: {error}")));
            return;
        }
        if let Err(error) = poster.post(move || {
            let ready = (|| {
                let pending = crate::termination_macos::pending_for_selftest().map_err(|error| error.to_string())?;
                let stopping = jiffshot_workflow::image_shutdown_requested_for_selftest()?;
                if pending.is_none() || !stopping {
                    return Ok(false);
                }
                if !crate::capture_engine_macos::running()? || NATIVE_TERMINATION_OBSERVED.load(Ordering::Acquire) {
                    return Err("native termination did not wait for the in-flight capture".into());
                }
                Ok(true)
            })();
            match ready {
                Ok(true) => release_image_shutdown_probe(Ok(())),
                Ok(false) if attempt < 49 => {
                    if let Err(error) = schedule_image_shutdown_probe(attempt + 1) {
                        release_image_shutdown_probe(Err(error));
                    }
                }
                Ok(false) => release_image_shutdown_probe(Err("native termination did not begin capture shutdown".into())),
                Err(error) => release_image_shutdown_probe(Err(error)),
            }
        }) {
            release_image_shutdown_probe(Err(format!("could not post the image shutdown probe: {error}")));
        }
    }).map_err(|error| error.to_string())
}

#[cfg(target_os = "macos")]
fn release_image_shutdown_probe(result: std::result::Result<(), String>) {
    let line = match result {
        Ok(()) => "native termination waited for the in-flight capture while the UI remained responsive".to_owned(),
        Err(error) => {
            FAILED.store(true, Ordering::Release);
            format!("FAILED: {error}")
        }
    };
    if let Err(error) = append_shutdown_log(&line) {
        FAILED.store(true, Ordering::Release);
        eprintln!("ui self-test: {error}");
    }
    IMAGE_JOB_RELEASED.store(true, Ordering::Release);
    match IMAGE_JOB_RELEASE.lock() {
        Ok(mut release) => match release.take() {
            Some(sender) if sender.send(()).is_ok() => {}
            _ => {
                FAILED.store(true, Ordering::Release);
                eprintln!("ui self-test: could not release image publication");
            }
        },
        Err(_) => {
            FAILED.store(true, Ordering::Release);
            eprintln!("ui self-test: the image release lock is poisoned");
        }
    }
}

#[cfg(target_os = "macos")]
struct DeniedImagePublication {
    folder: PathBuf,
    permissions: Option<std::fs::Permissions>,
}

#[cfg(target_os = "macos")]
impl DeniedImagePublication {
    fn restore(&mut self) -> std::result::Result<(), String> {
        if let Some(permissions) = &self.permissions {
            std::fs::set_permissions(&self.folder, permissions.clone())
                .map_err(|error| format!("could not restore image library permissions: {error}"))?;
            self.permissions = None;
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
impl Drop for DeniedImagePublication {
    fn drop(&mut self) {
        if let Err(error) = self.restore() {
            eprintln!("ui self-test: {error}");
        }
    }
}

#[cfg(target_os = "macos")]
fn deny_image_publication(folder: PathBuf) -> std::result::Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if unsafe { libc::geteuid() } == 0 {
        return Err("the image publication failure fixture requires a non-root account".into());
    }
    let permissions = std::fs::metadata(&folder).map_err(|error| error.to_string())?.permissions();
    let mut denied = permissions.clone();
    denied.set_mode(permissions.mode() & !0o222);
    std::fs::set_permissions(&folder, denied).map_err(|error| error.to_string())?;
    DENIED_IMAGE_PUBLICATION.with(|slot| {
        *slot.borrow_mut() = Some(DeniedImagePublication { folder, permissions: Some(permissions) });
    });
    Ok(())
}

#[cfg(target_os = "macos")]
fn verify_image_publication_failure() -> std::result::Result<(), String> {
    let error = crate::capture_engine_macos::result()?.ok_or("the capture engine is still running")?
        .err().ok_or("the capture engine did not report the publication error")?;
    if !error.contains("Could not save the capture") {
        return Err(format!("the capture save failure was not reported: {error}"));
    }
    let toast = sink().toast.get_untracked();
    if !toast.contains("Could not quit Jiffshot") || !toast.contains("Could not save the capture") {
        return Err(format!("the user-facing shutdown error omitted the capture failure: {toast}"));
    }
    let mut denied = DENIED_IMAGE_PUBLICATION.with(|slot| slot.borrow_mut().take())
        .ok_or("the image publication failure fixture is unavailable")?;
    denied.restore()
}

#[cfg(target_os = "macos")]
fn recording_shutdown_script() -> Script {
    let mut script = Script(VecDeque::new());
    script.wait(800);
    script.step(|test| {
        super::scope().expect("the application scope is unavailable")
            .set_shutdown_mode(rustolonia::ShutdownMode::OnExplicitShutdown).expect("could not set explicit shutdown");
        let library = empty_scratch_library(test);
        let folder = library.join("fixture-edits");
        std::fs::create_dir(&folder).expect("create the scratch capture folder");
        let image = folder.join("native-quit.png");
        jiffshot_doc::Pixmap::new(20, 15).expect("create a synthetic image")
            .save_png(&image).expect("save the synthetic image");
        crate::app::act(|app| {
            app.open_path(&image);
            app.resize_to(12, 9);
        }).expect("edit the synthetic capture");
        let area = platform::start_recording_shutdown_fixture().expect("create the synthetic recording fixture");
        let receiver = jiffshot_workflow::start_recording_shutdown_selftest(area)
            .expect("start the recording shutdown fixture");
        *RECORDING_QUIT_RESULT.lock().expect("recording result lock") = Some(receiver);
        test.line("started a synthetic recording before AppKit termination");
        1500
    });
    for attempt in 0..40 {
        script.step(move |test| {
            if RECORDING_QUIT_REQUESTED.load(Ordering::Acquire) {
                if env("JIFFSHOT_UITEST_RECORDING_PUBLICATION_FAILURE").is_some()
                    && !RECORDING_FAILURE_VERIFIED.load(Ordering::Acquire)
                {
                    if !matches!(crate::capture_engine_macos::result(), Ok(Some(Err(_))))
                        || crate::termination_macos::pending_for_selftest().ok() != Some(None)
                    {
                        if attempt == 39 {
                            panic!("native termination did not cancel after the recording publication failure");
                        }
                        return 250;
                    }
                    let line = verify_recording_publication_failure().expect("verify the recording recovery path");
                    test.line(line);
                    test.flush();
                    RECORDING_FAILURE_VERIFIED.store(true, Ordering::Release);
                    FINAL_NATIVE_REQUESTED.store(true, Ordering::Release);
                    platform::request_application_termination().expect("retry AppKit termination");
                }
                return 250;
            }
            let frames = jiffshot_workflow::recording_frames_for_selftest().expect("inspect the recording toolbar");
            if frames.is_some_and(|frames| frames >= 6) {
                RECORDING_QUIT_REQUESTED.store(true, Ordering::Release);
                test.line(format!("requested termination after {} recorded frames", frames.unwrap()));
                test.flush();
                if env("JIFFSHOT_UITEST_RECORDING_PUBLICATION_FAILURE").is_some() {
                    deny_recording_publication().expect("block publication of the staged recording");
                }
                if env("JIFFSHOT_UITEST_RECORDING_EXTERNAL_QUIT").is_some() {
                    request_external_quit().expect("request external termination");
                } else {
                    platform::watch_application_termination().expect("observe AppKit termination");
                    if env("JIFFSHOT_UITEST_RECORDING_PUBLICATION_FAILURE").is_none() {
                        FINAL_NATIVE_REQUESTED.store(true, Ordering::Release);
                    }
                    platform::request_application_termination().expect("request AppKit termination");
                }
            } else if attempt == 39 {
                panic!("the synthetic recording did not produce enough frames: {frames:?}");
            }
            250
        });
    }
    script
}

#[cfg(target_os = "macos")]
struct DeniedRecordingPublication {
    folder: PathBuf,
    permissions: Option<std::fs::Permissions>,
    staged: PathBuf,
}

#[cfg(target_os = "macos")]
impl DeniedRecordingPublication {
    fn restore(&mut self) -> std::result::Result<(), String> {
        if let Some(permissions) = &self.permissions {
            std::fs::set_permissions(&self.folder, permissions.clone())
                .map_err(|error| format!("could not restore recording folder permissions: {error}"))?;
            self.permissions = None;
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
impl Drop for DeniedRecordingPublication {
    fn drop(&mut self) {
        if let Err(error) = self.restore() {
            eprintln!("ui self-test: {error}");
        }
    }
}

#[cfg(target_os = "macos")]
fn deny_recording_publication() -> std::result::Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if unsafe { libc::geteuid() } == 0 {
        return Err("the publication failure fixture requires a non-root account".into());
    }
    let root = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").ok_or("the scratch library is unavailable")?);
    let mut stages = Vec::new();
    for folder in std::fs::read_dir(&root).map_err(|error| error.to_string())? {
        let folder = folder.map_err(|error| error.to_string())?;
        if !folder.file_type().map_err(|error| error.to_string())?.is_dir() {
            continue;
        }
        let folder = folder.path();
        for entry in std::fs::read_dir(&folder).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            if entry.file_name().to_string_lossy().starts_with(".jiffshot-recording-")
                && entry.file_type().map_err(|error| error.to_string())?.is_dir()
            {
                stages.push((folder.clone(), entry.path().join("recording.mp4")));
            }
        }
    }
    let [(folder, staged)] = stages.as_slice() else {
        return Err(format!("expected one staged recording, found {}", stages.len()));
    };
    let permissions = std::fs::metadata(folder).map_err(|error| error.to_string())?.permissions();
    let mut denied = permissions.clone();
    denied.set_mode(permissions.mode() & !0o222);
    std::fs::set_permissions(folder, denied).map_err(|error| error.to_string())?;
    DENIED_RECORDING_PUBLICATION.with(|slot| {
        *slot.borrow_mut() = Some(DeniedRecordingPublication {
            folder: folder.clone(), permissions: Some(permissions), staged: staged.clone(),
        });
    });
    Ok(())
}

#[cfg(target_os = "macos")]
fn verify_recording_publication_failure() -> std::result::Result<String, String> {
    let mut denied = DENIED_RECORDING_PUBLICATION.with(|slot| slot.borrow_mut().take())
        .ok_or("the recording publication failure fixture is unavailable")?;
    let staged = denied.staged.clone();
    denied.restore()?;
    drop(denied);
    let receiver = RECORDING_QUIT_RESULT.lock().map_err(|_| "the recording result lock is poisoned".to_owned())?
        .take().ok_or("the recording result is unavailable")?;
    let error = receiver.try_recv().map_err(|error| format!("the recording did not finish: {error}"))?
        .err().ok_or("the recording unexpectedly published")?;
    let engine_error = crate::capture_engine_macos::result()?.ok_or("the capture engine is still running")?
        .err().ok_or("the capture engine did not report the publication error")?;
    let staged_name = staged.display().to_string();
    if !error.contains(&staged_name) || !engine_error.contains(&staged_name) {
        return Err(format!("the staged recovery path was not reported: {error}; {engine_error}"));
    }
    let toast = sink().toast.get_untracked();
    if !toast.contains(&staged_name) || !toast.contains("Could not quit Jiffshot") {
        return Err(format!("the user-facing shutdown error omitted the recovery path: {toast}"));
    }
    let edits = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").ok_or("the scratch library is unavailable")?)
        .join("fixture-edits/native-quit.jsd");
    if jiffshot_doc::io::load_document(&edits).map_err(|error| error.to_string())?.size() != (12, 9) {
        return Err("the edited synthetic capture was not saved before termination was cancelled".into());
    }
    let mut reader = jiffshot_capture::media::Reader::open(&staged)?;
    if reader.duration <= 0 || reader.next_video()?.is_none() {
        return Err("the preserved staged recording is not decodable".into());
    }
    Ok("recording publication failure cancelled native termination and reported a decodable recovery file".into())
}

#[cfg(target_os = "macos")]
fn request_external_quit() -> std::result::Result<(), String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let status = std::process::Command::new(executable).arg("--quit").status().map_err(|error| error.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("external quit exited with {status}")) }
}

#[cfg(target_os = "macos")]
fn engine_quit_script() -> Script {
    let discard = env("JIFFSHOT_UITEST_ENGINE_QUIT").as_deref() == Some("discard");
    let mut script = Script(VecDeque::new());
    script.wait(800);
    script.step(|_| {
        super::scope().expect("the application scope is unavailable")
            .set_shutdown_mode(rustolonia::ShutdownMode::OnExplicitShutdown).expect("set explicit shutdown");
        crate::app::act(|app| {
            app.new_image();
            app.resize_to(12, 9);
        }).expect("edit an untitled document");
        request_external_quit().expect("request external termination");
        100
    });
    static PROMPT_ANSWERED: AtomicBool = AtomicBool::new(false);
    const ATTEMPTS: usize = 100;
    for attempt in 0..ATTEMPTS {
        script.step(move |test| {
            if PROMPT_ANSWERED.load(Ordering::Acquire) {
                return 0;
            }
            assert!(crate::capture_engine_macos::running().expect("inspect the capture engine"),
                "external quit stopped the capture engine despite unsaved work");
            assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true));
            let Some(prompt) = crate::app::with(|app| app.quit_prompt()).flatten() else {
                assert!(attempt + 1 < ATTEMPTS, "external quit did not ask about unsaved edits");
                return 100;
            };
            assert_eq!(prompt.title().ok().flatten().as_deref(), Some("Quit Jiffshot"));
            assert!(prompt.is_visible().unwrap_or(false), "the unsaved-edits prompt is hidden");
            PROMPT_ANSWERED.store(true, Ordering::Release);
            test.line("external quit asked about unsaved work and kept the capture engine running");
            if discard {
                empty_scratch_library(test);
                test.line("answered Don't Save");
                test.flush();
                prompt.close_with_object(super::dialogs::UNSAVED_DISCARD).expect("answer Don't Save");
                return 0;
            }
            prompt.close().expect("cancel the unsaved-edits prompt");
            500
        });
    }
    if discard {
        return script;
    }
    script.step(|test| {
        assert!(crate::capture_engine_macos::running().expect("inspect the capture engine"),
            "cancelling the unsaved-edits prompt stopped the capture engine");
        assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true));
        test.line("cancelling the prompt kept the untitled edits and Jiffshot running");
        let library = empty_scratch_library(test);
        let folder = library.join("2026-01");
        std::fs::create_dir(&folder).expect("create the scratch capture folder");
        let image = folder.join("native-quit.png");
        jiffshot_doc::Pixmap::new(20, 15).expect("create a synthetic image")
            .save_png(&image).expect("save the synthetic image");
        crate::app::act(|app| {
            app.open_path(&image);
            app.resize_to(12, 9);
        }).expect("edit the synthetic capture");
        test.line("requested capture-tray Exit");
        test.flush();
        jiffshot_workflow::TrayAction::Exit.post();
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn tray_termination_script() -> Script {
    let mut script = Script(VecDeque::new());
    script.wait(800);
    script.step(|test| {
        let scope = super::scope().expect("the application scope is unavailable");
        scope.set_shutdown_mode(rustolonia::ShutdownMode::OnExplicitShutdown).expect("set explicit shutdown");
        let library = empty_scratch_library(test);
        let folder = library.join("2026-01");
        std::fs::create_dir(&folder).expect("create the scratch capture folder");
        let image = folder.join("native-quit.png");
        jiffshot_doc::Pixmap::new(20, 15).expect("create a synthetic image")
            .save_png(&image).expect("save the synthetic image");
        crate::app::act(|app| {
            app.open_path(&image);
            app.resize_to(12, 9);
        }).expect("edit the synthetic capture");
        for window in scope.windows() {
            if window.is_visible().expect("inspect a window") {
                window.hide().expect("hide a window");
            }
        }
        assert!(scope.windows().iter().all(|window| !window.is_visible().expect("inspect a window")),
            "a window remained visible");
        assert!(crate::capture_engine_macos::running().expect("inspect the capture engine"));
        platform::watch_application_termination().expect("observe AppKit termination");
        test.line("requested AppKit termination with no visible windows");
        test.flush();
        FINAL_NATIVE_REQUESTED.store(true, Ordering::Release);
        platform::request_application_termination().expect("request AppKit termination");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn panel_shutdown_script() -> Script {
    if env("JIFFSHOT_UITEST_PANEL_SHUTDOWN").as_deref() == Some("retry") {
        return panel_shutdown_retry_script();
    }
    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        super::scope().expect("the application scope is unavailable")
            .set_shutdown_mode(rustolonia::ShutdownMode::OnExplicitShutdown).expect("set explicit shutdown");
        empty_scratch_library(test);
        let receiver = jiffshot_workflow::start_program_share_shutdown_selftest()
            .expect("start the automatic share on the capture engine");
        *PANEL_SHARE_RESULT.lock().expect("panel result lock") = Some(receiver);
        test.line("started an automatic share on the capture engine");
        test.flush();
        0
    });
    for attempt in 0..100 {
        script.step(move |test| {
            let count = jiffshot_capture::macos::active_file_panels_for_selftest().expect("inspect file panels");
            if count == 0 {
                assert!(attempt < 99, "the automatic share did not open its file panel");
                return 100;
            }
            assert_eq!(count, 1, "the automatic share opened unexpected file panels");
            test.line("requested quit with an automatic share panel open");
            test.flush();
            PANEL_QUIT_REQUESTED.store(true, Ordering::Release);
            if env("JIFFSHOT_UITEST_PANEL_SHUTDOWN").as_deref() == Some("explicit") {
                crate::app::act(|app| app.exit()).expect("request application exit");
            } else {
                platform::watch_application_termination().expect("observe AppKit termination");
                FINAL_NATIVE_REQUESTED.store(true, Ordering::Release);
                platform::request_application_termination().expect("request AppKit termination");
            }
            0
        });
    }
    script
}

#[cfg(target_os = "macos")]
fn check_panel_shutdown() -> std::result::Result<(), String> {
    if !matches!(crate::capture_engine_macos::result(), Ok(Some(Ok(())))) {
        return Err("the capture engine was not joined after closing the share panel".into());
    }
    check_panel_captures()
}

#[cfg(target_os = "macos")]
fn check_panel_captures() -> std::result::Result<(), String> {
    if jiffshot_capture::macos::active_file_panels_for_selftest().map_err(|error| error.to_string())? != 0 {
        return Err("a file panel remained open after the capture engine stopped".into());
    }
    let receiver = PANEL_SHARE_RESULT.lock().map_err(|_| "the panel result lock was poisoned")?
        .take().ok_or("the panel share result is unavailable")?;
    let messages = receiver.try_recv().map_err(|error| format!("the panel share did not finish: {error}"))??;
    if messages.len() != 2 || messages.iter().any(|message| {
        !message.contains("saved as") || message.contains("selected program") || message.contains("share failed")
    }) {
        return Err(format!("the two cancelled shares did not finish normally: {messages:?}"));
    }
    let library = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").ok_or("the scratch library is unavailable")?);
    let mut images = Vec::new();
    for folder in std::fs::read_dir(library).map_err(|error| error.to_string())? {
        let folder = folder.map_err(|error| error.to_string())?;
        if folder.file_type().map_err(|error| error.to_string())?.is_dir() {
            for entry in std::fs::read_dir(folder.path()).map_err(|error| error.to_string())? {
                let path = entry.map_err(|error| error.to_string())?.path();
                if path.extension().is_some_and(|extension| extension == "png")
                    && !path.file_name().unwrap_or_default().to_string_lossy().ends_with(".cursor.png")
                {
                    images.push(path);
                }
            }
        }
    }
    if images.len() != 2 {
        return Err(format!("expected two saved captures, found {}", images.len()));
    }
    for path in images {
        let image = image::open(&path).map_err(|error| error.to_string())?.to_rgba8();
        let (cursor, placement) = jiffshot_capture::library::cursor_paths(&path);
        let cursor = image::open(cursor).map_err(|error| error.to_string())?.to_rgba8();
        let placement: jiffshot_capture::library::CursorPlacement =
            serde_json::from_slice(&std::fs::read(placement).map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?;
        if image.dimensions() != (8, 8)
            || image.get_pixel(2, 3).0 != [60, 40, 20, 255]
            || cursor.dimensions() != (2, 2)
            || cursor.get_pixel(0, 0).0 != [200, 100, 50, 255]
            || (placement.x, placement.y) != (2.0, 3.0)
        {
            return Err(format!("the saved capture or its editable pointer was not preserved: {}", path.display()));
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn panel_shutdown_retry_script() -> Script {
    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        super::scope().expect("the application scope is unavailable")
            .set_shutdown_mode(rustolonia::ShutdownMode::OnExplicitShutdown).expect("set explicit shutdown");
        empty_scratch_library(test);
        let receiver = jiffshot_workflow::start_program_share_shutdown_selftest()
            .expect("start the automatic share on the capture engine");
        *PANEL_SHARE_RESULT.lock().expect("panel result lock") = Some(receiver);
        test.line("started an automatic share on the capture engine");
        0
    });
    let veto_requested = Rc::new(RefCell::new(false));
    for attempt in 0..50 {
        let veto_requested = veto_requested.clone();
        script.step(move |_| {
            if !*veto_requested.borrow() {
                let count = jiffshot_capture::macos::active_file_panels_for_selftest().expect("inspect file panels");
                if count == 0 {
                    assert!(attempt < 49, "the automatic share did not open its file panel");
                } else {
                    assert_eq!(count, 1, "the automatic share opened unexpected file panels");
                    crate::app::act(|app| {
                        app.new_image();
                        app.resize_to(12, 9);
                    }).expect("create synthetic unsaved edits");
                    *veto_requested.borrow_mut() = true;
                    platform::request_application_termination().expect("request AppKit termination with unsaved edits");
                }
            }
            100
        });
    }
    script.step(|test| {
        assert_eq!(crate::termination_macos::pending_for_selftest().unwrap(), None,
            "unsaved edits did not cancel native termination");
        assert!(crate::capture_engine_macos::running().expect("inspect the capture engine"),
            "unsaved edits stopped the capture engine");
        assert_eq!(jiffshot_capture::macos::active_file_panels_for_selftest().unwrap(), 1,
            "a rejected quit closed the pending share panel");
        assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true));
        crate::canvas::with_editor(|editor| editor.mark_saved());
        test.line("unsaved edits cancelled quit without closing the share panel");
        0
    });
    for attempt in 0..50 {
        script.step(move |test| {
            if !PANEL_QUIT_REQUESTED.load(Ordering::Acquire) {
                let count = jiffshot_capture::macos::active_file_panels_for_selftest().expect("inspect file panels");
                if count == 0 {
                    assert!(attempt < 49, "the automatic share did not open its file panel");
                } else {
                    assert_eq!(count, 1, "the automatic share opened unexpected file panels");
                    test.line("requested quit with an automatic share panel open");
                    test.flush();
                    PANEL_QUIT_REQUESTED.store(true, Ordering::Release);
                    platform::request_application_termination().expect("request AppKit termination");
                }
            }
            100
        });
    }
    let reopened = Rc::new(RefCell::new(None::<std::sync::mpsc::Receiver<std::result::Result<Option<PathBuf>, String>>>));
    let started = reopened.clone();
    script.step(move |test| {
        assert!(matches!(crate::capture_engine_macos::result(),
            Ok(Some(Err(ref error))) if error.contains("injected file-panel shutdown failure")),
            "the injected capture-engine failure was not reported");
        assert_eq!(crate::termination_macos::pending_for_selftest().unwrap(), None,
            "the failed native quit was not cancelled");
        check_panel_captures().expect("preserve the two cancelled captures");
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("jiffshot-panel-retry-fixture".into()).spawn(move || {
            let result = jiffshot_capture::os::choose_application_path("Verify the restored application picker", None)
                .map_err(|error| error.to_string());
            if sender.send(result).is_err() {
                eprintln!("ui self-test: the restored panel result was not received");
            }
        }).expect("start the restored application picker");
        *started.borrow_mut() = Some(receiver);
        test.line("failed quit reported the capture-engine error and cancelled native termination");
        0
    });
    let cancelled = Rc::new(RefCell::new(false));
    for attempt in 0..50 {
        let cancelled = cancelled.clone();
        script.step(move |_| {
            if !*cancelled.borrow() {
                let count = jiffshot_capture::macos::active_file_panels_for_selftest().expect("inspect restored panels");
                if count == 0 {
                    assert!(attempt < 49, "a file panel did not reopen after the failed quit");
                } else {
                    assert_eq!(count, 1, "the restored picker opened unexpected file panels");
                    jiffshot_capture::macos::suspend_file_panels_for_shutdown().expect("cancel the restored test picker");
                    jiffshot_capture::macos::resume_file_panels_after_failed_shutdown().expect("resume panels after the test cancellation");
                    *cancelled.borrow_mut() = true;
                }
            }
            100
        });
    }
    script.step(move |test| {
        assert!(*cancelled.borrow(), "the restored picker did not open");
        let result = reopened.borrow_mut().take().expect("the restored picker result is missing")
            .try_recv().expect("the restored picker did not finish").expect("the restored picker failed");
        assert_eq!(result, None, "the restored picker was not cancelled");
        test.line("a failed quit restored file panels and the next picker opened");
        test.flush();
        PANEL_RETRY_VERIFIED.store(true, Ordering::Release);
        crate::app::act(|app| app.exit()).expect("retry application exit");
        0
    });
    script
}

#[cfg(target_os = "macos")]
fn popup_shutdown_script(case: &str) -> Script {
    let (explicit, case) = case.strip_prefix("exit-").map_or((false, case), |case| (true, case));
    let (native, case) = case.strip_prefix("native-").map_or((false, case), |case| (true, case));
    let (with_engine, case) = case.strip_prefix("engine-").map_or((false, case), |case| (true, case));
    let (automatic, case) = case.strip_prefix("auto-").map_or((false, case), |case| (true, case));
    let (widget, pending, cancelled) = match case {
        "widget-pending" => (true, true, false),
        "widget-revealed" => (true, false, false),
        "toolbar-pending" => (false, true, false),
        "toolbar-revealed" => (false, false, false),
        "widget-cancelled-pending" => (true, true, true),
        "widget-cancelled-revealed" => (true, false, true),
        _ => panic!("unknown popup shutdown case: {case}"),
    };
    assert!((explicit as u8 + native as u8 + automatic as u8) <= 1, "a shutdown case has conflicting origins");
    assert!(!with_engine || native || explicit, "the capture engine fixture requires application termination");
    assert!(!explicit || with_engine, "the application exit fixture requires the capture engine");
    assert!(!((automatic || native || explicit) && cancelled), "cancelled-close cases require explicit shutdown");
    let mut s = Script(VecDeque::new());
    let k = sink();
    if native && env("JIFFSHOT_UITEST_EXIT_UNTITLED").is_some() {
        s.step(|_| {
            super::scope().expect("the application scope is unavailable")
                .set_shutdown_mode(rustolonia::ShutdownMode::OnExplicitShutdown).expect("set explicit shutdown");
            crate::app::act(|app| {
                app.new_image();
                app.resize_to(12, 9);
            }).expect("edit an untitled document");
            platform::request_application_termination().expect("request AppKit termination");
            500
        });
        s.step(|test| {
            assert!(crate::capture_engine_macos::running().expect("inspect the capture engine"));
            assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true));
            assert_eq!(crate::termination_macos::pending_for_selftest().unwrap(), None);
            test.line("an untitled modified document cancelled native termination without stopping the capture engine");
            0
        });
    }
    s.step(move |test| {
        if automatic {
            super::scope().expect("the application scope is unavailable")
                .set_shutdown_mode(rustolonia::ShutdownMode::OnLastWindowClose).expect("could not set automatic shutdown");
        } else if native || explicit {
            super::scope().expect("the application scope is unavailable")
                .set_shutdown_mode(rustolonia::ShutdownMode::OnExplicitShutdown).expect("could not set explicit shutdown");
            let library = empty_scratch_library(test);
            if explicit && env("JIFFSHOT_UITEST_EXIT_UNTITLED").is_some() {
                crate::app::act(|app| {
                    app.new_image();
                    app.resize_to(12, 9);
                    app.exit();
                }).expect("could not request exit with an unsaved document");
                assert!(crate::capture_engine_macos::running().expect("could not inspect the capture engine"),
                    "an unsaved document did not prevent capture-engine shutdown");
                assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true),
                    "the untitled document was marked saved");
                test.line("an untitled modified document cancelled exit without stopping the capture engine");
            }
            let folder = library.join("2026-01");
            std::fs::create_dir(&folder).expect("create the scratch capture folder");
            let image = folder.join("native-quit.png");
            jiffshot_doc::Pixmap::new(20, 15).expect("create a synthetic image")
                .save_png(&image).expect("save the synthetic image");
            crate::app::act(|app| {
                assert_eq!(app.library.root, library, "the app is not using the scratch library");
                app.open_path(&image);
                app.resize_to(12, 9);
            }).expect("edit the synthetic capture");
            assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true));
            assert!(!image.with_extension("jsd").exists(), "the fixture was saved before termination");
        }
        if widget {
            set(k.widget.local(), true);
        } else {
            let toolbar: serde_json::Value = serde_json::from_str(HUD_RECORDING).expect("recording toolbar fixture");
            set(k.hud.local(), serde_json::json!({ "panels": [toolbar], "borders": [] }).to_string());
        }
        600
    });
    if (explicit || native) && env("JIFFSHOT_UITEST_EXIT_SAVE_FAILURE").is_some() {
        s.step(move |_| {
            let path = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").expect("scratch JIFFSHOT_LIBRARY"))
                .join("2026-01/native-quit.jsd");
            std::fs::create_dir(&path).expect("block the autosave destination");
            if native {
                platform::request_application_termination().expect("request AppKit termination");
            } else {
                crate::app::act(|app| app.exit()).expect("could not request application exit");
            }
            500
        });
        s.step(move |test| {
            assert!(crate::capture_engine_macos::running().expect("could not inspect the capture engine"),
                "autosave failure stopped the capture engine");
            assert_eq!(crate::canvas::with_editor(|editor| editor.is_modified()), Some(true),
                "autosave failure marked the document saved");
            let path = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").expect("scratch JIFFSHOT_LIBRARY"))
                .join("2026-01/native-quit.jsd");
            std::fs::remove_dir(&path).expect("unblock the autosave destination");
            if native {
                assert_eq!(crate::termination_macos::pending_for_selftest().unwrap(), None);
            }
            test.line("an autosave failure cancelled exit without stopping the capture engine");
            0
        });
    }
    if explicit && env("JIFFSHOT_UITEST_EXIT_PENDING_WORK").is_some() {
        s.step(|test| {
            crate::video::with_pending_export_for_selftest(|| {
                assert!(crate::video::pending_work(), "the pending export was not tracked");
                crate::app::act(|app| app.exit()).expect("could not request application exit");
                assert!(crate::capture_engine_macos::running().expect("could not inspect the capture engine"),
                    "a pending export did not prevent capture-engine shutdown");
            });
            assert!(!crate::video::pending_work(), "the pending export did not clear");
            test.line("an unfinished video export cancelled exit without stopping the capture engine");
            0
        });
    }
    if native && env("JIFFSHOT_UITEST_EXIT_PENDING_WORK").is_some() {
        s.step(|_| {
            TEST_PENDING_EXPORT.with(|slot| *slot.borrow_mut() = Some(crate::video::hold_pending_export_for_selftest()));
            platform::request_application_termination().expect("request AppKit termination");
            500
        });
        s.step(|test| {
            assert!(crate::video::pending_work(), "the pending export was not tracked");
            assert!(crate::capture_engine_macos::running().expect("inspect the capture engine"));
            assert_eq!(crate::termination_macos::pending_for_selftest().unwrap(), None);
            TEST_PENDING_EXPORT.with(|slot| { slot.borrow_mut().take(); });
            test.line("an unfinished video export cancelled native termination without stopping the capture engine");
            0
        });
    }
    if explicit {
        s.step(|_| {
            let (release, blocked) = std::sync::mpsc::channel();
            *EXIT_ENGINE_RELEASE.lock().expect("capture engine release lock") = Some(release);
            jiffshot_workflow::on_capture_thread(move || {
                EXIT_ENGINE_BLOCKED.store(true, Ordering::Release);
                if blocked.recv_timeout(Duration::from_secs(8)).is_err() {
                    eprintln!("ui self-test: the UI did not release the capture engine");
                }
            });
            300
        });
    }
    if widget {
        s.step(|_| {
            super::extras::expand_widget_for_selftest().expect("could not expand the Capture Widget");
            300
        });
    }
    s.step(move |t| {
        if with_engine {
            let log = std::fs::read_to_string(jiffshot_capture::paths::local_dir().join("capture.log"))
                .expect("capture engine log");
            assert!(log.contains("capture side started"), "the capture engine did not start");
            assert!(crate::capture_engine_macos::running().expect("could not inspect the capture engine"),
                "the capture engine is not running");
        }
        assert_eq!(super::hud::native_popup_macos::state_for_selftest(), (1, true), "the popup owner was not protected");
        let before = super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations");
        if widget {
            super::extras::widget_tooltip_for_selftest(true).expect("could not open the Capture Widget tooltip");
        } else {
            super::hud::toolbar_menu_for_selftest(9003, true).expect("could not open the toolbar menu");
        }
        let after = super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations");
        let added: Vec<_> = after.into_iter().filter(|entry| !before.contains(entry)).collect();
        assert_eq!(added.len(), 1, "opening a popup did not create exactly one gate token");
        let popup = added[0];
        assert_eq!(platform::exclusion_window_visible(popup.1), Some(false), "the popup was shown before acknowledgment");
        t.popup = Some(popup);
        t.gate_probe = Some(super::hud::native_popup_macos::drop_probe_for_selftest().expect("could not track the auxiliary gate"));
        if cancelled && pending {
            check_cancelled_popup(t, true);
        }
        if (automatic || native || explicit) && pending && !cancelled {
            request_shutdown_with_popup(t, widget, native, explicit);
        }
        if pending { 0 } else { 500 }
    });
    if !pending {
        s.step(move |t| {
            let popup = t.popup.expect("the popup was not recorded");
            assert_eq!(platform::exclusion_window_visible(popup.1), Some(true), "the popup was not revealed");
            if (automatic || native || explicit) && !cancelled {
                request_shutdown_with_popup(t, widget, native, explicit);
            }
            0
        });
    }
    if cancelled && !pending {
        s.step(|t| {
            check_cancelled_popup(t, false);
            0
        });
    }
    s
}

#[cfg(target_os = "macos")]
fn check_cancelled_popup(test: &mut Test, pending: bool) {
    let popup = test.popup.expect("the popup was not recorded");
    let scope = super::scope().expect("the application scope is unavailable");
    super::hud::native_popup_macos::retry_unloaded_owner_for_selftest(&scope)
        .expect("an unload failure did not prevent unsafe gate reuse");
    assert!(super::extras::try_close_widget_for_selftest().expect("could not try closing the Capture Widget"),
        "the Capture Widget did not cancel its close");
    assert_eq!(super::hud::native_popup_macos::state_for_selftest(), (1, true),
        "a failed clear or cancelled close removed the gate");
    assert!(super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations").contains(&popup),
        "a failed clear or cancelled close removed the popup token");
    assert_eq!(platform::exclusion_window_visible(popup.1), Some(!pending),
        "a failed clear or cancelled close changed the popup visibility");
    super::hud::native_popup_macos::cancel_shutdown_for_selftest(&scope)
        .expect("shutdown did not respect a cancelled protected owner close");
    assert!(!super::hud::native_popup_macos::stopping(), "a cancelled shutdown was not reset");
    assert_eq!(super::hud::native_popup_macos::state_for_selftest(), (1, true),
        "a cancelled shutdown removed the popup gate");
    assert!(super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations").contains(&popup),
        "a cancelled shutdown removed the popup token");

    super::extras::widget_tooltip_for_selftest(false).expect("could not close the old Capture Widget tooltip");
    assert_popup_closed(popup);
    super::hud::native_popup_macos::cancel_shutdown_for_selftest(&scope)
        .expect("shutdown cleared a visible owner after its popup closed");
    assert_eq!(super::hud::native_popup_macos::state_for_selftest(), (1, true),
        "a cancelled close removed protection from a visible owner");
    super::hud::native_popup_macos::reinstall_unloaded_owner_for_selftest(&scope)
        .expect("could not reinstall protection after the popup closed");
    assert!(test.gate_probe.take().expect("the old gate was not tracked").dropped(),
        "the old auxiliary gate survived replacement");
    assert_eq!(super::hud::native_popup_macos::state_for_selftest(), (1, true),
        "the reused owner was not protected");
    super::extras::widget_tooltip_for_selftest(true).expect("could not open a tooltip after reinstalling protection");
    let after = super::hud::native_popup_macos::pending_for_selftest().expect("could not inspect popup registrations");
    let [replacement] = after.as_slice() else { panic!("the reused owner did not create one popup token") };
    assert_eq!(platform::exclusion_window_visible(replacement.1), Some(false),
        "the reused owner's popup bypassed exclusion");
    test.popup = Some(*replacement);
    test.gate_probe = Some(super::hud::native_popup_macos::drop_probe_for_selftest().expect("could not track the replacement gate"));
    test.line("failed unload, cancelled shutdown and owner reuse preserved popup protection");
}

#[cfg(target_os = "macos")]
fn request_shutdown_with_popup(test: &mut Test, widget: bool, native: bool, explicit: bool) {
    if explicit {
        assert!(EXIT_ENGINE_BLOCKED.load(Ordering::Acquire), "the capture engine did not enter the test barrier");
        let release = EXIT_ENGINE_RELEASE.lock().expect("capture engine release lock").take()
            .expect("the capture engine release is unavailable");
        test.line("requested application exit while the capture engine was busy");
        test.flush();
        crate::app::act(|app| app.exit()).expect("could not request application exit");
        let scope = super::scope().expect("the application scope is unavailable");
        if env("JIFFSHOT_UITEST_EXIT_OVERLAP_NATIVE").is_some() {
            platform::watch_application_termination().expect("observe AppKit termination");
            let delay = scope.delay(Duration::from_millis(200)).expect("schedule the UI progress check");
            let poster = scope.clone();
            scope.spawn(async move {
                delay.await.expect("wait for the UI progress check");
                poster.post(move || {
                    if crate::termination_macos::pending_for_selftest().is_ok_and(|token| token.is_some())
                        && release.send(()).is_ok()
                    {
                        EXIT_UI_PROGRESS.store(true, Ordering::Release);
                    }
                }).expect("post the UI progress check");
            }).expect("start the UI progress check");
            FINAL_NATIVE_REQUESTED.store(true, Ordering::Release);
            platform::request_application_termination().expect("request AppKit termination");
        } else {
            scope.post(move || {
                if release.send(()).is_ok() {
                    EXIT_UI_PROGRESS.store(true, Ordering::Release);
                }
            }).expect("could not post the UI progress check");
        }
        return;
    }
    if native {
        test.line("requested AppKit termination with a protected popup");
        test.flush();
        platform::watch_application_termination().expect("observe AppKit termination");
        FINAL_NATIVE_REQUESTED.store(true, Ordering::Release);
        platform::request_application_termination().expect("request AppKit termination");
        return;
    }
    let scope = super::scope().expect("the application scope is unavailable");
    for window in scope.windows() {
        window.close().expect("could not close a mounted window");
    }
    if widget {
        super::extras::close_widget_for_selftest().expect("could not close the Capture Widget");
    } else {
        super::hud::close_toolbar_for_selftest(9003).expect("could not close the toolbar");
    }
    test.line("requested automatic shutdown with a protected popup");
}

/// The Capture window: each tab, a switch, then closed.
fn capture_window_selftest_action(action: String) {
    #[cfg(target_os = "macos")]
    if !crate::capture_engine_macos::running().expect("could not check the capture engine") {
        crate::capture_window::ui_only_selftest_action(&action);
        return;
    }
    super::capture().model.run(|model| model.run(action));
}

fn capture_window_steps(s: &mut Script) {
    let original_theme = Rc::new(RefCell::new(String::new()));
    s.step(|t| {
        t.remember_windows();
        if let Some(scope) = super::scope() {
            crate::capture_window::show(&scope);
        }
        400
    })
    .step(|t| {
        t.note = t.new_windows().first().map(|w| w.to_string()).unwrap_or_default();
        if t.note.is_empty() {
            t.line("capture window: not shown");
        }
        0
    });
    for tab in 0..3 {
        s.step(move |_| {
            capture_window_selftest_action(format!("tab:{tab}"));
            300
        })
        .step(move |t| {
            if let Ok(hwnd) = t.note.parse::<isize>() {
                t.shot_of(hwnd, &format!("ui-18-capture-tab{tab}.png"));
            }
            0
        });
    }
    let saved_theme = original_theme.clone();
    s.step(move |_| {
        *saved_theme.borrow_mut() = sink().theme.get_untracked();
        run("theme:Dark");
        300
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "ui-18-capture-dark.png");
        }
        0
    })
    .step(|_| {
        run("theme:Light");
        300
    })
    .step(|t| {
        if let Ok(hwnd) = t.note.parse::<isize>() {
            t.shot_of(hwnd, "ui-18-capture-light.png");
        }
        0
    })
    .step(move |_| {
        run(format!("theme:{}", original_theme.borrow()));
        300
    });
    s.step(|_| {
        capture_window_selftest_action("tab:1".into());
        capture_window_selftest_action("switch:clipboard".into());
        300
    })
    .log(|_| format!("capture view: {}", super::capture().sink.view.get_untracked()))
    .step(|t| {
        capture_window_selftest_action("switch:clipboard".into());
        if let Ok(hwnd) = t.note.parse::<isize>() {
            close_window(hwnd);
        }
        200
    });
}

fn capture_workflow_script() -> Script {
    use super::capture_view;
    let shot_capture_window = |test: &mut Test, name: &str| {
        let scope = super::scope().unwrap();
        let window = crate::capture_window::window().unwrap();
        if let Ok(handle) = scope.platform_handle(&window) {
            #[cfg(target_os = "macos")]
            let handle = crate::mac_window::window(handle).unwrap().windowNumber() as isize;
            test.shot_of(handle, name);
        }
    };
    let mut script = Script(VecDeque::new());
    script.wait(800).step(|test| {
        let library = empty_scratch_library(test);
        for (name, width) in [("first-shot.png", 41), ("second-shot.png", 63)] {
            let mut image = jiffshot_doc::Pixmap::new(width, 31).unwrap();
            image.fill(tiny_skia::Color::from_rgba8(30, 90, 160, 255));
            image.save_png(library.join(name)).unwrap();
        }
        run("theme:Dark");
        crate::app::act(|app| app.show_capture_window()).unwrap();
        capture_window_selftest_action("tab:1".into());
        350
    });
    script.step(move |test| {
        assert!(capture_view::workflow_state_for_selftest().unwrap().0);
        shot_capture_window(test, "capture-default-on.png");
        capture_window_selftest_action("switch:preview".into());
        let mut settings = jiffshot_workflow::settings::Settings::load();
        settings.open_in_editor = false;
        settings.save();
        assert!(!jiffshot_workflow::settings::Settings::load().open_in_editor);
        300
    });
    script.step(|test| {
        assert!(!capture_view::workflow_state_for_selftest().unwrap().0);
        let scope = super::scope().unwrap();
        scope.main_window().unwrap().hide().unwrap();
        let title = sink().title.get_untracked();
        let first_id = capture_view::starting_capture(true).expect("request ID");
        crate::capture_window::window().unwrap().hide().unwrap();
        // Reopening Capture or finishing an unrelated request ID must not drop the in-flight request.
        crate::app::act(|app| app.show_capture_window()).unwrap();
        crate::capture_window::window().unwrap().hide().unwrap();
        assert!(!capture_view::image_finished(first_id + 99, Some(test.dir.join("hotkey.png")), false, true));
        let path = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").unwrap()).join("first-shot.png");
        assert!(capture_view::image_finished(first_id, Some(path.clone()), false, true));
        crate::app::act(|app| app.show_capture_window()).unwrap();
        // Toast suppression must survive showing the Capture window.
        assert!(capture_view::take_suppressed_save_toast("Capture saved", false));
        assert!(!capture_view::take_suppressed_save_toast("Capture saved", false));
        assert!(!scope.main_window().unwrap().is_visible().unwrap(), "saving opened the editor");
        assert_eq!(sink().title.get_untracked(), title, "saving replaced the editor document");
        assert!(crate::capture_window::window().unwrap().is_visible().unwrap());
        let (_, confirmation, last) = capture_view::workflow_state_for_selftest().unwrap();
        assert_eq!(confirmation, "Capture saved");
        assert_eq!(last, Some(path));
        assert!(!capture_view::image_finished(first_id, Some(test.dir.join("background-shot.png")), false, true), "a duplicate completion took over the confirmation");
        test.line("editor-free capture returned to Capture, preserved toast suppression, and ignored unrelated completions");
        4000
    });
    script.step(|test| {
        let cancel_id = capture_view::starting_capture(true).expect("cancel request ID");
        assert!(capture_view::image_finished(cancel_id, None, false, true), "cancellation did not finish the request");
        assert!(!capture_view::image_finished(cancel_id, Some(test.dir.join("unrelated.png")), false, true), "a cancelled request consumed a later capture");
        let non_image_id = capture_view::starting_capture(true).expect("Select->Video request ID");
        assert!(!capture_view::image_finished(non_image_id, None, false, false), "Select->Video reopened Capture");
        assert!(!capture_view::take_suppressed_save_toast("Capture saved", false));
        let second_id = capture_view::starting_capture(true).expect("second request ID");
        let path = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").unwrap()).join("second-shot.png");
        assert!(capture_view::image_finished(second_id, Some(path.clone()), false, true));
        assert!(capture_view::take_suppressed_save_toast("Capture saved", false));
        assert_eq!(capture_view::workflow_state_for_selftest().unwrap().2, Some(path));
        4500
    });
    script.step(move |test| {
        let (_, confirmation, path) = capture_view::workflow_state_for_selftest().unwrap();
        assert_eq!(confirmation, "Capture saved", "the previous timer dismissed the newer capture");
        assert!(path.unwrap().ends_with("second-shot.png"));
        shot_capture_window(test, "capture-without-editor.png");
        run("theme:Light");
        300
    });
    script.step(move |test| {
        shot_capture_window(test, "capture-without-editor-light.png");
        run("theme:Dark");
        capture_window_selftest_action("tab:0".into());
        300
    });
    script.step(move |test| {
        shot_capture_window(test, "capture-select-tab.png");
        capture_window_selftest_action("tab:2".into());
        300
    });
    script.step(move |test| {
        shot_capture_window(test, "capture-video-tab.png");
        capture_window_selftest_action("tab:1".into());
        3200
    });
    script.step(|_| {
        let (_, confirmation, path) = capture_view::workflow_state_for_selftest().unwrap();
        assert!(confirmation.is_empty() && path.is_none(), "the confirmation did not expire");
        let edit_id = capture_view::starting_capture(true).expect("edit request ID");
        let path = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").unwrap()).join("second-shot.png");
        assert!(capture_view::image_finished(edit_id, Some(path), false, true));
        assert!(capture_view::take_suppressed_save_toast("Capture saved", false));
        capture_view::edit_last_capture();
        assert!(capture_view::workflow_state_for_selftest().unwrap().1.is_empty(), "Edit did not clear the confirmation");
        500
    });
    script.step(|_| {
        assert!(super::scope().unwrap().main_window().unwrap().is_visible().unwrap());
        assert!(sink().title.get_untracked().contains("second-shot"), "Edit did not open the most recent image");
        capture_window_selftest_action("switch:preview".into());
        let mut settings = jiffshot_workflow::settings::Settings::load();
        settings.open_in_editor = true;
        settings.save();
        crate::app::act(|app| app.show_capture_window()).unwrap();
        300
    });
    let close_reopen_rows = Rc::new(std::cell::Cell::new(0usize));
    let expected_rows = close_reopen_rows.clone();
    script.step(move |test| {
        let (open, confirmation, path) = capture_view::workflow_state_for_selftest().unwrap();
        assert!(open, "the auto-open default could not be restored");
        assert!(confirmation.is_empty() && path.is_none());
        assert!(capture_view::starting_capture(false).is_none());
        let rows_before = capture_view::rendered_row_count_for_selftest().expect("Capture rows before close");
        assert!(rows_before > 0, "Capture left-hand rows should be populated before closing to tray");
        expected_rows.set(rows_before);
        capture_view::close_to_tray_for_selftest();
        assert_eq!(
            capture_view::rendered_row_count_for_selftest().expect("Capture rows while hidden"),
            0,
            "closing Capture to tray should release dynamic rows while hidden"
        );
        crate::app::act(|app| app.show_capture_window()).unwrap();
        test.line(format!("capture close_to_tray reopen check: rows_before={rows_before}"));
        300
    });
    let expected_rows = close_reopen_rows.clone();
    script.step(move |test| {
        let rows_after = capture_view::rendered_row_count_for_selftest().expect("Capture rows after reopen");
        assert_eq!(
            rows_after,
            expected_rows.get(),
            "reopening Capture after close_to_tray with unchanged settings left the left-hand panel empty"
        );
        assert!(
            crate::capture_window::window().unwrap().is_visible().unwrap(),
            "Capture window should be visible after reopen"
        );
        // Also verify direct window.show() (without publish_view) rebuilds cleared rows.
        capture_view::close_to_tray_for_selftest();
        assert_eq!(
            capture_view::rendered_row_count_for_selftest().expect("Capture rows before direct show"),
            0
        );
        crate::capture_window::window().unwrap().show().unwrap();
        assert_eq!(
            capture_view::rendered_row_count_for_selftest().expect("Capture rows immediately after direct show"),
            expected_rows.get(),
            "direct window.show() after close_to_tray did not rebuild left-hand rows synchronously"
        );
        test.line(format!(
            "capture workflow confirmation expired, Edit dismissed and opened the image, interval captures stayed in the background, and close_to_tray reopen restored {rows_after} left-hand rows"
        ));
        0
    });
    script
}

// ---- running ------------------------------------------------------------------

#[cfg(target_os = "macos")]
fn awaiting_recording_shutdown() -> bool {
    env("JIFFSHOT_UITEST_RECORDING_SHUTDOWN").is_some()
        && RECORDING_QUIT_REQUESTED.load(Ordering::Acquire)
        && (env("JIFFSHOT_UITEST_RECORDING_PUBLICATION_FAILURE").is_none() || RECORDING_FAILURE_VERIFIED.load(Ordering::Acquire))
}

#[cfg(target_os = "macos")]
fn awaiting_image_shutdown() -> bool {
    env("JIFFSHOT_UITEST_IMAGE_SHUTDOWN").is_some()
        && IMAGE_JOB_RELEASED.load(Ordering::Acquire)
        && (env("JIFFSHOT_UITEST_IMAGE_PUBLICATION_FAILURE").is_none() || IMAGE_FAILURE_VERIFIED.load(Ordering::Acquire))
}

#[cfg(target_os = "macos")]
fn awaiting_panel_shutdown() -> bool {
    env("JIFFSHOT_UITEST_PANEL_SHUTDOWN").is_some_and(|case| {
        case != "retry" || PANEL_RETRY_VERIFIED.load(Ordering::Acquire)
    }) && PANEL_QUIT_REQUESTED.load(Ordering::Acquire)
}

fn next(runner: UiOnly<Rc<RefCell<Runner>>>) {
    #[cfg(target_os = "macos")]
    if awaiting_recording_shutdown() || awaiting_image_shutdown()
        || (awaiting_panel_shutdown() && !FAILED.load(Ordering::Acquire))
    {
        return;
    }
    #[cfg(target_os = "macos")]
    let probe_deadline = runner.get().borrow().test.probe_deadline;
    #[cfg(target_os = "macos")]
    if let Some(deadline) = probe_deadline {
        match platform::poll_exclusion_reply() {
            Ok(true) => runner.get().borrow_mut().test.probe_deadline = None,
            Ok(false) if Instant::now() < deadline => {
                schedule_next(runner, 50);
                return;
            }
            Ok(false) => {
                fail_runner(runner.get(), "the exclusion probe timed out".into());
                return;
            }
            Err(error) => {
                fail_runner(runner.get(), error);
                return;
            }
        }
    }
    #[cfg(target_os = "macos")]
    let window_reveal = runner.get().borrow().test.window_reveal;
    #[cfg(target_os = "macos")]
    if let Some((window, deadline)) = window_reveal {
        match platform::exclusion_window_alpha(window) {
            Some(1.0) => runner.get().borrow_mut().test.window_reveal = None,
            Some(_) if Instant::now() < deadline => {
                schedule_next(runner, 50);
                return;
            }
            Some(alpha) => {
                fail_runner(runner.get(), format!("window {window} was not revealed (alpha {alpha})"));
                return;
            }
            None => {
                fail_runner(runner.get(), format!("window {window} closed before it was revealed"));
                return;
            }
        }
    }
    #[cfg(target_os = "macos")]
    let application_name_check = runner.get().borrow().test.application_name_check;
    #[cfg(target_os = "macos")]
    if let Some((window, deadline)) = application_name_check {
        let result = match crate::mac_window::window(window) {
            Some(window) if window.isKeyWindow() => platform::check_application_name(),
            Some(_) => Err("the expected window is not key".into()),
            None => Err("the expected window is not live".into()),
        };
        match result {
            Ok(()) => runner.get().borrow_mut().test.application_name_check = None,
            Err(_) if Instant::now() < deadline => {
                schedule_next(runner, 50);
                return;
            }
            Err(error) => {
                fail_runner(runner.get(), format!("application name: {error}"));
                return;
            }
        }
    }
    let step = runner.get().borrow_mut().steps.pop_front();
    let Some(step) = step else {
        finish(runner.get());
        return;
    };
    let wait = {
        let mut r = runner.get().borrow_mut();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| step(&mut r.test)));
        let wait = match outcome {
            Ok(wait) => wait,
            Err(_) => {
                FAILED.store(true, Ordering::Release);
                r.test.line("FAILED: a step panicked");
                r.steps.clear();
                0
            }
        };
        #[cfg(target_os = "macos")]
        let flush = !FINAL_NATIVE_REQUESTED.load(Ordering::Acquire) || FAILED.load(Ordering::Acquire);
        #[cfg(not(target_os = "macos"))]
        let flush = true;
        if flush {
            r.test.flush();
        }
        wait
    };
    #[cfg(target_os = "macos")]
    if (awaiting_recording_shutdown() || awaiting_image_shutdown() || awaiting_panel_shutdown())
        && !FAILED.load(Ordering::Acquire)
    {
        return;
    }
    #[cfg(target_os = "macos")]
    if wait == 0 && env("JIFFSHOT_UITEST_RECORDING_SHUTDOWN").is_some() && runner.get().borrow().steps.is_empty() {
        if FAILED.load(Ordering::Acquire) {
            finish(runner.get());
        }
        return;
    }
    #[cfg(target_os = "macos")]
    if wait == 0 && env("JIFFSHOT_UITEST_IMAGE_SHUTDOWN").is_some() && runner.get().borrow().steps.is_empty() {
        if FAILED.load(Ordering::Acquire) {
            finish(runner.get());
        }
        return;
    }
    #[cfg(target_os = "macos")]
    if wait == 0 && env("JIFFSHOT_UITEST_TERMINATION_TRAY_ONLY").is_some() && runner.get().borrow().steps.is_empty() {
        if FAILED.load(Ordering::Acquire) {
            finish(runner.get());
        }
        return;
    }
    #[cfg(target_os = "macos")]
    if wait == 0 && env("JIFFSHOT_UITEST_ENGINE_QUIT").is_some() && runner.get().borrow().steps.is_empty() {
        if FAILED.load(Ordering::Acquire) {
            finish(runner.get());
        }
        return;
    }
    #[cfg(target_os = "macos")]
    if wait == 0 && env("JIFFSHOT_UITEST_POPUP_SHUTDOWN").is_some() && runner.get().borrow().steps.is_empty() {
        if FAILED.load(Ordering::Acquire) || !env("JIFFSHOT_UITEST_POPUP_SHUTDOWN")
            .is_some_and(|case| case.starts_with("auto-") || case.starts_with("native-") || case.starts_with("exit-"))
        {
            finish(runner.get());
        }
        return;
    }
    schedule_next(runner, wait);
}

fn schedule_next(runner: UiOnly<Rc<RefCell<Runner>>>, wait: u64) {
    let scope = runner.get().borrow().scope.clone();
    let delay = match scope.delay(Duration::from_millis(wait.max(1))) {
        Ok(delay) => delay,
        Err(error) => {
            fail_runner(runner.get(), format!("could not schedule the next step: {error:?}"));
            return;
        }
    };
    let poster = scope.clone();
    let task_runner = runner.clone();
    let spawned = scope.spawn(async move {
        if let Err(error) = delay.await {
            fail_runner(task_runner.get(), format!("could not wait for the next step: {error:?}"));
            return;
        }
        let next_runner = task_runner.clone();
        if let Err(error) = poster.post(move || next(next_runner)) {
            fail_runner(task_runner.get(), format!("could not post the next step: {error:?}"));
        }
    });
    if let Err(error) = spawned {
        fail_runner(runner.get(), format!("could not start the next step: {error:?}"));
    }
}

fn fail_runner(runner: &Rc<RefCell<Runner>>, message: String) {
    FAILED.store(true, Ordering::Release);
    eprintln!("ui self-test: {message}");
    {
        let mut r = runner.borrow_mut();
        r.test.line(format!("FAILED: {message}"));
        r.test.flush();
        r.steps.clear();
    }
    finish(runner);
}

fn finish(runner: &Rc<RefCell<Runner>>) {
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_LIBRARY_DRAG").is_some() {
        if let Err(error) = platform::stop_observing_native_file_drag() {
            FAILED.store(true, Ordering::Release);
            runner.borrow_mut().test.line(format!("FAILED: could not restore the native drag observer: {error}"));
        }
    }
    #[cfg(target_os = "macos")]
    if env("JIFFSHOT_UITEST_IMAGE_SHUTDOWN").is_some() {
        if let Some(release) = IMAGE_JOB_RELEASE.lock().expect("image release lock").take() {
            if release.send(()).is_err() {
                eprintln!("ui self-test: the image shutdown fixture had already stopped");
            }
        }
        if let Some(mut denied) = DENIED_IMAGE_PUBLICATION.with(|slot| slot.borrow_mut().take()) {
            if let Err(error) = denied.restore() {
                FAILED.store(true, Ordering::Release);
                runner.borrow_mut().test.line(format!("FAILED: {error}"));
            }
        }
    }
    let scope = {
        let r = runner.borrow();
        r.test.flush();
        r.scope.clone()
    };
    if env("JIFFSHOT_UITEST_KEEP").is_none() {
        #[cfg(windows)]
        if env("JIFFSHOT_UITEST_GRAB_TEXT").is_some() {
            jiffshot_workflow::stop_engine();
        }
        #[cfg(target_os = "macos")]
        if let Err(error) = crate::capture_engine_macos::stop() {
            FAILED.store(true, Ordering::Release);
            eprintln!("ui self-test: {error}");
            let mut r = runner.borrow_mut();
            r.test.line(format!("FAILED: {error}"));
            r.test.flush();
        }
        // Hidden windows (Capture, the widget…) would keep it running.
        if let Err(error) = super::shutdown(&scope) {
            FAILED.store(true, Ordering::Release);
            eprintln!("ui self-test: could not shut down: {error:?}");
            if let Err(error) = scope.shutdown() {
                eprintln!("ui self-test: emergency shutdown failed: {error:?}");
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(case) = env("JIFFSHOT_UITEST_POPUP_SHUTDOWN") {
            let mut r = runner.borrow_mut();
            let state = super::hud::native_popup_macos::state_for_selftest();
            let pending = super::hud::native_popup_macos::pending_for_selftest();
            let retired = r.test.popup.is_some_and(|(_, number)| !jiffshot_capture::screen::is_excluded_window(number));
            let released = r.test.gate_probe.as_ref().is_some_and(|probe| probe.dropped());
            if state != (0, false) || !matches!(pending, Ok(ref tokens) if tokens.is_empty()) || !retired || !released {
                FAILED.store(true, Ordering::Release);
                r.test.line(format!("FAILED: popup shutdown left state {state:?}, pending {pending:?}, retired {retired}, released {released}"));
            } else {
                r.test.line(format!("{case}: popup closed, exclusion retired and auxiliary gate released"));
            }
            r.test.flush();
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn before_native_termination() -> std::result::Result<(), String> {
    if env("JIFFSHOT_UITEST_TERMINATION_OS_REASON").is_some() {
        let requests = crate::termination_macos::requests_for_selftest();
        if !requests.last().is_some_and(|(_, flags)| flags & 3 == 3) {
            return Err(format!("the self-directed logout-reason event was not classified as an OS termination: {requests:?}"));
        }
    }
    if env("JIFFSHOT_UITEST_PANEL_SHUTDOWN").is_some() {
        check_panel_shutdown()?;
        append_shutdown_log("pending and late share panels were cancelled after saving their captures")?;
    } else if env("JIFFSHOT_UITEST_IMAGE_SHUTDOWN").is_some() {
        if !IMAGE_QUIT_REQUESTED.load(Ordering::Acquire) || !IMAGE_JOB_RELEASED.load(Ordering::Acquire) {
            return Err("native termination reached acceptance before the image fixture was released".into());
        }
        if env("JIFFSHOT_UITEST_IMAGE_PUBLICATION_FAILURE").is_some() {
            if !IMAGE_FAILURE_VERIFIED.load(Ordering::Acquire)
                || !matches!(crate::capture_engine_macos::result(), Ok(Some(Err(_))))
            {
                return Err("the capture publication failure was not acknowledged before retrying".into());
            }
            let mut requests = crate::termination_macos::requests_for_selftest();
            requests.dedup_by_key(|request| request.0);
            if requests.len() != 2 || requests[0].0 == requests[1].0 {
                return Err(format!("the capture failure retry did not receive a fresh request token: {requests:?}"));
            }
            append_shutdown_log("native termination was retried after the image publication failure was reported")?;
        } else {
            check_image_shutdown()?;
            append_shutdown_log("AppKit termination saved the synthetic image and metadata before accepting termination")?;
        }
    } else if env("JIFFSHOT_UITEST_RECORDING_SHUTDOWN").is_some() {
        let result = if env("JIFFSHOT_UITEST_RECORDING_PUBLICATION_FAILURE").is_some() {
            if !RECORDING_FAILURE_VERIFIED.load(Ordering::Acquire) {
                Err("the recording publication failure was not acknowledged before retrying".into())
            } else if {
                let mut requests = crate::termination_macos::requests_for_selftest();
                requests.dedup_by_key(|request| request.0);
                requests.len() != 2 || requests[0].0 == requests[1].0
            } {
                Err("the retried termination did not receive a fresh request token".into())
            } else {
                Ok("native termination was retried after the recording recovery path was reported".into())
            }
        } else {
            check_recording_shutdown()
        };
        match result {
            Ok(line) => {
                append_shutdown_log(&line)?;
                platform::close_recording_shutdown_fixture();
            }
            Err(error) => {
                FAILED.store(true, Ordering::Release);
                append_shutdown_log(&format!("FAILED: recording shutdown: {error}"))?;
                return Err(error);
            }
        }
    } else if env("JIFFSHOT_UITEST_TERMINATION_TRAY_ONLY").is_some() {
        let scope = super::scope().ok_or("the application scope is unavailable")?;
        if scope.windows().iter().any(|window| window.is_visible().unwrap_or(true)) {
            return Err("a window became visible before tray-only termination".into());
        }
        if !matches!(crate::capture_engine_macos::result(), Ok(Some(Ok(())))) {
            return Err("the capture engine was not joined before tray-only termination".into());
        }
        let edits = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").ok_or("the scratch library is unavailable")?)
            .join("2026-01/native-quit.jsd");
        if jiffshot_doc::io::load_document(&edits).map_err(|error| error.to_string())?.size() != (12, 9) {
            return Err("the edited synthetic capture was not saved before tray-only termination".into());
        }
        append_shutdown_log("tray-only termination saved the document and joined the capture engine before acceptance")?;
    } else if let Some(case) = env("JIFFSHOT_UITEST_POPUP_SHUTDOWN")
        .filter(|case| case.starts_with("native-") || env("JIFFSHOT_UITEST_EXIT_OVERLAP_NATIVE").is_some())
    {
        let state = super::hud::native_popup_macos::state_for_selftest();
        let pending = super::hud::native_popup_macos::pending_for_selftest().map_err(|error| error.to_string())?;
        if state != (1, true) || pending.len() != 1 {
            return Err(format!("the native request closed its protected popup before cleanup: {state:?}, {pending:?}"));
        }
        let edits = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").ok_or("the scratch library is unavailable")?)
            .join("2026-01/native-quit.jsd");
        let saved = jiffshot_doc::io::load_document(&edits).map_err(|error| error.to_string())?;
        if saved.size() != (12, 9) {
            return Err("the edited synthetic capture was not saved before native termination".into());
        }
        if (case.starts_with("native-engine-") || case.starts_with("exit-engine-"))
            && !matches!(crate::capture_engine_macos::result(), Ok(Some(Ok(()))))
        {
            return Err("the capture engine was not joined before native termination".into());
        }
        let mut requests = crate::termination_macos::requests_for_selftest();
        requests.dedup_by_key(|request| request.0);
        let cancelled = ["JIFFSHOT_UITEST_EXIT_UNTITLED", "JIFFSHOT_UITEST_EXIT_SAVE_FAILURE", "JIFFSHOT_UITEST_EXIT_PENDING_WORK"]
            .iter().filter(|name| case.starts_with("native-") && env(name).is_some()).count();
        if requests.len() < cancelled + 1
            || requests.iter().map(|request| request.0).collect::<std::collections::HashSet<_>>().len() != requests.len()
        {
            return Err(format!("native cancellation/retry did not use fresh termination tokens: {requests:?}"));
        }
        append_shutdown_log("native termination cleanup finished before accepting the request")?;
    } else {
        return Ok(());
    }
    NATIVE_CLEANUP_VERIFIED.store(true, Ordering::Release);
    Ok(())
}

#[cfg(target_os = "macos")]
fn append_shutdown_log(line: &str) -> std::result::Result<(), String> {
    use std::io::Write as _;
    let dir = env("JIFFSHOT_UITEST").ok_or("the UI self-test directory is unavailable")?;
    std::fs::OpenOptions::new().append(true).open(Path::new(&dir).join("ui-log.txt"))
        .and_then(|mut file| writeln!(file, "{line}"))
        .map_err(|error| format!("could not write the UI shutdown result: {error}"))
}

#[cfg(target_os = "macos")]
pub(super) fn native_will_terminate() {
    NATIVE_TERMINATION_OBSERVED.store(true, Ordering::Release);
    if !NATIVE_CLEANUP_VERIFIED.load(Ordering::Acquire) {
        FAILED.store(true, Ordering::Release);
        if let Err(error) = append_shutdown_log("FAILED: AppKit terminated before cleanup was verified") {
            eprintln!("ui self-test: {error}");
        }
        return;
    }
    if env("JIFFSHOT_UITEST_IMAGE_SHUTDOWN").is_none()
        && env("JIFFSHOT_UITEST_RECORDING_SHUTDOWN").is_none()
        && env("JIFFSHOT_UITEST_TERMINATION_TRAY_ONLY").is_none()
    {
        report_popup_shutdown();
    }
    if let Err(error) = append_shutdown_log("AppKit WillTerminate observed after cleanup") {
        FAILED.store(true, Ordering::Release);
        eprintln!("ui self-test: {error}");
    }
}

#[cfg(target_os = "macos")]
fn check_image_shutdown() -> std::result::Result<(), String> {
    if !matches!(crate::capture_engine_macos::result(), Ok(Some(Ok(())))) {
        return Err("the capture engine did not finish before native termination".into());
    }
    let library = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").ok_or("the scratch library is unavailable")?);
    let mut images = Vec::new();
    for folder in std::fs::read_dir(library).map_err(|error| error.to_string())? {
        let folder = folder.map_err(|error| error.to_string())?;
        if !folder.file_type().map_err(|error| error.to_string())?.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(folder.path()).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            if entry.path().extension().is_some_and(|extension| extension == "png") {
                images.push(entry.path());
            }
        }
    }
    let [path] = images.as_slice() else {
        return Err(format!("expected one saved image, found {}", images.len()));
    };
    let image = jiffshot_doc::io::load_image(path).map_err(|error| error.to_string())?;
    if (image.width(), image.height()) != (16, 12)
        || image.data().chunks_exact(4).any(|pixel| pixel != [207, 38, 14, 255])
    {
        return Err("the saved synthetic capture has unexpected dimensions or pixels".into());
    }
    let meta = jiffshot_capture::library::read_meta_checked(path).map_err(|error| error.to_string())?
        .ok_or("the saved synthetic capture has no metadata")?;
    if meta.kind != jiffshot_capture::library::CaptureKind::Region || (meta.width, meta.height) != (16, 12) {
        return Err("the saved synthetic capture has unexpected metadata".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn check_recording_shutdown() -> std::result::Result<String, String> {
    (|| {
        if !RECORDING_QUIT_REQUESTED.load(Ordering::Acquire) {
            return Err("AppKit termination was not requested during recording".into());
        }
        if !matches!(crate::capture_engine_macos::result(), Ok(Some(Ok(())))) {
            return Err("the capture engine did not stop before native termination".into());
        }
        let receiver = RECORDING_QUIT_RESULT.lock().map_err(|_| "the recording result lock is poisoned".to_owned())?
            .take().ok_or("the recording result is unavailable")?;
        let path = receiver.try_recv().map_err(|error| format!("the recording did not finish: {error}"))??
            .ok_or("the recording was discarded during AppKit termination")?;
        let edits = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").ok_or("the scratch library is unavailable")?)
            .join("fixture-edits/native-quit.jsd");
        let saved = jiffshot_doc::io::load_document(&edits).map_err(|error| error.to_string())?;
        if saved.size() != (12, 9) {
            return Err(format!("the synthetic capture was saved at the wrong size: {:?}", saved.size()));
        }
        let mut reader = jiffshot_capture::media::Reader::open(&path)?;
        if reader.duration <= 0 {
            return Err("the recording has no duration".into());
        }
        let mut frames = 0;
        let mut saw_red = false;
        while let Some(frame) = reader.next_video()? {
            frames += 1;
            let at = ((frame.height / 2 * frame.width + frame.width / 2) * 4) as usize;
            let pixel = frame.bgra.get(at..at + 3).ok_or("the recording frame is too small")?;
            saw_red |= u16::from(pixel[2]) > u16::from(pixel[0]) + 80
                && u16::from(pixel[2]) > u16::from(pixel[1]) + 80;
        }
        if frames < 2 || !saw_red {
            return Err("the saved recording did not contain the synthetic red fixture".into());
        }
        Ok(format!("AppKit termination saved the edited capture and finalized {frames} synthetic recording frames before accepting termination"))
    })()
}

#[cfg(target_os = "macos")]
pub(super) fn after_run() {
    if NATIVE_TERMINATION_OBSERVED.load(Ordering::Acquire) {
        return;
    }
    if let Some(case) = env("JIFFSHOT_UITEST_PANEL_SHUTDOWN") {
        let result = if case == "retry" && PANEL_RETRY_VERIFIED.load(Ordering::Acquire) {
            Ok(())
        } else if case == "explicit" {
            check_panel_shutdown()
        } else {
            Err("AppKit termination was not observed after file-panel cleanup".into())
        };
        let line = match result {
            Ok(()) => "pending and late share panels were cancelled after saving their captures".to_owned(),
            Err(error) => {
                FAILED.store(true, Ordering::Release);
                format!("FAILED: file-panel shutdown: {error}")
            }
        };
        if let Err(error) = append_shutdown_log(&line) {
            FAILED.store(true, Ordering::Release);
            eprintln!("ui self-test: {error}");
        }
        return;
    }
    if env("JIFFSHOT_UITEST_IMAGE_SHUTDOWN").is_some() {
        FAILED.store(true, Ordering::Release);
        if let Err(error) = append_shutdown_log("FAILED: AppKit termination was not observed after image cleanup") {
            eprintln!("ui self-test: {error}");
        }
        return;
    }
    if env("JIFFSHOT_UITEST_RECORDING_SHUTDOWN").is_some() {
        if env("JIFFSHOT_UITEST_RECORDING_EXTERNAL_QUIT").is_some() {
            let result = check_recording_shutdown();
            platform::close_recording_shutdown_fixture();
            let line = match result {
                Ok(line) => line.replace("AppKit termination", "External quit").replace("before accepting termination", "before the UI loop exited"),
                Err(error) => {
                    FAILED.store(true, Ordering::Release);
                    format!("FAILED: recording shutdown: {error}")
                }
            };
            if let Err(error) = append_shutdown_log(&line) {
                FAILED.store(true, Ordering::Release);
                eprintln!("ui self-test: {error}");
            }
            return;
        }
        FAILED.store(true, Ordering::Release);
        if let Err(error) = append_shutdown_log("FAILED: AppKit termination was not observed after recording cleanup") {
            eprintln!("ui self-test: {error}");
        }
        return;
    }
    if env("JIFFSHOT_UITEST_ENGINE_QUIT").as_deref() == Some("discard") {
        let result = (|| -> std::result::Result<(), String> {
            if !matches!(crate::capture_engine_macos::result(), Ok(Some(Ok(())))) {
                return Err("Don't Save did not quit and join the capture engine".into());
            }
            let library = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").ok_or("the scratch library is unavailable")?);
            let entries = std::fs::read_dir(&library).map_err(|error| error.to_string())?.count();
            if entries != 0 {
                return Err(format!("Don't Save wrote {entries} item(s) to the library"));
            }
            Ok(())
        })();
        let line = match result {
            Ok(()) => "Don't Save discarded the untitled edits and joined the capture engine".to_owned(),
            Err(error) => {
                FAILED.store(true, Ordering::Release);
                format!("FAILED: {error}")
            }
        };
        if let Err(error) = append_shutdown_log(&line) {
            FAILED.store(true, Ordering::Release);
            eprintln!("ui self-test: {error}");
        }
        return;
    }
    if env("JIFFSHOT_UITEST_ENGINE_QUIT").is_some() {
        let result = (|| -> std::result::Result<(), String> {
            if !matches!(crate::capture_engine_macos::result(), Ok(Some(Ok(())))) {
                return Err("capture-tray Exit did not join the capture engine".into());
            }
            let path = PathBuf::from(std::env::var_os("JIFFSHOT_LIBRARY").ok_or("the scratch library is unavailable")?)
                .join("2026-01/native-quit.jsd");
            if jiffshot_doc::io::load_document(&path).map_err(|error| error.to_string())?.size() != (12, 9) {
                return Err("capture-tray Exit did not save the edited document".into());
            }
            Ok(())
        })();
        let line = match result {
            Ok(()) => "capture-tray Exit saved the document and joined the capture engine".to_owned(),
            Err(error) => {
                FAILED.store(true, Ordering::Release);
                format!("FAILED: {error}")
            }
        };
        if let Err(error) = append_shutdown_log(&line) {
            FAILED.store(true, Ordering::Release);
            eprintln!("ui self-test: {error}");
        }
        return;
    }
    report_popup_shutdown();
}

#[cfg(target_os = "macos")]
fn report_popup_shutdown() {
    use std::io::Write as _;
    let Some(case) = env("JIFFSHOT_UITEST_POPUP_SHUTDOWN")
        .filter(|case| case.starts_with("auto-") || case.starts_with("native-") || case.starts_with("exit-"))
    else { return };
    let Some(dir) = env("JIFFSHOT_UITEST") else { return };
    let state = super::hud::native_popup_macos::state_for_selftest();
    let pending = super::hud::native_popup_macos::pending_for_selftest();
    let released = super::hud::native_popup_macos::test_gate_dropped();
    let mut line = if state == (0, false) && matches!(pending, Ok(ref tokens) if tokens.is_empty()) && released {
        format!("{case}: application shutdown closed the popup and released the auxiliary gate")
    } else {
        FAILED.store(true, Ordering::Release);
        format!("FAILED: automatic shutdown left state {state:?}, pending {pending:?}, released {released}")
    };
    if case.starts_with("native-") || case.starts_with("exit-") {
        let edits = std::env::var_os("JIFFSHOT_LIBRARY").map(PathBuf::from)
            .map(|library| library.join("2026-01/native-quit.jsd"));
        let saved = edits.as_deref().ok_or_else(|| "the scratch library is unavailable".to_owned())
            .and_then(jiffshot_doc::io::load_document)
            .map(|document| document.size());
        if saved == Ok((12, 9)) {
            line.push_str("\napplication termination autosaved the synthetic capture");
        } else {
            FAILED.store(true, Ordering::Release);
            line.push_str(&format!("\nFAILED: application termination did not autosave the synthetic capture: {saved:?}"));
        }
    }
    if case.starts_with("native-engine-") || case.starts_with("exit-engine-") {
        match crate::capture_engine_macos::result() {
            Ok(Some(Ok(()))) => line.push_str("\napplication shutdown joined the capture engine"),
            result => {
                FAILED.store(true, Ordering::Release);
                line.push_str(&format!("\nFAILED: application shutdown did not join the capture engine: {result:?}"));
            }
        }
        if case.starts_with("exit-engine-") {
            if EXIT_UI_PROGRESS.load(Ordering::Acquire) {
                line.push_str("\nthe UI remained responsive while the capture engine stopped");
            } else {
                FAILED.store(true, Ordering::Release);
                line.push_str("\nFAILED: the UI did not remain responsive while the capture engine stopped");
            }
        }
    }
    match std::fs::OpenOptions::new().append(true).open(Path::new(&dir).join("ui-log.txt"))
        .and_then(|mut file| writeln!(file, "{line}"))
    {
        Ok(()) => {}
        Err(error) => {
            FAILED.store(true, Ordering::Release);
            eprintln!("ui self-test: could not record automatic shutdown: {error}");
        }
    }
}

/// Starts the walk, writing into `dir`. On the UI thread, once the editor
/// window is mounted.
pub fn start(scope: &AppScope, dir: &Path) {
    if let Err(error) = std::fs::create_dir_all(dir) {
        FAILED.store(true, Ordering::Release);
        eprintln!("ui self-test: could not create {}: {error}", dir.display());
        if env("JIFFSHOT_UITEST_KEEP").is_none() {
            if let Err(error) = super::shutdown(scope) {
                eprintln!("ui self-test: could not shut down: {error:?}");
            }
        }
        return;
    }
    let mut test = Test {
        dir: dir.to_path_buf(), log: String::new(), w: 0.0, h: 0.0, note: String::new(), windows_before: Vec::new(),
        #[cfg(target_os = "macos")]
        popup: None,
        #[cfg(target_os = "macos")]
        probe_area: None,
        #[cfg(target_os = "macos")]
        popup_samples: Vec::new(),
        #[cfg(target_os = "macos")]
        editor_popup_rect: None,
        #[cfg(target_os = "macos")]
        probe_deadline: None,
        #[cfg(target_os = "macos")]
        window_reveal: None,
        #[cfg(target_os = "macos")]
        application_name_check: None,
        #[cfg(target_os = "macos")]
        gate_probe: None,
    };
    test.line("started");
    let runner = Rc::new(RefCell::new(Runner { scope: scope.clone(), test, steps: script().0 }));
    next(UiOnly::new(runner));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_edits_require_an_existing_subdirectory_of_test_output() {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("system clock before epoch").as_nanos();
        let root = std::env::temp_dir().join(format!("jiffshot-ui-test-{}-{unique}", std::process::id()));
        let output = root.join("output");
        let library = output.join("library");
        let other = root.join("other");
        std::fs::create_dir_all(&library).expect("create isolated library");
        std::fs::create_dir(&other).expect("create unrelated library");
        assert!(isolated_library(&library, &output));
        assert!(!isolated_library(&other, &output));
        assert!(!isolated_library(&output, &output));
        assert!(!isolated_library(&output.join("missing"), &output));
        std::fs::remove_dir(&library).expect("remove isolated library");
        std::fs::remove_dir(&output).expect("remove test output");
        std::fs::remove_dir(&other).expect("remove unrelated library");
        std::fs::remove_dir(&root).expect("remove test root");
    }
}
