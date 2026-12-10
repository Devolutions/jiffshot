//! Finding things on screen for the control server: top-level windows (and
//! bringing one to the front), text by OCR, and controls by UI Automation.

use super::matching::{contains_ascii_icase, normalize};
use jiffshot_capture::{ocr, targets, Rect};
use serde::Serialize;
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_OWNER, SW_RESTORE,
    WS_EX_TOOLWINDOW,
};

#[derive(Clone, Debug, Serialize)]
pub struct Window {
    /// The window handle, as a number.
    pub hwnd: isize,
    pub title: String,
    pub class: String,
    pub pid: u32,
    /// Executable file name, e.g. `notepad.exe`.
    pub process: String,
    /// On-screen bounds (without the invisible resize border).
    pub rect: Rect,
    pub minimized: bool,
    pub foreground: bool,
    /// The window that owns this one (a dialog's parent), if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<isize>,
    /// Whether it blocks its owner: an owned window whose owner is disabled.
    pub modal: bool,
    /// False while a modal window of its own blocks it.
    pub enabled: bool,
}

/// What to look for among top-level windows.
#[derive(Default, Clone)]
pub struct Query {
    pub hwnd: Option<isize>,
    /// Substring of the title, any case.
    pub title: Option<String>,
    /// The whole title must match (any case).
    pub title_exact: bool,
    /// Executable name, any case, `.exe` optional.
    pub process: Option<String>,
    pub class: Option<String>,
    /// Windows to leave out (those already there before an action).
    pub exclude: Vec<isize>,
    /// Untitled, tool and our own windows too.
    pub all: bool,
}

impl Query {
    pub fn is_empty(&self) -> bool {
        self.hwnd.is_none()
            && self.title.is_none()
            && self.process.is_none()
            && self.class.is_none()
    }

    #[cfg(test)]
    fn matches(&self, w: &Window) -> bool {
        CompiledQuery::new(self).matches_window(w)
    }
}

struct CompiledQuery<'a> {
    query: &'a Query,
    title_needle: Option<String>,
    process_needle: Option<String>,
}

impl<'a> CompiledQuery<'a> {
    fn new(query: &'a Query) -> Self {
        let title_needle = query.title.as_deref().map(|t| {
            if query.title_exact {
                normalize(t)
            } else {
                t.to_lowercase()
            }
        });
        let process_needle = query.process.as_deref().map(str::to_ascii_lowercase);
        Self {
            query,
            title_needle,
            process_needle,
        }
    }

    fn matches_title(&self, title: &str) -> bool {
        let Some(needle) = &self.title_needle else {
            return true;
        };
        if self.query.title_exact {
            normalize(title) == *needle
        } else if needle.is_ascii() && title.is_ascii() {
            contains_ascii_icase(title, needle)
        } else {
            title.to_lowercase().contains(needle.as_str())
        }
    }

    fn matches_class(&self, class: &str) -> bool {
        self.query
            .class
            .as_deref()
            .is_none_or(|c| class.eq_ignore_ascii_case(c))
    }

    fn matches_process(&self, process: &str) -> bool {
        let Some(needle) = &self.process_needle else {
            return true;
        };
        process.eq_ignore_ascii_case(needle)
            || (process.len() >= 4
                && process.is_char_boundary(process.len() - 4)
                && process[process.len() - 4..].eq_ignore_ascii_case(".exe")
                && process[..process.len() - 4].eq_ignore_ascii_case(needle))
    }

    #[cfg(test)]
    fn matches_window(&self, w: &Window) -> bool {
        self.query.hwnd.is_none_or(|h| h == w.hwnd)
            && !self.query.exclude.contains(&w.hwnd)
            && self.matches_title(&w.title)
            && self.matches_process(&w.process)
            && self.matches_class(&w.class)
    }
}

pub fn bounds(hwnd: HWND) -> Rect {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: out-parameters of the right size.
    unsafe {
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut r as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        ) != 0
        {
            GetWindowRect(hwnd, &mut r);
        }
    }
    Rect::from_ltrb(r.left, r.top, r.right, r.bottom)
}

fn is_visible_uncloaked(hwnd: HWND) -> bool {
    // SAFETY: plain reads of a window that may since have closed.
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return false;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut _,
            4,
        );
        cloaked == 0
    }
}

fn read_title(hwnd: HWND) -> String {
    let mut title = [0u16; 512];
    // SAFETY: buffer with its size.
    let len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
    String::from_utf16_lossy(&title[..len.max(0) as usize])
}

fn read_class(hwnd: HWND) -> String {
    let mut class = [0u16; 256];
    // SAFETY: buffer with its size.
    let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    String::from_utf16_lossy(&class[..len.max(0) as usize])
}

fn finish_describe(
    hwnd: HWND,
    foreground: HWND,
    pid: u32,
    title: String,
    class: String,
    process: String,
    rect: Rect,
) -> Window {
    // SAFETY: plain reads on a window handle.
    let (minimized, owner, enabled) = unsafe {
        (
            IsIconic(hwnd) != 0,
            GetWindow(hwnd, GW_OWNER),
            IsWindowEnabled(hwnd) != 0,
        )
    };
    let owner = (!owner.is_null()).then_some(owner);
    // SAFETY: plain read of a window that may since have closed.
    let modal = owner.is_some_and(|o| unsafe { IsWindowEnabled(o) } == 0);
    Window {
        hwnd: hwnd as isize,
        title,
        class,
        pid,
        process,
        rect,
        minimized,
        foreground: hwnd == foreground,
        owner: owner.map(|o| o as isize),
        modal,
        enabled,
    }
}

/// Describes one visible, uncloaked top-level window without enumerating
/// the desktop.
pub fn window(hwnd: isize) -> Option<Window> {
    let h = hwnd as HWND;
    // SAFETY: plain Win32 calls on a window handle.
    if unsafe { IsWindow(h) } == 0 || !is_visible_uncloaked(h) {
        return None;
    }
    let mut pid = 0;
    // SAFETY: plain Win32 calls.
    let foreground = unsafe {
        GetWindowThreadProcessId(h, &mut pid);
        GetForegroundWindow()
    };
    Some(finish_describe(
        h,
        foreground,
        pid,
        read_title(h),
        read_class(h),
        targets::process_name(pid).unwrap_or_default(),
        bounds(h),
    ))
}

/// Visible top-level popup windows of `pid` (untitled or owned by `owner`),
/// without querying process names, class names or DWM bounds.
pub fn popup_windows(pid: u32, owner: isize) -> Vec<isize> {
    struct State {
        pid: u32,
        owner: HWND,
        out: Vec<isize>,
    }
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let state = &mut *(data as *mut State);
        if hwnd == state.owner {
            return 1;
        }
        let mut wpid = 0;
        GetWindowThreadProcessId(hwnd, &mut wpid);
        if wpid != state.pid || !is_visible_uncloaked(hwnd) {
            return 1;
        }
        let owned = GetWindow(hwnd, GW_OWNER) == state.owner;
        if owned || GetWindowTextLengthW(hwnd) == 0 || read_title(hwnd).trim().is_empty() {
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd, &mut r) != 0 && r.right > r.left && r.bottom > r.top {
                state.out.push(hwnd as isize);
            }
        }
        1
    }
    let mut state = State {
        pid,
        owner: owner as HWND,
        out: Vec::new(),
    };
    // SAFETY: `state` outlives `EnumWindows`.
    unsafe { EnumWindows(Some(each), &mut state as *mut _ as LPARAM) };
    state.out
}

/// Visible top-level windows matching `query`, front to back.
pub fn windows(query: &Query) -> Vec<Window> {
    let compiled = CompiledQuery::new(query);
    // Single-HWND fast path: avoid enumerating the whole desktop.
    if let Some(h) = query.hwnd {
        if query.exclude.contains(&h) {
            return Vec::new();
        }
        return window(h)
            .filter(|w| {
                compiled.matches_title(&w.title)
                    && compiled.matches_class(&w.class)
                    && compiled.matches_process(&w.process)
            })
            .into_iter()
            .collect();
    }
    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> BOOL {
        (*(list as *mut Vec<HWND>)).push(hwnd);
        1
    }
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into `handles`, which outlives the call.
    unsafe { EnumWindows(Some(each), &mut handles as *mut _ as LPARAM) };
    // SAFETY: plain calls.
    let (own, foreground) = unsafe { (GetCurrentProcessId(), GetForegroundWindow()) };
    let mut out = Vec::new();
    for hwnd in handles {
        let hwnd_id = hwnd as isize;
        if query.exclude.contains(&hwnd_id) || !is_visible_uncloaked(hwnd) {
            continue;
        }
        let mut pid = 0;
        // SAFETY: out-parameter.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if !query.all {
            if pid == own {
                continue;
            }
            // SAFETY: plain read.
            let tool = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOOLWINDOW != 0;
            if tool {
                continue;
            }
            // Skip untitled windows without allocating a title String.
            // SAFETY: plain read.
            if unsafe { GetWindowTextLengthW(hwnd) } == 0 {
                continue;
            }
        }
        let title = read_title(hwnd);
        if (!query.all && title.is_empty()) || !compiled.matches_title(&title) {
            continue;
        }
        let class = read_class(hwnd);
        if !compiled.matches_class(&class) {
            continue;
        }
        let rect = bounds(hwnd);
        if !query.all && (rect.width <= 0 || rect.height <= 0) {
            continue;
        }
        let process = targets::process_name(pid).unwrap_or_default();
        if !compiled.matches_process(&process) {
            continue;
        }
        out.push(finish_describe(
            hwnd, foreground, pid, title, class, process, rect,
        ));
    }
    out
}

pub fn alive(hwnd: isize) -> bool {
    // SAFETY: plain call.
    unsafe { IsWindow(hwnd as HWND) != 0 }
}

/// Restores and brings `hwnd` to the front, then gives it a moment to
/// paint. Returns whether it is the foreground window.
pub fn activate(hwnd: isize) -> bool {
    let hwnd = hwnd as HWND;
    // SAFETY: plain calls on a window handle (harmless if it has closed).
    unsafe {
        if GetForegroundWindow() == hwnd && IsIconic(hwnd) == 0 {
            return true;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        super::input::nudge();
        SetForegroundWindow(hwnd);
        BringWindowToTop(hwnd);
    }
    let started = Instant::now();
    // SAFETY: plain call.
    while unsafe { GetForegroundWindow() } != hwnd
        && started.elapsed() < Duration::from_millis(1500)
    {
        std::thread::sleep(Duration::from_millis(25));
        // SAFETY: as above.
        unsafe { SetForegroundWindow(hwnd) };
    }
    // Restore animations and the first repaint.
    std::thread::sleep(Duration::from_millis(250));
    // SAFETY: plain call.
    unsafe { GetForegroundWindow() == hwnd }
}

#[derive(Clone, Debug, Serialize)]
pub struct Text {
    pub text: String,
    /// Screen rectangle.
    pub rect: Rect,
    /// Its center, where a click goes.
    pub center: (i32, i32),
}

fn text(text: String, rect: Rect) -> Text {
    Text {
        center: (rect.x + rect.width / 2, rect.y + rect.height / 2),
        text,
        rect,
    }
}

/// Lines of text in a captured `frame` whose top-left is at `(x, y)` on
/// screen. `enhance` cleans up contrast and polarity first (see [`enhanced`]).
pub fn recognize(
    frame: &jiffshot_capture::Frame,
    x: i32,
    y: i32,
    enhance: bool,
) -> Result<Vec<ocr::Line>, String> {
    let mut lines = if enhance {
        let pixels = enhanced(frame.width, frame.height, &frame.pixels);
        ocr::recognize(frame.width, frame.height, &pixels)?
    } else {
        ocr::recognize(frame.width, frame.height, &frame.pixels)?
    };
    let shift = |r: &mut Rect| {
        r.x += x;
        r.y += y;
    };
    for line in &mut lines {
        shift(&mut line.rect);
        line.words.iter_mut().for_each(|w| shift(&mut w.rect));
    }
    Ok(lines)
}

/// Builds a 256-entry contrast-stretching lookup table using 0.2% / 99.8%
/// percentiles so sparse text never collapses into solid background noise.
fn contrast_lut(histogram: &[usize; 256], count: usize, invert: bool) -> [u8; 256] {
    let margin = count / 500;
    let find_level = |target: usize, fallback: i32| {
        let mut seen = 0usize;
        (0..256)
            .find(|&i| {
                seen += histogram[i];
                seen > target
            })
            .map_or(fallback, |i| i as i32)
    };
    let lo = find_level(margin, 0);
    let hi = find_level(count.saturating_sub(margin + 1), 255);
    let (lo, hi) = if hi - lo >= 32 { (lo, hi) } else { (0, 255) };
    let span = hi - lo;
    let mut lut = [0u8; 256];
    for (g, slot) in lut.iter_mut().enumerate() {
        let v = ((g as i32 - lo) * 255 / span).clamp(0, 255) as u8;
        *slot = if invert { 255 - v } else { v };
    }
    lut
}

/// A copy of a BGRA image cleaned up for recognition: gray, dark text on a
/// light background (light-on-dark themes are inverted), and gently contrast
/// stretched. Scaling and tiling are owned by `ocr::recognize`.
pub fn enhanced(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    let n = (width as usize).saturating_mul(height as usize);
    let mut gray = Vec::with_capacity(n);
    let mut histogram = [0usize; 256];
    let mut sum = 0u64;
    for p in bgra.as_chunks::<4>().0.iter().take(n) {
        let g = ((p[2] as u32 * 299 + p[1] as u32 * 587 + p[0] as u32 * 114) / 1000) as u8;
        gray.push(g);
        histogram[g as usize] += 1;
        sum += g as u64;
    }
    let invert = sum / (gray.len().max(1) as u64) < 128;
    let lut = contrast_lut(&histogram, gray.len(), invert);
    let mut out = vec![0u8; n * 4];
    for (&g, dst) in gray.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
        let v = lut[g as usize];
        *dst = [v, v, v, 255];
    }
    out
}

/// Matches as reported to clients.
pub fn texts(found: Vec<(String, Rect)>) -> Vec<Text> {
    found.into_iter().map(|(t, r)| text(t, r)).collect()
}

pub fn lines(lines: &[ocr::Line]) -> Vec<Text> {
    lines.iter().map(|l| text(l.text.clone(), l.rect)).collect()
}

/// Where `phrase` appears (any case and spacing): the smallest run of words
/// on a line that contains it, in reading order.
#[cfg(test)]
pub fn find_text(lines: &[ocr::Line], phrase: &str) -> Vec<Text> {
    ocr::find_text(lines, phrase)
        .into_iter()
        .map(|(content, rect)| text(content, rect))
        .collect()
}

fn automation() -> Result<IUIAutomation, String> {
    // SAFETY: COM is initialized on the calling (connection) thread.
    unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| format!("UI Automation is unavailable: {e}"))
}

/// UI Automation's "Click the Save button" for the control at `p`.
pub fn describe_click(p: (i32, i32), right: bool) -> String {
    crate::stepcap::describe_with(automation().ok().as_ref(), p, right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiffshot_capture::ocr::{Line, Word};

    fn line(words: &[(&str, i32)]) -> Line {
        let words: Vec<Word> = words
            .iter()
            .map(|&(t, x)| Word {
                rect: Rect::new(x, 10, 40, 12),
                text: t.into(),
            })
            .collect();
        let text = words
            .iter()
            .map(|w| w.text.clone())
            .collect::<Vec<_>>()
            .join(" ");
        let rect = Rect::from_ltrb(words[0].rect.x, 10, words.last().unwrap().rect.right(), 22);
        Line { rect, text, words }
    }

    #[test]
    fn text_is_found_as_the_smallest_run_of_words() {
        let lines = [
            line(&[("File", 0), ("Edit", 50), ("Save", 100), ("As", 150)]),
            line(&[("nothing", 0)]),
        ];
        let found = find_text(&lines, "save  as");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text, "Save As");
        assert_eq!(found[0].rect, Rect::from_ltrb(100, 10, 190, 22));
        assert_eq!(found[0].center, (145, 16));
        assert!(find_text(&lines, "print").is_empty());
        assert!(find_text(&lines, "").is_empty());
    }

    #[test]
    fn text_search_returns_each_occurrence_on_one_line() {
        let lines = [line(&[("Save", 0), ("As", 50), ("Save", 100), ("As", 150)])];
        let found = find_text(&lines, "save as");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].rect, Rect::from_ltrb(0, 10, 90, 22));
        assert_eq!(found[1].rect, Rect::from_ltrb(100, 10, 190, 22));
    }

    #[test]
    fn window_queries_match_title_process_and_class() {
        let w = Window {
            hwnd: 1,
            title: "Untitled - Notepad".into(),
            class: "Notepad".into(),
            pid: 1,
            process: "Notepad.exe".into(),
            rect: Rect::new(0, 0, 1, 1),
            minimized: false,
            foreground: false,
            owner: None,
            modal: false,
            enabled: true,
        };
        assert!(Query {
            title: Some("untitled - notepad".into()),
            title_exact: true,
            ..Query::default()
        }
        .matches(&w));
        assert!(!Query {
            title: Some("notepad".into()),
            title_exact: true,
            ..Query::default()
        }
        .matches(&w));
        assert!(!Query {
            title: Some("notepad".into()),
            exclude: vec![1],
            ..Query::default()
        }
        .matches(&w));
        assert!(Query {
            title: Some("notepad".into()),
            ..Query::default()
        }
        .matches(&w));
        assert!(Query {
            process: Some("notepad".into()),
            ..Query::default()
        }
        .matches(&w));
        assert!(Query {
            process: Some("NOTEPAD.EXE".into()),
            class: Some("notepad".into()),
            ..Query::default()
        }
        .matches(&w));
        assert!(!Query {
            process: Some("note".into()),
            ..Query::default()
        }
        .matches(&w));
        assert!(!Query {
            hwnd: Some(2),
            ..Query::default()
        }
        .matches(&w));
    }

    #[test]
    fn enhanced_inverts_dark_themes_and_preserves_sparse_text() {
        // 2x1 dark frame: dark background (20) with lighter text pixel (200).
        let bgra = [20, 20, 20, 255, 200, 200, 200, 255];
        let pixels = enhanced(2, 1, &bgra);
        // Dark theme is inverted: background becomes light (255), text dark (0).
        assert_eq!(&pixels[0..4], &[255, 255, 255, 255]);
        assert_eq!(&pixels[4..8], &[0, 0, 0, 255]);

        // Sparse-text white frame (1% dark text, 99% white) must not collapse span.
        let mut sparse = vec![255u8; 100 * 4];
        sparse[0..4].copy_from_slice(&[20, 20, 20, 255]);
        let out = enhanced(100, 1, &sparse);
        assert_eq!(out[0], 0);
        assert_eq!(out[4], 255);
    }
}
