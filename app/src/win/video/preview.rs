//! Latest-request-only frame decoding, off the UI thread.
//!
//! A request that takes a while shows the frames passed on the way (first
//! the keyframe the decoder starts from), so clicking far along the
//! timeline or dragging the playhead shows a picture at once and the exact
//! frame a moment later. A request superseded mid-decode still shows how
//! far it got, which keeps a fast drag moving.

use super::frames::{Frames, PREVIEWING};
use super::{app, show, to_pixmap, Pixmap};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long a decode runs before the frames it passes are shown, and how
/// often after that.
const INTERIM: Duration = Duration::from_millis(45);

#[derive(Clone, Copy)]
struct Request {
    time: i64,
    revision: u64,
}

#[derive(Default)]
struct Pending {
    request: Option<Request>,
    release_reader: bool,
    closed: bool,
}

#[derive(Default)]
struct State {
    pending: Mutex<Pending>,
    wake: Condvar,
    revision: AtomicU64,
    /// Requests up to this revision were cancelled: their in-between
    /// frames must not be shown either.
    cancelled: AtomicU64,
    /// An in-between frame is on its way to the UI thread.
    showing: Arc<AtomicBool>,
}

/// A decoded picture on its way to the canvas.
enum Shown {
    /// On the way to a requested frame.
    Interim(Pixmap),
    /// The requested frame (or why there is none).
    Exact(Result<Option<Pixmap>, String>),
}

/// Marks the in-between frame on its way to the UI as handled when dropped.
struct Handled(Arc<AtomicBool>);

impl Drop for Handled {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(super) struct Preview {
    state: Arc<State>,
}

enum WorkerAction {
    Decode(Request),
    ReleaseReader,
    Exit,
}

impl Preview {
    /// `size` is the frame size the editor's reader reports for `path`.
    pub fn new(path: &Path, size: (u32, u32)) -> Result<Self, String> {
        let path = path.to_path_buf();
        let mut frames: Option<Frames> = None;
        // The exact frame last decoded, for a request that lands on it again.
        let mut last: Option<(i64, Pixmap)> = None;
        // When an in-between frame was last sent, across requests: a fast
        // drag supersedes requests far more often than frames are shown.
        let mut last_interim: Option<Instant> = None;
        Self::spawn(
            move |time, current, interim| {
                let Some(time) = time else {
                    frames = None;
                    last = None;
                    return Ok(None);
                };
                if frames.is_none() {
                    frames = Some(Frames::open(&path, size)?);
                }
                let frames = frames.as_mut().expect("the preview reader was opened");
                let half = frames.half();
                let time = time.min(frames.duration().saturating_sub(1)).max(0);
                if let Some((at, pm)) = &last {
                    if *at - half < time && time <= *at + half {
                        return Ok(Some(pm.clone()));
                    }
                }
                PREVIEWING.fetch_add(1, Ordering::AcqRel);
                struct Done;
                impl Drop for Done {
                    fn drop(&mut self) {
                        PREVIEWING.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                let _done = Done;
                let started = Instant::now();
                let frame = frames.frame_at(time, current, &mut |copy| {
                    let now = Instant::now();
                    let slow = now - started >= INTERIM || !current();
                    if slow && last_interim.is_none_or(|at| now - at >= INTERIM) {
                        if let Some(pm) = copy().as_ref().and_then(to_pixmap) {
                            last_interim = Some(now);
                            interim(pm);
                        }
                    }
                })?;
                let Some(frame) = frame else {
                    return Ok(None);
                };
                let pm = to_pixmap(&frame).ok_or("Could not display the video frame.")?;
                last = Some((frame.time, pm.clone()));
                Ok(Some(pm))
            },
            |state, revision, shown| {
                let interim = matches!(shown, Shown::Interim(_));
                // Clears `showing` once the frame is handled, or if the UI
                // drops it unrun, so in-between frames never stop for good.
                let handled = interim.then(|| Handled(state.showing.clone()));
                app::post(move |app| {
                    let _handled = handled;
                    let accepted = if interim {
                        revision > state.cancelled.load(Ordering::Acquire)
                    } else {
                        state.revision.load(Ordering::Acquire) == revision
                    };
                    let video = app
                        .video
                        .as_mut()
                        .filter(|video| accepted && Arc::ptr_eq(&video.preview.state, &state));
                    if let Some(video) = video {
                        match shown {
                            // Not over playback or the exact frame once shown.
                            Shown::Interim(frame) => {
                                if video.player.is_none() && video.current.is_none() {
                                    show(app, frame);
                                }
                            }
                            Shown::Exact(result) => {
                                video.requested = false;
                                match result {
                                    Ok(Some(frame)) => {
                                        video.current = Some(frame.clone());
                                        show(app, frame);
                                    }
                                    Ok(None) => app.set_status(
                                        "No video frame is available at this position.",
                                    ),
                                    Err(error) => {
                                        app.set_status(format!("Video preview failed: {error}"))
                                    }
                                }
                            }
                        }
                    }
                });
            },
        )
    }

    fn spawn(
        mut decode: impl FnMut(
                Option<i64>,
                &dyn Fn() -> bool,
                &mut dyn FnMut(Pixmap),
            ) -> Result<Option<Pixmap>, String>
            + Send
            + 'static,
        publish: impl Fn(Arc<State>, u64, Shown) + Send + 'static,
    ) -> Result<Self, String> {
        let state = Arc::<State>::default();
        let worker = state.clone();
        std::thread::Builder::new()
            .name("video-preview".into())
            .spawn(move || loop {
                let action = {
                    let pending = worker
                        .pending
                        .lock()
                        .expect("preview request lock poisoned");
                    let mut pending = worker
                        .wake
                        .wait_while(pending, |pending| {
                            pending.request.is_none()
                                && !pending.release_reader
                                && !pending.closed
                        })
                        .expect("preview request lock poisoned");
                    if pending.closed {
                        WorkerAction::Exit
                    } else if let Some(request) = pending.request.take() {
                        pending.release_reader = false;
                        WorkerAction::Decode(request)
                    } else {
                        pending.release_reader = false;
                        WorkerAction::ReleaseReader
                    }
                };
                match action {
                    WorkerAction::Exit => break,
                    WorkerAction::ReleaseReader => {
                        let _ = decode(None, &|| false, &mut |_| {});
                    }
                    WorkerAction::Decode(request) => {
                        let current =
                            || worker.revision.load(Ordering::Acquire) == request.revision;
                        if !current() {
                            continue;
                        }
                        let mut interim = |pm: Pixmap| {
                            // One at a time: a frame the UI has not shown yet
                            // is not followed by another.
                            if !worker.showing.swap(true, Ordering::AcqRel) {
                                publish(worker.clone(), request.revision, Shown::Interim(pm));
                            }
                        };
                        let result = decode(Some(request.time), &current, &mut interim);
                        if current() {
                            publish(worker.clone(), request.revision, Shown::Exact(result));
                        }
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { state })
    }

    pub fn request(&self, time: i64) {
        let mut pending = self
            .state
            .pending
            .lock()
            .expect("preview request lock poisoned");
        let revision = self.state.revision.fetch_add(1, Ordering::AcqRel) + 1;
        pending.release_reader = false;
        pending.request = Some(Request { time, revision });
        self.state.wake.notify_one();
    }

    pub fn cancel(&self) {
        let mut pending = self
            .state
            .pending
            .lock()
            .expect("preview request lock poisoned");
        let revision = self.state.revision.fetch_add(1, Ordering::AcqRel) + 1;
        self.state.cancelled.store(revision, Ordering::Release);
        pending.request = None;
    }

    /// Drops the background decoder's open media reader while the editor is
    /// hidden; the next [`Preview::request`] reopens it lazily.
    pub fn release_reader(&self) {
        let mut pending = self
            .state
            .pending
            .lock()
            .expect("preview request lock poisoned");
        let revision = self.state.revision.fetch_add(1, Ordering::AcqRel) + 1;
        self.state.cancelled.store(revision, Ordering::Release);
        pending.request = None;
        pending.release_reader = true;
        self.state.wake.notify_one();
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        let mut pending = self
            .state
            .pending
            .lock()
            .expect("preview request lock poisoned");
        let revision = self.state.revision.fetch_add(1, Ordering::AcqRel) + 1;
        self.state.cancelled.store(revision, Ordering::Release);
        pending.closed = true;
        self.state.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn exact(shown: Shown) -> Pixmap {
        match shown {
            Shown::Exact(frame) => frame.unwrap().unwrap(),
            Shown::Interim(_) => panic!("only exact frames are expected here"),
        }
    }

    #[test]
    fn dragging_does_not_wait_for_decoding_and_only_the_latest_frame_is_published() {
        let (started, decoding) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let (published, result) = mpsc::channel();
        let preview = Preview::spawn(
            move |time, current, _| {
                let time = time.expect("decode request");
                started.send(time).unwrap();
                if time == 0 {
                    blocked.recv().unwrap();
                    assert!(!current(), "a superseded decode must be cancelled");
                }
                Ok(Pixmap::new(u32::try_from(time).unwrap() + 1, 1))
            },
            move |_, _, shown| published.send(exact(shown)).unwrap(),
        )
        .unwrap();
        preview.request(0);
        assert_eq!(decoding.recv_timeout(Duration::from_secs(2)).unwrap(), 0);
        for time in 1..=10_000 {
            preview.request(time);
        }
        release.send(()).unwrap();
        assert_eq!(
            decoding.recv_timeout(Duration::from_secs(2)).unwrap(),
            10_000,
            "intermediate pointer positions must not be queued for decoding"
        );
        assert_eq!(
            result.recv_timeout(Duration::from_secs(2)).unwrap().width(),
            10_001,
            "the displayed frame must belong to the final pointer position"
        );
        assert!(
            result.try_recv().is_err(),
            "the superseded frame must not be published"
        );
    }

    #[test]
    fn a_superseded_decode_still_shows_how_far_it_got_but_only_the_latest_is_exact() {
        let (started, decoding) = mpsc::channel();
        let (release, blocked) = mpsc::channel::<()>();
        let (published, result) = mpsc::channel();
        let preview = Preview::spawn(
            move |time, current, interim| {
                let time = time.expect("decode request");
                if time == 0 {
                    started.send(()).unwrap();
                    blocked.recv().unwrap();
                    assert!(!current());
                    interim(Pixmap::new(50, 1).unwrap());
                    return Ok(None);
                }
                Ok(Pixmap::new(u32::try_from(time).unwrap() + 1, 1))
            },
            move |state, revision, shown| {
                let shown = match shown {
                    Shown::Interim(pm) => ("interim", pm.width()),
                    Shown::Exact(frame) => ("exact", frame.unwrap().unwrap().width()),
                };
                // The UI shows interim frames one at a time.
                state.showing.store(false, Ordering::Release);
                published.send((revision, shown)).unwrap();
            },
        )
        .unwrap();
        preview.request(0);
        decoding.recv_timeout(Duration::from_secs(2)).unwrap();
        preview.request(9);
        release.send(()).unwrap();
        let wait = Duration::from_secs(2);
        assert_eq!(result.recv_timeout(wait).unwrap(), (1, ("interim", 50)));
        assert_eq!(result.recv_timeout(wait).unwrap(), (2, ("exact", 10)));
        assert!(result.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn cancelled_or_closed_previews_do_not_publish_in_flight_frames() {
        const WORKER_TIMEOUT: Duration = Duration::from_secs(15);

        for close in [false, true] {
            let (started, decoding) = mpsc::channel();
            let (release, blocked) = mpsc::channel();
            let (finished, done) = mpsc::channel();
            let (published, result) = mpsc::channel();
            let preview = Preview::spawn(
                move |time, current, _| {
                    let time = time.expect("decode request");
                    if time == 1 {
                        started.send(()).unwrap();
                        blocked.recv().unwrap();
                        assert!(!current(), "a stopped preview must cancel its decoder");
                        finished.send(()).unwrap();
                    }
                    Ok(Pixmap::new(time as u32, 1))
                },
                move |_, _, shown| published.send(exact(shown).width()).unwrap(),
            )
            .unwrap();
            preview.request(1);
            decoding
                .recv_timeout(WORKER_TIMEOUT)
                .expect("the preview worker should start decoding");
            let preview = if close {
                drop(preview);
                None
            } else {
                preview.cancel();
                Some(preview)
            };
            release.send(()).unwrap();
            done.recv_timeout(WORKER_TIMEOUT)
                .expect("the in-flight decode should finish");
            if let Some(preview) = preview {
                preview.request(2);
                assert_eq!(
                    result.recv_timeout(WORKER_TIMEOUT).unwrap(),
                    2,
                    "the first published frame must be from the next request"
                );
            } else {
                assert_eq!(
                    result.recv_timeout(WORKER_TIMEOUT),
                    Err(mpsc::RecvTimeoutError::Disconnected),
                    "the closed worker must exit without publishing a frame"
                );
            }
        }
    }

    #[test]
    fn release_reader_drops_decoder_and_allows_subsequent_requests() {
        let (released_tx, released_rx) = mpsc::channel();
        let (published_tx, published_rx) = mpsc::channel();
        let preview = Preview::spawn(
            move |time, _, _| match time {
                None => {
                    released_tx.send(()).unwrap();
                    Ok(None)
                }
                Some(t) => Ok(Pixmap::new(u32::try_from(t).unwrap() + 1, 1)),
            },
            move |_, _, shown| published_tx.send(exact(shown).width()).unwrap(),
        )
        .unwrap();
        preview.release_reader();
        released_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        preview.request(5);
        assert_eq!(published_rx.recv_timeout(Duration::from_secs(2)).unwrap(), 6);
    }
}
