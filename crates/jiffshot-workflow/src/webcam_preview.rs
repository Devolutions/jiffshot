//! A live preview of the webcam while recording (Windows): a see-through,
//! click-through window exactly where the recorder puts the webcam, so the
//! person recording sees themselves as the video will show them. It is left
//! out of screen captures (unless `JIFFSHOT_HUD_CAPTURABLE` is set), so it
//! never ends up in the recording; the recorder draws the webcam there
//! itself.

use crate::log;
use jiffshot_capture::{wide, Rect};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MsgWaitForMultipleObjects,
    PeekMessageW, PostMessageW, RegisterClassExW, SetWindowDisplayAffinity, SetWindowPos,
    ShowWindow, TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, MSG, PM_REMOVE, QS_ALLINPUT,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA,
    WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WM_NULL, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const CLASS: &str = "Jiffshot.WebcamPreview";

/// What to show: premultiplied BGRA, `area`'s size, at `area` (desktop
/// pixels).
struct Picture {
    area: Rect,
    pixels: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    /// The next change: `Some(None)` hides the window.
    pending: Mutex<Option<Option<Picture>>>,
    stop: AtomicBool,
    hwnd: AtomicIsize,
}

/// The preview window, on its own thread; closed on drop.
pub(crate) struct WebcamPreview {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl WebcamPreview {
    pub(crate) fn start() -> WebcamPreview {
        let shared = Arc::new(Shared::default());
        let for_thread = shared.clone();
        let thread = std::thread::Builder::new()
            .name("webcam preview".into())
            .spawn(move || run(&for_thread))
            .map_err(|error| log(&format!("no webcam preview: {error}")))
            .ok();
        WebcamPreview { shared, thread }
    }

    /// Shows `pixels` (premultiplied BGRA, `area`'s size) at `area`.
    pub(crate) fn show(&self, area: Rect, pixels: Vec<u8>) {
        if area.width <= 0
            || area.height <= 0
            || pixels.len() != area.width as usize * area.height as usize * 4
        {
            return self.hide();
        }
        *self
            .shared
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Some(Picture { area, pixels }));
        self.wake();
    }

    pub(crate) fn hide(&self) {
        let mut pending = self
            .shared
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !matches!(*pending, Some(None)) {
            *pending = Some(None);
            drop(pending);
            self.wake();
        }
    }

    fn wake(&self) {
        let hwnd = self.shared.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            // SAFETY: posting to our own window, which may be closing.
            unsafe { PostMessageW(hwnd as HWND, WM_NULL, 0, 0) };
        }
    }

    #[cfg(test)]
    fn hwnd(&self) -> HWND {
        self.shared.hwnd.load(Ordering::Acquire) as HWND
    }
}

impl Drop for WebcamPreview {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.wake();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the default handling of our own window's messages.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// A 32-bit top-down bitmap selected into a memory DC.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl Surface {
    fn new(width: i32, height: i32) -> Option<Surface> {
        // SAFETY: a DIB section of the given size, selected into a fresh DC;
        // all of it is released in `drop`.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                },
                ..std::mem::zeroed()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            Some(Surface {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                width,
                height,
            })
        }
    }

    fn fill(&mut self, pixels: &[u8]) {
        let len = self.width as usize * self.height as usize * 4;
        if pixels.len() == len {
            // SAFETY: the DIB holds exactly `len` bytes (32 bpp, no padding).
            unsafe {
                GdiFlush();
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), self.bits, len);
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: undoes `new`.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

fn create_window() -> HWND {
    let class = wide(CLASS);
    // SAFETY: registers our class (again is harmless) and creates a hidden
    // layered popup on this thread.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            wide("Jiffshot webcam preview").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if !hwnd.is_null()
            && std::env::var_os("JIFFSHOT_HUD_CAPTURABLE").is_none()
            && SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) == 0
        {
            // Before Windows 10 2004: captures show black there instead,
            // which the recorder covers with the webcam anyway.
            SetWindowDisplayAffinity(hwnd, WDA_MONITOR);
        }
        hwnd
    }
}

fn run(shared: &Shared) {
    let hwnd = create_window();
    if hwnd.is_null() {
        log("no webcam preview: the window could not be created");
        return;
    }
    shared.hwnd.store(hwnd as isize, Ordering::Release);
    let mut surface: Option<Surface> = None;
    let mut visible = false;
    while !shared.stop.load(Ordering::Acquire) {
        let change = shared
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        match change {
            Some(Some(picture)) => {
                let Rect {
                    x,
                    y,
                    width,
                    height,
                } = picture.area;
                if surface
                    .as_ref()
                    .is_none_or(|s| s.width != width || s.height != height)
                {
                    surface = Surface::new(width, height);
                }
                if let Some(surface) = surface.as_mut() {
                    surface.fill(&picture.pixels);
                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    };
                    let (at, size, origin) = (
                        POINT { x, y },
                        SIZE {
                            cx: width,
                            cy: height,
                        },
                        POINT { x: 0, y: 0 },
                    );
                    // SAFETY: our window and our selected DIB, of `size`.
                    unsafe {
                        UpdateLayeredWindow(
                            hwnd,
                            std::ptr::null_mut(),
                            &at,
                            &size,
                            surface.dc,
                            &origin,
                            0,
                            &blend,
                            ULW_ALPHA,
                        );
                        if !visible {
                            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            SetWindowPos(
                                hwnd,
                                HWND_TOPMOST,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                            visible = true;
                        }
                    }
                }
            }
            Some(None) if visible => {
                // SAFETY: our own window.
                unsafe { ShowWindow(hwnd, SW_HIDE) };
                visible = false;
            }
            _ => {}
        }
        // SAFETY: a plain wait and message pump for this thread.
        unsafe {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 50, QS_ALLINPUT);
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    shared.hwnd.store(0, Ordering::Release);
    drop(surface);
    // SAFETY: our own window, on the thread that made it.
    unsafe { DestroyWindow(hwnd) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowDisplayAffinity, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, GWL_EXSTYLE,
    };

    fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ok() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn the_preview_shows_where_asked_out_of_captures_and_hides() {
        let preview = WebcamPreview::start();
        wait_for("the window", || !preview.hwnd().is_null());
        let hwnd = preview.hwnd();
        // SAFETY: plain queries on the test's window.
        let visible = || unsafe { IsWindowVisible(hwnd) != 0 };
        assert!(!visible());
        let area = Rect::new(40, 50, 24, 16);
        preview.show(area, vec![0xFF; 24 * 16 * 4]);
        wait_for("the window to show", visible);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut affinity = 0;
        // SAFETY: plain queries on the test's window.
        let style = unsafe {
            GetWindowRect(hwnd, &mut rect);
            GetWindowDisplayAffinity(hwnd, &mut affinity);
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32
        };
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (40, 50, 64, 66)
        );
        if std::env::var_os("JIFFSHOT_HUD_CAPTURABLE").is_none() {
            assert_ne!(affinity, 0, "the preview must stay out of the recording");
        }
        assert_ne!(
            style & WS_EX_TRANSPARENT,
            0,
            "clicks go through the preview"
        );
        assert_ne!(style & WS_EX_NOACTIVATE, 0);
        preview.hide();
        wait_for("the window to hide", || !visible());
        drop(preview);
        // SAFETY: a query on a handle that is gone, which it tolerates.
        assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
    }
}
