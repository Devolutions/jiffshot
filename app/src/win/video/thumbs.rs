//! Small frames along the video, decoded in the background, for the
//! picture that follows the pointer over the timeline.

use super::frames::{Frames, PREVIEWING};
use super::timeline::{source_time, Span};
use super::{hns, VideoFrame};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Thumbnails per second of video, within [`MIN_COUNT`]..=[`MAX_COUNT`].
const PER_SECOND: f64 = 2.0;
const MIN_COUNT: usize = 16;
const MAX_COUNT: usize = 120;
/// Decoded first, spread over the whole video, before the rest in order.
const FIRST_PASS: usize = 16;
/// The largest thumbnail, in pixels.
const MAX_WIDTH: u32 = 192;
const MAX_HEIGHT: u32 = 120;

/// An opaque RGBA picture.
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct Strip {
    path: PathBuf,
    /// The frame size the editor's own reader reports.
    size: (u32, u32),
    /// The source duration, in media ticks.
    duration: i64,
    /// Bumped to stop the decoding thread; a thread decodes only while the
    /// generation it was started with is current.
    generation: AtomicU64,
    /// A decoding thread is running.
    running: AtomicBool,
    /// The video was closed: decoding never starts again.
    closed: AtomicBool,
    /// The edited timeline, to map hovered times to the source.
    spans: Mutex<Vec<Span>>,
    /// Evenly spaced over the source; filled in as they are decoded.
    slots: Mutex<Vec<Option<Arc<Thumbnail>>>>,
}

/// The open video's thumbnails, read from the UI thread.
static CURRENT: Mutex<Option<Arc<Strip>>> = Mutex::new(None);

/// Owns the open video's thumbnails; dropping it stops decoding them.
pub(super) struct Thumbnails(Arc<Strip>);

impl Thumbnails {
    pub fn start(path: &Path, size: (u32, u32), duration: i64) -> Self {
        let count = ((super::seconds(duration) * PER_SECOND).ceil() as usize)
            .clamp(MIN_COUNT, MAX_COUNT);
        let strip = Arc::new(Strip {
            path: path.to_path_buf(),
            size,
            duration,
            generation: AtomicU64::new(0),
            running: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            spans: Mutex::new(vec![Span {
                start: 0,
                end: duration,
            }]),
            slots: Mutex::new(vec![None; count]),
        });
        *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(strip.clone());
        resume(&strip);
        Self(strip)
    }

    pub fn set_spans(&self, spans: &[Span]) {
        *self.0.spans.lock().unwrap_or_else(|e| e.into_inner()) = spans.to_vec();
    }

    /// Stops decoding (and closes its reader) while the editor is hidden;
    /// the thumbnails decoded so far stay, and the rest resume on the next
    /// hover.
    pub fn release(&self) {
        stop(&self.0);
    }
}

impl Drop for Thumbnails {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::Release);
        stop(&self.0);
        let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        if current.as_ref().is_some_and(|strip| Arc::ptr_eq(strip, &self.0)) {
            *current = None;
        }
    }
}

fn stop(strip: &Strip) {
    strip.generation.fetch_add(1, Ordering::AcqRel);
    strip.running.store(false, Ordering::Release);
}

/// Starts decoding the missing thumbnails, unless that is under way, done,
/// or the video was closed.
fn resume(strip: &Arc<Strip>) {
    let missing = strip
        .slots
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(Option::is_none);
    if !missing
        || strip.closed.load(Ordering::Acquire)
        || strip.running.swap(true, Ordering::AcqRel)
    {
        return;
    }
    let generation = strip.generation.fetch_add(1, Ordering::AcqRel) + 1;
    let worker = strip.clone();
    // Without thumbnails the timeline still works; a failure only means no
    // picture follows the pointer.
    let spawned = std::thread::Builder::new()
        .name("video-thumbnails".into())
        .spawn(move || {
            let _ = decode_all(&worker, generation);
            if worker.generation.load(Ordering::Acquire) == generation {
                worker.running.store(false, Ordering::Release);
            }
        });
    if spawned.is_err() {
        strip.running.store(false, Ordering::Release);
    }
}

/// The thumbnail nearest `edited` seconds into the open video, if any has
/// been decoded yet.
pub fn hover_thumbnail(edited: f64) -> Option<Arc<Thumbnail>> {
    let strip = CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    resume(&strip);
    let source = {
        let spans = strip.spans.lock().unwrap_or_else(|e| e.into_inner());
        source_time(&spans, hns(edited))
    };
    let slots = strip.slots.lock().unwrap_or_else(|e| e.into_inner());
    let index = slot_index(source, slots.len(), strip.duration)?;
    nearest(&slots, index).cloned()
}

fn slot_time(index: usize, count: usize, duration: i64) -> i64 {
    ((index as f64 + 0.5) * duration as f64 / count as f64) as i64
}

fn slot_index(source: i64, count: usize, duration: i64) -> Option<usize> {
    if count == 0 || duration <= 0 {
        return None;
    }
    let index = (source as f64 / duration as f64 * count as f64).floor();
    Some((index.max(0.0) as usize).min(count - 1))
}

/// The filled slot closest to `index`.
fn nearest<T>(slots: &[Option<T>], index: usize) -> Option<&T> {
    (0..slots.len()).find_map(|distance| {
        let before = index.checked_sub(distance).and_then(|i| slots.get(i)?.as_ref());
        before.or_else(|| slots.get(index + distance)?.as_ref())
    })
}

/// The order slots are decoded in: a few spread evenly over the video first
/// (so the whole timeline soon has pictures), then the rest from the start,
/// which decodes on from one to the next without seeking.
fn order(count: usize) -> Vec<usize> {
    let first = FIRST_PASS.min(count);
    let spread: Vec<usize> = (0..first).map(|i| i * count / first).collect();
    let rest = (0..count).filter(|i| !spread.contains(i));
    spread.iter().copied().chain(rest).collect()
}

fn decode_all(strip: &Strip, generation: u64) -> Result<(), String> {
    let mut frames = Frames::open(&strip.path, strip.size)?;
    let count = strip.slots.lock().unwrap_or_else(|e| e.into_inner()).len();
    let running = || strip.generation.load(Ordering::Acquire) == generation;
    for index in order(count) {
        if strip.slots.lock().unwrap_or_else(|e| e.into_inner())[index].is_some() {
            continue;
        }
        // The playhead preview comes first.
        while running() && PREVIEWING.load(Ordering::Acquire) > 0 {
            std::thread::sleep(Duration::from_millis(15));
        }
        if !running() {
            break;
        }
        let time = slot_time(index, count, strip.duration);
        // A frame that fails to decode leaves a gap: its neighbours stand in.
        if let Ok(Some(frame)) = frames.frame_at(time, &running, &mut |_| {}) {
            let thumbnail = Arc::new(shrink(&frame));
            strip.slots.lock().unwrap_or_else(|e| e.into_inner())[index] = Some(thumbnail);
        }
    }
    Ok(())
}

/// `frame` scaled down to fit [`MAX_WIDTH`] by [`MAX_HEIGHT`], averaging the
/// pixels each thumbnail pixel covers.
fn shrink(frame: &VideoFrame) -> Thumbnail {
    let (width, height) = (frame.width.max(1) as usize, frame.height.max(1) as usize);
    let scale = (f64::from(MAX_WIDTH) / width as f64)
        .min(f64::from(MAX_HEIGHT) / height as f64)
        .min(1.0);
    let tw = ((width as f64 * scale).round() as usize).max(1);
    let th = ((height as f64 * scale).round() as usize).max(1);
    let mut rgba = vec![255u8; tw * th * 4];
    if frame.bgra.len() < width * height * 4 {
        return Thumbnail {
            width: tw as u32,
            height: th as u32,
            rgba,
        };
    }
    for ty in 0..th {
        let (y0, y1) = (ty * height / th, ((ty + 1) * height / th).max(ty * height / th + 1));
        for tx in 0..tw {
            let (x0, x1) = (tx * width / tw, ((tx + 1) * width / tw).max(tx * width / tw + 1));
            let mut sum = [0u32; 3];
            for y in y0..y1 {
                let row = &frame.bgra[(y * width + x0) * 4..(y * width + x1) * 4];
                for pixel in row.as_chunks::<4>().0 {
                    sum[0] += u32::from(pixel[2]);
                    sum[1] += u32::from(pixel[1]);
                    sum[2] += u32::from(pixel[0]);
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let out = &mut rgba[(ty * tw + tx) * 4..][..3];
            for (channel, total) in out.iter_mut().zip(sum) {
                *channel = (total / n) as u8;
            }
        }
    }
    Thumbnail {
        width: tw as u32,
        height: th as u32,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_order_covers_the_video_first_then_every_slot_once() {
        for count in [MIN_COUNT, 17, 60, MAX_COUNT] {
            let order = order(count);
            let mut sorted = order.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, (0..count).collect::<Vec<_>>(), "{count}");
            let first = &order[..FIRST_PASS];
            assert_eq!(first[0], 0);
            assert!(
                first.windows(2).all(|pair| pair[1] - pair[0] <= count / FIRST_PASS + 1),
                "the first pass spreads over the video: {first:?}"
            );
        }
    }

    #[test]
    fn hovering_finds_the_nearest_decoded_slot() {
        let slots = [None, Some(1), None, None, Some(4), None];
        assert_eq!(nearest(&slots, 0), Some(&1));
        assert_eq!(nearest(&slots, 2), Some(&1));
        assert_eq!(nearest(&slots, 3), Some(&4));
        assert_eq!(nearest(&slots, 5), Some(&4));
        assert_eq!(nearest::<u8>(&[None, None], 1), None);
        assert_eq!(slot_index(0, 10, 100), Some(0));
        assert_eq!(slot_index(55, 10, 100), Some(5));
        assert_eq!(slot_index(100, 10, 100), Some(9));
        assert_eq!(slot_index(5, 0, 100), None);
        assert_eq!(slot_time(5, 10, 100), 55);
    }

    #[test]
    fn shrinking_keeps_the_aspect_ratio_and_averages_colors() {
        let (width, height) = (400u32, 200u32);
        let mut bgra = Vec::new();
        for _ in 0..height {
            for x in 0..width {
                // Blue on the left half, red on the right.
                bgra.extend_from_slice(if x < width / 2 { &[255, 0, 0, 0] } else { &[0, 0, 255, 0] });
            }
        }
        let thumbnail = shrink(&VideoFrame {
            time: 0,
            width,
            height,
            bgra,
        });
        assert_eq!((thumbnail.width, thumbnail.height), (192, 96));
        assert_eq!(&thumbnail.rgba[..4], &[0, 0, 255, 255]);
        let last = thumbnail.rgba.len() - 4;
        assert_eq!(&thumbnail.rgba[last..], &[255, 0, 0, 255]);
    }
}
