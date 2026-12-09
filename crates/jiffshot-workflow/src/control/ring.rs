//! A rolling buffer: the last N seconds of a screen area, kept in memory at
//! a low frame rate and written to MP4 on demand (`ring save`), so a failed
//! step can be diagnosed without rerunning it. It runs beside, not instead
//! of, a regular recording.

use super::{internal, invalid, not_found};
use jiffshot_capture::media::{VideoSpec, Writer};
use jiffshot_capture::{screen, Frame, Rect};
use jiffshot_control::{Error, ErrorCode};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const HNS_PER_SECOND: i64 = 10_000_000;

struct Shot {
    at: Instant,
    /// PNG bytes, shared between identical consecutive frames.
    png: Arc<Vec<u8>>,
}

struct Ring {
    rect: Rect,
    width: u32,
    height: u32,
    fps: u32,
    seconds: u32,
    started: Instant,
    shots: Arc<Mutex<VecDeque<Shot>>>,
    error: Arc<Mutex<Option<String>>>,
    stop: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

static RING: Mutex<Option<Ring>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn scaled(frame: Frame, width: u32, height: u32) -> Option<Frame> {
    if frame.width == width && frame.height == height {
        Some(frame)
    } else {
        frame.resized_nearest(width, height)
    }
}

struct CaptureConfig {
    rect: Rect,
    width: u32,
    height: u32,
    keep: Duration,
    period: Duration,
}

fn capture_loop(
    cfg: CaptureConfig,
    shots: Arc<Mutex<VecDeque<Shot>>>,
    error: Arc<Mutex<Option<String>>>,
    halt: Arc<(Mutex<bool>, Condvar)>,
) {
    let mut last: Option<(Vec<u8>, Arc<Vec<u8>>)> = None;
    loop {
        if *lock(&halt.0) {
            break;
        }
        let tick = Instant::now();
        match screen::grab(cfg.rect).map(|f| scaled(f, cfg.width, cfg.height)) {
            Ok(Some(frame)) => {
                let png = match &last {
                    Some((pixels, png)) if *pixels == frame.pixels => Some(png.clone()),
                    _ => match frame.encode_png_vec() {
                        Ok(bytes) => {
                            let png = Arc::new(bytes);
                            last = Some((frame.pixels, png.clone()));
                            Some(png)
                        }
                        Err(err) => {
                            *lock(&error) = Some(err.to_string());
                            None
                        }
                    },
                };
                if let Some(png) = png {
                    *lock(&error) = None;
                    let mut buf = lock(&shots);
                    buf.push_back(Shot { at: tick, png });
                    while buf
                        .front()
                        .is_some_and(|f| tick.duration_since(f.at) > cfg.keep)
                    {
                        buf.pop_front();
                    }
                }
            }
            Ok(None) => *lock(&error) = Some("the frame could not be scaled".into()),
            Err(err) => *lock(&error) = Some(err.to_string()),
        }
        if let Some(rest) = cfg.period.checked_sub(tick.elapsed()) {
            let guard = lock(&halt.0);
            if *guard {
                break;
            }
            let _ = halt.1.wait_timeout(guard, rest);
        }
    }
}

pub fn start(rect: Rect, seconds: u32, fps: u32, scale: f64) -> Result<Value, Error> {
    let mut slot = lock(&RING);
    if slot.is_some() {
        return Err(Error::new(
            ErrorCode::Conflict,
            "a rolling buffer is already running; ring stop first",
        ));
    }
    // H.264 requires even frame dimensions.
    let width = (((rect.width as f64 * scale) as u32).max(16)) & !1;
    let height = (((rect.height as f64 * scale) as u32).max(16)) & !1;
    let shots = Arc::new(Mutex::new(VecDeque::new()));
    let error = Arc::new(Mutex::new(None));
    let stop = Arc::new((Mutex::new(false), Condvar::new()));
    let (s, e, halt) = (shots.clone(), error.clone(), stop.clone());
    let cfg = CaptureConfig {
        rect,
        width,
        height,
        keep: Duration::from_secs(seconds as u64),
        period: Duration::from_secs_f64(1.0 / fps as f64),
    };
    let thread = std::thread::Builder::new()
        .name("jiffshot-ring".into())
        .spawn(move || capture_loop(cfg, s, e, halt))
        .map_err(internal)?;
    *slot = Some(Ring {
        rect,
        width,
        height,
        fps,
        seconds,
        started: Instant::now(),
        shots,
        error,
        stop,
        thread: Some(thread),
    });
    Ok(
        json!({ "running": true, "rect": rect, "width": width, "height": height, "fps": fps, "seconds": seconds }),
    )
}

pub fn status() -> Value {
    match lock(&RING).as_ref() {
        None => json!({ "running": false }),
        Some(r) => {
            let shots = lock(&r.shots);
            let buffered = match (shots.front(), shots.back()) {
                (Some(a), Some(b)) => b.at.duration_since(a.at).as_secs_f64(),
                _ => 0.0,
            };
            let mut seen = std::collections::HashSet::with_capacity(shots.len());
            let bytes: usize = shots
                .iter()
                .filter(|s| seen.insert(Arc::as_ptr(&s.png)))
                .map(|s| s.png.len())
                .sum();
            json!({
                "running": true,
                "rect": r.rect,
                "width": r.width,
                "height": r.height,
                "fps": r.fps,
                "seconds": r.seconds,
                "frames": shots.len(),
                "buffered_seconds": buffered,
                "memory_bytes": bytes,
                "uptime_seconds": r.started.elapsed().as_secs(),
                "error": *lock(&r.error),
            })
        }
    }
}

/// Writes the buffer (or its last `seconds`) to `out`.
pub fn save(out: &Path, seconds: Option<u32>, force: bool) -> Result<Value, Error> {
    if out.exists() && !force {
        return Err(invalid(format!(
            "{} already exists (pass force to replace it)",
            out.display()
        )));
    }
    let (shots, width, height, fps) = {
        let slot = lock(&RING);
        let r = slot
            .as_ref()
            .ok_or_else(|| not_found("no rolling buffer is running; ring start first"))?;
        let shots = lock(&r.shots);
        let newest = shots.back().map(|s| s.at);
        let kept: Vec<(Instant, Arc<Vec<u8>>)> = shots
            .iter()
            .filter(|s| match (seconds, newest) {
                (Some(n), Some(end)) => end.duration_since(s.at) <= Duration::from_secs(n as u64),
                _ => true,
            })
            .map(|s| (s.at, s.png.clone()))
            .collect();
        (kept, r.width, r.height, r.fps)
    };
    if shots.is_empty() {
        return Err(not_found("the rolling buffer holds no frames yet"));
    }
    // Write to a sibling temporary `.mp4` (Media Foundation infers the container
    // from the extension) and replace `out` only after `finish()` succeeds, so
    // an interrupted save never corrupts or deletes an existing file.
    static SAVE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SAVE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("ring");
    let tmp = out.with_file_name(format!(".{stem}.{}.{seq}.tmp.mp4", std::process::id()));
    struct TempCleanup(std::path::PathBuf, bool);
    impl Drop for TempCleanup {
        fn drop(&mut self) {
            if self.1 {
                let _ = std::fs::remove_file(&self.0);
            }
        }
    }
    let mut cleanup = TempCleanup(tmp.clone(), true);
    let spec = VideoSpec::for_size(width, height, fps);
    let frame_time = HNS_PER_SECOND / fps as i64;
    let mut writer = Writer::create(&tmp, spec, None)
        .map_err(|e| internal(format!("cannot create {}: {e}", out.display())))?;
    let start = shots[0].0;
    let mut written = 0i64;
    let mut frame: Option<Frame> = None;
    let mut last_png: Option<&Arc<Vec<u8>>> = None;
    for (i, (at, png)) in shots.iter().enumerate() {
        if !last_png.is_some_and(|prev| Arc::ptr_eq(prev, png)) {
            frame = Some(
                Frame::decode_png(std::io::Cursor::new(png.as_slice()))
                    .map_err(|e| internal(format!("buffered frame {i}: {e}")))?,
            );
            last_png = Some(png);
        }
        let Some(f) = &frame else { continue };
        // Real capture times, on the output frame grid.
        let due = (at.duration_since(start).as_secs_f64() * fps as f64).round() as i64;
        let until = if i + 1 < shots.len() {
            (shots[i + 1].0.duration_since(start).as_secs_f64() * fps as f64).round() as i64
        } else {
            due + 1
        };
        while written < until.max(due + 1) {
            writer
                .write_frame(&f.pixels, written * frame_time, frame_time)
                .map_err(|e| internal(format!("writing {}: {e}", out.display())))?;
            written += 1;
        }
    }
    // Software H.264 MFT on Windows can reject a 1-frame stream on Finalize;
    // duplicate the final frame once when only a single frame was buffered.
    if written == 1 {
        if let Some(f) = &frame {
            writer
                .write_frame(&f.pixels, written * frame_time, frame_time)
                .map_err(|e| internal(format!("writing {}: {e}", out.display())))?;
            written += 1;
        }
    }
    writer
        .finish()
        .map_err(|e| internal(format!("finishing {}: {e}", out.display())))?;
    if out.exists() {
        std::fs::remove_file(out)
            .map_err(|e| invalid(format!("cannot replace {}: {e}", out.display())))?;
    }
    std::fs::rename(&tmp, out)
        .map_err(|e| internal(format!("cannot move video to {}: {e}", out.display())))?;
    cleanup.1 = false;
    Ok(json!({
        "path": out,
        "frames": written,
        "duration": written as f64 / fps as f64,
        "width": spec.width,
        "height": spec.height,
        "fps": fps,
    }))
}

pub fn stop() -> Result<Value, Error> {
    let mut ring = lock(&RING)
        .take()
        .ok_or_else(|| not_found("no rolling buffer is running"))?;
    *lock(&ring.stop.0) = true;
    ring.stop.1.notify_all();
    if let Some(t) = ring.thread.take() {
        let _ = t.join();
    }
    Ok(json!({ "running": false }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_force_preserves_existing_file_when_no_ring_is_running() {
        let path =
            std::env::temp_dir().join(format!("jiffshot-ring-force-{}.mp4", std::process::id()));
        std::fs::write(&path, b"keep-me").unwrap();
        let err = save(&path, None, true).unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        assert_eq!(std::fs::read(&path).unwrap(), b"keep-me");
        let _ = std::fs::remove_file(&path);
    }
}
