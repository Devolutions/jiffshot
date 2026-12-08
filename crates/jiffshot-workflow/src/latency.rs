//! Capture-to-editor latency: the time from the selection being made (the
//! pointer released over the overlay) until the editor shows the capture.
//!
//! The capture log gets one line per capture that reaches the editor. Set
//! `JIFFSHOT_TRACE_LATENCY` to also log each step in between, with its
//! wall-clock time in Unix milliseconds for lining up with screen recordings.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static ORIGIN: Mutex<Option<Instant>> = Mutex::new(None);

/// Longer than any capture takes to reach the editor: an older start belongs
/// to a selection that never got there (a cancelled or failed capture).
const STALE_AFTER: Duration = Duration::from_secs(60);

fn traced() -> bool {
    static TRACED: OnceLock<bool> = OnceLock::new();
    *TRACED.get_or_init(|| std::env::var_os("JIFFSHOT_TRACE_LATENCY").is_some())
}

fn elapsed() -> Option<Duration> {
    let origin = *ORIGIN.lock().unwrap_or_else(|e| e.into_inner());
    origin
        .map(|origin| origin.elapsed())
        .filter(|elapsed| *elapsed < STALE_AFTER)
}

/// Starts timing a capture: the user has just made the selection.
pub fn start() {
    *ORIGIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

/// Logs `step` with the time since [`start`] when tracing is enabled.
pub fn mark(step: &str) {
    if !traced() {
        return;
    }
    if let Some(elapsed) = elapsed() {
        let unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        crate::log(&format!(
            "latency +{:.1} ms {step} @{unix}",
            elapsed.as_secs_f64() * 1000.0
        ));
    }
}

/// Logs the last step of a capture, always, and stops timing it.
pub fn end(step: &str) {
    mark(step);
    let elapsed = elapsed();
    *ORIGIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(elapsed) = elapsed {
        crate::log(&format!(
            "{step} {:.0} ms after the selection",
            elapsed.as_secs_f64() * 1000.0
        ));
    }
}
