//! Positioned frame decoding for previews: decodes forward without copying
//! the frames it passes over, and keeps going from where it stopped instead
//! of seeking when the next frame wanted is a little later.

use super::{Reader, VideoFrame, HNS_PER_SECOND};
use std::path::Path;
use std::sync::atomic::AtomicUsize;

/// Playhead previews being decoded; background decoding waits for them.
pub(super) static PREVIEWING: AtomicUsize = AtomicUsize::new(0);

/// How far ahead the next wanted frame may be for decoding on to it rather
/// than seeking back to a keyframe.
const FORWARD: i64 = HNS_PER_SECOND;

/// Offered each frame passed on the way to a wanted one, with a closure that
/// copies that frame out.
pub(super) type Progress<'a> = &'a mut dyn FnMut(&mut dyn FnMut() -> Option<VideoFrame>);

pub(super) struct Frames {
    reader: Reader,
    /// The time of the last decoded frame, when the reader is positioned
    /// right after it.
    at: Option<i64>,
    /// The reader reached the end of the stream after `at`.
    ended: bool,
    #[cfg(not(windows))]
    held: Option<VideoFrame>,
}

impl Frames {
    /// Opens `path` for display, matching the `size` the editor's own reader
    /// reports (a faster decoder is used when it agrees).
    pub fn open(path: &Path, size: (u32, u32)) -> Result<Self, String> {
        #[cfg(windows)]
        let reader = match Reader::open_fast(path) {
            Ok(fast) if (fast.width, fast.height) == size => fast,
            _ => Reader::open(path)?,
        };
        #[cfg(not(windows))]
        let reader = {
            let _ = size;
            Reader::open(path)?
        };
        Ok(Self {
            reader,
            at: None,
            ended: false,
            #[cfg(not(windows))]
            held: None,
        })
    }

    /// Half a frame, in media ticks.
    pub fn half(&self) -> i64 {
        (HNS_PER_SECOND as f64 / self.reader.fps.max(1.0) / 2.0) as i64
    }

    pub fn duration(&self) -> i64 {
        self.reader.duration
    }

    /// The frame showing at `time`, or `None` when `keep_going` turned
    /// false first. `progress` is offered each frame passed on the way; it
    /// may call the given closure to copy that frame out.
    pub fn frame_at(
        &mut self,
        time: i64,
        keep_going: &dyn Fn() -> bool,
        progress: Progress<'_>,
    ) -> Result<Option<VideoFrame>, String> {
        let result = self.decode_to(time, keep_going, progress);
        if result.is_err() {
            // Where the reader stopped is unknown: seek next time.
            self.at = None;
        }
        result
    }

    fn decode_to(
        &mut self,
        time: i64,
        keep_going: &dyn Fn() -> bool,
        progress: Progress<'_>,
    ) -> Result<Option<VideoFrame>, String> {
        let half = self.half();
        let ahead = self
            .at
            .is_some_and(|at| time > at + half && time - at <= FORWARD);
        if ahead && self.ended {
            // Nothing follows the last frame.
            return self.held();
        }
        if !ahead {
            self.at = None;
            self.ended = false;
            self.seek(time)?;
        }
        loop {
            if !keep_going() {
                // Still positioned after the last frame decoded.
                return Ok(None);
            }
            let Some(frame) = self.skip()? else {
                self.ended = true;
                break;
            };
            self.at = Some(frame);
            if frame + half >= time {
                break;
            }
            progress(&mut || self.held().ok().flatten());
        }
        self.held()
    }

    fn seek(&mut self, time: i64) -> Result<(), String> {
        #[cfg(not(windows))]
        {
            self.held = None;
        }
        self.reader.seek(time)
    }

    #[cfg(windows)]
    fn skip(&mut self) -> Result<Option<i64>, String> {
        self.reader.skip_video()
    }

    #[cfg(windows)]
    fn held(&self) -> Result<Option<VideoFrame>, String> {
        self.reader.held_video()
    }

    #[cfg(not(windows))]
    fn skip(&mut self) -> Result<Option<i64>, String> {
        let Some(frame) = self.reader.next_video()? else {
            return Ok(None);
        };
        let time = frame.time;
        self.held = Some(frame);
        Ok(Some(time))
    }

    #[cfg(not(windows))]
    fn held(&self) -> Result<Option<VideoFrame>, String> {
        Ok(self.held.clone())
    }
}
