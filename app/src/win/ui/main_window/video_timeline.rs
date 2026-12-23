//! A draggable video selection with independent playhead and visible cut joins.
//!
//! The playhead can be grabbed anywhere along its line (or anywhere in the
//! strip above the track) and dragged to scrub. While the pointer is over the
//! timeline, a small frame from under it floats above.

use super::main_common::{Theme, Tone};
use crate::ui::UiOnly;
use crate::vm::MainViewModelSink;
use rustolonia::pixel_surface::{
    Cursor, Interpolation, MouseButton, PixelFormat, Placement, PointerKind, SurfaceInput,
    SurfaceMetrics,
};
use rustolonia::{Border, Effect, El, PixelSurface, Result};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

const INSET: f64 = 10.0;
const HANDLE_HIT: f64 = 8.0;
/// How close to the playhead line a press grabs it.
const PLAYHEAD_HIT: f64 = 6.0;
/// Above the track, a press anywhere grabs the playhead.
const SCRUB_STRIP: f64 = 12.0;
/// The hover picture's largest size and its gap above the timeline, in
/// device-independent pixels.
const HOVER_WIDTH: f64 = 160.0;
const HOVER_HEIGHT: f64 = 100.0;
const HOVER_GAP: f64 = 6.0;
/// The playback and editing buttons above the timeline, which the hover
/// picture stays clear of.
const BUTTON_ROW: f64 = 40.0;
const THUMBNAIL_LAYER: usize = 1;
const HOVER_LINE_LAYER: usize = 2;
const ACCENT: u32 = 0xFF37A9F5;

#[derive(Clone, Copy)]
enum Drag {
    Selection(f64),
    Playhead,
}

impl Drag {
    /// Whether the frame under the pointer is shown: the playhead always
    /// follows the pointer; a selection shows where it was started (a plain
    /// click) and where it ends.
    fn previews(self, kind: PointerKind) -> bool {
        matches!(self, Self::Playhead) || matches!(kind, PointerKind::Pressed | PointerKind::Released)
    }
}

/// What a press at a point grabs, from the distances to the playhead and to
/// the selection's nearest handle (when within reach). A handle wins a tie:
/// after a selection the playhead sits on its end handle, and the strip above
/// the track (where the playhead's grip is) still grabs the playhead.
fn grab_kind(in_strip: bool, playhead: f64, handle: Option<f64>) -> Grab {
    if in_strip {
        return Grab::Playhead;
    }
    match handle {
        Some(handle) if handle <= playhead || playhead > PLAYHEAD_HIT => Grab::Handle,
        _ if playhead <= PLAYHEAD_HIT => Grab::Playhead,
        _ => Grab::Track,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grab {
    Playhead,
    Handle,
    Track,
}

struct TimelineView {
    surface: PixelSurface,
    sink: MainViewModelSink,
    theme: Theme,
    metrics: Cell<SurfaceMetrics>,
    layer: Cell<(u32, u32)>,
    drag: Cell<Option<Drag>>,
    /// The pointer's x over the timeline.
    hover: Cell<Option<f64>>,
    /// The thumbnail in [`THUMBNAIL_LAYER`].
    thumbnail: RefCell<Option<Arc<crate::video::Thumbnail>>>,
    hover_line: Cell<bool>,
    cursor: Cell<Option<Cursor>>,
}

pub(super) fn timeline(sink: MainViewModelSink, theme: Theme) -> El<Border> {
    Border::el()
        .height(54.0)
        .clip_to_bounds(false)
        .tool_tip_tip("Click to jump; drag the playhead (or the strip above the track) to scrub; drag the track to select a section. Delete cuts the selection; Ctrl+Z undoes a cut.")
        .with_op(move |scope, border| {
            let slot: Arc<OnceLock<UiOnly<Rc<TimelineView>>>> = Arc::default();
            let input = slot.clone();
            let surface = scope.create_pixel_surface(move |event| {
                match input.get() {
                    Some(view) => view.get().input(event),
                    None => Ok(false),
                }
            })?;
            // The hover picture is drawn above the control.
            surface.control().set_clip_to_bounds(false)?;
            border.set_child(surface.control())?;
            let view = Rc::new(TimelineView {
                surface,
                sink,
                theme,
                metrics: Cell::new(SurfaceMetrics::default()),
                layer: Cell::new((0, 0)),
                drag: Cell::new(None),
                hover: Cell::new(None),
                thumbnail: RefCell::new(None),
                hover_line: Cell::new(false),
                cursor: Cell::new(None),
            });
            let _ = slot.set(UiOnly::new(view.clone()));
            // The hover picture also goes when the video or mode changes.
            Effect::new(move || {
                view.draw()?;
                view.draw_hover()
            })?;
            Ok(())
        })
}

impl TimelineView {
    fn x(&self, time: f64) -> f64 {
        let width = (self.metrics.get().width - 2.0 * INSET).max(1.0);
        INSET + time / self.sink.video_duration.get().max(0.001) * width
    }

    fn time(&self, x: f64) -> f64 {
        let width = (self.metrics.get().width - 2.0 * INSET).max(1.0);
        ((x - INSET) / width).clamp(0.0, 1.0) * self.sink.video_duration.get()
    }

    /// What a press at (`x`, `y`) grabs, and the drag it starts.
    fn grab(&self, x: f64, y: f64) -> (Grab, Drag) {
        let at = self.time(x);
        let start = self.sink.trim_start.get().min(self.sink.trim_end.get());
        let end = self.sink.trim_start.get().max(self.sink.trim_end.get());
        let duration = self.sink.video_duration.get();
        let playhead = (x - self.x(self.sink.video_position.get())).abs();
        let to_start = (x - self.x(start)).abs();
        let to_end = (x - self.x(end)).abs();
        let handle = (end > start)
            .then(|| to_start.min(to_end))
            .filter(|distance| *distance <= HANDLE_HIT);
        let kind = if duration > 0.0 {
            grab_kind(y < SCRUB_STRIP, playhead, handle)
        } else {
            Grab::Track
        };
        let drag = match kind {
            Grab::Playhead => Drag::Playhead,
            // Dragging one handle keeps the other end.
            Grab::Handle if to_start <= to_end => Drag::Selection(end),
            Grab::Handle => Drag::Selection(start),
            Grab::Track => Drag::Selection(at),
        };
        (kind, drag)
    }

    fn input(&self, input: &SurfaceInput) -> Result<bool> {
        match input {
            SurfaceInput::Resize(metrics) => {
                self.metrics.set(*metrics);
                self.draw()?;
                self.draw_hover()?;
                Ok(true)
            }
            SurfaceInput::Pointer(pointer) => {
                if self.sink.video_saving.get() {
                    // The release is not seen: forget the drag, or later hover
                    // moves would keep selecting and seeking.
                    self.drag.set(None);
                    self.set_hover(None)?;
                    return Ok(false);
                }
                let at = self.time(pointer.x);
                let metrics = self.metrics.get();
                let inside = (0.0..=metrics.width).contains(&pointer.x)
                    && (0.0..=metrics.height).contains(&pointer.y);
                match pointer.kind {
                    PointerKind::Pressed if pointer.button == MouseButton::Left => {
                        let (_, drag) = self.grab(pointer.x, pointer.y);
                        self.drag.set(Some(drag));
                        self.move_to(drag, at, pointer.kind);
                        self.set_hover(Some(pointer.x))?;
                        Ok(true)
                    }
                    PointerKind::Moved | PointerKind::Released => {
                        let dragging = self.drag.get();
                        if let Some(drag) = dragging {
                            self.move_to(drag, at, pointer.kind);
                            if pointer.kind == PointerKind::Released {
                                self.drag.set(None);
                            }
                        }
                        // A drag keeps its picture even outside the timeline.
                        let keep = inside || (dragging.is_some() && pointer.kind == PointerKind::Moved);
                        self.set_hover(keep.then_some(pointer.x))?;
                        if inside && self.drag.get().is_none() {
                            let (kind, _) = self.grab(pointer.x, pointer.y);
                            self.set_cursor(if kind == Grab::Track {
                                Cursor::Arrow
                            } else {
                                Cursor::SizeWestEast
                            })?;
                        }
                        Ok(dragging.is_some())
                    }
                    PointerKind::Exited => {
                        if self.drag.get().is_none() {
                            self.set_hover(None)?;
                        }
                        Ok(false)
                    }
                    PointerKind::CaptureLost => {
                        self.drag.set(None);
                        self.set_hover(None)?;
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            _ => Ok(false),
        }
    }

    fn set_cursor(&self, cursor: Cursor) -> Result<()> {
        if self.cursor.get() != Some(cursor) {
            self.surface.set_cursor(cursor)?;
            self.cursor.set(Some(cursor));
        }
        Ok(())
    }

    fn set_hover(&self, x: Option<f64>) -> Result<()> {
        if self.hover.get() != x {
            self.hover.set(x);
            self.draw_hover()?;
        }
        Ok(())
    }

    /// The frame under the pointer above the timeline, and a line on the
    /// track where it is.
    fn draw_hover(&self) -> Result<()> {
        let metrics = self.metrics.get();
        let duration = self.sink.video_duration.get();
        let video_mode = self.sink.mode.with(|m| m == "Video");
        let x = self
            .hover
            .get()
            .filter(|_| video_mode && duration > 0.0 && metrics.width > 2.0 * INSET)
            .map(|x| x.clamp(INSET, metrics.width - INSET));
        let Some(x) = x else {
            if self.thumbnail.borrow_mut().take().is_some() {
                self.surface.set_layer(THUMBNAIL_LAYER, 0, 0, PixelFormat::Rgba8)?;
            }
            if self.hover_line.replace(false) {
                self.surface.set_layer(HOVER_LINE_LAYER, 0, 0, PixelFormat::Rgba8)?;
            }
            return Ok(());
        };
        if !self.hover_line.replace(true) {
            self.surface
                .set_layer_pixels(HOVER_LINE_LAYER, 1, 1, PixelFormat::Rgba8, &[255, 255, 255, 255])?;
        }
        self.surface.place_layer(
            HOVER_LINE_LAYER,
            Placement::Rect {
                x: x - 0.5,
                y: 15.0,
                width: 1.0,
                height: 24.0,
            },
            Interpolation::None,
            0.6,
        )?;
        let Some(thumbnail) = crate::video::hover_thumbnail(self.time(x)) else {
            if self.thumbnail.borrow_mut().take().is_some() {
                self.surface.set_layer(THUMBNAIL_LAYER, 0, 0, PixelFormat::Rgba8)?;
            }
            return Ok(());
        };
        let changed = !self
            .thumbnail
            .borrow()
            .as_ref()
            .is_some_and(|shown| Arc::ptr_eq(shown, &thumbnail));
        let (w, h) = (thumbnail.width, thumbnail.height);
        if changed {
            // A one-pixel accent frame around the picture.
            let (bw, bh) = (w as usize + 2, h as usize + 2);
            let accent = [(ACCENT >> 16) as u8, (ACCENT >> 8) as u8, ACCENT as u8, 255];
            let mut pixels = accent.repeat(bw * bh);
            for y in 0..h as usize {
                let row = &thumbnail.rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
                let at = ((y + 1) * bw + 1) * 4;
                pixels[at..at + row.len()].copy_from_slice(row);
            }
            self.surface
                .set_layer_pixels(THUMBNAIL_LAYER, bw as u32, bh as u32, PixelFormat::Rgba8, &pixels)?;
            *self.thumbnail.borrow_mut() = Some(thumbnail);
        }
        let scale = (HOVER_WIDTH / f64::from(w)).min(HOVER_HEIGHT / f64::from(h));
        let (width, height) = (f64::from(w + 2) * scale, f64::from(h + 2) * scale);
        let left = (x - width / 2.0).clamp(0.0, (metrics.width - width).max(0.0));
        self.surface.place_layer(
            THUMBNAIL_LAYER,
            Placement::Rect {
                x: left,
                y: -(height + HOVER_GAP + BUTTON_ROW),
                width,
                height,
            },
            Interpolation::High,
            1.0,
        )
    }

    fn move_to(&self, drag: Drag, at: f64, kind: PointerKind) {
        crate::app::post(move |app| {
            if let Drag::Selection(anchor) = drag {
                crate::video::select(app, anchor, at);
            }
            if drag.previews(kind) {
                crate::video::seek(app, at);
            }
        });
    }

    fn draw(&self) -> Result<()> {
        let video_mode = self.sink.mode.with(|m| m == "Video");
        if !video_mode {
            if self.layer.get() != (0, 0) {
                self.surface.set_layer(0, 0, 0, PixelFormat::Rgba8)?;
                self.layer.set((0, 0));
            }
            return Ok(());
        }
        let duration = self.sink.video_duration.get();
        let position = self.sink.video_position.get();
        let (start, end) = (self.sink.trim_start.get(), self.sink.trim_end.get());
        let joins = self.sink.video_joins.get();
        let panel_bg = self.theme.argb(Tone::Panel);
        let well_bg = self.theme.argb(Tone::Well);
        let text_fg = self.theme.argb(Tone::Text);
        let muted_fg = self.theme.argb(Tone::Muted);
        let metrics = self.metrics.get();
        let (width, height) = (
            (metrics.width * metrics.scaling).ceil() as u32,
            (metrics.height * metrics.scaling).ceil() as u32,
        );
        if width == 0 || height == 0 {
            if self.layer.get() != (0, 0) {
                self.surface.set_layer(0, 0, 0, PixelFormat::Rgba8)?;
                self.layer.set((0, 0));
            }
            return Ok(());
        }
        let Some(mut image) = tiny_skia::Pixmap::new(width, height) else {
            return Err(rustolonia::Error::Load(
                "Could not allocate the video timeline.".into(),
            ));
        };
        let scale = metrics.scaling as f32;
        let color = |argb: u32| {
            tiny_skia::Color::from_rgba8(
                (argb >> 16) as u8,
                (argb >> 8) as u8,
                argb as u8,
                (argb >> 24) as u8,
            )
        };
        image.fill(color(panel_bg));
        let mut rect = |x: f64, y: f64, w: f64, h: f64, argb: u32| {
            if let Some(rect) = tiny_skia::Rect::from_xywh(
                x as f32 * scale,
                y as f32 * scale,
                w.max(1.0) as f32 * scale,
                h as f32 * scale,
            ) {
                let mut paint = tiny_skia::Paint {
                    anti_alias: false,
                    ..Default::default()
                };
                paint.set_color(color(argb));
                image.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
            }
        };
        let track_width = (metrics.width - 2.0 * INSET).max(1.0);
        rect(INSET, 15.0, track_width, 24.0, well_bg);
        if duration > 0.0 {
            let left = self.x(start.min(end));
            let right = self.x(start.max(end));
            if end != start {
                rect(left, 15.0, right - left, 24.0, 0xFF245B80);
                rect(left - 3.0, 12.0, 6.0, 30.0, 0xFF37A9F5);
                rect(right - 3.0, 12.0, 6.0, 30.0, 0xFF37A9F5);
            }
            for join in joins {
                rect(self.x(join) - 1.0, 17.0, 2.0, 20.0, 0xFFF9A825);
            }
            let playhead = self.x(position);
            rect(playhead - 1.0, 3.0, 2.0, 40.0, text_fg);
            // A grip to grab.
            rect(playhead - 5.0, 2.0, 10.0, 7.0, text_fg);
            rect(playhead - 3.0, 9.0, 6.0, 2.0, text_fg);
            for tick in 0..=10 {
                rect(
                    INSET + track_width * f64::from(tick) / 10.0,
                    44.0,
                    1.0,
                    5.0,
                    muted_fg,
                );
            }
        }
        if self.layer.get() != (width, height) {
            self.surface
                .set_layer(0, width, height, PixelFormat::Rgba8)?;
            self.layer.set((width, height));
        }
        self.surface
            .write_layer(0, 0, 0, width, height, image.data(), width as usize * 4)?;
        self.surface
            .place_layer(0, Placement::Fill, Interpolation::None, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selections_preview_where_they_start_and_end_but_not_in_between() {
        for anchor in [0.0, 5.0, 10.0] {
            let drag = Drag::Selection(anchor);
            assert!(drag.previews(PointerKind::Pressed));
            for _ in 0..200 {
                assert!(!drag.previews(PointerKind::Moved));
            }
            assert!(drag.previews(PointerKind::Released));
        }
    }

    #[test]
    fn playhead_scrubbing_keeps_requesting_live_previews() {
        for kind in [
            PointerKind::Pressed,
            PointerKind::Moved,
            PointerKind::Released,
        ] {
            assert!(Drag::Playhead.previews(kind));
        }
    }

    #[test]
    fn the_playhead_is_grabbed_along_its_line_unless_a_handle_is_as_close() {
        assert_eq!(grab_kind(true, 300.0, Some(0.0)), Grab::Playhead);
        assert_eq!(grab_kind(false, 0.0, None), Grab::Playhead);
        assert_eq!(grab_kind(false, PLAYHEAD_HIT, None), Grab::Playhead);
        assert_eq!(grab_kind(false, PLAYHEAD_HIT + 1.0, None), Grab::Track);
        assert_eq!(grab_kind(false, 3.0, Some(1.0)), Grab::Handle);
        assert_eq!(grab_kind(false, 1.0, Some(3.0)), Grab::Playhead);
        assert_eq!(grab_kind(false, 2.0, Some(2.0)), Grab::Handle);
        assert_eq!(grab_kind(false, 0.0, Some(0.0)), Grab::Handle);
        assert_eq!(grab_kind(false, 40.0, Some(7.0)), Grab::Handle);
    }
}
