//! Coordinates tray, persistent notification, and automatic global shortcuts
//! while a Linux screen recording is active.

use super::capture::RecordingState;
use super::notification::{self, RecordingAction, RecordingNotification};
use super::shortcut::{self, ShortcutAction, ShortcutEnd};
use super::tray::{self, RecordingMenuState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone)]
pub(super) struct Actions {
    pub(super) on_stop: Arc<dyn Fn() + Send + Sync>,
    pub(super) on_toggle_pause: Arc<dyn Fn() + Send + Sync>,
    pub(super) on_cancel: Arc<dyn Fn() + Send + Sync>,
    pub(super) on_open: Arc<dyn Fn() + Send + Sync>,
    pub(super) on_quit: Arc<dyn Fn() + Send + Sync>,
    pub(super) on_status: Arc<dyn Fn(String) + Send + Sync>,
}

struct ActiveControls {
    generation: u64,
    state: notification::RecordingState,
    notification: RecordingNotification,
    temp_tray: Option<tray::Session>,
    shortcut_stop: Option<async_channel::Sender<()>>,
    shortcut_hint: Arc<Mutex<Option<String>>>,
}

impl Drop for ActiveControls {
    fn drop(&mut self) {
        self.notification.close();
        if let Some(stop) = self.shortcut_stop.take() {
            let _ = stop.try_send(());
        }
    }
}

#[derive(Default)]
struct Coordinator {
    generation: u64,
    active: Option<ActiveControls>,
}

static COORDINATOR: Mutex<Coordinator> = Mutex::new(Coordinator {
    generation: 0,
    active: None,
});

/// `None` when persistent recording shortcuts are not bound; `Some(hint)` when
/// they are active (with `hint` formatted from any non-empty portal triggers).
static PERSISTENT_SHORTCUTS: Mutex<Option<Option<String>>> = Mutex::new(None);

/// Suppresses repeated automatic portal prompts in the current run after the
/// desktop denies or lacks GlobalShortcuts support.
static AUTO_SHORTCUTS_SUPPRESSED: AtomicBool = AtomicBool::new(false);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Records whether persistent global shortcuts currently include recording
/// pause/stop controls so automatic recording shortcuts avoid duplicate binds.
pub(super) fn set_persistent_recording_shortcuts(bindings: Option<Vec<(ShortcutAction, String)>>) {
    let hint = bindings.map(|bindings| shortcut::format_recording_shortcut_hint(&bindings));
    if hint.is_some() {
        AUTO_SHORTCUTS_SUPPRESSED.store(false, Ordering::Release);
    }
    *lock(&PERSISTENT_SHORTCUTS) = hint;
}

/// Dismisses any active recording controls (notification, temporary tray, and
/// recording-scoped global shortcuts).
pub(super) fn clear() {
    let dropped = lock(&COORDINATOR).active.take();
    drop(dropped);
}

/// Synchronizes tray, desktop notification, and automatic recording shortcuts
/// with a recording state transition (`None` when the recorder has exited).
pub(super) fn on_recording_state(
    state: Option<RecordingState>,
    has_persistent_tray: bool,
    update_persistent_tray: impl FnOnce(RecordingMenuState),
    actions: &Actions,
) {
    let tray_status = tray_status_for_recording_state(state);
    update_persistent_tray(tray_status);

    let Some(notification_state) = notification_state_for_recording_state(state) else {
        if matches!(
            state,
            Some(RecordingState::Stopping | RecordingState::Cancelling) | None
        ) {
            let dropped = lock(&COORDINATOR).active.take();
            drop(dropped);
        }
        return;
    };

    let mut shortcut_to_spawn = None;
    {
        let mut coordinator = lock(&COORDINATOR);
        if let Some(active) = coordinator.active.as_mut() {
            active.state = notification_state;
            let hint = lock(&active.shortcut_hint).clone();
            active.notification.update(notification_state, hint);
            if let Some(temp_tray) = &active.temp_tray {
                temp_tray.set_recording_state(tray_status);
            }
            return;
        }

        coordinator.generation += 1;
        let generation = coordinator.generation;
        let persistent = lock(&PERSISTENT_SHORTCUTS).clone();
        let initial_hint = persistent.clone().flatten();
        let shortcut_hint = Arc::new(Mutex::new(initial_hint.clone()));

        let notification_actions = actions.clone();
        let notification =
            RecordingNotification::start(notification_state, initial_hint, move |action| {
                match action {
                    RecordingAction::Stop => (notification_actions.on_stop)(),
                    RecordingAction::TogglePause => (notification_actions.on_toggle_pause)(),
                }
            });

        let temp_tray = if has_persistent_tray {
            None
        } else {
            let tray_actions = actions.clone();
            tray::Session::start_with_recording(tray_status, move |event| match event {
                tray::Event::StopRecording => (tray_actions.on_stop)(),
                tray::Event::PauseRecording => (tray_actions.on_toggle_pause)(),
                tray::Event::CancelRecording => (tray_actions.on_cancel)(),
                tray::Event::Open => (tray_actions.on_open)(),
                tray::Event::Quit => (tray_actions.on_quit)(),
                tray::Event::Ready
                | tray::Event::Capture
                | tray::Event::Record
                | tray::Event::Unavailable(_) => {}
            })
            .ok()
        };

        let shortcut_stop = if should_request_auto_shortcuts(
            persistent.is_some(),
            AUTO_SHORTCUTS_SUPPRESSED.load(Ordering::Acquire),
        ) {
            let (stop_tx, stop_rx) = async_channel::bounded(1);
            shortcut_to_spawn = Some((
                generation,
                stop_rx,
                Arc::clone(&shortcut_hint),
                actions.clone(),
            ));
            Some(stop_tx)
        } else {
            None
        };

        coordinator.active = Some(ActiveControls {
            generation,
            state: notification_state,
            notification,
            temp_tray,
            shortcut_stop,
            shortcut_hint,
        });
    }

    if let Some((generation, stop_rx, hint_slot, actions)) = shortcut_to_spawn {
        spawn_recording_shortcuts(generation, stop_rx, hint_slot, actions);
    }
}

fn spawn_recording_shortcuts(
    generation: u64,
    stop: async_channel::Receiver<()>,
    hint_slot: Arc<Mutex<Option<String>>>,
    actions: Actions,
) {
    if let Err(error) = std::thread::Builder::new()
        .name("jiffshot-recording-shortcuts".to_owned())
        .spawn(move || {
            let bound_actions = actions.clone();
            let result = futures_lite::future::block_on(shortcut::listen_recording_controls(
                stop,
                move |bindings| {
                    let hint = shortcut::format_recording_shortcut_hint(&bindings);
                    *lock(&hint_slot) = hint.clone();
                    apply_bound_shortcut_hint(generation, hint, &bound_actions);
                    Ok(())
                },
                move |action| {
                    match action {
                        ShortcutAction::StopRecording => (actions.on_stop)(),
                        ShortcutAction::PauseRecording => (actions.on_toggle_pause)(),
                        ShortcutAction::Capture
                        | ShortcutAction::ToggleRecording
                        | ShortcutAction::Preset(_) => {}
                    }
                    Ok(())
                },
            ));
            match result {
                Ok(ShortcutEnd::Stopped) => {}
                Ok(ShortcutEnd::ClosedByDesktop) => {
                    AUTO_SHORTCUTS_SUPPRESSED.store(true, Ordering::Release);
                    eprintln!(
                        "jiffshot: the desktop closed automatic recording shortcuts; use the tray, notification, or jiffshot --record to stop"
                    );
                }
                Err(error) => {
                    AUTO_SHORTCUTS_SUPPRESSED.store(true, Ordering::Release);
                    eprintln!("jiffshot: automatic recording shortcuts unavailable: {error}");
                }
            }
        })
    {
        eprintln!("jiffshot: could not start automatic recording shortcuts: {error}");
    }
}

fn apply_bound_shortcut_hint(generation: u64, hint: Option<String>, actions: &Actions) {
    let updated = {
        let coordinator = lock(&COORDINATOR);
        match coordinator.active.as_ref() {
            Some(active) if active.generation == generation => {
                active.notification.update(active.state, hint.clone());
                true
            }
            _ => false,
        }
    };
    if updated {
        if let Some(status) = status_for_bound_shortcuts(hint.as_deref()) {
            (actions.on_status)(status);
        }
    }
}

fn tray_status_for_recording_state(state: Option<RecordingState>) -> RecordingMenuState {
    match state {
        Some(RecordingState::Recording | RecordingState::Restarting) => {
            RecordingMenuState::Recording
        }
        Some(RecordingState::Paused) => RecordingMenuState::Paused,
        Some(RecordingState::Starting | RecordingState::Stopping | RecordingState::Cancelling)
        | None => RecordingMenuState::Idle,
    }
}

fn notification_state_for_recording_state(
    state: Option<RecordingState>,
) -> Option<notification::RecordingState> {
    match state {
        Some(RecordingState::Recording) => Some(notification::RecordingState::Recording),
        Some(RecordingState::Paused) => Some(notification::RecordingState::Paused),
        Some(
            RecordingState::Starting
            | RecordingState::Stopping
            | RecordingState::Restarting
            | RecordingState::Cancelling,
        )
        | None => None,
    }
}

fn should_request_auto_shortcuts(persistent_active: bool, suppressed: bool) -> bool {
    !persistent_active && !suppressed
}

fn status_for_bound_shortcuts(hint: Option<&str>) -> Option<String> {
    let hint = hint.map(str::trim).filter(|hint| !hint.is_empty())?;
    Some(format!("Recording… {hint}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_states_map_cleanly_to_tray_and_notification_states() {
        assert_eq!(
            tray_status_for_recording_state(Some(RecordingState::Starting)),
            RecordingMenuState::Idle
        );
        assert_eq!(
            tray_status_for_recording_state(Some(RecordingState::Recording)),
            RecordingMenuState::Recording
        );
        assert_eq!(
            tray_status_for_recording_state(Some(RecordingState::Paused)),
            RecordingMenuState::Paused
        );
        assert_eq!(
            tray_status_for_recording_state(Some(RecordingState::Stopping)),
            RecordingMenuState::Idle
        );
        assert_eq!(
            tray_status_for_recording_state(Some(RecordingState::Cancelling)),
            RecordingMenuState::Idle
        );
        assert_eq!(
            tray_status_for_recording_state(None),
            RecordingMenuState::Idle
        );

        assert_eq!(
            notification_state_for_recording_state(Some(RecordingState::Starting)),
            None
        );
        assert_eq!(
            notification_state_for_recording_state(Some(RecordingState::Recording)),
            Some(notification::RecordingState::Recording)
        );
        assert_eq!(
            notification_state_for_recording_state(Some(RecordingState::Paused)),
            Some(notification::RecordingState::Paused)
        );
        assert_eq!(
            notification_state_for_recording_state(Some(RecordingState::Stopping)),
            None
        );
        assert_eq!(notification_state_for_recording_state(None), None);
    }

    #[test]
    fn auto_shortcuts_respect_persistent_bindings_and_suppression() {
        assert!(should_request_auto_shortcuts(false, false));
        assert!(!should_request_auto_shortcuts(true, false));
        assert!(!should_request_auto_shortcuts(false, true));
        assert!(!should_request_auto_shortcuts(true, true));
    }

    #[test]
    fn bound_shortcut_status_skips_empty_hints() {
        assert_eq!(status_for_bound_shortcuts(None), None);
        assert_eq!(status_for_bound_shortcuts(Some("  ")), None);
        assert_eq!(
            status_for_bound_shortcuts(Some("Press Shift+F10 to stop")),
            Some("Recording… Press Shift+F10 to stop".to_owned())
        );
    }
}
