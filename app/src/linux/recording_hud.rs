//! Floating always-on-top recording controls window for Linux.
//!
//! Wayland compositors such as Hyprland often hide or omit system tray icons,
//! so active recordings always display a compact on-screen bar with Pause,
//! Stop and Cancel controls.

use super::capture::RecordingState;
use rustolonia::{
    AppScope, Border, Brush, Button, Color, Ellipse, EventSubscription, FontWeight,
    HorizontalAlignment, Orientation, Result, SizeToContent, StackPanel, TextBlock,
    VerticalAlignment, Window, WindowDecorations,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BAR_BG: Color = Color::rgb(0x1B, 0x1C, 0x1F);
const BAR_BORDER: Color = Color::rgb(0x47, 0x4A, 0x51);
const TEXT_WHITE: Color = Color::rgb(0xFF, 0xFF, 0xFF);
const DOT_LIVE: Color = Color::rgb(0xFF, 0x52, 0x52);
const DOT_PAUSED: Color = Color::rgb(0xFF, 0xC1, 0x07);
const STOP_BG: Color = Color::rgb(0xD1, 0x34, 0x38);
const BUTTON_BG: Color = Color::rgb(0x32, 0x35, 0x3B);

#[derive(Default)]
struct RecordingClock {
    accumulated: Duration,
    started_at: Option<Instant>,
}

impl RecordingClock {
    fn resume(&mut self, now: Instant) {
        if self.started_at.is_none() {
            self.started_at = Some(now);
        }
    }

    fn pause(&mut self, now: Instant) {
        if let Some(started) = self.started_at.take() {
            self.accumulated += now.saturating_duration_since(started);
        }
    }

    fn elapsed(&self, now: Instant) -> Duration {
        self.accumulated
            + self.started_at.map_or(Duration::ZERO, |started| {
                now.saturating_duration_since(started)
            })
    }
}

fn format_clock(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

fn status_text(state: RecordingState, elapsed: Duration) -> String {
    match state {
        RecordingState::Starting => "Starting…".to_owned(),
        RecordingState::Recording => format!("REC  {}", format_clock(elapsed)),
        RecordingState::Paused => format!("PAUSED  {}", format_clock(elapsed)),
        RecordingState::Stopping => "Saving…".to_owned(),
        RecordingState::Restarting => "Restarting…".to_owned(),
        RecordingState::Cancelling => "Cancelling…".to_owned(),
    }
}

struct HudWindow {
    window: Window,
    dot: Ellipse,
    label: TextBlock,
    pause_button: Button,
    stop_button: Button,
    cancel_button: Button,
    state: RecordingState,
    clock: Arc<Mutex<RecordingClock>>,
    stop_ticker: Arc<AtomicBool>,
    programmatic_close: Arc<AtomicBool>,
    _subscriptions: Vec<EventSubscription>,
}

impl HudWindow {
    fn new(scope: &AppScope, initial_state: RecordingState) -> Result<Self> {
        let mut subscriptions = Vec::new();
        let clock = Arc::new(Mutex::new(RecordingClock::default()));
        if initial_state == RecordingState::Recording {
            clock
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .resume(Instant::now());
        }

        let dot = Ellipse::new()?;
        dot.set_width(10.0)?;
        dot.set_height(10.0)?;
        dot.set_fill(Brush::solid(if initial_state == RecordingState::Paused {
            DOT_PAUSED
        } else {
            DOT_LIVE
        }))?;
        dot.set_vertical_alignment(VerticalAlignment::Center)?;

        let label = TextBlock::new()?;
        label.set_text(status_text(initial_state, Duration::ZERO))?;
        label.set_foreground(Brush::solid(TEXT_WHITE))?;
        label.set_font_weight(FontWeight::DemiBold)?;
        label.set_font_size(13.0)?;
        label.set_min_width(116.0)?;
        label.set_vertical_alignment(VerticalAlignment::Center)?;

        let pause_button = Button::new()?;
        pause_button.set_content(if initial_state == RecordingState::Paused {
            "Resume"
        } else {
            "Pause"
        })?;
        pause_button.set_background(Brush::solid(BUTTON_BG))?;
        pause_button.set_foreground(Brush::solid(TEXT_WHITE))?;
        pause_button.set_padding((10.0, 5.0))?;
        pause_button.set_vertical_alignment(VerticalAlignment::Center)?;
        subscriptions.push(pause_button.subscribe_click(|_| {
            super::shared::pause_recording();
        })?);

        let stop_button = Button::new()?;
        stop_button.set_content("Stop")?;
        stop_button.set_background(Brush::solid(STOP_BG))?;
        stop_button.set_foreground(Brush::solid(TEXT_WHITE))?;
        stop_button.set_font_weight(FontWeight::DemiBold)?;
        stop_button.set_padding((12.0, 5.0))?;
        stop_button.set_vertical_alignment(VerticalAlignment::Center)?;
        subscriptions.push(stop_button.subscribe_click(|_| {
            super::shared::stop_recording();
        })?);

        let cancel_button = Button::new()?;
        cancel_button.set_content("Cancel")?;
        cancel_button.set_background(Brush::solid(BUTTON_BG))?;
        cancel_button.set_foreground(Brush::solid(TEXT_WHITE))?;
        cancel_button.set_padding((10.0, 5.0))?;
        cancel_button.set_vertical_alignment(VerticalAlignment::Center)?;
        subscriptions.push(cancel_button.subscribe_click(|_| {
            super::shared::cancel_recording();
        })?);

        let row = StackPanel::new()?;
        row.set_orientation(Orientation::Horizontal)?;
        row.set_spacing(8.0)?;
        row.set_horizontal_alignment(HorizontalAlignment::Center)?;
        row.set_vertical_alignment(VerticalAlignment::Center)?;
        let children = row.children()?;
        children.add(&dot)?;
        children.add(&label)?;
        children.add(&pause_button)?;
        children.add(&stop_button)?;
        children.add(&cancel_button)?;

        let frame = Border::new()?;
        frame.set_background(Brush::solid(BAR_BG))?;
        frame.set_border_brush(Brush::solid(BAR_BORDER))?;
        frame.set_border_thickness(1.0)?;
        frame.set_padding((12.0, 8.0))?;
        frame.set_child(&row)?;

        let window = Window::new()?;
        window.set_title("Jiffshot Recording")?;
        window.set_window_decorations(WindowDecorations::Full)?;
        window.set_can_resize(false)?;
        window.set_size_to_content(SizeToContent::WIDTH_AND_HEIGHT)?;
        window.set_show_in_taskbar(true)?;
        window.set_background(Brush::solid(BAR_BG))?;
        window.set_content(&frame)?;
        scope.set_topmost(&window, true)?;

        let programmatic_close = Arc::new(AtomicBool::new(false));
        let closing_flag = Arc::clone(&programmatic_close);
        subscriptions.push(window.subscribe_closing(move |event| {
            if !closing_flag.load(Ordering::Acquire) && super::control::recording_active() {
                // Closing the recording bar stops and saves the active recording
                // rather than leaving an unstoppable background process.
                event.cancel = true;
                super::shared::stop_recording();
            }
        })?);

        window.show()?;

        let stop_ticker = Arc::new(AtomicBool::new(false));
        let ticker_stop = Arc::clone(&stop_ticker);
        let ticker_scope = scope.clone();
        let _ = std::thread::Builder::new()
            .name("jiffshot-recording-hud-clock".to_owned())
            .spawn(move || {
                while !ticker_stop.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(500));
                    if ticker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if ticker_scope.post(refresh_clock_on_ui).is_err() {
                        break;
                    }
                }
            });

        Ok(Self {
            window,
            dot,
            label,
            pause_button,
            stop_button,
            cancel_button,
            state: initial_state,
            clock,
            stop_ticker,
            programmatic_close,
            _subscriptions: subscriptions,
        })
    }

    fn apply_state(&mut self, state: RecordingState) {
        self.state = state;
        let now = Instant::now();
        let elapsed = {
            let mut clock = self
                .clock
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            match state {
                RecordingState::Recording => clock.resume(now),
                RecordingState::Restarting => {
                    *clock = RecordingClock::default();
                }
                RecordingState::Paused
                | RecordingState::Stopping
                | RecordingState::Cancelling
                | RecordingState::Starting => clock.pause(now),
            }
            clock.elapsed(now)
        };
        let dot_color = match state {
            RecordingState::Paused => DOT_PAUSED,
            _ => DOT_LIVE,
        };
        let _ = self.dot.set_fill(Brush::solid(dot_color));
        let _ = self.label.set_text(status_text(state, elapsed));
        let _ = self
            .pause_button
            .set_content(if state == RecordingState::Paused {
                "Resume"
            } else {
                "Pause"
            });
        let interactive = matches!(state, RecordingState::Recording | RecordingState::Paused);
        let _ = self.pause_button.set_enabled(interactive);
        let _ = self.stop_button.set_enabled(interactive);
        let _ = self.cancel_button.set_enabled(interactive);
    }

    fn refresh_clock(&self) {
        if matches!(
            self.state,
            RecordingState::Recording | RecordingState::Paused
        ) {
            let elapsed = self
                .clock
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .elapsed(Instant::now());
            let _ = self.label.set_text(status_text(self.state, elapsed));
        }
    }

    fn close(self) {
        self.stop_ticker.store(true, Ordering::Release);
        self.programmatic_close.store(true, Ordering::Release);
        if let Err(error) = self.window.close() {
            eprintln!("jiffshot: could not close the recording controls window: {error}");
        }
    }
}

thread_local! {
    static HUD: RefCell<Option<HudWindow>> = const { RefCell::new(None) };
}

fn refresh_clock_on_ui() {
    HUD.with(|slot| {
        if let Some(hud) = slot.borrow().as_ref() {
            hud.refresh_clock();
        }
    });
}

/// Shows, updates, or closes the on-screen recording controls on the UI thread.
pub(crate) fn update(state: Option<RecordingState>) {
    let Some(scope) = crate::app::scope() else {
        return;
    };
    let _ = scope.clone().post(move || match state {
        Some(RecordingState::Starting) => {
            // Wait until the desktop portal dialog closes and recording begins.
        }
        Some(active) => {
            HUD.with(|slot| {
                let mut hud = slot.borrow_mut();
                if let Some(existing) = hud.as_mut() {
                    existing.apply_state(active);
                } else {
                    match HudWindow::new(&scope, active) {
                        Ok(created) => *hud = Some(created),
                        Err(error) => {
                            eprintln!("jiffshot: could not open recording controls window: {error}")
                        }
                    }
                }
            });
        }
        None => {
            let existing = HUD.with(|slot| slot.borrow_mut().take());
            if let Some(hud) = existing {
                hud.close();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_clock_accumulates_active_time_and_freezes_while_paused() {
        let mut clock = RecordingClock::default();
        let t0 = Instant::now();
        assert_eq!(clock.elapsed(t0), Duration::ZERO);
        clock.resume(t0);
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(clock.elapsed(t1), Duration::from_secs(5));
        clock.pause(t1);
        let t2 = t1 + Duration::from_secs(10);
        assert_eq!(clock.elapsed(t2), Duration::from_secs(5));
        clock.resume(t2);
        let t3 = t2 + Duration::from_secs(3);
        assert_eq!(clock.elapsed(t3), Duration::from_secs(8));
    }

    #[test]
    fn status_text_formats_recording_paused_and_stopping_states() {
        assert_eq!(
            status_text(RecordingState::Recording, Duration::from_secs(3_661)),
            "REC  01:01:01"
        );
        assert_eq!(
            status_text(RecordingState::Paused, Duration::from_secs(65)),
            "PAUSED  00:01:05"
        );
        assert_eq!(
            status_text(RecordingState::Stopping, Duration::ZERO),
            "Saving…"
        );
    }
}
