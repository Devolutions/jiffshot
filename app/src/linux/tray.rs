//! StatusNotifier tray integration with a visible-window fallback.

use ksni::TrayMethods;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

const STARTING: u8 = 0;
const READY: u8 = 1;
const ACTIVE: u8 = 2;
const LOST: u8 = 3;
const STOPPED: u8 = 4;
const RECORDING_IDLE: u8 = 0;
const RECORDING_ACTIVE: u8 = 1;
const RECORDING_PAUSED: u8 = 2;
const HOST_CHECK_INTERVAL: Duration = Duration::from_secs(2);
const HOST_CHECK_TIMEOUT: Duration = Duration::from_secs(3);
const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum RecordingMenuState {
    #[default]
    Idle,
    Recording,
    Paused,
}

impl RecordingMenuState {
    fn as_u8(self) -> u8 {
        match self {
            Self::Idle => RECORDING_IDLE,
            Self::Recording => RECORDING_ACTIVE,
            Self::Paused => RECORDING_PAUSED,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            RECORDING_ACTIVE => Self::Recording,
            RECORDING_PAUSED => Self::Paused,
            _ => Self::Idle,
        }
    }
}

#[derive(Debug)]
pub(crate) enum Event {
    Ready,
    Open,
    Capture,
    Record,
    StopRecording,
    PauseRecording,
    CancelRecording,
    Quit,
    Unavailable(String),
}

enum Message {
    Open,
    Capture,
    Record,
    StopRecording,
    PauseRecording,
    CancelRecording,
    UpdateMenu,
    Quit,
    Lost(String),
    Stop,
}

pub(crate) struct Session {
    state: Arc<AtomicU8>,
    recording: Arc<AtomicU8>,
    sender: mpsc::Sender<Message>,
}

impl Session {
    pub(crate) fn start(on_event: impl Fn(Event) + Send + 'static) -> Result<Self, String> {
        Self::start_with_recording(RecordingMenuState::Idle, on_event)
    }

    pub(crate) fn start_with_recording(
        initial_recording: RecordingMenuState,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Self, String> {
        let icons = tray_icons(super::settings::dark_tray_icon().unwrap_or(false))?;
        let state = Arc::new(AtomicU8::new(STARTING));
        let recording = Arc::new(AtomicU8::new(initial_recording.as_u8()));
        let (sender, receiver) = mpsc::channel();
        let item = Item {
            icons,
            state: Arc::clone(&state),
            recording: Arc::clone(&recording),
            sender: sender.clone(),
        };
        let worker_state = Arc::clone(&state);
        std::thread::Builder::new()
            .name("jiffshot-tray".to_owned())
            .spawn(move || run(item, worker_state, receiver, on_event))
            .map_err(|error| format!("could not start the tray worker: {error}"))?;
        Ok(Self {
            state,
            recording,
            sender,
        })
    }

    pub(crate) fn activate(&self) -> bool {
        self.state
            .compare_exchange(READY, ACTIVE, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(crate) fn is_active(&self) -> bool {
        self.state.load(Ordering::Acquire) == ACTIVE
    }

    pub(crate) fn set_recording_state(&self, next: RecordingMenuState) {
        if self.recording.swap(next.as_u8(), Ordering::AcqRel) != next.as_u8() {
            let _ = self.sender.send(Message::UpdateMenu);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.state.store(STOPPED, Ordering::Release);
        let _ = self.sender.send(Message::Stop);
    }
}

struct TrayIcons {
    idle: Vec<u8>,
    recording: Vec<u8>,
    paused: Vec<u8>,
}

struct Item {
    icons: TrayIcons,
    state: Arc<AtomicU8>,
    recording: Arc<AtomicU8>,
    sender: mpsc::Sender<Message>,
}

impl Item {
    fn send(&self, message: Message) {
        if self.sender.send(message).is_err() && self.state.load(Ordering::Acquire) != STOPPED {
            eprintln!("Could not deliver a tray action: the tray worker has stopped");
        }
    }

    fn recording_state(&self) -> RecordingMenuState {
        RecordingMenuState::from_u8(self.recording.load(Ordering::Acquire))
    }

    fn current_icon(&self) -> &[u8] {
        match self.recording_state() {
            RecordingMenuState::Idle => &self.icons.idle,
            RecordingMenuState::Recording => &self.icons.recording,
            RecordingMenuState::Paused => &self.icons.paused,
        }
    }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        "jiffshot".to_owned()
    }

    fn title(&self) -> String {
        match self.recording_state() {
            RecordingMenuState::Idle => "Jiffshot".to_owned(),
            RecordingMenuState::Recording => "Jiffshot — Recording".to_owned(),
            RecordingMenuState::Paused => "Jiffshot — Recording paused".to_owned(),
        }
    }

    fn status(&self) -> ksni::Status {
        match self.recording_state() {
            RecordingMenuState::Idle => ksni::Status::Active,
            RecordingMenuState::Recording | RecordingMenuState::Paused => {
                ksni::Status::NeedsAttention
            }
        }
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        let description = match self.recording_state() {
            RecordingMenuState::Idle => String::new(),
            RecordingMenuState::Recording => "Screen recording in progress".to_owned(),
            RecordingMenuState::Paused => "Screen recording paused".to_owned(),
        };
        ksni::ToolTip {
            title: self.title(),
            description,
            ..Default::default()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![ksni::Icon {
            width: 32,
            height: 32,
            data: self.current_icon().to_vec(),
        }]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(Message::Open);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;

        match self.recording_state() {
            RecordingMenuState::Idle => vec![
                StandardItem {
                    label: "Open Jiffshot".to_owned(),
                    activate: Box::new(|item: &mut Self| item.send(Message::Open)),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Capture screen or window".to_owned(),
                    activate: Box::new(|item: &mut Self| item.send(Message::Capture)),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Record screen".to_owned(),
                    activate: Box::new(|item: &mut Self| item.send(Message::Record)),
                    ..Default::default()
                }
                .into(),
                ksni::MenuItem::Separator,
                StandardItem {
                    label: "Quit Jiffshot".to_owned(),
                    activate: Box::new(|item: &mut Self| item.send(Message::Quit)),
                    ..Default::default()
                }
                .into(),
            ],
            RecordingMenuState::Recording | RecordingMenuState::Paused => {
                let pause_label = match self.recording_state() {
                    RecordingMenuState::Paused => "Resume recording",
                    RecordingMenuState::Recording | RecordingMenuState::Idle => "Pause recording",
                };
                vec![
                    StandardItem {
                        label: "Stop recording".to_owned(),
                        activate: Box::new(|item: &mut Self| item.send(Message::StopRecording)),
                        ..Default::default()
                    }
                    .into(),
                    StandardItem {
                        label: pause_label.to_owned(),
                        activate: Box::new(|item: &mut Self| item.send(Message::PauseRecording)),
                        ..Default::default()
                    }
                    .into(),
                    StandardItem {
                        label: "Cancel recording".to_owned(),
                        activate: Box::new(|item: &mut Self| item.send(Message::CancelRecording)),
                        ..Default::default()
                    }
                    .into(),
                    ksni::MenuItem::Separator,
                    StandardItem {
                        label: "Open Jiffshot".to_owned(),
                        activate: Box::new(|item: &mut Self| item.send(Message::Open)),
                        ..Default::default()
                    }
                    .into(),
                    ksni::MenuItem::Separator,
                    StandardItem {
                        label: "Quit Jiffshot".to_owned(),
                        activate: Box::new(|item: &mut Self| item.send(Message::Quit)),
                        ..Default::default()
                    }
                    .into(),
                ]
            }
        }
    }

    fn watcher_offline(&self, reason: ksni::OfflineReason) -> bool {
        if mark_lost(&self.state) {
            self.send(Message::Lost(format!(
                "the desktop tray watcher went away ({reason:?})"
            )));
        }
        false
    }
}

fn tray_icons(dark: bool) -> Result<TrayIcons, String> {
    let idle = tray_icon(dark)?;
    let recording = badge_tray_icon(&idle, RecordingMenuState::Recording);
    let paused = badge_tray_icon(&idle, RecordingMenuState::Paused);
    Ok(TrayIcons {
        idle,
        recording,
        paused,
    })
}

fn badge_tray_icon(base: &[u8], status: RecordingMenuState) -> Vec<u8> {
    const SIZE: i32 = 32;
    const CENTER_X: i32 = 24;
    const CENTER_Y: i32 = 24;
    const OUTER_RADIUS_SQ: i32 = 49;
    const INNER_RADIUS_SQ: i32 = 25;
    const WHITE_RING: [u8; 4] = [255, 255, 255, 255];
    const RECORDING_RED: [u8; 4] = [255, 229, 57, 53];
    const PAUSED_AMBER: [u8; 4] = [255, 245, 158, 11];
    const PAUSED_BAR: [u8; 4] = [255, 30, 41, 59];

    let mut pixels = base.to_vec();
    let fill = match status {
        RecordingMenuState::Idle => return pixels,
        RecordingMenuState::Recording => RECORDING_RED,
        RecordingMenuState::Paused => PAUSED_AMBER,
    };
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x - CENTER_X;
            let dy = y - CENTER_Y;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq > OUTER_RADIUS_SQ {
                continue;
            }
            let pixel = if dist_sq > INNER_RADIUS_SQ {
                WHITE_RING
            } else if status == RecordingMenuState::Paused
                && (21..=27).contains(&y)
                && (matches!(x, 22 | 23 | 25 | 26))
            {
                PAUSED_BAR
            } else {
                fill
            };
            let offset = ((y * SIZE + x) * 4) as usize;
            pixels[offset..offset + 4].copy_from_slice(&pixel);
        }
    }
    pixels
}

fn tray_icon(dark: bool) -> Result<Vec<u8>, String> {
    let bytes = if dark {
        include_bytes!("../../../assets/jiffshot-tray-dark.png").as_slice()
    } else {
        include_bytes!("../../../assets/jiffshot-tray.png").as_slice()
    };
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|error| format!("could not load the tray icon: {error}"))?
        .into_rgba8();
    if image.dimensions() != (32, 32) {
        return Err("the tray icon must be 32 by 32 pixels".to_owned());
    }
    let mut pixels = image.into_raw();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    Ok(pixels)
}

fn mark_lost(state: &AtomicU8) -> bool {
    let mut current = state.load(Ordering::Acquire);
    loop {
        if !matches!(current, STARTING | READY | ACTIVE) {
            return false;
        }
        match state.compare_exchange_weak(current, LOST, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(actual) => current = actual,
        }
    }
}

struct WorkerGuard<'a, F: Fn(Event)> {
    state: &'a AtomicU8,
    on_event: &'a F,
}

impl<F: Fn(Event)> Drop for WorkerGuard<'_, F> {
    fn drop(&mut self) {
        if mark_lost(self.state) {
            (self.on_event)(Event::Unavailable(
                "the system tray worker stopped unexpectedly".to_owned(),
            ));
        }
    }
}

fn run(
    item: Item,
    state: Arc<AtomicU8>,
    receiver: mpsc::Receiver<Message>,
    on_event: impl Fn(Event),
) {
    let _guard = WorkerGuard {
        state: &state,
        on_event: &on_event,
    };
    let handle = match futures_lite::future::block_on(item.spawn()) {
        Ok(handle) => handle,
        Err(error) => {
            if mark_lost(&state) || state.load(Ordering::Acquire) == LOST {
                on_event(Event::Unavailable(error.to_string()));
            }
            return;
        }
    };
    let connection = match futures_lite::future::block_on(zbus::Connection::session()) {
        Ok(connection) => connection,
        Err(error) => {
            if mark_lost(&state) || state.load(Ordering::Acquire) == LOST {
                on_event(Event::Unavailable(format!(
                    "could not monitor the desktop tray: {error}"
                )));
            }
            futures_lite::future::block_on(handle.shutdown());
            return;
        }
    };
    let watcher = match futures_lite::future::block_on(async {
        zbus::proxy::Builder::<zbus::Proxy<'_>>::new(&connection)
            .destination(WATCHER_NAME)?
            .path(WATCHER_PATH)?
            .interface(WATCHER_NAME)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
    }) {
        Ok(watcher) => watcher,
        Err(error) => {
            if mark_lost(&state) || state.load(Ordering::Acquire) == LOST {
                on_event(Event::Unavailable(format!(
                    "could not monitor the desktop tray: {error}"
                )));
            }
            futures_lite::future::block_on(handle.shutdown());
            return;
        }
    };
    let host_available = || {
        futures_lite::future::block_on(futures_lite::future::or(
            async {
                watcher
                    .get_property::<bool>("IsStatusNotifierHostRegistered")
                    .await
                    .map_err(|error| format!("could not check the desktop tray host: {error}"))
                    .and_then(|available| {
                        available
                            .then_some(())
                            .ok_or_else(|| "the desktop tray host is unavailable".to_owned())
                    })
            },
            async {
                async_io::Timer::after(HOST_CHECK_TIMEOUT).await;
                Err("the desktop tray host did not respond".to_owned())
            },
        ))
    };
    if let Err(error) = host_available() {
        if mark_lost(&state) || state.load(Ordering::Acquire) == LOST {
            on_event(Event::Unavailable(error));
        }
    } else if state
        .compare_exchange(STARTING, READY, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        on_event(Event::Ready);
        loop {
            match receiver.recv_timeout(HOST_CHECK_INTERVAL) {
                Ok(Message::Open) => on_event(Event::Open),
                Ok(Message::Capture) => on_event(Event::Capture),
                Ok(Message::Record) => on_event(Event::Record),
                Ok(Message::StopRecording) => on_event(Event::StopRecording),
                Ok(Message::PauseRecording) => on_event(Event::PauseRecording),
                Ok(Message::CancelRecording) => on_event(Event::CancelRecording),
                Ok(Message::UpdateMenu) => {
                    let _ = futures_lite::future::block_on(handle.update(|_| {}));
                }
                Ok(Message::Quit) => on_event(Event::Quit),
                Ok(Message::Lost(reason)) => {
                    if state.load(Ordering::Acquire) != STOPPED {
                        on_event(Event::Unavailable(reason));
                    } else if state.load(Ordering::Acquire) == LOST {
                        on_event(Event::Unavailable(
                            "the desktop tray became unavailable while starting".to_owned(),
                        ));
                    }
                    break;
                }
                Ok(Message::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let result = if handle.is_closed() {
                        Err("the desktop tray service stopped".to_owned())
                    } else {
                        host_available()
                    };
                    if let Err(error) = result {
                        if mark_lost(&state) || state.load(Ordering::Acquire) == LOST {
                            on_event(Event::Unavailable(error));
                        }
                        break;
                    }
                }
            }
        }
    }
    futures_lite::future::block_on(handle.shutdown());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_is_not_active_until_host_ready_and_acknowledged() {
        let (sender, _receiver) = mpsc::channel();
        let session = Session {
            state: Arc::new(AtomicU8::new(STARTING)),
            recording: Arc::new(AtomicU8::new(RECORDING_IDLE)),
            sender,
        };
        assert!(!session.is_active());
        assert!(!session.activate());
        session.state.store(READY, Ordering::Release);
        assert!(!session.is_active());
        assert!(session.activate());
        assert!(session.is_active());
        assert!(!session.activate());
    }

    #[test]
    fn losing_the_host_disables_close_to_tray_even_before_ui_dispatch() {
        let (sender, _receiver) = mpsc::channel();
        let session = Session {
            state: Arc::new(AtomicU8::new(ACTIVE)),
            recording: Arc::new(AtomicU8::new(RECORDING_IDLE)),
            sender,
        };
        assert!(mark_lost(&session.state));
        assert!(!session.is_active());
        assert!(!session.activate());
        assert!(!mark_lost(&session.state));
    }

    #[test]
    fn tray_menu_exposes_recording_controls_when_recording_or_paused() {
        use ksni::Tray;

        let labels = |item: &Item| -> Vec<String> {
            item.menu()
                .into_iter()
                .filter_map(|entry| match entry {
                    ksni::MenuItem::Standard(standard) => Some(standard.label),
                    _ => None,
                })
                .collect()
        };
        let (sender, receiver) = mpsc::channel();
        let state = Arc::new(AtomicU8::new(ACTIVE));
        let recording = Arc::new(AtomicU8::new(RECORDING_IDLE));
        let session = Session {
            state: Arc::clone(&state),
            recording: Arc::clone(&recording),
            sender: sender.clone(),
        };
        let item = Item {
            icons: tray_icons(false).expect("tray icons should build"),
            state,
            recording,
            sender,
        };
        assert!(labels(&item).contains(&"Record screen".to_owned()));
        assert!(!labels(&item).contains(&"Stop recording".to_owned()));

        session.set_recording_state(RecordingMenuState::Recording);
        assert!(matches!(receiver.try_recv(), Ok(Message::UpdateMenu)));
        let active_labels = labels(&item);
        assert!(active_labels.contains(&"Stop recording".to_owned()));
        assert!(active_labels.contains(&"Pause recording".to_owned()));
        assert!(active_labels.contains(&"Cancel recording".to_owned()));

        session.set_recording_state(RecordingMenuState::Paused);
        assert!(matches!(receiver.try_recv(), Ok(Message::UpdateMenu)));
        let paused_labels = labels(&item);
        assert!(paused_labels.contains(&"Stop recording".to_owned()));
        assert!(paused_labels.contains(&"Resume recording".to_owned()));
        assert!(paused_labels.contains(&"Cancel recording".to_owned()));

        session.set_recording_state(RecordingMenuState::Idle);
        assert!(matches!(receiver.try_recv(), Ok(Message::UpdateMenu)));
        assert!(labels(&item).contains(&"Record screen".to_owned()));
    }

    #[test]
    fn unexpected_worker_exit_reports_failure_and_disables_the_tray() {
        let state = AtomicU8::new(ACTIVE);
        let (sender, receiver) = mpsc::channel();
        {
            let callback = |event| sender.send(event).expect("the receiver should remain open");
            let _guard = WorkerGuard {
                state: &state,
                on_event: &callback,
            };
        }
        assert_eq!(state.load(Ordering::Acquire), LOST);
        assert!(matches!(
            receiver.try_recv().expect("the worker failure should be reported"),
            Event::Unavailable(message) if message.contains("stopped unexpectedly")
        ));
    }

    #[test]
    fn tray_icon_matches_the_embedded_argb_pixels() {
        let pixels = tray_icon(false).expect("the embedded icon should decode");
        let source = image::load_from_memory_with_format(
            include_bytes!("../../../assets/jiffshot-tray.png"),
            image::ImageFormat::Png,
        )
        .expect("the original icon should decode")
        .into_rgba8();
        assert_eq!(pixels.len(), 32 * 32 * 4);
        for (argb, rgba) in pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(source.as_raw().as_chunks::<4>().0)
        {
            assert_eq!(*argb, [rgba[3], rgba[0], rgba[1], rgba[2]]);
        }
        assert!(pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[0] != 0));
    }

    fn menu_labels(item: &Item) -> Vec<String> {
        use ksni::Tray;
        item.menu()
            .into_iter()
            .filter_map(|entry| match entry {
                ksni::MenuItem::Standard(standard) => Some(standard.label),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn tray_menu_title_status_and_icon_reflect_recording_state() {
        use ksni::Tray;

        let (sender, receiver) = mpsc::channel();
        let recording = Arc::new(AtomicU8::new(RECORDING_IDLE));
        let mut item = Item {
            icons: tray_icons(false).expect("tray icons should build"),
            recording: Arc::clone(&recording),
            state: Arc::new(AtomicU8::new(ACTIVE)),
            sender,
        };

        assert_eq!(
            menu_labels(&item),
            vec![
                "Open Jiffshot",
                "Capture screen or window",
                "Record screen",
                "Quit Jiffshot",
            ]
        );
        assert_eq!(item.title(), "Jiffshot");
        assert_eq!(item.status(), ksni::Status::Active);
        assert_eq!(item.tool_tip().description, "");
        let idle_pixmap = item.icon_pixmap()[0].data.clone();

        recording.store(RECORDING_ACTIVE, Ordering::Release);
        assert_eq!(
            menu_labels(&item),
            vec![
                "Stop recording",
                "Pause recording",
                "Cancel recording",
                "Open Jiffshot",
                "Quit Jiffshot",
            ]
        );
        assert!(item.title().contains("Recording"));
        assert_eq!(item.status(), ksni::Status::NeedsAttention);
        assert!(item.tool_tip().description.contains("in progress"));
        let recording_pixmap = item.icon_pixmap()[0].data.clone();
        assert_ne!(recording_pixmap, idle_pixmap);
        assert_eq!(recording_pixmap.len(), 32 * 32 * 4);
        let center = ((24 * 32 + 24) * 4) as usize;
        assert_eq!(&recording_pixmap[center..center + 4], &[255, 229, 57, 53]);

        // Activating Stop, Pause, and Cancel menu items delivers the expected worker messages.
        let mut recording_menu = item.menu();
        if let ksni::MenuItem::Standard(stop) = &mut recording_menu[0] {
            (stop.activate)(&mut item);
        }
        if let ksni::MenuItem::Standard(pause) = &mut recording_menu[1] {
            (pause.activate)(&mut item);
        }
        if let ksni::MenuItem::Standard(cancel) = &mut recording_menu[2] {
            (cancel.activate)(&mut item);
        }
        assert!(matches!(receiver.try_recv(), Ok(Message::StopRecording)));
        assert!(matches!(receiver.try_recv(), Ok(Message::PauseRecording)));
        assert!(matches!(receiver.try_recv(), Ok(Message::CancelRecording)));

        recording.store(RECORDING_PAUSED, Ordering::Release);
        assert_eq!(
            menu_labels(&item),
            vec![
                "Stop recording",
                "Resume recording",
                "Cancel recording",
                "Open Jiffshot",
                "Quit Jiffshot",
            ]
        );
        assert!(item.title().contains("paused"));
        assert_eq!(item.status(), ksni::Status::NeedsAttention);
        assert!(item.tool_tip().description.contains("paused"));
        let paused_pixmap = item.icon_pixmap()[0].data.clone();
        assert_ne!(paused_pixmap, idle_pixmap);
        assert_ne!(paused_pixmap, recording_pixmap);
    }
}
