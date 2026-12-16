//! Video in the editor: scrubbing and playback (frames shown on the
//! canvas), trimming, export to MP4 or animated GIF, and taking a frame
//! into the image editor. Decoding and encoding use Media Foundation or
//! AVFoundation through `jiffshot_capture::media`.

use crate::app::{self, App};
use crate::canvas::with_editor;
use jiffshot_capture::media::{
    AudioBlock, AudioCapture, AudioSpec, Reader, VideoFrame, VideoSpec, Writer, HNS_PER_SECOND,
};
use jiffshot_doc::{raster, Document, Pixmap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
#[path = "video/frames.rs"]
mod frames;
#[cfg(not(target_os = "linux"))]
mod frames;
#[cfg(target_os = "linux")]
#[path = "video/thumbs.rs"]
mod thumbs;
#[cfg(not(target_os = "linux"))]
mod thumbs;
#[cfg(target_os = "linux")]
#[path = "video/preview.rs"]
mod preview;
#[cfg(not(target_os = "linux"))]
mod preview;
#[cfg(target_os = "linux")]
#[path = "video/timeline.rs"]
mod timeline;
#[cfg(not(target_os = "linux"))]
mod timeline;
use preview::Preview;
pub use thumbs::{hover_thumbnail, Thumbnail};
use thumbs::Thumbnails;
use timeline::{Span, Timeline};

/// Rounded, so a time read back from [`seconds`] is the same tick (the
/// end of the video stays the end, not one tick before it).
fn hns(seconds: f64) -> i64 {
    (seconds * HNS_PER_SECOND as f64).round() as i64
}

fn seconds(hns: i64) -> f64 {
    hns as f64 / HNS_PER_SECOND as f64
}

/// A decoded frame as an opaque pixmap.
pub fn to_pixmap(frame: &VideoFrame) -> Option<Pixmap> {
    let mut rgba = Vec::with_capacity(frame.bgra.len());
    for p in frame.bgra.chunks_exact(4) {
        rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
    }
    Pixmap::from_vec(
        rgba,
        tiny_skia::IntSize::from_wh(frame.width, frame.height)?,
    )
}

struct Player {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

#[cfg(target_os = "macos")]
impl Player {
    fn request_shutdown(self) -> PlaybackShutdown {
        self.stop.store(true, Ordering::Release);
        PlaybackShutdown(self)
    }
}

#[cfg(target_os = "macos")]
pub(crate) struct PlaybackShutdown(Player);

#[cfg(target_os = "macos")]
impl PlaybackShutdown {
    pub(crate) fn join(self) -> Result<(), String> {
        self.0
            .thread
            .join()
            .map_err(|_| "the video playback thread panicked".to_owned())
    }
}

pub struct Session {
    path: PathBuf,
    reader: Reader,
    preview: Preview,
    position: f64,
    trim: (f64, f64),
    timeline: Timeline,
    saved_path: Option<PathBuf>,
    saving: bool,
    player: Option<Player>,
    /// The exact frame at `position`, once decoded.
    current: Option<Pixmap>,
    /// The preview is decoding the frame at `position`.
    requested: bool,
    /// Small frames along the video, for hovering over the timeline.
    thumbnails: Thumbnails,
    /// Playback volume as 0..=0xFFFF, read by the sound thread.
    volume: Arc<AtomicU32>,
}

impl Session {
    pub fn open(path: &Path) -> Result<Session, String> {
        let reader = Reader::open(path)?;
        let timeline = Timeline::new(reader.duration)?;
        let size = (reader.width, reader.height);
        let preview = Preview::new(path, size)?;
        let thumbnails = Thumbnails::start(path, size, reader.duration);
        Ok(Session {
            path: path.to_path_buf(),
            reader,
            preview,
            position: 0.0,
            trim: (0.0, 0.0),
            timeline,
            saved_path: None,
            saving: false,
            player: None,
            current: None,
            requested: false,
            thumbnails,
            volume: Arc::new(AtomicU32::new(0xFFFF)),
        })
    }

    pub fn duration(&self) -> f64 {
        seconds(self.timeline.duration())
    }

    pub fn is_dirty(&self) -> bool {
        self.timeline.is_dirty()
    }

    pub fn is_saving(&self) -> bool {
        self.saving
    }

    pub fn can_undo(&self) -> bool {
        self.timeline.can_undo() && !self.saving
    }

    pub fn can_redo(&self) -> bool {
        self.timeline.can_redo() && !self.saving
    }

    pub fn can_cut(&self) -> bool {
        let selected = hns((self.trim.1 - self.trim.0).abs());
        let frame = hns(1.0 / self.reader.fps.max(1.0));
        !self.saving && selected >= frame && self.timeline.duration() - selected >= frame
    }

    pub fn info(&self) -> String {
        format!(
            "{} × {} · {:.0} fps · {}",
            self.reader.width,
            self.reader.height,
            self.reader.fps,
            if self.reader.audio.is_some() {
                "with audio"
            } else {
                "no audio"
            }
        )
    }

    pub fn frame_at(&mut self, at: f64) -> Option<Pixmap> {
        self.preview.cancel();
        self.requested = false;
        let source = self.timeline.source_time(hns(at));
        let frame = self
            .reader
            .frame_at(source.min(self.reader.duration.saturating_sub(1)))
            .ok()
            .flatten()?;
        let pm = to_pixmap(&frame);
        self.current = pm.clone();
        pm
    }

    fn stop_playing(&mut self) -> bool {
        self.preview.cancel();
        self.requested = false;
        self.stop_player()
    }

    /// Stops playback, leaving a frame being decoded for the playhead.
    fn stop_player(&mut self) -> bool {
        match self.player.take() {
            Some(p) => {
                p.stop.store(true, Ordering::Release);
                let _ = p.thread.join();
                true
            }
            None => false,
        }
    }

    pub fn stop(mut self) {
        self.stop_playing();
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn stop_for_shutdown(mut self) -> Option<PlaybackShutdown> {
        self.player.take().map(Player::request_shutdown)
    }
}

/// Puts a frame on the canvas, keeping the view.
fn show(app: &mut App, pm: Pixmap) {
    with_editor(|e| e.load(Document::new(pm)));
    app.bump_frame();
}

pub(crate) fn publish(app: &mut App) {
    let Some(v) = &app.video else { return };
    let (position, trim, playing) = (v.position, v.trim, v.player.is_some());
    if let Some(sink) = &app.sink {
        let _ = sink.set_video_position(position);
        let _ = sink.set_trim_start(trim.0);
        let _ = sink.set_trim_end(trim.1);
        let _ = sink.set_playing(playing);
        let _ = sink.set_video_duration(v.duration());
        let _ = sink.set_video_info(format!(
            "{} · Selection {:.2}–{:.2} s ({:.2} s){}",
            v.info(),
            trim.0.min(trim.1),
            trim.0.max(trim.1),
            (trim.1 - trim.0).abs(),
            if v.is_dirty() { " · Unsaved cuts" } else { "" },
        ));
        let _ = sink.set_video_joins(v.timeline.joins());
        v.thumbnails.set_spans(v.timeline.spans());
        let _ = sink.set_cut_selection_enabled(v.can_cut());
        let _ = sink.set_undo_enabled(v.can_undo());
        let _ = sink.set_redo_enabled(v.can_redo());
        let _ = sink.set_video_saving(v.saving);
    }
}

/// Pauses playback and releases idle decoder and cached-frame buffers while the
/// editor is hidden with unsaved video cuts.
pub(crate) fn release_for_idle(app: &mut App) {
    let changed = if let Some(v) = app.video.as_mut() {
        let stopped = v.stop_playing();
        v.current = None;
        v.requested = false;
        v.preview.release_reader();
        v.thumbnails.release();
        stopped
    } else {
        false
    };
    if changed {
        publish(app);
    }
}

/// Updates the range handles without changing the playhead.
pub fn select(app: &mut App, from: f64, to: f64) {
    let Some(v) = app.video.as_mut() else { return };
    if !from.is_finite() || !to.is_finite() {
        return app.set_status("The video selection must contain finite times.");
    }
    // A frame being decoded for the playhead (from the press that started
    // this selection) is still wanted.
    if v.stop_player() {
        v.preview.cancel();
        v.requested = false;
    }
    v.trim = (from.clamp(0.0, v.duration()), to.clamp(0.0, v.duration()));
    publish(app);
}

/// The slider moved.
pub fn seek(app: &mut App, at: f64) {
    if !at.is_finite() {
        return app.set_status("The video position must be finite.");
    }
    let Some(v) = app.video.as_mut() else { return };
    let at = at.clamp(0.0, v.duration());
    // Already showing, or decoding, this frame.
    if (v.position - at).abs() < 1e-3 && v.player.is_none() && (v.current.is_some() || v.requested) {
        return;
    }
    // The new request supersedes a decode under way, which still shows how
    // far it got; only playback's frames must stop.
    if v.stop_player() {
        v.preview.cancel();
    }
    v.position = at;
    v.current = None;
    let source = v.timeline.source_time(hns(v.position));
    v.preview
        .request(source.min(v.reader.duration.saturating_sub(1)));
    v.requested = true;
    publish(app);
}

fn play(app: &mut App) {
    let Some(v) = app.video.as_mut() else { return };
    if v.stop_playing() {
        return publish(app);
    }
    let (path, mut from, end) = (v.path.clone(), v.position, v.duration());
    if from >= end - 1.0 / v.reader.fps.max(1.0) {
        from = 0.0;
    }
    let pieces = v.timeline.pieces(hns(from), hns(end));
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let sound = v.reader.audio.is_some().then(|| {
        let (path, stop, volume, pieces) =
            (path.clone(), stop.clone(), v.volume.clone(), pieces.clone());
        std::thread::spawn(move || sound::play(&path, &pieces, &stop, &volume))
    });
    // Frames go to the UI thread one at a time; if it is still showing the
    // last one, the next is dropped rather than queued.
    let showing = Arc::new(AtomicBool::new(false));
    let thread = std::thread::spawn(move || {
        let started = Instant::now();
        let result = (|| -> Result<(), String> {
            let mut reader = Reader::open(&path)?;
            let mut offset = from;
            for piece in pieces {
                reader.seek(piece.start)?;
                while !flag.load(Ordering::Acquire) {
                    let Some(frame) = reader.next_video()? else {
                        break;
                    };
                    if frame.time < piece.start {
                        continue;
                    }
                    if frame.time >= piece.end {
                        break;
                    }
                    let t = offset + seconds(frame.time - piece.start);
                    let wait = (t - from) - started.elapsed().as_secs_f64();
                    if wait > 0.0 {
                        std::thread::sleep(Duration::from_secs_f64(wait.min(0.5)));
                    }
                    if flag.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    if showing.swap(true, Ordering::AcqRel) {
                        continue;
                    }
                    let pm = to_pixmap(&frame).ok_or("Could not display the video frame.")?;
                    let (done, active) = (showing.clone(), flag.clone());
                    app::post(move |app| {
                        if !active.load(Ordering::Acquire) {
                            if let Some(v) = app.video.as_mut() {
                                v.position = t;
                                v.current = Some(pm.clone());
                                show(app, pm);
                                if let Some(sink) = &app.sink {
                                    let _ = sink.set_video_position(t);
                                }
                            }
                        }
                        done.store(false, Ordering::Release);
                    });
                }
                offset += seconds(piece.duration());
                if flag.load(Ordering::Acquire) {
                    break;
                }
            }
            Ok(())
        })();
        if result.is_ok() {
            while !flag.load(Ordering::Acquire) && started.elapsed().as_secs_f64() < end - from {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        flag.store(true, Ordering::Release);
        if let Some(sound) = sound {
            if sound.join().is_err() {
                app::post(|app| app.set_status("The video audio playback thread failed."));
            }
        }
        app::post(move |app| {
            if let Some(v) = app.video.as_mut() {
                if v.player
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(&p.stop, &flag))
                {
                    v.player.take();
                    if result.is_ok() {
                        v.position = end;
                    }
                    if let Err(error) = result {
                        app.set_status(format!("Playback failed: {error}"));
                    }
                }
            }
            publish(app);
        });
    });
    v.player = Some(Player { stop, thread });
    publish(app);
}

/// PCM reader shared by the platform audio outputs; cuts never reach the device.
struct PlaybackAudio {
    reader: Reader,
    spec: AudioSpec,
    pieces: Vec<Span>,
    index: usize,
    seek: bool,
}

impl PlaybackAudio {
    fn open(path: &Path, pieces: &[Span]) -> Result<Self, String> {
        let mut reader = Reader::open(path)?;
        let spec = reader.audio.ok_or("The video has no audio stream.")?;
        if spec.sample_rate == 0 || spec.channels == 0 {
            return Err("The video has an invalid audio format.".into());
        }
        reader.select_video(false)?;
        reader.select_audio(true)?;
        Ok(Self {
            reader,
            spec,
            pieces: pieces.to_vec(),
            index: 0,
            seek: true,
        })
    }

    fn next(&mut self) -> Result<Option<Vec<i16>>, String> {
        while let Some(piece) = self.pieces.get(self.index).copied() {
            if self.seek {
                self.reader.seek(piece.start)?;
                self.seek = false;
            }
            let Some((at, pcm)) = self.reader.next_audio()? else {
                self.index += 1;
                self.seek = true;
                continue;
            };
            if at >= piece.end {
                self.index += 1;
                self.seek = true;
                continue;
            }
            let range = audio_range(at, piece, self.spec, pcm.len());
            if !range.is_empty() {
                return Ok(Some(pcm[range].to_vec()));
            }
        }
        Ok(None)
    }
}

fn audio_range(at: i64, piece: Span, spec: AudioSpec, samples: usize) -> std::ops::Range<usize> {
    let channels = spec.channels.max(1) as usize;
    let frames = samples / channels;
    let frame_at = |time: i64| {
        let ticks = i128::from(time) - i128::from(at);
        ((ticks.max(0) * i128::from(spec.sample_rate) + i128::from(HNS_PER_SECOND) - 1)
            / i128::from(HNS_PER_SECOND))
        .min(frames as i128) as usize
    };
    let first = frame_at(piece.start);
    let last = frame_at(piece.end).max(first);
    first * channels..last * channels
}

/// Fits a frame into `w` x `h` (BGRA), scaled to fit and centered on
/// black; a frame of that size is copied as it is.
fn fit_frame(frame: &VideoFrame, w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let (fw, fh) = (frame.width as usize, frame.height as usize);
    if fw >= w && fh >= h && fw - w < 2 && fh - h < 2 {
        // Even sizes for H.264: drop an odd last row or column.
        for y in 0..h {
            let src = y * fw * 4;
            out[y * w * 4..(y + 1) * w * 4].copy_from_slice(&frame.bgra[src..src + w * 4]);
        }
        return out;
    }
    if let Some(pm) = to_pixmap(frame) {
        paste_fitted(&pm, &mut out, w, h);
    }
    out
}

/// Draws `pm` scaled to fit and centered into the BGRA buffer `out`.
fn paste_fitted(pm: &Pixmap, out: &mut [u8], w: usize, h: usize) {
    let scale = (w as f64 / pm.width() as f64).min(h as f64 / pm.height() as f64);
    let sw = ((pm.width() as f64 * scale).round() as u32).clamp(1, w as u32);
    let sh = ((pm.height() as f64 * scale).round() as u32).clamp(1, h as u32);
    let small = if (sw, sh) == (pm.width(), pm.height()) {
        Some(pm.clone())
    } else {
        raster::resample(pm, sw, sh)
    };
    let Some(small) = small else { return };
    let (x0, y0) = ((w - sw as usize) / 2, (h - sh as usize) / 2);
    for (i, p) in small.pixels().iter().enumerate() {
        let (x, y) = (i % sw as usize, i / sw as usize);
        // Premultiplied, so this is the picture over black.
        let d = ((y0 + y) * w + x0 + x) * 4;
        out[d..d + 4].copy_from_slice(&[p.blue(), p.green(), p.red(), 0]);
    }
}

/// One piece of a new video: `(file, from, to)` in seconds.
pub type Segment = (PathBuf, f64, f64);

/// Writes the segments one after another to a new MP4 (re-encoded) at the
/// first one's size; others are fitted in. Audio is kept when `audio` is
/// set and every source has the same sound format.
fn export_segments(
    segments: &[Segment],
    out: &Path,
    audio: bool,
    progress: impl Fn(f64),
) -> Result<(), String> {
    let first = Reader::open(&segments.first().ok_or("nothing to export")?.0)?;
    let spec = VideoSpec::for_size(first.width, first.height, first.fps.round().max(1.0) as u32);
    let usable = |a: Option<jiffshot_capture::media::AudioSpec>| {
        a.filter(|a| (a.sample_rate == 44_100 || a.sample_rate == 48_000) && a.channels <= 2)
    };
    let mut audio_spec = if audio { usable(first.audio) } else { None };
    drop(first);
    for (path, ..) in &segments[1..] {
        if audio_spec.is_some() && usable(Reader::open(path)?.audio) != audio_spec {
            audio_spec = None;
        }
    }
    let mut writer = Writer::create(out, spec, audio_spec)?;
    let frame_time = HNS_PER_SECOND / spec.fps as i64;
    let rate = audio_spec.map_or(48_000, |a| a.sample_rate) as i64;
    let channels = audio_spec.map_or(2, |a| a.channels) as i64;
    let (w, h) = (spec.width as usize, spec.height as usize);
    let total = segments
        .iter()
        .map(|(_, a, b)| (b - a).max(0.0))
        .sum::<f64>()
        .max(0.01);
    let mut base = 0i64;
    let mut done = 0.0;
    for (source, from, to) in segments {
        let mut video = Reader::open(source)?;
        let mut sound = match audio_spec {
            Some(_) => {
                let mut r = Reader::open(source)?;
                r.select_video(false)?;
                r.select_audio(true)?;
                r.seek(hns(*from))?;
                Some(r)
            }
            None => None,
        };
        let (start, end) = (hns(*from), hns(*to));
        video.seek(start)?;
        let mut pending_audio: Option<(i64, Vec<i16>)> = None;
        let mut audio_done = sound.is_none();
        while let Some(frame) = video.next_video()? {
            if frame.time + frame_time / 2 < start {
                continue;
            }
            if frame.time >= end {
                break;
            }
            writer.write_frame(
                &fit_frame(&frame, w, h),
                base + (frame.time - start).max(0),
                frame_time,
            )?;
            // Audio up to this frame's time, from the second reader.
            while !audio_done {
                let block = match pending_audio.take() {
                    Some(b) => Some(b),
                    None => sound.as_mut().unwrap().next_audio()?,
                };
                let Some((at, pcm)) = block else {
                    audio_done = true;
                    break;
                };
                if at > frame.time + frame_time {
                    pending_audio = Some((at, pcm));
                    break;
                }
                let range = audio_range(
                    at,
                    Span { start, end },
                    audio_spec.expect("an audio reader has an audio format"),
                    pcm.len(),
                );
                if !range.is_empty() {
                    let clipped_at = at + range.start as i64 / channels * HNS_PER_SECOND / rate;
                    let n = range.len() as i64 / channels;
                    writer.write_audio(
                        &pcm[range],
                        base + (clipped_at - start).max(0),
                        n * HNS_PER_SECOND / rate,
                    )?;
                }
            }
            progress((done + seconds(frame.time - start)) / total);
        }
        base += end - start;
        done += to - from;
    }
    writer.finish()
}

/// Copies the trimmed range to a new MP4 (re-encoded, audio included).
#[cfg(test)]
fn export_mp4(
    source: &Path,
    out: &Path,
    (from, to): (f64, f64),
    progress: impl Fn(f64),
) -> Result<(), String> {
    export_segments(&[(source.to_path_buf(), from, to)], out, true, progress)
}

/// GIF choices: frames a second, largest width, loop, fade the end to
/// black, dither.
#[derive(Clone, Copy, Debug)]
pub struct GifOptions {
    pub fps: f64,
    pub max_width: u32,
    pub looped: bool,
    pub fade: bool,
    pub dither: bool,
}

/// A 4x4 ordered-dither offset, so smooth gradients survive the 256-color
/// palette as fine patterns instead of bands.
fn dither(rgba: &mut image::RgbaImage) {
    const BAYER: [[i32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    for (x, y, p) in rgba.enumerate_pixels_mut() {
        let d = (BAYER[(y % 4) as usize][(x % 4) as usize] - 8) * 2;
        for c in 0..3 {
            p.0[c] = (p.0[c] as i32 + d).clamp(0, 255) as u8;
        }
    }
}

fn slide_frame_counts(
    seconds: &[f64],
    count: usize,
    fps: u32,
    narrated: bool,
) -> Result<Vec<usize>, String> {
    if fps == 0 {
        return Err("invalid slideshow frame rate".into());
    }
    let minimum = if narrated { 1.0 / f64::from(fps) } else { 0.5 };
    let mut exact_end = 0.0;
    let mut previous_end = 0usize;
    let mut result = Vec::with_capacity(count);
    for i in 0..count {
        let duration = seconds.get(i).or(seconds.last()).copied().unwrap_or(3.0);
        if !duration.is_finite() {
            return Err("invalid slideshow duration".into());
        }
        let frames = duration.max(minimum) * f64::from(fps);
        exact_end += frames;
        if !exact_end.is_finite() || exact_end >= usize::MAX as f64 {
            return Err("the slideshow is too long".into());
        }
        let end = if narrated {
            (exact_end.round() as usize).max(
                previous_end
                    .checked_add(1)
                    .ok_or("the slideshow is too long")?,
            )
        } else {
            previous_end
                .checked_add(frames.round() as usize)
                .ok_or("the slideshow is too long")?
        };
        result.push(end - previous_end);
        previous_end = end;
    }
    Ok(result)
}

/// Makes a video from pictures, each shown for its time in `seconds` (the
/// last time repeats for the rest) with a short cross-fade, at the size of
/// the largest (at most 1920 x 1080), with `sound` (16-bit PCM) as its
/// soundtrack.
fn slideshow(
    images: &[PathBuf],
    out: &Path,
    seconds: &[f64],
    sound: Option<(jiffshot_capture::media::AudioSpec, Vec<i16>)>,
    progress: impl Fn(f64),
) -> Result<(), String> {
    let pictures: Vec<Pixmap> = images
        .iter()
        .map(|path| {
            jiffshot_doc::io::load_image(path)
                .map_err(|error| format!("Could not open {}: {error}", path.display()))
        })
        .collect::<Result<_, _>>()?;
    if pictures.is_empty() {
        return Err("none of the files is a picture".into());
    }
    let (w, h) = pictures.iter().fold((0u32, 0u32), |(w, h), p| {
        (w.max(p.width()), h.max(p.height()))
    });
    let fit = (1920.0 / w as f64).min(1080.0 / h as f64).min(1.0);
    let spec = VideoSpec::for_size(
        ((w as f64 * fit) as u32).max(16),
        ((h as f64 * fit) as u32).max(16),
        30,
    );
    let (w, h) = (spec.width as usize, spec.height as usize);
    let slides: Vec<Vec<u8>> = pictures
        .iter()
        .map(|pm| {
            let mut buf = vec![0u8; w * h * 4];
            paste_fitted(pm, &mut buf, w, h);
            buf
        })
        .collect();
    let slide_frames = slide_frame_counts(seconds, slides.len(), spec.fps, sound.is_some())?;
    let mut writer = Writer::create(out, spec, sound.as_ref().map(|s| s.0))?;
    let frame_time = HNS_PER_SECOND / spec.fps as i64;
    let total: usize = slide_frames.iter().sum();
    if let Some((a, pcm)) = &sound {
        // The soundtrack, in tenth-of-a-second blocks, up to the video's end.
        let ch = a.channels.max(1) as usize;
        let block = a.sample_rate as usize / 10 * ch;
        let limit = (total as f64 / spec.fps as f64 * a.sample_rate as f64) as usize * ch;
        for (n, chunk) in pcm[..pcm.len().min(limit)].chunks(block).enumerate() {
            let at = n as i64 * HNS_PER_SECOND / 10;
            writer.write_audio(
                chunk,
                at,
                (chunk.len() / ch) as i64 * HNS_PER_SECOND / a.sample_rate as i64,
            )?;
        }
    }
    let mut mixed = vec![0u8; w * h * 4];
    let (mut i, mut start) = (0usize, 0usize);
    for n in 0..total {
        while n >= start + slide_frames[i] {
            start += slide_frames[i];
            i += 1;
        }
        let (per, k) = (slide_frames[i], n - start);
        let fade = (spec.fps as usize / 2).min(per / 2);
        let frame = match slides.get(i + 1) {
            Some(next) if k >= per - fade => {
                let t = (k + fade + 1 - per) as u32 * 256 / (fade as u32 + 1);
                for ((m, a), b) in mixed.iter_mut().zip(&slides[i]).zip(next) {
                    *m = ((*a as u32 * (256 - t) + *b as u32 * t) >> 8) as u8;
                }
                &mixed
            }
            _ => &slides[i],
        };
        writer.write_frame(frame, n as i64 * frame_time, frame_time)?;
        progress(n as f64 / total as f64);
    }
    writer.finish()
}

/// Writes the trimmed range as an animated GIF.
fn export_gif(
    source: &Path,
    out: &Path,
    pieces: &[Span],
    options: GifOptions,
    progress: impl Fn(f64),
) -> Result<(), String> {
    use image::codecs::gif::{GifEncoder, Repeat};
    let GifOptions { fps, max_width, .. } = options;
    let mut reader = Reader::open(source)?;
    let scale = (max_width as f64 / reader.width as f64).min(1.0);
    let (w, h) = (
        ((reader.width as f64 * scale).round() as u32).max(1),
        ((reader.height as f64 * scale).round() as u32).max(1),
    );
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut encoder = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 10);
    encoder
        .set_repeat(if options.looped {
            Repeat::Infinite
        } else {
            Repeat::Finite(0)
        })
        .map_err(|e| e.to_string())?;
    let step = 1.0 / fps;
    let mut next = 0.0;
    let mut timing = GifTiming::default();
    let total = pieces
        .iter()
        .map(|piece| seconds(piece.duration()))
        .sum::<f64>();
    let mut offset = 0.0;
    let mut pending: Option<(image::RgbaImage, f64)> = None;
    for piece in pieces {
        reader.seek(piece.start)?;
        while let Some(frame) = reader.next_video()? {
            if frame.time >= piece.end {
                break;
            }
            if frame.time < piece.start {
                continue;
            }
            let t = offset + seconds(frame.time - piece.start);
            if !should_sample_gif_frame(t, &mut next, step) {
                continue;
            }
            let Some(pm) = to_pixmap(&frame) else {
                continue;
            };
            let small = if scale < 1.0 {
                raster::resample(&pm, w, h).ok_or("resize failed")?
            } else {
                pm
            };
            let mut rgba = jiffshot_doc::io::to_rgba_image(&small);
            // The last half second fades to black.
            let left = total - t;
            if options.fade && left < 0.5 {
                let k = (left / 0.5).clamp(0.0, 1.0);
                for p in rgba.pixels_mut() {
                    for c in 0..3 {
                        p.0[c] = (p.0[c] as f64 * k) as u8;
                    }
                }
            }
            if options.dither {
                dither(&mut rgba);
            }
            if let Some((previous, previous_time)) = pending.take() {
                if let Some(delay_ms) =
                    timing.frame_delay_ms(seconds_to_ns((t - previous_time).max(0.0))?)?
                {
                    encoder
                        .encode_frame(image::Frame::from_parts(
                            previous,
                            0,
                            0,
                            image::Delay::from_numer_denom_ms(delay_ms, 1),
                        ))
                        .map_err(|e| e.to_string())?;
                }
                pending = Some((rgba, t));
            } else {
                // The first sampled frame is displayed from the beginning of the export.
                pending = Some((rgba, 0.0));
            }
            progress(t / total.max(0.01));
        }
        offset += seconds(piece.duration());
    }
    if let Some((last, last_time)) = pending {
        if let Some(delay_ms) =
            timing.frame_delay_ms(seconds_to_ns((total - last_time).max(0.0))?)?
        {
            encoder
                .encode_frame(image::Frame::from_parts(
                    last,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(delay_ms, 1),
                ))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn should_sample_gif_frame(time: f64, next: &mut f64, step: f64) -> bool {
    if time + 1e-3 < *next {
        return false;
    }
    *next += step;
    true
}

fn seconds_to_ns(seconds: f64) -> Result<u64, String> {
    if !seconds.is_finite() || seconds < 0.0 || seconds > u64::MAX as f64 / 1_000_000_000.0 {
        return Err("invalid frame duration for GIF export".to_owned());
    }
    Ok((seconds * 1_000_000_000.0).round() as u64)
}

#[derive(Default)]
struct GifTiming {
    elapsed_ns: u64,
    emitted_ticks: u64,
}

impl GifTiming {
    fn frame_delay_ms(&mut self, duration_ns: u64) -> Result<Option<u32>, String> {
        const TICK_NS: u64 = 10_000_000;
        let elapsed_ns = self
            .elapsed_ns
            .checked_add(duration_ns)
            .ok_or_else(|| "video duration is too long for GIF export".to_owned())?;
        let ticks = elapsed_ns / TICK_NS + u64::from(elapsed_ns % TICK_NS >= TICK_NS / 2);
        let frame_ticks = u16::try_from(ticks - self.emitted_ticks)
            .map_err(|_| "a video frame lasts too long for GIF export".to_owned())?;
        self.elapsed_ns = elapsed_ns;
        self.emitted_ticks = ticks;
        Ok((frame_ticks > 0).then_some(u32::from(frame_ticks) * 10))
    }
}

#[cfg(any(windows, target_os = "macos"))]
static PENDING_EXPORTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(target_os = "macos")]
static PENDING_NARRATION_SAVES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(any(windows, target_os = "macos"))]
pub(crate) struct PendingWork(&'static std::sync::atomic::AtomicUsize);

#[cfg(any(windows, target_os = "macos"))]
impl PendingWork {
    fn new(counter: &'static std::sync::atomic::AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::AcqRel);
        Self(counter)
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl Drop for PendingWork {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn pending_work() -> bool {
    PENDING_EXPORTS.load(Ordering::Acquire) != 0 || {
        #[cfg(target_os = "macos")]
        {
            PENDING_NARRATION_SAVES.load(Ordering::Acquire) != 0
        }
        #[cfg(windows)]
        {
            false
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn with_pending_export_for_selftest(f: impl FnOnce()) {
    let _pending = PendingWork::new(&PENDING_EXPORTS);
    f();
}

#[cfg(target_os = "macos")]
pub(crate) fn hold_pending_export_for_selftest() -> PendingWork {
    PendingWork::new(&PENDING_EXPORTS)
}

/// Runs `work` (given a progress callback) off the UI thread, reporting
/// progress in the status bar; opens the result when `open` is set.
fn in_background(
    out: PathBuf,
    open: bool,
    work: impl FnOnce(&Path, &dyn Fn(f64)) -> Result<(), String> + Send + 'static,
) {
    #[cfg(any(windows, target_os = "macos"))]
    let pending = PendingWork::new(&PENDING_EXPORTS);
    std::thread::spawn(move || {
        let started = Instant::now();
        let last = std::sync::Mutex::new(Instant::now());
        let progress = |f: f64| {
            let mut l = last.lock().unwrap();
            if l.elapsed() > Duration::from_millis(400) {
                *l = Instant::now();
                let pct = (f * 100.0).clamp(0.0, 100.0);
                app::post(move |app| {
                    if app.narration.is_none() && app.narration_request.is_none() {
                        app.set_status(format!("Exporting… {pct:.0}%"));
                    }
                });
            }
        };
        let result = work(&out, &progress);
        let secs = started.elapsed().as_secs_f64();
        app::post(move |app| {
            #[cfg(any(windows, target_os = "macos"))]
            let _pending = pending;
            let narrating = app.narration.is_some() || app.narration_request.is_some();
            match result {
                Ok(()) if narrating => {
                    app.toast("Video exported", &out.display().to_string(), false)
                }
                Err(error) if narrating => app.toast("Video export failed", &error, true),
                Ok(()) => {
                    if open {
                        app.open_path(&out);
                    }
                    app.set_status(format!("Exported {} in {secs:.1} s", out.display()));
                }
                Err(error) => app.set_status(format!("Export failed: {error}")),
            }
        });
    });
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Recording".into())
}

fn same_file_path(left: &Path, right: &Path) -> bool {
    left == right
        || match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
            (Ok(left), Ok(right)) => left == right,
            _ => false,
        }
}

fn run_export(app: &mut App, gif: bool) {
    let Some(v) = app.video.as_mut() else { return };
    v.stop_playing();
    let source = v.path.clone();
    let (from, to) = if (v.trim.1 - v.trim.0).abs() > 0.001 {
        (v.trim.0.min(v.trim.1), v.trim.0.max(v.trim.1))
    } else {
        (0.0, v.duration())
    };
    let pieces = v.timeline.pieces(hns(from), hns(to));
    let segments: Vec<Segment> = pieces
        .iter()
        .map(|piece| (source.clone(), seconds(piece.start), seconds(piece.end)))
        .collect();
    let (kind, ext) = if gif {
        ("Animated GIF", "gif")
    } else {
        ("MP4 video", "mp4")
    };
    let name = format!("{} (selection).{ext}", stem_of(&source));
    let prefs = app.settings.video.clone();
    app.pick_save(
        if gif {
            "Export GIF"
        } else {
            "Save selection as"
        },
        &name,
        &[(kind, ext)],
        move |app, out| {
            if same_file_path(&out, &source) {
                return app.set_status("Choose a different file than the one being edited.");
            }
            app.set_status(format!("Exporting {}…", out.display()));
            let (fps, max_width) = prefs.gif();
            let options = GifOptions {
                fps,
                max_width,
                looped: prefs.gif_loop,
                fade: prefs.gif_fade,
                dither: prefs.gif_dither,
            };
            in_background(out, false, move |out, progress| {
                if gif {
                    export_gif(&source, out, &pieces, options, progress)
                } else {
                    export_segments(&segments, out, true, progress)
                }
            });
        },
    );
}

/// Removes a range from the editable timeline without changing the source file.
fn cut_selection(app: &mut App) {
    let Some(v) = app.video.as_mut() else { return };
    if v.saving {
        return app.set_status("Wait for the video to finish saving.");
    }
    v.stop_playing();
    let (a, b) = (v.trim.0.min(v.trim.1), v.trim.0.max(v.trim.1));
    if let Err(error) = v
        .timeline
        .cut(hns(a), hns(b), hns(1.0 / v.reader.fps.max(1.0)))
    {
        return app.set_status(error);
    }
    v.position = a.min(v.duration());
    v.trim = (v.position, v.position);
    let at = v.position;
    if let Some(pm) = v.frame_at(at) {
        show(app, pm);
    }
    app.set_status(format!(
        "Cut {:.2} s. Play to preview; Ctrl+S saves an edited copy.",
        b - a
    ));
    publish(app);
}

fn history(app: &mut App, redo: bool) {
    let Some(v) = app.video.as_mut() else { return };
    if v.saving {
        return app.set_status("Wait for the video to finish saving.");
    }
    v.stop_playing();
    let changed = if redo {
        v.timeline.redo()
    } else {
        v.timeline.undo()
    };
    if !changed {
        return;
    }
    v.position = v.position.min(v.duration());
    v.trim = (v.position, v.position);
    let at = v.position;
    if let Some(pm) = v.frame_at(at) {
        show(app, pm);
    }
    app.set_status(if redo {
        "Redid the video cut."
    } else {
        "Undid the video cut."
    });
    publish(app);
}

/// Saves the edited movie, keeping its original available for further cuts and undo.
pub fn save(app: &mut App, save_as: bool) {
    let Some(v) = app.video.as_mut() else { return };
    if v.saving {
        return app.set_status("The video is already being saved.");
    }
    v.stop_playing();
    if save_as {
        let name = format!("{} (edited).mp4", stem_of(&v.path));
        let source = v.path.clone();
        let spans = v.timeline.spans().to_vec();
        app.pick_save(
            "Save edited video as",
            &name,
            &[("MP4 video", "mp4")],
            move |app, out| {
                if !app
                    .video
                    .as_ref()
                    .is_some_and(|v| v.path == source && v.timeline.spans() == spans)
                {
                    return app
                        .set_status("The video changed while choosing a file. Save it again.");
                }
                save_to(app, out, None);
            },
        );
    } else if let Some(path) = v.saved_path.clone() {
        save_to(app, path, None);
    } else {
        let stem = stem_of(&v.path);
        let copy = app
            .library
            .recording_path()
            .map_err(|error| error.to_string())
            .and_then(|path| {
                reserve_edited_copy(
                    path.parent()
                        .ok_or("The library recording has no parent folder.")?,
                    &stem,
                )
            });
        match copy {
            Ok(copy) => save_to(app, copy.path.clone(), Some(copy)),
            Err(error) => app.set_status(format!("Could not save an edited copy: {error}")),
        }
    }
    publish(app);
}

struct CopyReservation {
    path: PathBuf,
    marker: PathBuf,
}

impl Drop for CopyReservation {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.marker) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("Could not release the edited-copy filename: {error}");
            }
        }
    }
}

fn reserve_edited_copy(folder: &Path, stem: &str) -> Result<CopyReservation, String> {
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    for index in 1_u64.. {
        let suffix = if index == 1 {
            String::new()
        } else {
            format!(" {index}")
        };
        let path = folder.join(format!("{stem} (edited){suffix}.mp4"));
        if path.exists() {
            continue;
        }
        let marker = path.with_extension("mp4.jiffshot-saving");
        match std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&marker)
        {
            Ok(_) => {
                let copy = CopyReservation { path, marker };
                if !copy.path.exists() {
                    return Ok(copy);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("No edited-copy filename is available.".into())
}

struct SaveStage {
    folder: PathBuf,
    file: PathBuf,
}

impl SaveStage {
    fn new(out: &Path) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = out.parent().ok_or("The output has no parent folder.")?;
        loop {
            let folder = parent.join(format!(
                ".jiffshot-video-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&folder) {
                Ok(()) => {
                    return Ok(Self {
                        file: folder.join("edited.mp4"),
                        folder,
                    })
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.to_string()),
            }
        }
    }

    fn publish(&self, out: &Path, replace: bool) -> Result<(), String> {
        if replace {
            std::fs::rename(&self.file, out)
        } else {
            #[cfg(windows)]
            {
                use std::os::windows::ffi::OsStrExt;
                let from: Vec<u16> = self.file.as_os_str().encode_wide().chain(Some(0)).collect();
                let to: Vec<u16> = out.as_os_str().encode_wide().chain(Some(0)).collect();
                // SAFETY: both paths are live, NUL-terminated buffers; omitting
                // REPLACE_EXISTING preserves any concurrently created capture.
                if unsafe {
                    windows_sys::Win32::Storage::FileSystem::MoveFileExW(
                        from.as_ptr(),
                        to.as_ptr(),
                        windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH,
                    )
                } == 0
                {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(())
                }
            }
            #[cfg(not(windows))]
            std::fs::hard_link(&self.file, out)
        }
        .map_err(|error| error.to_string())
    }
}

impl Drop for SaveStage {
    fn drop(&mut self) {
        for result in [
            std::fs::remove_file(&self.file),
            std::fs::remove_dir(&self.folder),
        ] {
            if let Err(error) = result {
                if error.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("Could not clean up the video save staging area: {error}");
                }
            }
        }
    }
}

fn save_to(app: &mut App, out: PathBuf, reservation: Option<CopyReservation>) {
    let Some(v) = app.video.as_mut() else { return };
    if v.saving {
        return app.set_status("The video is already being saved.");
    }
    if same_file_path(&out, &v.path) {
        return app.set_status("Save an edited copy instead of replacing the original recording.");
    }
    v.stop_playing();
    v.saving = true;
    let source = v.path.clone();
    let spans = v.timeline.spans().to_vec();
    let segments: Vec<Segment> = spans
        .iter()
        .map(|span| (source.clone(), seconds(span.start), seconds(span.end)))
        .collect();
    app.set_status(format!("Saving edited video to {}…", out.display()));
    publish(app);
    #[cfg(any(windows, target_os = "macos"))]
    let pending = PendingWork::new(&PENDING_EXPORTS);
    std::thread::spawn(move || {
        let result = (|| {
            let stage = SaveStage::new(&out)?;
            export_segments(&segments, &stage.file, true, |_| {})?;
            stage.publish(&out, reservation.is_none())
        })();
        drop(reservation);
        app::post(move |app| {
            #[cfg(any(windows, target_os = "macos"))]
            let _pending = pending;
            if let Some(v) = app.video.as_mut().filter(|v| v.path == source) {
                v.saving = false;
                if result.is_ok() {
                    v.timeline.mark_saved(spans);
                    v.saved_path = Some(out.clone());
                }
            }
            match result {
                Ok(()) => {
                    app.video_saved(out.clone());
                    app.set_status(format!(
                        "Saved edited video to {}. Original kept.",
                        out.display()
                    ));
                }
                Err(error) => app.set_status(format!(
                    "Video save failed; cuts are still editable: {error}"
                )),
            }
            publish(app);
        });
    });
}

fn silent_copy(app: &mut App) {
    let Some(v) = app.video.as_mut() else { return };
    v.stop_playing();
    let source = v.path.clone();
    let segments: Vec<Segment> = v
        .timeline
        .spans()
        .iter()
        .map(|piece| (source.clone(), seconds(piece.start), seconds(piece.end)))
        .collect();
    let name = format!("{} (silent).mp4", stem_of(&source));
    app.pick_save(
        "Save a silent copy",
        &name,
        &[("MP4 video", "mp4")],
        move |app, out| {
            if same_file_path(&out, &source) {
                return app.set_status("Choose a different file than the one being edited.");
            }
            in_background(out, false, move |out, progress| {
                export_segments(&segments, out, false, progress)
            });
        },
    );
}

/// Joins `files` end to end, asking where to save.
pub fn combine_files(app: &mut App, files: Vec<PathBuf>) {
    let mut segments = Vec::new();
    for f in &files {
        match Reader::open(f) {
            Ok(r) => segments.push((f.clone(), 0.0, seconds(r.duration))),
            Err(error) => return app.set_status(format!("{}: {error}", f.display())),
        }
    }
    save_combined(app, segments);
}

fn save_combined(app: &mut App, segments: Vec<Segment>) {
    let Some(first) = segments.first() else {
        return app.set_status("Pick videos to combine.");
    };
    let name = format!("{} (combined).mp4", stem_of(&first.0));
    app.pick_save(
        "Save the combined video",
        &name,
        &[("MP4 video", "mp4")],
        move |app, out| {
            if segments
                .iter()
                .any(|(source, ..)| same_file_path(&out, source))
            {
                return app.set_status("Choose a different file than the videos being combined.");
            }
            app.set_status(format!("Combining {} videos…", segments.len()));
            in_background(out, true, move |out, progress| {
                export_segments(&segments, out, true, progress)
            });
        },
    );
}

/// Joins videos end to end (the open one first).
fn combine(app: &mut App) {
    let current = app
        .video
        .as_mut()
        .map(|v| {
            v.stop_playing();
            v.timeline
                .spans()
                .iter()
                .map(|piece| (v.path.clone(), seconds(piece.start), seconds(piece.end)))
                .collect::<Vec<Segment>>()
        })
        .unwrap_or_default();
    app.pick_files(
        "Videos to add at the end",
        true,
        "MP4 videos",
        &["mp4"],
        move |app, picked| {
            if current.is_empty() && picked.len() < 2 {
                return app.set_status("Pick at least two videos to combine.");
            }
            if picked.is_empty() {
                return;
            }
            let mut segments = current;
            for path in picked {
                match Reader::open(&path) {
                    Ok(reader) => segments.push((path, 0.0, seconds(reader.duration))),
                    Err(error) => return app.set_status(format!("{}: {error}", path.display())),
                }
            }
            save_combined(app, segments);
        },
    );
}

fn from_images(app: &mut App) {
    let seconds_each = app.settings.video.slide_seconds;
    app.pick_files(
        "Pictures for the video",
        true,
        "Images",
        &["png", "jpg", "jpeg", "bmp", "gif", "webp"],
        move |app, images| {
            if images.is_empty() {
                return;
            }
            let name = format!("{} (slideshow).mp4", stem_of(&images[0]));
            app.pick_save(
                "Save the video",
                &name,
                &[("MP4 video", "mp4")],
                move |app, out| {
                    app.set_status(format!("Making a video of {} pictures…", images.len()));
                    in_background(out, true, move |out, progress| {
                        slideshow(&images, out, &[seconds_each], None, progress)
                    });
                },
            );
        },
    );
}

/// A narration: the pictures shown one at a time in the editor while
/// the microphone records; Next moves on and marks the time.
pub struct Narration {
    id: u64,
    images: Vec<PathBuf>,
    index: usize,
    started: Option<Instant>,
    marks: Vec<f64>,
    spec: Option<AudioSpec>,
    sound: Arc<Mutex<NarrationSound>>,
    stop: Arc<AtomicBool>,
    stop_at: Arc<Mutex<Option<Instant>>>,
    finished_at: Option<Instant>,
    finish_error: Option<String>,
    thread: Option<std::thread::JoinHandle<Result<(), String>>>,
}

impl Narration {
    fn request_stop(&self, at: Instant) {
        *self.stop_at.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
        self.stop.store(true, Ordering::Release);
    }

    fn join(&mut self) -> Result<(), String> {
        match self.thread.take() {
            Some(thread) => join_narration(thread),
            None => Ok(()),
        }
    }

    pub(crate) fn cancel(&mut self) {
        *self.stop_at.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            if let Err(error) = std::thread::Builder::new()
                .name("narration-cleanup".into())
                .spawn(move || {
                    if let Err(error) = join_narration(thread) {
                        eprintln!("Narration ended with an error: {error}");
                    }
                })
            {
                eprintln!("Could not wait for narration cleanup: {error}");
            }
        }
    }
}

impl Drop for Narration {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn panic_message(panic: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = panic.downcast_ref::<String>() {
        message.clone()
    } else if let Some(message) = panic.downcast_ref::<&str>() {
        (*message).into()
    } else {
        "unknown panic".into()
    }
}

fn join_narration(thread: std::thread::JoinHandle<Result<(), String>>) -> Result<(), String> {
    thread
        .join()
        .map_err(|panic| format!("narration worker failed: {}", panic_message(panic)))?
}

#[derive(Default)]
struct NarrationSound {
    samples: Vec<i16>,
    #[cfg(target_os = "macos")]
    covered: Vec<(usize, usize)>,
}

#[derive(Default)]
struct FinishedNarration {
    samples: Vec<i16>,
    missing_audio: bool,
}

impl NarrationSound {
    fn insert(
        &mut self,
        started: Instant,
        spec: AudioSpec,
        block: AudioBlock,
    ) -> Result<(), String> {
        #[cfg(any(windows, target_os = "linux"))]
        {
            let _ = (started, spec);
            self.samples.extend_from_slice(&block.samples);
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            let channels = spec.channels as usize;
            if spec.sample_rate == 0 || channels == 0 || block.samples.len() % channels != 0 {
                return Err("the microphone supplied an invalid audio block".into());
            }
            let captured_at = block
                .captured_at
                .ok_or("the microphone supplied audio without a capture timestamp")?;
            if captured_at > Instant::now() + Duration::from_secs(30) {
                return Err("the microphone timestamp is too far ahead of narration".into());
            }
            let count = block.samples.len() / channels;
            let skip = if captured_at < started {
                narration_frames(started - captured_at, spec.sample_rate, true)?.min(count)
            } else {
                0
            };
            if skip == count {
                return Ok(());
            }
            let offset_nanos =
                u64::try_from(skip as u128 * 1_000_000_000 / u128::from(spec.sample_rate))
                    .map_err(|_| "the microphone audio block is too long")?;
            let first_time = captured_at
                .checked_add(Duration::from_nanos(offset_nanos))
                .ok_or("the microphone timestamp is out of range")?;
            let first = narration_frames(
                first_time.saturating_duration_since(started),
                spec.sample_rate,
                false,
            )?;
            let end = first
                .checked_add(count - skip)
                .ok_or("the narration is too long")?;
            let end_samples = end
                .checked_mul(channels)
                .ok_or("the narration is too long")?;
            if end_samples > self.samples.len() {
                self.samples
                    .try_reserve(end_samples - self.samples.len())
                    .map_err(|_| "not enough memory for narration audio")?;
                self.samples.resize(end_samples, 0);
            }
            self.samples[first * channels..end_samples]
                .copy_from_slice(&block.samples[skip * channels..]);
            let begin = self.covered.partition_point(|&(_, end)| end < first);
            let (mut merged_start, mut merged_end) = (first, end);
            let mut last = begin;
            while last < self.covered.len() && self.covered[last].0 <= merged_end {
                merged_start = merged_start.min(self.covered[last].0);
                merged_end = merged_end.max(self.covered[last].1);
                last += 1;
            }
            self.covered
                .splice(begin..last, [(merged_start, merged_end)]);
            Ok(())
        }
    }

    fn finish(
        self,
        started: Instant,
        ended: Instant,
        spec: AudioSpec,
    ) -> Result<FinishedNarration, String> {
        #[cfg(any(windows, target_os = "linux"))]
        {
            let _ = (started, ended, spec);
            Ok(FinishedNarration {
                samples: self.samples,
                missing_audio: false,
            })
        }
        #[cfg(target_os = "macos")]
        {
            let elapsed = ended
                .checked_duration_since(started)
                .ok_or("the narration ended before it started")?;
            let frames = narration_frames(elapsed, spec.sample_rate, false)?;
            if self
                .covered
                .first()
                .is_none_or(|&(first, _)| first >= frames)
            {
                return Ok(FinishedNarration::default());
            }
            let mut missing = 0usize;
            let mut at = 0usize;
            for &(start, end) in &self.covered {
                if start >= frames {
                    break;
                }
                missing += start.saturating_sub(at);
                at = end.min(frames).max(at);
            }
            missing += frames - at;
            let count = frames
                .checked_mul(spec.channels as usize)
                .ok_or("the narration is too long")?;
            let mut samples = self.samples;
            if count > samples.len() {
                samples
                    .try_reserve(count - samples.len())
                    .map_err(|_| "not enough memory for narration audio")?;
            }
            samples.resize(count, 0);
            Ok(FinishedNarration {
                samples,
                missing_audio: missing >= (spec.sample_rate as usize).div_ceil(20),
            })
        }
    }
}

#[cfg(target_os = "macos")]
fn narration_frames(duration: Duration, rate: u32, round_up: bool) -> Result<usize, String> {
    if rate == 0 {
        return Err("the microphone supplied an invalid sample rate".into());
    }
    let adjustment = if round_up { 999_999_999 } else { 500_000_000 };
    usize::try_from((duration.as_nanos() * u128::from(rate) + adjustment) / 1_000_000_000)
        .map_err(|_| "the narration is too long".into())
}

trait NarrationSource: Send {
    fn spec(&self) -> AudioSpec;
    fn next_block(&self) -> Result<Option<AudioBlock>, String>;
}

impl NarrationSource for AudioCapture {
    fn spec(&self) -> AudioSpec {
        self.spec
    }

    fn next_block(&self) -> Result<Option<AudioBlock>, String> {
        match self.samples.try_recv() {
            Ok(block) => Ok(Some(block)),
            Err(error) => {
                if let Some(error) = self.failure() {
                    return Err(error);
                }
                match error {
                    TryRecvError::Empty => Ok(None),
                    TryRecvError::Disconnected => Err("the microphone sample stream closed".into()),
                }
            }
        }
    }
}

fn narration_worker<S: NarrationSource + 'static>(
    stop: Arc<AtomicBool>,
    stop_at: Arc<Mutex<Option<Instant>>>,
    sound: Arc<Mutex<NarrationSound>>,
    open: impl FnOnce(Arc<AtomicBool>) -> Result<S, String> + Send + 'static,
    ready: impl FnOnce(AudioSpec, Sender<()>) + Send + 'static,
    began: impl FnOnce(Instant, Sender<()>) + Send + 'static,
    finished: impl FnOnce(Result<(), String>) + Send + 'static,
) -> std::thread::JoinHandle<Result<(), String>> {
    std::thread::spawn(move || {
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let capture = match open(stop.clone()) {
                Ok(capture) => capture,
                Err(_) if stop.load(Ordering::Acquire) => return Ok(()),
                Err(error) => return Err(error),
            };
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            let (ack, start) = mpsc::channel();
            ready(capture.spec(), ack);
            if !wait_for_narration_ack(&start, &stop) {
                return Ok(());
            }
            // Samples produced while the first slide was loading precede its timeline.
            loop {
                if stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                match capture.next_block()? {
                    Some(_) => {}
                    None => break,
                }
            }
            let started = Instant::now();
            let (ack, start) = mpsc::channel();
            began(started, ack);
            if !wait_for_narration_ack(&start, &stop) {
                return Ok(());
            }
            let save = |block| {
                sound.lock().unwrap_or_else(|e| e.into_inner()).insert(
                    started,
                    capture.spec(),
                    block,
                )
            };
            while !stop.load(Ordering::Acquire) {
                match capture.next_block()? {
                    Some(block) => save(block)?,
                    None => std::thread::sleep(Duration::from_millis(20)),
                }
            }
            #[cfg(target_os = "macos")]
            let stopping_at = *stop_at.lock().unwrap_or_else(|e| e.into_inner());
            #[cfg(target_os = "macos")]
            if let Some(at) = stopping_at {
                let until = at + Duration::from_millis(500);
                while Instant::now() < until
                    && stop_at.lock().unwrap_or_else(|e| e.into_inner()).is_some()
                {
                    match capture.next_block()? {
                        Some(block) => save(block)?,
                        None => std::thread::sleep(
                            until
                                .saturating_duration_since(Instant::now())
                                .min(Duration::from_millis(20)),
                        ),
                    }
                }
            }
            if stop_at.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                return Ok(());
            }
            for _ in 0..1024 {
                match capture.next_block()? {
                    Some(block) => save(block)?,
                    None => return Ok(()),
                }
            }
            Err("the microphone sample queue did not drain".into())
        }));
        let result = run.unwrap_or_else(|panic| {
            Err(format!("Narration worker failed: {}", panic_message(panic)))
        });
        let finishing = stop_at.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        if !stop.load(Ordering::Acquire) || finishing {
            finished(result.clone());
        }
        result
    })
}

fn wait_for_narration_ack(receiver: &Receiver<()>, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(()) => return !stop.load(Ordering::Acquire),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}

static NEXT_NARRATION: AtomicU64 = AtomicU64::new(1);

fn show_slide(app: &mut App) -> Result<(), String> {
    let Some(n) = &app.narration else {
        return Err("narration is no longer active".into());
    };
    let path = n.images[n.index].clone();
    let pm = jiffshot_doc::io::load_image(&path)
        .map_err(|error| format!("Could not open {}: {error}", path.display()))?;
    app.load_narration_slide(Document::new(pm));
    show_slide_status(app);
    app.publish_narration();
    Ok(())
}

fn show_slide_status(app: &mut App) {
    let Some(n) = &app.narration else { return };
    if n.started.is_none() {
        app.set_status("Starting microphone. Finish cancels narration.");
        return;
    }
    let (i, count) = (n.index, n.images.len());
    let last = i + 1 == count;
    app.set_status(format!(
        "● Narrating picture {} of {count}: talk, then {}",
        i + 1,
        if last { "Finish" } else { "Next picture" }
    ));
}

/// Starts a narrated video: pick pictures, then talk over each.
fn narrate(app: &mut App) {
    app.cancel_narration();
    let id = NEXT_NARRATION.fetch_add(1, Ordering::Relaxed);
    app.narration_request = Some(id);
    let picked = app.pick_files_with_completion(
        "Pictures to narrate",
        true,
        "Images",
        &["png", "jpg", "jpeg", "bmp", "gif", "webp"],
        move |app, outcome| {
            narration_picked(app, id, outcome, |cancel| {
                jiffshot_capture::media::capture_audio_cancellable(true, cancel)
            });
        },
    );
    if !picked && app.narration_request == Some(id) {
        app.narration_request = None;
    }
}

fn narration_picked<S: NarrationSource + 'static>(
    app: &mut App,
    id: u64,
    outcome: Result<Option<Vec<PathBuf>>, String>,
    open: impl FnOnce(Arc<AtomicBool>) -> Result<S, String> + Send + 'static,
) {
    if app.narration_request != Some(id) {
        return;
    }
    let images = match outcome {
        Ok(Some(images)) => images,
        Ok(None) => {
            app.narration_request = None;
            return;
        }
        Err(error) => {
            app.narration_request = None;
            app.set_status(format!("File picker failed: {error}"));
            return;
        }
    };
    if images.is_empty() {
        app.narration_request = None;
        return;
    }
    // Narrating closes the open video: its unsaved cuts must not be lost.
    if app.video.is_some() {
        if let Err(error) = app.autosave_checked() {
            app.narration_request = None;
            return app.set_status(error);
        }
    }
    app.stop_video();
    let sound: Arc<Mutex<NarrationSound>> = Arc::default();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_at = Arc::new(Mutex::new(None));
    let thread = narration_worker(
        stop.clone(),
        stop_at.clone(),
        sound.clone(),
        open,
        move |spec, ack| {
            app::post(move |app| {
                let Some(n) = app
                    .narration
                    .as_mut()
                    .filter(|n| n.id == id && !n.stop.load(Ordering::Acquire))
                else {
                    return;
                };
                n.spec = Some(spec);
                if let Err(error) = show_slide(app) {
                    request_narration_finish(app, Some(error));
                    return;
                }
                if ack.send(()).is_err() {
                    request_narration_finish(
                        app,
                        Some("the microphone worker stopped before narration began".into()),
                    );
                }
            });
        },
        move |started, ack| {
            app::post(move |app| {
                let Some(n) = app
                    .narration
                    .as_mut()
                    .filter(|n| n.id == id && !n.stop.load(Ordering::Acquire))
                else {
                    return;
                };
                n.started = Some(started);
                show_slide_status(app);
                if ack.send(()).is_err() {
                    request_narration_finish(
                        app,
                        Some("the microphone worker stopped as narration began".into()),
                    );
                }
            });
        },
        move |result| {
            app::post(move |app| {
                let Some(n) = app.narration.as_ref().filter(|n| n.id == id) else {
                    return;
                };
                if n.finished_at.is_none() {
                    let error = result
                        .as_ref()
                        .err()
                        .cloned()
                        .unwrap_or_else(|| "the microphone worker stopped unexpectedly".into());
                    request_narration_finish(app, Some(error));
                }
                complete_narration(app, result.err());
            });
        },
    );
    app.narration = Some(Narration {
        id,
        images,
        index: 0,
        started: None,
        marks: Vec::new(),
        spec: None,
        sound,
        stop,
        stop_at,
        finished_at: None,
        finish_error: None,
        thread: Some(thread),
    });
    app.publish_narration();
    app.set_status("Waiting for microphone access. Finish cancels narration.");
}

fn narrate_next(app: &mut App) {
    let Some(n) = app.narration.as_mut() else {
        return;
    };
    if n.finished_at.is_some() {
        app.set_status("Finishing narration audio…");
        return;
    }
    let Some(started) = n.started else {
        app.set_status("Waiting for microphone access. Finish cancels narration.");
        return;
    };
    n.marks
        .push(started.elapsed().as_secs_f64() - n.marks.iter().sum::<f64>());
    if n.index + 1 < n.images.len() {
        n.index += 1;
        if let Err(error) = show_slide(app) {
            if let Some(n) = app.narration.as_mut() {
                n.index -= 1;
            }
            request_narration_finish(app, Some(error));
        }
    } else {
        narrate_finish(app);
    }
}

/// Stops recording and saves the narrated video.
fn narrate_finish(app: &mut App) {
    request_narration_finish(app, None);
}

fn request_narration_finish(app: &mut App, failure: Option<String>) {
    let Some(n) = app.narration.as_mut() else {
        return;
    };
    let Some(started) = n.started else {
        let mut n = app.narration.take().unwrap();
        n.cancel();
        app.publish_narration();
        app.set_status(failure.map_or_else(
            || "Narration cancelled before the microphone started.".into(),
            |error| format!("Narration could not start: {error}"),
        ));
        return;
    };
    if n.finished_at.is_some() {
        return;
    }
    let ended = Instant::now();
    if n.marks.len() <= n.index {
        n.marks
            .push((ended - started).as_secs_f64() - n.marks.iter().sum::<f64>());
    }
    n.finished_at = Some(ended);
    n.finish_error = failure;
    n.request_stop(ended);
    app.set_status("Finishing narration audio…");
}

fn complete_narration(app: &mut App, failure: Option<String>) {
    let Some(mut n) = app.narration.take() else {
        return;
    };
    let Some(started) = n.started else { return };
    let Some(ended) = n.finished_at else { return };
    let stop_error = n.join().err();
    let failure = n.finish_error.take().or(failure).or(stop_error);
    let sound = std::mem::take(&mut *n.sound.lock().unwrap_or_else(|e| e.into_inner()));
    app.publish_narration();
    let Some(spec) = n.spec else {
        app.set_status("The narration's audio format is unavailable; narration was not saved.");
        return;
    };
    let output = match sound.finish(started, ended, spec) {
        Ok(output) => output,
        Err(error) => {
            app.set_status(format!("Narration audio could not be finalized: {error}"));
            return;
        }
    };
    if output.samples.is_empty() {
        app.set_status(failure.map_or_else(
            || "No microphone samples were recorded; narration was not saved.".into(),
            |error| format!("Narration stopped: {error}. No narration audio was recorded."),
        ));
        return;
    }
    // Pictures not reached are left out.
    let images: Vec<PathBuf> = std::mem::take(&mut n.images)
        .into_iter()
        .take(n.marks.len())
        .collect();
    let marks = std::mem::take(&mut n.marks);
    let warning = output
        .missing_audio
        .then_some("Some microphone audio was missing; silence was inserted.");
    if failure.is_some() || warning.is_some() {
        let notes = failure
            .into_iter()
            .chain(warning.map(str::to_owned))
            .collect::<Vec<_>>()
            .join(" ");
        app.set_status(format!(
            "Narration stopped: {notes} Save the narration recorded so far."
        ));
    }
    let pcm = output.samples;
    let name = format!("{} (narrated).mp4", stem_of(&images[0]));
    #[cfg(target_os = "macos")]
    let pending = PendingWork::new(&PENDING_NARRATION_SAVES);
    app.pick_save(
        "Save the narrated video",
        &name,
        &[("MP4 video", "mp4")],
        move |app, out| {
            #[cfg(target_os = "macos")]
            let _pending = pending;
            if app.narration.is_none() && app.narration_request.is_none() {
                app.set_status(format!(
                    "Making a narrated video of {} pictures…",
                    images.len()
                ));
            }
            in_background(out, true, move |out, progress| {
                slideshow(&images, out, &marks, Some((spec, pcm)), progress)
            });
        },
    );
}

/// Moves the playhead by `frames` frames.
fn step(app: &mut App, frames: f64) {
    let Some(v) = app.video.as_ref() else { return };
    let at = v.position + frames / v.reader.fps.max(1.0);
    seek(app, at);
}

/// Applies the saved volume to the open video.
pub fn apply_volume(app: &mut App) {
    let prefs = &app.settings.video;
    let level = if prefs.muted {
        0.0
    } else {
        prefs.volume.clamp(0.0, 1.0)
    };
    if let Some(v) = &app.video {
        v.volume.store((level * 65535.0) as u32, Ordering::Release);
    }
}

pub fn action(app: &mut App, what: &str) {
    match what {
        "record" => match crate::winutil::start_recording() {
            Ok(()) => app.set_status("Select the area to record…"),
            Err(error) => app.set_status(error),
        },
        "play" => play(app),
        "start" | "end" => {
            if let Some(v) = app.video.as_mut() {
                let p = v.position;
                if what == "start" {
                    v.trim.0 = p;
                } else {
                    v.trim.1 = p;
                }
                let (a, b) = v.trim;
                app.set_status(format!("Selected {:.2} s to {:.2} s", a.min(b), a.max(b)));
                publish(app);
            }
        }
        "export-mp4" => run_export(app, false),
        "export-gif" => run_export(app, true),
        "cut" => cut_selection(app),
        "undo" => history(app, false),
        "redo" => history(app, true),
        "silent" => silent_copy(app),
        "combine" => combine(app),
        "slideshow" => from_images(app),
        "narrate" => narrate(app),
        "narrate-next" => narrate_next(app),
        "narrate-finish" => narrate_finish(app),
        "prev" => step(app, -1.0),
        "next" => step(app, 1.0),
        "mute" => {
            app.settings.video.muted = !app.settings.video.muted;
            app.settings.save();
            apply_volume(app);
            let state = if app.settings.video.muted {
                "Sound off"
            } else {
                "Sound on"
            };
            app.set_status(state);
        }
        "frame" => {
            if app
                .video
                .as_ref()
                .is_some_and(|v| v.is_dirty() || v.is_saving())
            {
                return app.set_status("Save the edited video (Ctrl+S) before editing a frame.");
            }
            // Decoded again with the editor's reader, as export would: the
            // preview's faster decoder may differ slightly.
            let frame = app.video.as_mut().and_then(|v| {
                v.stop_playing();
                let p = v.position;
                v.frame_at(p)
            });
            if let Some(pm) = frame {
                app.stop_video();
                app.load(Document::new(pm), None, None);
                app.set_status("The video frame is now an image; annotate and save it as usual.");
            }
        }
        _ => {}
    }
}

/// A library thumbnail: the frame half a second in.
pub fn thumbnail(path: &Path) -> Option<Pixmap> {
    let mut reader = Reader::open(path).ok()?;
    let at = (reader.duration / 2).min(HNS_PER_SECOND / 2);
    reader
        .frame_at(at)
        .ok()
        .flatten()
        .as_ref()
        .and_then(to_pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gif_sampling_preserves_duration_for_rounded_delays_and_upsampling() {
        for (source_fps, output_fps, expected_frames) in [(30, 12, 120), (15, 20, 150)] {
            let duration = 10.0;
            let step = 1.0 / f64::from(output_fps);
            let mut next = 0.0;
            let mut emitted = Vec::new();
            for frame in 0..source_fps * duration as u32 {
                let time = f64::from(frame) / f64::from(source_fps);
                if should_sample_gif_frame(time, &mut next, step) {
                    emitted.push(time);
                }
            }
            assert_eq!(emitted.len(), expected_frames);

            let mut timing = GifTiming::default();
            let mut encoded_duration = 0;
            for (index, &start) in emitted.iter().enumerate() {
                let end = emitted.get(index + 1).copied().unwrap_or(duration);
                let delay = timing
                    .frame_delay_ms(seconds_to_ns(end - start).unwrap())
                    .unwrap()
                    .expect("sampled frames have a positive display interval");
                encoded_duration += delay;
            }
            assert_eq!(encoded_duration, 10_000, "{source_fps} -> {output_fps} fps");
        }
    }

    #[cfg(windows)]
    #[test]
    fn pending_export_is_reported_as_pending_work() {
        let before = PENDING_EXPORTS.load(Ordering::Acquire);
        let pending = PendingWork::new(&PENDING_EXPORTS);
        assert_eq!(PENDING_EXPORTS.load(Ordering::Acquire), before + 1);
        assert!(pending_work());
        drop(pending);
        assert_eq!(PENDING_EXPORTS.load(Ordering::Acquire), before);
    }

    #[test]
    fn cutting_a_selection_to_the_end_leaves_no_sliver_clip() {
        // These durations read back one tick short when truncated.
        for duration in [21, 30_000_004, 30_000_088] {
            assert_eq!(hns(seconds(duration)), duration, "{duration}");
            let mut timeline = Timeline::new(duration).unwrap();
            let end = seconds(timeline.duration());
            timeline.cut(hns(end / 2.0), hns(end), 1).unwrap();
            assert_eq!(
                timeline.spans().len(),
                1,
                "{duration}: {:?}",
                timeline.spans()
            );
            assert!(timeline.joins().is_empty(), "{duration}");
        }
    }

    #[test]
    fn clips_pcm_to_retained_source_ranges_on_sample_boundaries() {
        let spec = AudioSpec {
            sample_rate: 4,
            channels: 2,
        };
        assert_eq!(
            audio_range(
                hns(1.0),
                Span {
                    start: hns(1.25),
                    end: hns(1.75)
                },
                spec,
                8
            ),
            2..6
        );
        assert_eq!(
            audio_range(
                hns(1.0),
                Span {
                    start: 0,
                    end: hns(1.5)
                },
                spec,
                8
            ),
            0..4
        );
        assert_eq!(
            audio_range(
                hns(1.0),
                Span {
                    start: hns(3.0),
                    end: hns(4.0)
                },
                spec,
                8
            ),
            8..8
        );
        assert_eq!(
            audio_range(
                0,
                Span {
                    start: 1,
                    end: hns(0.5) + 1
                },
                spec,
                8
            ),
            2..6
        );
    }

    #[test]
    fn edited_copy_reservations_and_failed_saves_preserve_existing_files() {
        let scratch = SaveStage::new(&std::env::temp_dir().join("jiffshot-save-test.mp4")).unwrap();
        let first = reserve_edited_copy(&scratch.folder, "Recording").unwrap();
        let second = reserve_edited_copy(&scratch.folder, "Recording").unwrap();
        assert_ne!(
            first.path, second.path,
            "concurrent saves must reserve different names"
        );
        assert!(
            !first.path.exists(),
            "an incomplete video must not appear in the library"
        );
        assert!(first.marker.exists());
        drop(second);

        let stage = SaveStage::new(&first.path).unwrap();
        std::fs::write(&stage.file, b"finished video").unwrap();
        std::fs::write(&first.path, b"another capture").unwrap();
        assert!(
            stage.publish(&first.path, false).is_err(),
            "a new save must not overwrite a concurrent capture"
        );
        assert_eq!(std::fs::read(&first.path).unwrap(), b"another capture");
        stage.publish(&first.path, true).unwrap();
        assert_eq!(std::fs::read(&first.path).unwrap(), b"finished video");
        drop(stage);

        let failed = SaveStage::new(&first.path).unwrap();
        let result = export_segments(
            &[(scratch.folder.join("missing.mp4"), 0.0, 1.0)],
            &failed.file,
            true,
            |_| {},
        );
        assert!(result.is_err());
        assert_eq!(
            std::fs::read(&first.path).unwrap(),
            b"finished video",
            "failed rendering must preserve the previous save"
        );
        assert!(same_file_path(
            &first.path,
            &scratch
                .folder
                .join(".")
                .join(first.path.file_name().unwrap())
        ));
        drop(failed);
        let marker = first.marker.clone();
        std::fs::remove_file(&first.path).unwrap();
        drop(first);
        assert!(
            !marker.exists(),
            "reservations must be cleaned after success or failure"
        );
        assert_eq!(
            std::fs::read_dir(&scratch.folder).unwrap().count(),
            0,
            "staging must be cleaned"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn pending_work_clears_on_drop_and_panic() {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let first = PendingWork::new(&COUNTER);
        let second = PendingWork::new(&COUNTER);
        assert_eq!(COUNTER.load(Ordering::Acquire), 2);
        drop(first);
        assert_eq!(COUNTER.load(Ordering::Acquire), 1);
        drop(second);
        let _ = std::panic::catch_unwind(|| {
            let _pending = PendingWork::new(&COUNTER);
            panic!("test worker failure");
        });
        assert_eq!(COUNTER.load(Ordering::Acquire), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn playback_shutdown_signals_without_waiting_for_the_worker() {
        let stop = Arc::new(AtomicBool::new(false));
        let (release, blocked) = mpsc::channel();
        let worker_stop = stop.clone();
        let thread = std::thread::spawn(move || {
            blocked.recv_timeout(Duration::from_secs(2)).unwrap();
            assert!(worker_stop.load(Ordering::Acquire));
        });
        let shutdown = Player {
            stop: stop.clone(),
            thread,
        }
        .request_shutdown();
        assert!(stop.load(Ordering::Acquire));
        let joining = std::thread::spawn(move || shutdown.join());
        release.send(()).unwrap();
        joining.join().unwrap().unwrap();
    }

    struct FakeNarrationSource {
        samples: Receiver<Result<AudioBlock, String>>,
        consumed: Sender<Vec<i16>>,
        emptied: Mutex<Option<Sender<()>>>,
        dropped: Sender<()>,
    }

    impl NarrationSource for FakeNarrationSource {
        fn spec(&self) -> AudioSpec {
            AudioSpec {
                sample_rate: 48_000,
                channels: 2,
            }
        }

        fn next_block(&self) -> Result<Option<AudioBlock>, String> {
            match self.samples.try_recv() {
                Ok(Ok(block)) => {
                    let _ = self.consumed.send(block.samples.clone());
                    Ok(Some(block))
                }
                Ok(Err(error)) => Err(error),
                Err(TryRecvError::Empty) => {
                    if let Some(emptied) = self.emptied.lock().unwrap().take() {
                        let _ = emptied.send(());
                    }
                    Ok(None)
                }
                Err(TryRecvError::Disconnected) => Err("fixture stream closed".into()),
            }
        }
    }

    impl Drop for FakeNarrationSource {
        fn drop(&mut self) {
            let _ = self.dropped.send(());
        }
    }

    struct NarrationFixture {
        source: FakeNarrationSource,
        samples: Sender<Result<AudioBlock, String>>,
        consumed: Receiver<Vec<i16>>,
        emptied: Receiver<()>,
        dropped: Receiver<()>,
    }

    fn narration_fixture() -> NarrationFixture {
        let (samples, rx) = mpsc::channel();
        let (consumed, consumed_rx) = mpsc::channel();
        let (emptied, emptied_rx) = mpsc::channel();
        let (dropped, dropped_rx) = mpsc::channel();
        NarrationFixture {
            source: FakeNarrationSource {
                samples: rx,
                consumed,
                emptied: Mutex::new(Some(emptied)),
                dropped,
            },
            samples,
            consumed: consumed_rx,
            emptied: emptied_rx,
            dropped: dropped_rx,
        }
    }

    #[test]
    fn narration_discards_only_pre_start_samples_and_reports_failure() {
        let NarrationFixture {
            source,
            samples,
            consumed,
            emptied,
            dropped,
        } = narration_fixture();
        samples
            .send(Ok(AudioBlock {
                samples: vec![1, 1],
                captured_at: Some(Instant::now()),
            }))
            .unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let sound = Arc::new(Mutex::new(NarrationSound::default()));
        let (ready, ready_rx) = mpsc::channel();
        let (began, began_rx) = mpsc::channel();
        let (failed, failed_rx) = mpsc::channel();
        let thread = narration_worker(
            stop,
            Arc::new(Mutex::new(None)),
            sound.clone(),
            move |_| Ok(source),
            move |spec, ack| ready.send((spec, ack)).unwrap(),
            move |at, ack| began.send((at, ack)).unwrap(),
            move |result| failed.send(result).unwrap(),
        );
        let (spec, ack) = ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            spec,
            AudioSpec {
                sample_rate: 48_000,
                channels: 2
            }
        );
        ack.send(()).unwrap();
        emptied.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            consumed.recv_timeout(Duration::from_secs(2)).unwrap(),
            vec![1, 1]
        );
        let (started, ack) = began_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        samples
            .send(Ok(AudioBlock {
                samples: vec![42, -42],
                captured_at: Some(started),
            }))
            .unwrap();
        ack.send(()).unwrap();
        assert_eq!(
            consumed.recv_timeout(Duration::from_secs(2)).unwrap(),
            vec![42, -42]
        );
        samples.send(Err("device disconnected".into())).unwrap();
        assert_eq!(
            failed_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Err("device disconnected".into())
        );
        assert_eq!(join_narration(thread), Err("device disconnected".into()));
        dropped.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(sound.lock().unwrap().samples, vec![42, -42]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn narration_places_out_of_order_audio_and_trims_to_its_wall_clock() {
        let started = Instant::now();
        let spec = AudioSpec {
            sample_rate: 1_000,
            channels: 2,
        };
        let stereo = |samples: &[i16]| {
            samples
                .iter()
                .flat_map(|&sample| [sample, sample])
                .collect()
        };
        let mut sound = NarrationSound::default();
        sound
            .insert(
                started,
                spec,
                AudioBlock {
                    captured_at: Some(started - Duration::from_millis(2)),
                    samples: stereo(&[1, 2, 3, 4]),
                },
            )
            .unwrap();
        sound
            .insert(
                started,
                spec,
                AudioBlock {
                    captured_at: Some(started + Duration::from_millis(7)),
                    samples: stereo(&[8, 9, 10, 11, 12]),
                },
            )
            .unwrap();
        sound
            .insert(
                started,
                spec,
                AudioBlock {
                    captured_at: Some(started + Duration::from_millis(4)),
                    samples: stereo(&[5, 6]),
                },
            )
            .unwrap();
        let output = sound
            .finish(started, started + Duration::from_millis(10), spec)
            .unwrap();
        assert_eq!(
            output
                .samples
                .chunks_exact(2)
                .map(|frame| frame[0])
                .collect::<Vec<_>>(),
            [3, 4, 0, 0, 5, 6, 0, 8, 9, 10]
        );
        assert!(!output.missing_audio);

        let mut after_stop = NarrationSound::default();
        after_stop
            .insert(
                started,
                spec,
                AudioBlock {
                    captured_at: Some(started + Duration::from_millis(20)),
                    samples: stereo(&[1]),
                },
            )
            .unwrap();
        assert!(after_stop
            .finish(started, started + Duration::from_millis(10), spec)
            .unwrap()
            .samples
            .is_empty());

        for (missing, warned) in [(49, false), (50, true)] {
            let mut sound = NarrationSound::default();
            sound
                .insert(
                    started,
                    spec,
                    AudioBlock {
                        captured_at: Some(started + Duration::from_millis(missing)),
                        samples: stereo(&[1; 100]),
                    },
                )
                .unwrap();
            let output = sound
                .finish(
                    started,
                    started + Duration::from_millis(missing + 100),
                    spec,
                )
                .unwrap();
            assert_eq!(output.missing_audio, warned);
        }

        let mut invalid = NarrationSound::default();
        assert!(invalid
            .insert(
                started,
                spec,
                AudioBlock {
                    captured_at: None,
                    samples: stereo(&[1])
                }
            )
            .unwrap_err()
            .contains("timestamp"));
        assert!(invalid
            .insert(
                started,
                spec,
                AudioBlock {
                    captured_at: Some(started),
                    samples: vec![1]
                }
            )
            .unwrap_err()
            .contains("invalid audio"));
        assert!(invalid
            .insert(
                started,
                spec,
                AudioBlock {
                    captured_at: Some(Instant::now() + Duration::from_secs(31)),
                    samples: stereo(&[1]),
                }
            )
            .unwrap_err()
            .contains("too far ahead"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn narration_waits_for_late_pre_stop_audio_and_discards_post_stop_audio() {
        let NarrationFixture {
            source,
            samples,
            consumed,
            ..
        } = narration_fixture();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_at = Arc::new(Mutex::new(None));
        let sound = Arc::new(Mutex::new(NarrationSound::default()));
        let (ready, ready_rx) = mpsc::channel();
        let (began, began_rx) = mpsc::channel();
        let (finished, finished_rx) = mpsc::channel();
        let thread = narration_worker(
            stop.clone(),
            stop_at.clone(),
            sound.clone(),
            move |_| Ok(source),
            move |_, ack| ready.send(ack).unwrap(),
            move |at, ack| began.send((at, ack)).unwrap(),
            move |result| finished.send(result).unwrap(),
        );
        ready_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .send(())
            .unwrap();
        let (started, ack) = began_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        ack.send(()).unwrap();
        samples
            .send(Ok(AudioBlock {
                captured_at: Some(started),
                samples: vec![1, 1],
            }))
            .unwrap();
        consumed.recv_timeout(Duration::from_secs(2)).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let ended = Instant::now();
        *stop_at.lock().unwrap() = Some(ended);
        stop.store(true, Ordering::Release);
        std::thread::sleep(Duration::from_millis(30));
        samples
            .send(Ok(AudioBlock {
                captured_at: Some(ended - Duration::from_millis(10)),
                samples: vec![42, -42],
            }))
            .unwrap();
        samples
            .send(Ok(AudioBlock {
                captured_at: Some(ended + Duration::from_millis(5)),
                samples: vec![88, -88],
            }))
            .unwrap();
        assert_eq!(
            finished_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Ok(())
        );
        assert_eq!(join_narration(thread), Ok(()));
        let sound = std::mem::take(&mut *sound.lock().unwrap());
        let pcm = sound
            .finish(
                started,
                ended,
                AudioSpec {
                    sample_rate: 48_000,
                    channels: 2,
                },
            )
            .unwrap()
            .samples;
        assert!(pcm.chunks_exact(2).any(|frame| frame == [42, -42]));
        assert!(!pcm.chunks_exact(2).any(|frame| frame == [88, -88]));
    }

    #[test]
    fn narration_cancel_releases_a_late_source_without_blocking() {
        let NarrationFixture {
            source,
            samples: _samples,
            dropped,
            ..
        } = narration_fixture();
        let stop = Arc::new(AtomicBool::new(false));
        let sound = Arc::new(Mutex::new(NarrationSound::default()));
        let stop_at = Arc::new(Mutex::new(None));
        let (opened, opened_rx) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let (events, events_rx) = mpsc::channel::<&str>();
        let (ready_events, began_events, failed_events) = (events.clone(), events.clone(), events);
        let thread = narration_worker(
            stop.clone(),
            stop_at.clone(),
            sound.clone(),
            move |_| {
                opened.send(()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(2)).unwrap();
                Ok(source)
            },
            move |_, _| ready_events.send("ready").unwrap(),
            move |_, _| began_events.send("began").unwrap(),
            move |_| failed_events.send("failed").unwrap(),
        );
        let mut narration = Narration {
            id: 1,
            images: Vec::new(),
            index: 0,
            started: None,
            marks: Vec::new(),
            spec: None,
            sound,
            stop,
            stop_at,
            finished_at: None,
            finish_error: None,
            thread: Some(thread),
        };
        opened_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let at = Instant::now();
        narration.cancel();
        assert!(
            at.elapsed() < Duration::from_secs(1),
            "cancellation waited for the pending source"
        );
        release.send(()).unwrap();
        dropped.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(events_rx.try_recv().is_err());
    }

    #[test]
    fn narration_cancel_while_waiting_for_ui_releases_source() {
        let NarrationFixture {
            source,
            samples: _samples,
            dropped,
            ..
        } = narration_fixture();
        let stop = Arc::new(AtomicBool::new(false));
        let (ready, ready_rx) = mpsc::channel();
        let thread = narration_worker(
            stop.clone(),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(NarrationSound::default())),
            move |_| Ok(source),
            move |_, ack| ready.send(ack).unwrap(),
            move |_, _| panic!("cancelled narration must not start"),
            move |result| panic!("cancelled narration unexpectedly completed: {result:?}"),
        );
        let _ack = ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        stop.store(true, Ordering::Release);
        assert_eq!(join_narration(thread), Ok(()));
        dropped.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn narration_reports_startup_and_worker_failures() {
        for panic_on_open in [false, true] {
            let (failed, failed_rx) = mpsc::channel();
            let thread = narration_worker(
                Arc::new(AtomicBool::new(false)),
                Arc::new(Mutex::new(None)),
                Arc::new(Mutex::new(NarrationSound::default())),
                move |_| -> Result<FakeNarrationSource, String> {
                    if panic_on_open {
                        panic!("synthetic worker panic");
                    }
                    Err("permission denied".into())
                },
                |_, _| panic!("failed narration cannot become ready"),
                |_, _| panic!("failed narration cannot start"),
                move |result| failed.send(result).unwrap(),
            );
            let error = failed_rx
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .unwrap_err();
            assert!(
                error.contains(if panic_on_open {
                    "synthetic worker panic"
                } else {
                    "permission denied"
                }),
                "{error}"
            );
            assert_eq!(join_narration(thread), Err(error));
        }
    }

    #[test]
    fn narrated_slide_boundaries_do_not_accumulate_rounding_drift() {
        let counts = slide_frame_counts(&[0.051], 100, 30, true).unwrap();
        let mut end = 0usize;
        for (index, count) in counts.iter().enumerate() {
            end += count;
            assert_eq!(end, ((index + 1) as f64 * 0.051 * 30.0).round() as usize);
        }
        assert_eq!(end, 153);
        assert_eq!(
            slide_frame_counts(&[0.051], 2, 30, false).unwrap(),
            [15, 15]
        );
        assert!(slide_frame_counts(&[f64::NAN], 1, 30, true).is_err());
        assert!(slide_frame_counts(&[1.0], 1, 0, true).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn timestamped_narration_round_trips_with_silence_at_the_right_times() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("slide.png"));
                let _ = std::fs::remove_file(self.0.join("narrated.mp4"));
                let _ = std::fs::remove_dir(&self.0);
            }
        }

        let name = format!(
            "jiffshot-narration-timeline-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let scratch = Scratch(std::env::temp_dir().join(name));
        std::fs::create_dir(&scratch.0).unwrap();
        let image = scratch.0.join("slide.png");
        let mut picture = Pixmap::new(32, 24).unwrap();
        picture.fill(tiny_skia::Color::from_rgba8(30, 90, 160, 255));
        picture.save_png(&image).unwrap();

        let spec = AudioSpec {
            sample_rate: 48_000,
            channels: 2,
        };
        let started = Instant::now();
        let tone = (0..14_400)
            .flat_map(|frame| {
                let value = ((frame as f64 * 440.0 * std::f64::consts::TAU
                    / f64::from(spec.sample_rate))
                .sin()
                    * 6_000.0) as i16;
                [value, value]
            })
            .collect();
        let mut sound = NarrationSound::default();
        sound
            .insert(
                started,
                spec,
                AudioBlock {
                    samples: tone,
                    captured_at: Some(started + Duration::from_millis(200)),
                },
            )
            .unwrap();
        let output = sound
            .finish(started, started + Duration::from_secs(1), spec)
            .unwrap();
        assert!(output.missing_audio);
        let pcm = output.samples;
        let path = scratch.0.join("narrated.mp4");
        slideshow(&[image], &path, &[1.0], Some((spec, pcm)), |_| {}).unwrap();

        let mut reader = Reader::open(&path).unwrap();
        reader.select_video(false).unwrap();
        reader.select_audio(true).unwrap();
        reader.seek(0).unwrap();
        let mut decoded = vec![0i16; spec.sample_rate as usize * spec.channels as usize];
        while let Some((time, block)) = reader.next_audio().unwrap() {
            let first = ((i128::from(time) * i128::from(spec.sample_rate)
                + i128::from(HNS_PER_SECOND) / 2)
                / i128::from(HNS_PER_SECOND))
            .max(0) as usize
                * spec.channels as usize;
            let count = block.len().min(decoded.len().saturating_sub(first));
            if count > 0 {
                decoded[first..first + count].copy_from_slice(&block[..count]);
            }
        }
        let rms = |from: usize, to: usize| {
            let samples = &decoded[from * 48 * 2..to * 48 * 2];
            (samples
                .iter()
                .map(|sample| f64::from(*sample).powi(2))
                .sum::<f64>()
                / samples.len() as f64)
                .sqrt()
        };
        assert!(rms(50, 150) < 200.0, "the initial gap must remain silent");
        assert!(
            rms(250, 450) > 2_000.0,
            "the captured interval must contain audio"
        );
        assert!(
            rms(650, 900) < 200.0,
            "the interval after capture must remain silent"
        );
    }

    #[test]
    fn edited_video_preserves_audio_at_trim_and_cut_boundaries() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                for name in [
                    "slide.png",
                    "blue.png",
                    "source.mp4",
                    "trim.mp4",
                    "cut.mp4",
                    "multiple.mp4",
                    "cuts.gif",
                ] {
                    let _ = std::fs::remove_file(self.0.join(name));
                }
                let _ = std::fs::remove_dir(&self.0);
            }
        }

        let name = format!(
            "jiffshot-video-audio-edits-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let scratch = Scratch(std::env::temp_dir().join(name));
        std::fs::create_dir(&scratch.0).unwrap();
        let image = scratch.0.join("slide.png");
        let mut picture = Pixmap::new(160, 120).unwrap();
        picture.fill(tiny_skia::Color::from_rgba8(220, 20, 20, 255));
        picture.save_png(&image).unwrap();
        let blue = scratch.0.join("blue.png");
        picture.fill(tiny_skia::Color::from_rgba8(20, 20, 220, 255));
        picture.save_png(&blue).unwrap();
        let spec = AudioSpec {
            sample_rate: 48_000,
            channels: 2,
        };
        let pcm = (0..spec.sample_rate as usize * 3)
            .flat_map(|frame| {
                let frequency = if frame < spec.sample_rate as usize * 3 / 2 {
                    440.0
                } else {
                    880.0
                };
                let value = ((frame as f64 * frequency * std::f64::consts::TAU
                    / f64::from(spec.sample_rate))
                .sin()
                    * 8_000.0) as i16;
                [value, value]
            })
            .collect();
        let source = scratch.0.join("source.mp4");
        slideshow(
            &[image, blue],
            &source,
            &[1.5, 1.5],
            Some((spec, pcm)),
            |_| {},
        )
        .unwrap();

        let trim = scratch.0.join("trim.mp4");
        export_mp4(&source, &trim, (0.413, 1.713), |_| {}).expect("export trimmed audio");
        let cut = scratch.0.join("cut.mp4");
        export_segments(
            &[(source.clone(), 0.0, 0.91), (source.clone(), 1.73, 2.77)],
            &cut,
            true,
            |_| {},
        )
        .expect("export cut audio");

        let samples = |path: &Path, duration: f64| {
            let mut reader = Reader::open(path).unwrap();
            assert_eq!(reader.audio, Some(spec));
            reader.select_video(false).unwrap();
            reader.select_audio(true).unwrap();
            reader.seek(0).unwrap();
            let mut decoded = vec![
                0i16;
                (duration * f64::from(spec.sample_rate)).ceil() as usize
                    * spec.channels as usize
            ];
            while let Some((time, block)) = reader.next_audio().unwrap() {
                let first = ((i128::from(time) * i128::from(spec.sample_rate)
                    + i128::from(HNS_PER_SECOND) / 2)
                    / i128::from(HNS_PER_SECOND))
                .max(0) as usize
                    * spec.channels as usize;
                let count = block.len().min(decoded.len().saturating_sub(first));
                if count > 0 {
                    decoded[first..first + count].copy_from_slice(&block[..count]);
                }
            }
            decoded
        };
        let rms = |samples: &[i16], start: f64, end: f64| {
            let first = (start * f64::from(spec.sample_rate)) as usize * spec.channels as usize;
            let last = (end * f64::from(spec.sample_rate)) as usize * spec.channels as usize;
            let block = &samples[first..last];
            (block
                .iter()
                .map(|sample| f64::from(*sample).powi(2))
                .sum::<f64>()
                / block.len() as f64)
                .sqrt()
        };
        let tone = |samples: &[i16], start: f64, end: f64, frequency: f64| {
            let first = (start * f64::from(spec.sample_rate)) as usize;
            let last = (end * f64::from(spec.sample_rate)) as usize;
            let (mut sin, mut cos) = (0.0, 0.0);
            for frame in first..last {
                let phase =
                    frame as f64 * frequency * std::f64::consts::TAU / f64::from(spec.sample_rate);
                let sample = f64::from(samples[frame * spec.channels as usize]);
                sin += sample * phase.sin();
                cos += sample * phase.cos();
            }
            sin.hypot(cos)
        };
        let trimmed = samples(&trim, 1.30);
        // Check just inside the trim; the AAC encoder may add priming and padding at the edges.
        for (start, end) in [(0.06, 0.07), (1.23, 1.24)] {
            let level = rms(&trimmed, start, end);
            assert!(
                level > 2_000.0,
                "trimmed audio is missing at {start:.3} s: RMS {level:.1}"
            );
        }
        assert!(tone(&trimmed, 0.70, 0.80, 440.0) > 3.0 * tone(&trimmed, 0.70, 0.80, 880.0));
        assert!(tone(&trimmed, 1.15, 1.25, 880.0) > 3.0 * tone(&trimmed, 1.15, 1.25, 440.0));
        let cut_audio = samples(&cut, 1.95);
        for (start, end) in [
            (0.88, 0.89),
            (0.90, 0.905),
            (0.915, 0.92),
            (0.93, 0.94),
            (1.92, 1.93),
        ] {
            let level = rms(&cut_audio, start, end);
            assert!(
                level > 2_000.0,
                "cut audio is missing at {start:.3} s: RMS {level:.1}"
            );
        }
        assert!(tone(&cut_audio, 0.70, 0.80, 440.0) > 3.0 * tone(&cut_audio, 0.70, 0.80, 880.0));
        assert!(tone(&cut_audio, 1.00, 1.10, 880.0) > 3.0 * tone(&cut_audio, 1.00, 1.10, 440.0));

        let mut edits = Timeline::new(hns(3.0)).unwrap();
        edits.cut(hns(0.4), hns(0.8), 1).unwrap();
        edits.cut(hns(0.8), hns(1.4), 1).unwrap();
        let mut preview = PlaybackAudio::open(&source, edits.spans()).unwrap();
        let mut preview_pcm = Vec::new();
        while let Some(pcm) = preview.next().unwrap() {
            preview_pcm.extend(pcm);
        }
        assert!(
            (preview_pcm.len() as i64 - i64::from(spec.sample_rate) * 4).abs() < 4_800,
            "preview must contain two seconds of stereo audio, not the removed sections"
        );
        assert!(tone(&preview_pcm, 0.6, 0.7, 440.0) > 3.0 * tone(&preview_pcm, 0.6, 0.7, 880.0));
        assert!(tone(&preview_pcm, 1.0, 1.1, 880.0) > 3.0 * tone(&preview_pcm, 1.0, 1.1, 440.0));
        let multiple = scratch.0.join("multiple.mp4");
        let pieces = edits
            .spans()
            .iter()
            .map(|piece| (source.clone(), seconds(piece.start), seconds(piece.end)))
            .collect::<Vec<_>>();
        export_segments(&pieces, &multiple, true, |_| {}).unwrap();
        let exported_audio = samples(&multiple, 2.0);
        assert!(
            tone(&exported_audio, 0.6, 0.7, 440.0) > 3.0 * tone(&exported_audio, 0.6, 0.7, 880.0)
        );
        assert!(
            tone(&exported_audio, 1.0, 1.1, 880.0) > 3.0 * tone(&exported_audio, 1.0, 1.1, 440.0)
        );
        let mut movie = Reader::open(&multiple).unwrap();
        assert!(
            (seconds(movie.duration) - 2.0).abs() < 0.12,
            "edited duration must match the preview"
        );
        for (at, channel) in [(0.2, 2), (1.4, 0)] {
            let frame = movie
                .frame_at(hns(at))
                .unwrap()
                .expect("an edited video frame");
            let pixel = &frame.bgra[(12 * frame.width as usize + 16) * 4..][..4];
            assert!(
                pixel[channel] > 170,
                "the expected source clip must appear at {at}: {pixel:?}"
            );
            assert!(
                pixel[2 - channel] < 70,
                "removed source content must not appear at {at}: {pixel:?}"
            );
        }
        let gif = scratch.0.join("cuts.gif");
        export_gif(
            &source,
            &gif,
            edits.spans(),
            GifOptions {
                fps: 10.0,
                max_width: 160,
                looped: false,
                fade: false,
                dither: false,
            },
            |_| {},
        )
        .unwrap();
        use image::AnimationDecoder;
        let decoder = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(
            std::fs::File::open(gif).unwrap(),
        ))
        .unwrap();
        let frames = decoder.into_frames().collect_frames().unwrap();
        assert_eq!(
            frames.len(),
            20,
            "GIF must contain only the two retained seconds"
        );
        let red = frames[0].buffer().get_pixel(16, 12).0;
        let blue = frames[15].buffer().get_pixel(16, 12).0;
        assert!(
            red[0] > 170 && red[2] < 70,
            "the first retained clip must be red: {red:?}"
        );
        assert!(
            blue[2] > 170 && blue[0] < 70,
            "the last retained clip must be blue: {blue:?}"
        );
        assert!(
            (seconds(Reader::open(&source).unwrap().duration) - 3.0).abs() < 0.12,
            "the source must remain unchanged"
        );
    }
}

#[cfg(target_os = "macos")]
#[path = "video/sound_macos.rs"]
mod sound;

#[cfg(target_os = "linux")]
#[path = "video/sound_linux.rs"]
mod sound;

#[cfg(target_os = "macos")]
#[path = "video/narration_selftest.rs"]
pub(crate) mod narration_selftest;

/// Playback sound through the wave-out API.
#[cfg(windows)]
mod sound {
    use super::{PlaybackAudio, Span};
    use std::collections::VecDeque;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::Duration;
    use windows_sys::Win32::Media::Audio::{
        waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutSetVolume,
        waveOutUnprepareHeader, waveOutWrite, CALLBACK_NULL, HWAVEOUT, WAVEFORMATEX, WAVEHDR,
        WAVE_MAPPER,
    };

    const WHDR_DONE: u32 = 1;

    /// A queued block: the header and the samples it points at, kept in
    /// place until the device is done with them.
    type Block = (Box<WAVEHDR>, Vec<i16>);

    /// Plays `path`'s sound from `from` to `end` seconds until `stop`.
    pub fn play(path: &Path, pieces: &[Span], stop: &AtomicBool, volume: &AtomicU32) {
        if let Err(error) = play_inner(path, pieces, stop, volume) {
            crate::app::post(move |app| app.set_status(format!("Audio playback failed: {error}")));
        }
    }

    fn play_inner(
        path: &Path,
        pieces: &[Span],
        stop: &AtomicBool,
        volume: &AtomicU32,
    ) -> Result<(), String> {
        let mut reader = PlaybackAudio::open(path, pieces)?;
        let spec = reader.spec;

        let channels = spec.channels as u16;
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: channels,
            nSamplesPerSec: spec.sample_rate,
            nAvgBytesPerSec: spec.sample_rate * channels as u32 * 2,
            nBlockAlign: channels * 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut out: HWAVEOUT = std::ptr::null_mut();
        // SAFETY: the format outlives the call; no callback.
        let status = unsafe { waveOutOpen(&mut out, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
        if status != 0 {
            return Err(format!(
                "Could not open the audio device (status {status})."
            ));
        }
        let header_size = std::mem::size_of::<WAVEHDR>() as u32;
        let mut queued: VecDeque<Block> = VecDeque::new();
        let release = |q: &mut VecDeque<Block>, all: bool| {
            while let Some((h, _)) = q.front_mut() {
                if !all && h.dwFlags & WHDR_DONE == 0 {
                    break;
                }
                // SAFETY: a header prepared on this device.
                unsafe { waveOutUnprepareHeader(out, &mut **h, header_size) };
                q.pop_front();
            }
        };
        let mut level = u32::MAX;
        let mut failure = None;
        while !stop.load(Ordering::Acquire) {
            let v = volume.load(Ordering::Acquire).min(0xFFFF);
            if v != level {
                level = v;
                // SAFETY: an open device.
                unsafe { waveOutSetVolume(out, v | (v << 16)) };
            }
            release(&mut queued, false);
            if queued.len() >= 8 {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            let pcm = match reader.next() {
                Ok(Some(pcm)) => pcm,
                Ok(None) => break,
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            };
            // SAFETY: a zeroed header is valid before it is filled in.
            let mut header: Box<WAVEHDR> = Box::new(unsafe { std::mem::zeroed() });
            header.lpData = pcm.as_ptr() as *mut u8;
            header.dwBufferLength = (pcm.len() * 2) as u32;
            // SAFETY: the header and its samples stay in `queued` until
            // they are unprepared.
            let ok = unsafe {
                waveOutPrepareHeader(out, &mut *header, header_size) == 0
                    && waveOutWrite(out, &mut *header, header_size) == 0
            };
            queued.push_back((header, pcm));
            if !ok {
                failure = Some("Could not queue the video's audio.".into());
                break;
            }
        }
        // Let what is queued finish playing, unless stopped.
        while !stop.load(Ordering::Acquire)
            && queued.iter().any(|(h, _)| h.dwFlags & WHDR_DONE == 0)
        {
            std::thread::sleep(Duration::from_millis(15));
        }
        // SAFETY: stops the device, frees what it held, then closes it.
        unsafe { waveOutReset(out) };
        release(&mut queued, true);
        unsafe { waveOutClose(out) };
        failure.map_or(Ok(()), Err)
    }
}
