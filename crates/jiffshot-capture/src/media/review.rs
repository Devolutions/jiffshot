//! Reading a recording without playing it: stills where the picture changed
//! or at chosen times, a contact sheet of them, and where the soundtrack has
//! sound. Everything is decoded by the platform reader, so no external tools
//! are needed.

use super::post::{to_pixmap, ExportError, Output};
use super::{Reader, VideoFrame, HNS_PER_SECOND};
use jiffshot_doc::text::{self, Align, TextStyle};
use jiffshot_doc::{Pixmap, Rgba};
use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

type Result<T> = std::result::Result<T, ExportError>;

fn error(message: impl Into<String>) -> ExportError {
    ExportError::from(message.into())
}

/// The share of the picture that must change for a new scene when no
/// threshold is given.
pub const DEFAULT_SCENE_THRESHOLD: f64 = 0.005;

/// A cell counts as changed when its mean brightness moves by more than this
/// (0..255), which ignores compression noise but not a typed character...
const CELL_TOLERANCE: f32 = 3.0;
/// ...or when one of its color channels moves by more than this: color is
/// noisier (H.264 halves its resolution), but a pale highlight on a light
/// background of the same brightness still counts.
const CELL_COLOR_TOLERANCE: f32 = 12.0;
/// The grid compared for scene changes is at most this many cells across.
const GRID_CELLS: u32 = 128;
/// A change is kept once the picture has been still for this long...
const SETTLE_SECONDS: f64 = 0.3;
/// ...or once it has been changing for this long (scrolling, video, typing).
const MAX_CHANGE_SECONDS: f64 = 2.0;
/// Targets further apart than this are reached by seeking instead of decoding.
const SEEK_GAP_SECONDS: f64 = 3.0;
/// At most this many brief changes are reported.
const MAX_BRIEF_CHANGES: usize = 200;

/// How stills are picked.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// The first frame, then each frame where at least `threshold` of the
    /// picture (0..1] changed from the last kept still, once it settles.
    Scenes { threshold: f64, from: f64, to: f64 },
    /// The frame showing at each of these source times, in seconds.
    Times(Vec<f64>),
}

/// Where stills go.
#[derive(Clone, Debug)]
pub struct FramesDir {
    pub path: PathBuf,
    /// Replace stills and an index left by an earlier run in this folder.
    pub replace: bool,
}

/// A contact sheet: numbered thumbnails with their times, in one PNG.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub path: PathBuf,
    /// Thumbnails per row; chosen from the count when absent.
    pub columns: Option<u32>,
    pub thumb_width: u32,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub pick: Pick,
    /// At most this many stills; scenes past it are reported as truncated.
    pub max_frames: usize,
    /// Scale stills down to at most this width.
    pub max_width: Option<u32>,
    pub frames: Option<FramesDir>,
    pub sheet: Option<Sheet>,
}

/// One kept still.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Still {
    /// 1-based; also the number on the contact sheet.
    pub index: usize,
    /// Source time of the decoded frame, in seconds.
    pub time: f64,
    /// The requested time, for picks by time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested: Option<f64>,
    /// When the change that led to this still began (scenes).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<f64>,
    /// Share of the picture that differs from the previous still (scenes).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
}

/// A change that came and went before it settled: a flicker, a tooltip, a
/// transient frame. No still is kept for it.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BriefChange {
    pub from: f64,
    pub to: f64,
    /// The largest share of the picture it changed.
    pub changed: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SheetInfo {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Extraction {
    pub frames: Vec<Still>,
    /// Scenes only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief_changes: Option<Vec<BriefChange>>,
    /// More scene changes followed than `max_frames` allowed.
    pub truncated: bool,
    /// Where to start a follow-up run (`from`) after truncation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_from: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<SheetInfo>,
}

/// The name a still is saved under: its number and source time.
pub fn still_name(index: usize, time: f64) -> String {
    format!("frame-{index:04}-{time:.3}s.png")
}

/// Stills and an index written by an earlier run into `dir`.
pub fn existing_outputs(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        if managed_name(&entry.file_name(), false) && entry.file_type()?.is_file() {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

fn managed_name(name: &std::ffi::OsStr, ignore_case: bool) -> bool {
    let name = name.to_string_lossy();
    let name = if ignore_case {
        name.to_ascii_lowercase().into()
    } else {
        name
    };
    name == "frames.json"
        || (name.starts_with("frame-")
            && name.len() > 10
            && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".png"))
}

pub struct PreparedExtraction {
    pub metadata: Extraction,
    source: PathBuf,
    frames: Option<(FramesDir, tempfile::TempDir)>,
    sheet: Option<Output>,
}

/// Decodes and stages the selected stills and contact sheet without replacing
/// any existing outputs.
///
/// # Errors
/// Fails when the video cannot be decoded, an output cannot be written, or
/// `cancelled` returns true.
pub fn prepare(
    source: &Path,
    options: &Options,
    cancelled: &dyn Fn() -> bool,
) -> Result<PreparedExtraction> {
    if options.frames.is_none() && options.sheet.is_none() {
        return Err(error(
            "give a folder for the stills, a contact sheet, or both",
        ));
    }
    if options.max_frames == 0 {
        return Err(error("max_frames must be at least 1"));
    }
    let mut reader =
        Reader::open(source).map_err(|e| error(format!("{}: {e}", source.display())))?;
    let half = half_frame(reader.fps);
    let duration = seconds(reader.duration.max(0));
    let staging = options
        .frames
        .as_ref()
        .map(|dir| stage_frames(&dir.path))
        .transpose()?;
    let mut sink = Sink {
        options,
        staging,
        stills: Vec::new(),
        thumbs: Vec::new(),
    };
    let mut truncated = false;
    let mut next_from = None;
    let mut brief = None;
    match &options.pick {
        Pick::Times(times) => {
            if times.len() > options.max_frames {
                return Err(error(format!(
                    "{} times were requested but at most {} stills are allowed",
                    times.len(),
                    options.max_frames
                )));
            }
            pick_times(&mut reader, half, times, &mut sink, cancelled)?;
        }
        Pick::Scenes {
            threshold,
            from,
            to,
        } => {
            let outcome = pick_scenes(
                &mut reader,
                half,
                (*threshold, *from, *to),
                &mut sink,
                cancelled,
            )?;
            truncated = outcome.next_from.is_some();
            next_from = outcome.next_from;
            brief = Some(outcome.brief);
        }
    }
    drop(reader);
    if sink.stills.is_empty() {
        return Err(error("no frames were decoded in the requested range"));
    }

    let sheet = match &options.sheet {
        Some(sheet) => Some(write_sheet(source, sheet, &sink.thumbs, duration)?),
        None => None,
    };
    let (sheet_info, sheet) = match sheet {
        Some((info, output)) => (Some(info), Some(output)),
        None => (None, None),
    };
    Ok(PreparedExtraction {
        metadata: Extraction {
            frames: sink.stills,
            brief_changes: brief,
            truncated,
            next_from,
            sheet: sheet_info,
        },
        source: source.to_path_buf(),
        frames: options.frames.clone().zip(sink.staging),
        sheet,
    })
}

fn half_frame(fps: f64) -> i64 {
    let fps = if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        30.0
    };
    (HNS_PER_SECOND as f64 / fps / 2.0) as i64
}

fn seconds(time: i64) -> f64 {
    time as f64 / HNS_PER_SECOND as f64
}

fn hns(seconds: f64) -> i64 {
    (seconds * HNS_PER_SECOND as f64).round() as i64
}

fn check(cancelled: &dyn Fn() -> bool) -> Result<()> {
    if cancelled() {
        Err(error("frame extraction cancelled"))
    } else {
        Ok(())
    }
}

/// Collects kept stills: saves each into staging and keeps a thumbnail.
struct Sink<'a> {
    options: &'a Options,
    staging: Option<tempfile::TempDir>,
    stills: Vec<Still>,
    thumbs: Vec<(Pixmap, usize, f64)>,
}

impl Sink<'_> {
    fn keep(
        &mut self,
        frame: &VideoFrame,
        requested: Option<f64>,
        change: Option<(f64, f64)>,
    ) -> Result<()> {
        let index = self.stills.len() + 1;
        let time = seconds(frame.time.max(0));
        let mut file = None;
        let (mut width, mut height) = (frame.width, frame.height);
        if let Some(staging) = &self.staging {
            let still = match self.options.max_width {
                Some(max) if max < frame.width => scaled(frame, max),
                _ => to_pixmap(frame),
            }
            .ok_or_else(|| error("invalid decoded frame"))?;
            (width, height) = (still.width(), still.height());
            let name = still_name(index, time);
            let path = staging.path().join(&name);
            still
                .save_png(&path)
                .map_err(|e| error(format!("cannot write {}: {e}", path.display())))?;
            file = self.options.frames.as_ref().map(|dir| dir.path.join(name));
        }
        if let Some(sheet) = &self.options.sheet {
            let thumb = scaled(frame, sheet.thumb_width.min(frame.width).max(1))
                .ok_or_else(|| error("invalid decoded frame"))?;
            self.thumbs.push((thumb, index, time));
        }
        self.stills.push(Still {
            index,
            time,
            requested,
            changed_at: change.map(|(at, _)| at),
            changed: change.map(|(_, share)| (share * 10_000.0).round() / 10_000.0),
            file,
            width,
            height,
        });
        Ok(())
    }
}

/// Keeps the frame showing at each time. Nearby times are reached by
/// decoding forward; distant ones by seeking. A frame is kept once even when
/// several times land on it.
fn pick_times(
    reader: &mut Reader,
    half: i64,
    times: &[f64],
    sink: &mut Sink,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let mut current: Option<VideoFrame> = None;
    let mut ended = false;
    let mut last_kept: Option<i64> = None;
    for &requested in times {
        check(cancelled)?;
        let target = hns(requested);
        let far = current
            .as_ref()
            .is_none_or(|frame| target > frame.time + hns(SEEK_GAP_SECONDS));
        if far {
            reader.seek(target)?;
            current = None;
            ended = false;
        }
        while !ended
            && current
                .as_ref()
                .is_none_or(|frame| frame.time + half < target)
        {
            check(cancelled)?;
            match reader.next_video()? {
                Some(frame) => current = Some(frame),
                None => ended = true,
            }
        }
        let Some(frame) = current.as_ref() else {
            break;
        };
        if last_kept == Some(frame.time) {
            continue;
        }
        last_kept = Some(frame.time);
        sink.keep(frame, Some(requested), None)?;
    }
    Ok(())
}

struct ScenesOutcome {
    brief: Vec<BriefChange>,
    next_from: Option<f64>,
}

/// A change waiting to settle.
struct Pending {
    frame: VideoFrame,
    signature: Signature,
    started: f64,
    quiet_since: f64,
    peak: f64,
}

fn pick_scenes(
    reader: &mut Reader,
    half: i64,
    (threshold, from, to): (f64, f64, f64),
    sink: &mut Sink,
    cancelled: &dyn Fn() -> bool,
) -> Result<ScenesOutcome> {
    if from > 0.0 {
        reader.seek(hns(from))?;
    }
    let (from, to) = (hns(from), hns(to));
    // Consecutive frames this similar count as a still picture, so a moving
    // pointer or a blinking caret does not keep a change from settling.
    let quiet = threshold / 4.0;
    let mut detector = SceneDetector::new(threshold, quiet);
    let mut outcome = ScenesOutcome {
        brief: Vec::new(),
        next_from: None,
    };
    while let Some(frame) = reader.next_video()? {
        check(cancelled)?;
        if frame.time + half < from {
            continue;
        }
        if frame.time >= to {
            break;
        }
        match detector.push(frame) {
            Step::None => {}
            Step::Keep(frame, change) => {
                if sink.stills.len() >= sink.options.max_frames {
                    outcome.next_from = Some(change.map_or(seconds(frame.time), |(at, _)| at));
                    return Ok(outcome);
                }
                sink.keep(&frame, None, change)?;
            }
            Step::Brief(change) => {
                if outcome.brief.len() < MAX_BRIEF_CHANGES {
                    outcome.brief.push(change);
                }
            }
        }
    }
    match detector.finish() {
        Step::Keep(frame, change) => {
            if sink.stills.len() >= sink.options.max_frames {
                outcome.next_from = Some(change.map_or(seconds(frame.time), |(at, _)| at));
            } else {
                sink.keep(&frame, None, change)?;
            }
        }
        Step::Brief(change) if outcome.brief.len() < MAX_BRIEF_CHANGES => {
            outcome.brief.push(change)
        }
        _ => {}
    }
    Ok(outcome)
}

enum Step {
    None,
    /// Keep this frame; for later scenes, when its change began and how much changed.
    Keep(VideoFrame, Option<(f64, f64)>),
    Brief(BriefChange),
}

/// Finds the frames where the picture changed and then settled.
struct SceneDetector {
    threshold: f64,
    quiet: f64,
    kept: Option<Signature>,
    previous: Option<Signature>,
    pending: Option<Pending>,
}

impl SceneDetector {
    fn new(threshold: f64, quiet: f64) -> Self {
        Self {
            threshold,
            quiet,
            kept: None,
            previous: None,
            pending: None,
        }
    }

    fn push(&mut self, frame: VideoFrame) -> Step {
        let signature = Signature::of(&frame);
        let at = seconds(frame.time.max(0));
        let moving = self
            .previous
            .as_ref()
            .is_none_or(|previous| previous.changed(&signature) >= self.quiet);
        self.previous = Some(signature.clone());
        let Some(kept) = &self.kept else {
            self.kept = Some(signature);
            return Step::Keep(frame, None);
        };
        let away = kept.changed(&signature);
        match &mut self.pending {
            None => {
                if away >= self.threshold {
                    self.pending = Some(Pending {
                        frame,
                        signature,
                        started: at,
                        quiet_since: at,
                        peak: away,
                    });
                }
                Step::None
            }
            Some(pending) => {
                pending.frame = frame;
                pending.signature = signature;
                pending.peak = pending.peak.max(away);
                if moving {
                    pending.quiet_since = at;
                }
                if at - pending.quiet_since >= SETTLE_SECONDS
                    || at - pending.started >= MAX_CHANGE_SECONDS
                {
                    self.resolve()
                } else {
                    Step::None
                }
            }
        }
    }

    /// Ends the pending change: a still when it stayed, else a brief change.
    fn resolve(&mut self) -> Step {
        let Some(pending) = self.pending.take() else {
            return Step::None;
        };
        let Some(kept) = &self.kept else {
            return Step::None;
        };
        let away = kept.changed(&pending.signature);
        if away >= self.threshold {
            self.kept = Some(pending.signature);
            Step::Keep(pending.frame, Some((pending.started, away)))
        } else {
            Step::Brief(BriefChange {
                from: pending.started,
                to: pending.quiet_since,
                changed: (pending.peak * 10_000.0).round() / 10_000.0,
            })
        }
    }

    fn finish(&mut self) -> Step {
        self.resolve()
    }
}

/// Mean color of each cell of a coarse grid over the picture. Color, not
/// just brightness, so a pale highlight on a light background still counts.
#[derive(Clone, Debug, PartialEq)]
struct Signature {
    width: u32,
    height: u32,
    cells: Vec<[f32; 3]>,
}

impl Signature {
    fn of(frame: &VideoFrame) -> Self {
        let (w, h) = (frame.width as usize, frame.height as usize);
        if w == 0 || h == 0 || frame.bgra.len() < w * h * 4 {
            return Self {
                width: frame.width,
                height: frame.height,
                cells: Vec::new(),
            };
        }
        let cell = (frame.width.max(frame.height).div_ceil(GRID_CELLS)).max(1) as usize;
        let (columns, rows) = (w.div_ceil(cell), h.div_ceil(cell));
        let mut sums = vec![[0u32; 3]; columns * rows];
        for y in 0..h {
            let row = &frame.bgra[y * w * 4..(y + 1) * w * 4];
            let base = (y / cell) * columns;
            for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                let sum = &mut sums[base + x / cell];
                sum[0] += u32::from(pixel[0]);
                sum[1] += u32::from(pixel[1]);
                sum[2] += u32::from(pixel[2]);
            }
        }
        let cells = sums
            .iter()
            .enumerate()
            .map(|(i, sum)| {
                let (column, row) = (i % columns, i / columns);
                let area = ((w - column * cell).min(cell) * (h - row * cell).min(cell)) as f32;
                sum.map(|channel| channel as f32 / area)
            })
            .collect();
        Self {
            width: frame.width,
            height: frame.height,
            cells,
        }
    }

    /// The share of cells whose color moved, from 0 to 1.
    fn changed(&self, other: &Signature) -> f64 {
        if self.width != other.width
            || self.height != other.height
            || self.cells.len() != other.cells.len()
        {
            return 1.0;
        }
        if self.cells.is_empty() {
            return 0.0;
        }
        let moved = self
            .cells
            .iter()
            .zip(&other.cells)
            .filter(|(a, b)| {
                (luma(a) - luma(b)).abs() > CELL_TOLERANCE
                    || a.iter()
                        .zip(b.iter())
                        .any(|(a, b)| (a - b).abs() > CELL_COLOR_TOLERANCE)
            })
            .count();
        moved as f64 / self.cells.len() as f64
    }
}

/// Brightness of a mean BGR color.
fn luma([b, g, r]: &[f32; 3]) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

/// Scales a frame down to `width` by averaging the pixels each one covers,
/// which keeps small screen text readable.
fn scaled(frame: &VideoFrame, width: u32) -> Option<Pixmap> {
    let (sw, sh) = (frame.width as usize, frame.height as usize);
    if sw == 0 || sh == 0 || width == 0 || frame.bgra.len() < sw * sh * 4 {
        return None;
    }
    if width as usize >= sw {
        return to_pixmap(frame);
    }
    let dw = width as usize;
    let dh = ((sh as f64 * dw as f64 / sw as f64).round() as usize).max(1);
    let mut rgba = Vec::with_capacity(dw * dh * 4);
    for oy in 0..dh {
        let (y0, y1) = (oy * sh / dh, ((oy + 1) * sh / dh).max(oy * sh / dh + 1));
        for ox in 0..dw {
            let (x0, x1) = (ox * sw / dw, ((ox + 1) * sw / dw).max(ox * sw / dw + 1));
            let mut sum = [0u32; 3];
            for y in y0..y1 {
                let row = &frame.bgra[(y * sw + x0) * 4..(y * sw + x1) * 4];
                for pixel in row.as_chunks::<4>().0 {
                    sum[0] += u32::from(pixel[2]);
                    sum[1] += u32::from(pixel[1]);
                    sum[2] += u32::from(pixel[0]);
                }
            }
            let count = ((y1 - y0) * (x1 - x0)) as u32;
            rgba.extend_from_slice(&[
                ((sum[0] + count / 2) / count) as u8,
                ((sum[1] + count / 2) / count) as u8,
                ((sum[2] + count / 2) / count) as u8,
                255,
            ]);
        }
    }
    Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(dw as u32, dh as u32)?)
}

fn stage_frames(destination: &Path) -> Result<tempfile::TempDir> {
    if !destination.is_absolute() {
        return Err(error("the stills folder must be an absolute path"));
    }
    fs::create_dir_all(destination)
        .map_err(|e| error(format!("cannot create {}: {e}", destination.display())))?;
    Ok(tempfile::Builder::new()
        .prefix(".jiffshot-frames-")
        .tempdir_in(destination)?)
}

impl PreparedExtraction {
    /// Publishes an export with its serialized index, restoring prior stills
    /// and index if any move or contact sheet replacement fails.
    pub fn publish(self, index: Option<&[u8]>, cancelled: &dyn Fn() -> bool) -> Result<()> {
        static PUBLISH: Mutex<()> = Mutex::new(());
        let _guard = PUBLISH
            .lock()
            .map_err(|_| error("frame publication lock poisoned"))?;
        check(cancelled)?;
        let Some((dir, staging)) = self.frames else {
            return self.sheet.map_or(Ok(()), Output::publish);
        };
        if let Some(sheet) = &self.metadata.sheet {
            if sheet
                .path
                .file_name()
                .is_some_and(|name| managed_name(name, cfg!(any(windows, target_os = "macos"))))
                && sheet.path.parent().map(fs::canonicalize).transpose()?
                    == Some(fs::canonicalize(&dir.path)?)
            {
                return Err(error(
                    "the contact sheet cannot use a still's name in the stills folder",
                ));
            }
        }
        let earlier = existing_outputs(&dir.path)?;
        if !dir.replace && !earlier.is_empty() {
            return Err(error(format!(
                "{} already holds stills from an earlier run",
                dir.path.display()
            )));
        }
        let source = fs::canonicalize(&self.source)?;
        for path in &earlier {
            if fs::canonicalize(path)? == source {
                return Err(error("output must not overwrite an input"));
            }
        }
        let index_path = dir.path.join("frames.json");
        fs::write(
            staging.path().join("frames.json"),
            index.ok_or_else(|| error("missing frame index"))?,
        )?;
        let destinations = self
            .metadata
            .frames
            .iter()
            .filter_map(|still| still.file.as_ref())
            .chain(std::iter::once(&index_path));
        for path in destinations.clone() {
            match fs::symlink_metadata(path) {
                Ok(metadata) if dir.replace && metadata.is_file() && earlier.contains(path) => {}
                Ok(_) => return Err(error(format!("cannot replace {}", path.display()))),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        let backup = staging.path().join("previous");
        fs::create_dir(&backup)?;
        let mut originals = Vec::new();
        let mut published = Vec::new();
        let outcome = (|| {
            for path in earlier {
                let saved = backup.join(path.file_name().expect("directory entry filename"));
                move_output(&path, &saved)?;
                originals.push((saved, path));
            }
            for path in destinations {
                let staged = staging
                    .path()
                    .join(path.file_name().expect("output filename"));
                move_output(&staged, path)?;
                published.push((path, staged));
            }
            // The sheet is atomically replaced on its own volume and is the
            // last operation that can fail.
            self.sheet.map_or(Ok(()), Output::publish)
        })();
        if let Err(cause) = outcome {
            let failures: Vec<_> = published
                .into_iter()
                .rev()
                .map(|(from, to)| move_output(from, &to))
                .chain(
                    originals
                        .into_iter()
                        .rev()
                        .map(|(from, to)| move_output(&from, &to)),
                )
                .filter_map(|result| result.err())
                .map(|e| e.to_string())
                .collect();
            if failures.is_empty() {
                return Err(cause);
            }
            let retained = staging.keep();
            return Err(error(format!(
                "{cause}; rollback incomplete: {}; recovery files retained at {}",
                failures.join("; "),
                retained.display()
            )));
        }
        staging
            .close()
            .unwrap_or_else(|e| eprintln!("could not clean up frame export staging: {e}"));
        Ok(())
    }
}

fn move_output(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to).map_err(|e| {
        error(format!(
            "cannot move {} to {}: {e}",
            from.display(),
            to.display()
        ))
    })
}

/// `m:ss.ss`, or `h:mm:ss.s` past an hour.
pub fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0);
    let hours = (seconds / 3600.0).floor();
    if hours >= 1.0 {
        let rest = seconds - hours * 3600.0;
        format!(
            "{}:{:02}:{:04.1}",
            hours as u64,
            (rest / 60.0).floor() as u64,
            rest % 60.0
        )
    } else {
        format!(
            "{}:{:05.2}",
            (seconds / 60.0).floor() as u64,
            seconds % 60.0
        )
    }
}

const SHEET_BACKGROUND: Rgba = Rgba::rgb(0x1E, 0x1E, 0x1E);
const SHEET_LABEL: Rgba = Rgba::rgb(0xF2, 0xF2, 0xF2);
const SHEET_MUTED: Rgba = Rgba::rgb(0xA8, 0xA8, 0xA8);
const SHEET_MARGIN: u32 = 12;
const SHEET_GAP: u32 = 10;
const SHEET_LABEL_HEIGHT: u32 = 26;
const SHEET_HEADER_HEIGHT: u32 = 30;

fn sheet_columns(count: usize, requested: Option<u32>) -> u32 {
    let count = count.max(1) as u32;
    match requested {
        Some(columns) => columns.clamp(1, count),
        None => ((count as f64).sqrt().ceil() as u32).clamp(1, 6).min(count),
    }
}

fn write_sheet(
    source: &Path,
    sheet: &Sheet,
    thumbs: &[(Pixmap, usize, f64)],
    duration: f64,
) -> Result<(SheetInfo, Output)> {
    let columns = sheet_columns(thumbs.len(), sheet.columns);
    let rows = (thumbs.len() as u32).div_ceil(columns);
    let cell_width = thumbs.iter().map(|(t, ..)| t.width()).max().unwrap_or(1);
    let cell_height = thumbs.iter().map(|(t, ..)| t.height()).max().unwrap_or(1);
    let width = SHEET_MARGIN * 2 + columns * cell_width + (columns - 1) * SHEET_GAP;
    let height = SHEET_MARGIN * 2
        + SHEET_HEADER_HEIGHT
        + rows * (cell_height + SHEET_LABEL_HEIGHT)
        + rows.saturating_sub(1) * SHEET_GAP;
    let mut canvas = Pixmap::new(width, height)
        .ok_or_else(|| error(format!("a {width}x{height} contact sheet is too large")))?;
    canvas.fill(SHEET_BACKGROUND.to_color());

    let name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let header = format!("{name}   {} stills from {}", thumbs.len(), clock(duration));
    label(
        &mut canvas,
        &header,
        SHEET_MARGIN,
        SHEET_MARGIN,
        width - SHEET_MARGIN * 2,
        15.0,
        SHEET_MUTED,
    );

    let top = SHEET_MARGIN + SHEET_HEADER_HEIGHT;
    for (slot, (thumb, index, time)) in thumbs.iter().enumerate() {
        let (column, row) = (slot as u32 % columns, slot as u32 / columns);
        let x = SHEET_MARGIN + column * (cell_width + SHEET_GAP);
        let y = top + row * (cell_height + SHEET_LABEL_HEIGHT + SHEET_GAP);
        canvas.draw_pixmap(
            x as i32,
            y as i32,
            thumb.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            tiny_skia::Transform::identity(),
            None,
        );
        label(
            &mut canvas,
            &format!("#{index}   {}", clock(*time)),
            x,
            y + cell_height + 4,
            cell_width,
            15.0,
            SHEET_LABEL,
        );
    }

    let output = Output::new(&sheet.path, &[source], "png")?;
    canvas
        .save_png(&output.staging)
        .map_err(|e| error(format!("cannot write the contact sheet: {e}")))?;
    let bytes = fs::metadata(&output.staging)?.len();
    Ok((
        SheetInfo {
            path: sheet.path.clone(),
            width,
            height,
            columns,
            bytes,
        },
        output,
    ))
}

fn label(canvas: &mut Pixmap, value: &str, x: u32, y: u32, width: u32, size: f32, color: Rgba) {
    let style = TextStyle {
        family: text::DEFAULT_FAMILY,
        size,
        bold: false,
        italic: false,
    };
    let layout = text::layout(value, &style, Some(width as f32));
    if layout.width() <= 0.0 {
        return;
    }
    text::draw(
        canvas,
        (0, 0),
        &layout,
        x as f32,
        y as f32,
        width as f32,
        Align::Left,
        color,
    );
}

// Sound ----------------------------------------------------------------------

/// Levels are measured over windows this long.
const SOUND_WINDOW_SECONDS: f64 = 0.05;
/// Quieter gaps shorter than this join two stretches of sound.
const SOUND_GAP_SECONDS: f64 = 0.5;
/// Stretches shorter than this are ignored (clicks, pops).
const SOUND_MIN_SECONDS: f64 = 0.2;
/// The quietest level reported, in dBFS.
const FLOOR_DB: f64 = -120.0;

/// Where a soundtrack has sound, from its level.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Sound {
    pub path: PathBuf,
    /// Whether the file has an audio track at all.
    pub track: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<u32>,
    /// Seconds of audio decoded.
    pub duration: f64,
    /// Whether any stretch rises above the threshold.
    pub has_sound: bool,
    /// Total seconds of sound.
    pub sound_seconds: f64,
    /// Stretches of sound, in source seconds.
    pub ranges: Vec<SoundRange>,
    /// Loudest sample, in dBFS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_db: Option<f64>,
    /// Level of the quiet parts (the 10th percentile window), in dBFS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub noise_floor_db: Option<f64>,
    /// Windows at or above this level, in dBFS, count as sound.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold_db: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SoundRange {
    pub from: f64,
    pub to: f64,
    /// Loudest window in the stretch, in dBFS.
    pub level_db: f64,
}

fn db(rms: f64) -> f64 {
    if rms <= 0.0 {
        FLOOR_DB
    } else {
        (20.0 * (rms / 32768.0).log10()).max(FLOOR_DB)
    }
}

fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// Measures where `source` has sound. With no `threshold_db`, it is set
/// 12 dB over the quiet parts, between -50 and -30 dBFS.
///
/// # Errors
/// Fails when the file cannot be opened, its audio cannot be decoded, or
/// `cancelled` returns true.
pub fn sound(
    source: &Path,
    threshold_db: Option<f64>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Sound> {
    let mut reader =
        Reader::open(source).map_err(|e| error(format!("{}: {e}", source.display())))?;
    let mut result = Sound {
        path: source.to_path_buf(),
        track: false,
        sample_rate: None,
        channels: None,
        duration: 0.0,
        has_sound: false,
        sound_seconds: 0.0,
        ranges: Vec::new(),
        peak_db: None,
        noise_floor_db: None,
        threshold_db: None,
        note: None,
    };
    let Some(spec) = reader.audio else {
        result.note = reader
            .audio_error()
            .map(|e| format!("the audio track cannot be decoded: {e}"));
        result.track = result.note.is_some();
        return Ok(result);
    };
    result.track = true;
    result.sample_rate = Some(spec.sample_rate);
    result.channels = Some(spec.channels);
    reader.select_video(false)?;
    reader.select_audio(true)?;

    let channels = spec.channels.max(1) as usize;
    let window =
        ((f64::from(spec.sample_rate) * SOUND_WINDOW_SECONDS).round() as usize).max(1) * channels;
    let mut start = None;
    let mut levels = Vec::new();
    let mut squares = 0.0;
    let mut filled = 0usize;
    let mut peak = 0i32;
    let mut total = 0usize;
    while let Some((time, samples)) = reader.next_audio()? {
        check(cancelled)?;
        start.get_or_insert(seconds(time.max(0)));
        total += samples.len();
        for sample in samples {
            peak = peak.max(i32::from(sample).abs());
            squares += f64::from(sample) * f64::from(sample);
            filled += 1;
            if filled == window {
                levels.push(db((squares / window as f64).sqrt()));
                squares = 0.0;
                filled = 0;
            }
        }
    }
    if filled > 0 {
        levels.push(db((squares / filled as f64).sqrt()));
    }
    let start = start.unwrap_or(0.0);
    let rate = f64::from(spec.sample_rate.max(1));
    let window_seconds = (window / channels) as f64 / rate;
    result.duration = round((total / channels) as f64 / rate, 3);
    if levels.is_empty() {
        result.note = Some("the audio track holds no samples".into());
        return Ok(result);
    }
    result.peak_db = Some(round(db(f64::from(peak)), 1));
    let floor = percentile(&levels, 0.10);
    let threshold = threshold_db.unwrap_or_else(|| (floor + 12.0).clamp(-50.0, -30.0));
    result.noise_floor_db = Some(round(floor, 1));
    result.threshold_db = Some(round(threshold, 1));
    result.ranges = sound_ranges(&levels, threshold, start, window_seconds);
    result.sound_seconds = round(result.ranges.iter().map(|r| r.to - r.from).sum(), 2);
    result.has_sound = !result.ranges.is_empty();
    Ok(result)
}

fn percentile(levels: &[f64], share: f64) -> f64 {
    let mut sorted = levels.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[((sorted.len() - 1) as f64 * share).round() as usize]
}

/// Joins loud windows into stretches, bridging short gaps and dropping short blips.
fn sound_ranges(levels: &[f64], threshold: f64, start: f64, window: f64) -> Vec<SoundRange> {
    let mut ranges: Vec<SoundRange> = Vec::new();
    for (i, level) in levels.iter().enumerate() {
        if *level < threshold {
            continue;
        }
        let (from, to) = (start + i as f64 * window, start + (i + 1) as f64 * window);
        match ranges.last_mut() {
            Some(last) if from - last.to <= SOUND_GAP_SECONDS => {
                last.to = to;
                last.level_db = last.level_db.max(*level);
            }
            _ => ranges.push(SoundRange {
                from,
                to,
                level_db: *level,
            }),
        }
    }
    ranges
        .into_iter()
        .filter(|range| range.to - range.from >= SOUND_MIN_SECONDS)
        .map(|range| SoundRange {
            from: round(range.from, 2),
            to: round(range.to, 2),
            level_db: round(range.level_db, 1),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn extract(
        source: &Path,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Extraction> {
        let prepared = prepare(source, options, cancelled)?;
        let metadata = prepared.metadata.clone();
        let index = options.frames.as_ref().map(|_| b"{}" as &[u8]);
        prepared.publish(index, cancelled)?;
        Ok(metadata)
    }

    fn solid(time: f64, width: u32, height: u32, bgra: [u8; 4]) -> VideoFrame {
        VideoFrame {
            time: hns(time),
            width,
            height,
            bgra: bgra.repeat((width * height) as usize),
        }
    }

    /// A white frame with a dark block covering `share` of its rows.
    fn with_block(time: f64, share: f64) -> VideoFrame {
        let mut frame = solid(time, 200, 100, [255, 255, 255, 0]);
        let rows = (100.0 * share).round() as usize;
        for pixel in frame.bgra[..rows * 200 * 4].as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&[20, 20, 20, 0]);
        }
        frame
    }

    fn run(detector: &mut SceneDetector, frames: Vec<VideoFrame>) -> Vec<String> {
        let mut seen = Vec::new();
        for frame in frames {
            match detector.push(frame) {
                Step::None => {}
                Step::Keep(frame, _) => seen.push(format!("keep {:.2}", seconds(frame.time))),
                Step::Brief(b) => seen.push(format!("brief {:.2}..{:.2}", b.from, b.to)),
            }
        }
        match detector.finish() {
            Step::Keep(frame, _) => seen.push(format!("keep {:.2}", seconds(frame.time))),
            Step::Brief(b) => seen.push(format!("brief {:.2}..{:.2}", b.from, b.to)),
            Step::None => {}
        }
        seen
    }

    #[test]
    fn keeps_the_first_frame_and_each_change_once_it_settles() {
        let mut frames = Vec::new();
        for i in 0..30 {
            let t = f64::from(i) * 0.1;
            // Still, then a dialog appears at 1.0 s and animates until 1.2 s.
            let share = match t {
                t if t < 0.95 => 0.0,
                t if t < 1.05 => 0.1,
                t if t < 1.15 => 0.2,
                _ => 0.3,
            };
            frames.push(with_block(t, share));
        }
        let seen = run(&mut SceneDetector::new(0.01, 0.0025), frames);
        // The settled frame is kept, 0.3 s after the animation stopped.
        assert_eq!(seen, ["keep 0.00", "keep 1.50"]);
    }

    #[test]
    fn a_change_that_reverts_is_brief_and_keeps_no_still() {
        let frames = (0..20)
            .map(|i| {
                let t = f64::from(i) * 0.1;
                with_block(t, if (0.45..0.65).contains(&t) { 0.5 } else { 0.0 })
            })
            .collect();
        let seen = run(&mut SceneDetector::new(0.01, 0.0025), frames);
        assert_eq!(seen, ["keep 0.00", "brief 0.50..0.70"]);
    }

    #[test]
    fn constant_motion_is_sampled_every_two_seconds() {
        // Every frame differs: the change never settles.
        let frames = (0..61)
            .map(|i| with_block(f64::from(i) * 0.1, if i % 2 == 0 { 0.2 } else { 0.6 }))
            .collect();
        let seen = run(&mut SceneDetector::new(0.01, 0.0025), frames);
        assert_eq!(seen[0], "keep 0.00");
        assert!(seen.len() >= 3, "{seen:?}");
    }

    #[test]
    fn small_changes_below_the_threshold_are_ignored() {
        let frames = (0..20)
            .map(|i| with_block(f64::from(i) * 0.1, if i > 5 { 0.01 } else { 0.0 }))
            .collect();
        let seen = run(&mut SceneDetector::new(0.05, 0.0125), frames);
        assert_eq!(seen, ["keep 0.00"]);
    }

    #[test]
    fn compression_noise_is_not_a_change() {
        let a = solid(0.0, 64, 64, [100, 100, 100, 0]);
        let mut b = solid(0.1, 64, 64, [100, 100, 100, 0]);
        for (i, byte) in b.bgra.iter_mut().enumerate() {
            *byte = byte.wrapping_add((i % 3) as u8);
        }
        assert_eq!(Signature::of(&a).changed(&Signature::of(&b)), 0.0);
        let c = solid(0.2, 32, 64, [100, 100, 100, 0]);
        assert_eq!(Signature::of(&a).changed(&Signature::of(&c)), 1.0);
    }

    #[test]
    fn a_pale_highlight_of_the_same_brightness_is_a_change() {
        let gray = solid(0.0, 64, 64, [0xF3, 0xF3, 0xF3, 0]);
        // Pale yellow, about as bright as the gray.
        let yellow = solid(0.1, 64, 64, [0xC4, 0xF8, 0xFF, 0]);
        assert!((luma(&[243.0; 3]) - luma(&[196.0, 248.0, 255.0])).abs() < 3.0);
        assert_eq!(Signature::of(&gray).changed(&Signature::of(&yellow)), 1.0);
    }

    #[test]
    fn scaling_averages_the_covered_pixels() {
        let mut frame = solid(0.0, 4, 2, [0, 0, 0, 0]);
        // Left half white.
        for y in 0..2 {
            for x in 0..2 {
                frame.bgra[(y * 4 + x) * 4..(y * 4 + x) * 4 + 3].copy_from_slice(&[255; 3]);
            }
        }
        let small = scaled(&frame, 2).expect("scaled");
        assert_eq!((small.width(), small.height()), (2, 1));
        assert_eq!(small.pixels()[0].red(), 255);
        assert_eq!(small.pixels()[1].red(), 0);
        let odd = scaled(&solid(0.0, 5, 3, [10, 20, 30, 0]), 2).expect("odd");
        assert_eq!((odd.width(), odd.height()), (2, 1));
        assert_eq!(odd.pixels()[0].red(), 30);
    }

    #[test]
    fn formats_times_and_names() {
        assert_eq!(clock(0.0), "0:00.00");
        assert_eq!(clock(12.5), "0:12.50");
        assert_eq!(clock(83.25), "1:23.25");
        assert_eq!(clock(3725.5), "1:02:05.5");
        assert_eq!(still_name(3, 12.5), "frame-0003-12.500s.png");
        assert_eq!(sheet_columns(1, None), 1);
        assert_eq!(sheet_columns(5, None), 3);
        assert_eq!(sheet_columns(100, None), 6);
        assert_eq!(sheet_columns(3, Some(8)), 3);
    }

    #[test]
    fn sound_ranges_bridge_short_gaps_and_drop_blips() {
        let mut levels = vec![-70.0; 100];
        // Speech from 1.0 to 2.0 s with a 0.2 s pause, and a 0.05 s click at 4.0 s.
        for level in &mut levels[20..40] {
            *level = -20.0;
        }
        levels[27] = -70.0;
        levels[28] = -70.0;
        levels[80] = -10.0;
        let ranges = sound_ranges(&levels, -40.0, 0.0, 0.05);
        assert_eq!(
            ranges,
            [SoundRange {
                from: 1.0,
                to: 2.0,
                level_db: -20.0
            }]
        );
        assert_eq!(db(0.0), FLOOR_DB);
        assert!((db(32768.0) - 0.0).abs() < 1e-9);
        assert_eq!(percentile(&[-10.0, -90.0, -50.0], 0.0), -90.0);
    }

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::current_dir().expect("cwd").join(format!(
                ".review-tests-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("fixture folder");
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// 3 s at 10 fps: white, a dark block over the top half from 1 s, and a
    /// one-frame flash at 2.5 s. A tone plays from 1 to 2 s.
    fn recording(dir: &Path) -> PathBuf {
        use super::super::{AudioSpec, VideoSpec, Writer};
        let path = dir.join("clip.mp4");
        let audio = AudioSpec {
            sample_rate: 48_000,
            channels: 2,
        };
        let mut writer =
            Writer::create(&path, VideoSpec::for_size(160, 96, 10), Some(audio)).expect("encoder");
        for i in 0..30u32 {
            let mut bgra = [255u8, 255, 255, 0].repeat(160 * 96);
            if i >= 10 && i != 25 {
                for pixel in bgra[..160 * 48 * 4].as_chunks_mut::<4>().0 {
                    pixel.copy_from_slice(&[30, 30, 30, 0]);
                }
            }
            if i == 25 {
                for pixel in bgra.as_chunks_mut::<4>().0 {
                    pixel.copy_from_slice(&[0, 0, 200, 0]);
                }
            }
            let at = i64::from(i) * HNS_PER_SECOND / 10;
            writer
                .write_frame(&bgra, at, HNS_PER_SECOND / 10)
                .expect("frame");
        }
        for block in 0..30u32 {
            let loud = (10..20).contains(&block);
            let samples: Vec<i16> = (0..4800)
                .flat_map(|n| {
                    let value = if loud {
                        (f64::from(n) * 0.06).sin() * 12_000.0
                    } else {
                        0.0
                    } as i16;
                    [value, value]
                })
                .collect();
            let at = i64::from(block) * HNS_PER_SECOND / 10;
            writer
                .write_audio(&samples, at, HNS_PER_SECOND / 10)
                .expect("audio");
        }
        writer.finish().expect("finalize");
        path
    }

    #[test]
    fn extracts_scenes_times_and_a_sheet_from_a_recording() {
        let fixture = Fixture::new();
        let source = recording(&fixture.0);
        let out = fixture.0.join("frames");
        let sheet = fixture.0.join("sheet.png");
        let scenes = extract(
            &source,
            &Options {
                pick: Pick::Scenes {
                    threshold: DEFAULT_SCENE_THRESHOLD,
                    from: 0.0,
                    to: 3.0,
                },
                max_frames: 10,
                max_width: Some(80),
                frames: Some(FramesDir {
                    path: out.clone(),
                    replace: false,
                }),
                sheet: Some(Sheet {
                    path: sheet.clone(),
                    columns: None,
                    thumb_width: 64,
                }),
            },
            &|| false,
        )
        .expect("scenes");
        let times: Vec<f64> = scenes.frames.iter().map(|f| f.time).collect();
        assert_eq!(times.len(), 2, "{:?}", scenes);
        assert!(times[0] < 0.05);
        assert!((1.2..=1.6).contains(&times[1]), "{times:?}");
        let change = scenes.frames[1].changed_at.expect("change start");
        assert!((0.95..=1.05).contains(&change), "{change}");
        let brief = scenes.brief_changes.as_ref().expect("brief list");
        assert_eq!(brief.len(), 1, "{brief:?}");
        assert!((2.45..=2.55).contains(&brief[0].from), "{brief:?}");
        for still in &scenes.frames {
            let file = still.file.as_ref().expect("file");
            assert!(file.starts_with(&out) && file.is_file(), "{file:?}");
            assert_eq!((still.width, still.height), (80, 48));
        }
        assert!(scenes
            .sheet
            .as_ref()
            .is_some_and(|s| s.path == sheet && sheet.is_file()));
        let leftovers: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(leftovers.is_empty());

        // A second run into the same folder needs `replace`.
        let at = Options {
            pick: Pick::Times(vec![0.5, 0.52, 2.0, 2.9]),
            max_frames: 10,
            max_width: None,
            frames: Some(FramesDir {
                path: out.clone(),
                replace: false,
            }),
            sheet: None,
        };
        assert!(extract(&source, &at, &|| false).is_err());
        assert_eq!(existing_outputs(&out).unwrap().len(), 3);
        let at = Options {
            frames: Some(FramesDir {
                path: out.clone(),
                replace: true,
            }),
            ..at
        };
        let picked = extract(&source, &at, &|| false).expect("times");
        let times: Vec<f64> = picked.frames.iter().map(|f| f.time).collect();
        // 0.5 and 0.52 land on the same frame.
        assert_eq!(times.len(), 3, "{times:?}");
        assert!((times[0] - 0.5).abs() < 0.06 && (times[1] - 2.0).abs() < 0.06);
        assert_eq!(existing_outputs(&out).unwrap().len(), 4);
        assert!(picked.brief_changes.is_none());

        let truncated = extract(
            &source,
            &Options {
                pick: Pick::Scenes {
                    threshold: DEFAULT_SCENE_THRESHOLD,
                    from: 0.0,
                    to: 3.0,
                },
                max_frames: 1,
                max_width: None,
                frames: None,
                sheet: Some(Sheet {
                    path: sheet.clone(),
                    columns: Some(4),
                    thumb_width: 64,
                }),
            },
            &|| false,
        )
        .expect("truncated scenes");
        assert!(truncated.truncated);
        assert!(truncated
            .next_from
            .is_some_and(|t| (0.95..=1.05).contains(&t)));
        assert!(extract(&source, &at, &|| true).is_err());
    }

    #[test]
    fn finds_the_sound_in_a_recording() {
        let fixture = Fixture::new();
        let source = recording(&fixture.0);
        let found = sound(&source, None, &|| false).expect("sound");
        assert!(found.track && found.has_sound, "{found:?}");
        assert_eq!(found.ranges.len(), 1, "{found:?}");
        assert!((found.ranges[0].from - 1.0).abs() < 0.1, "{found:?}");
        assert!((found.ranges[0].to - 2.0).abs() < 0.1, "{found:?}");
        assert!(found.peak_db.is_some_and(|peak| peak > -10.0));

        let silent = fixture.0.join("silent.mp4");
        let mut writer = super::super::Writer::create(
            &silent,
            super::super::VideoSpec::for_size(64, 48, 10),
            None,
        )
        .expect("encoder");
        for i in 0..5 {
            writer
                .write_frame(
                    &[0u8; 64 * 48 * 4],
                    i * HNS_PER_SECOND / 10,
                    HNS_PER_SECOND / 10,
                )
                .expect("frame");
        }
        writer.finish().expect("finalize");
        let none = sound(&silent, None, &|| false).expect("no track");
        assert!(!none.track && !none.has_sound && none.ranges.is_empty());
    }
}
