//! Desktop notifications for capture results and active recording controls.

use futures_util::StreamExt;
use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

const NOTIFICATION_TIMEOUT: Duration = Duration::from_secs(3);
const NOTIFICATIONS_NAME: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
const ACTION_STOP: &str = "stop";
const ACTION_PAUSE: &str = "pause";
const ACTION_RESUME: &str = "resume";

#[derive(Clone, Copy)]
pub(super) enum Urgency {
    Normal,
    Critical,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RecordingState {
    Recording,
    Paused,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RecordingAction {
    Stop,
    TogglePause,
}

enum RecordingCommand {
    Update {
        state: RecordingState,
        shortcut_hint: Option<String>,
    },
    Close,
}

/// Persistent, actionable desktop notification for an active screen recording.
pub(super) struct RecordingNotification {
    commands: async_channel::Sender<RecordingCommand>,
}

impl RecordingNotification {
    pub(super) fn start(
        state: RecordingState,
        shortcut_hint: Option<String>,
        on_action: impl Fn(RecordingAction) + Send + 'static,
    ) -> Self {
        let (commands, receiver) = async_channel::unbounded();
        if let Err(error) = std::thread::Builder::new()
            .name("jiffshot-recording-notification".to_owned())
            .spawn(move || {
                if let Err(error) = futures_lite::future::block_on(run_recording_notification(
                    state,
                    shortcut_hint,
                    receiver,
                    on_action,
                )) {
                    eprintln!("Could not show recording desktop notification: {error}");
                }
            })
        {
            eprintln!("Could not start recording desktop notification worker: {error}");
        }
        Self { commands }
    }

    pub(super) fn update(&self, state: RecordingState, shortcut_hint: Option<String>) {
        let _ = self.commands.try_send(RecordingCommand::Update {
            state,
            shortcut_hint,
        });
    }

    pub(super) fn close(&self) {
        let _ = self.commands.try_send(RecordingCommand::Close);
    }
}

impl Drop for RecordingNotification {
    fn drop(&mut self) {
        self.close();
    }
}

pub(super) fn send(summary: &'static str, body: String, urgency: Urgency) {
    if let Err(error) = std::thread::Builder::new()
        .name("jiffshot-notification".to_owned())
        .spawn(move || {
            if let Err(error) = futures_lite::future::block_on(send_async(summary, &body, urgency))
            {
                eprintln!("Could not deliver desktop notification ({summary}): {error}");
            }
        })
    {
        eprintln!("Could not start desktop notification ({summary}): {error}");
    }
}

async fn with_timeout<T>(
    timeout: Duration,
    future: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    futures_lite::future::or(future, async {
        async_io::Timer::after(timeout).await;
        Err("the notification service did not respond".to_owned())
    })
    .await
}

async fn connect_proxy() -> Result<zbus::Proxy<'static>, String> {
    let connection = zbus::Connection::session()
        .await
        .map_err(|error| format!("could not connect to the session bus: {error}"))?;
    zbus::Proxy::new(
        &connection,
        NOTIFICATIONS_NAME,
        NOTIFICATIONS_PATH,
        NOTIFICATIONS_NAME,
    )
    .await
    .map_err(|error| format!("could not connect to the notification service: {error}"))
}

async fn send_async(summary: &str, body: &str, urgency: Urgency) -> Result<(), String> {
    with_timeout(NOTIFICATION_TIMEOUT, async {
        let proxy = connect_proxy().await?;
        let hints: HashMap<&str, zbus::zvariant::Value<'_>> = [(
            "urgency",
            zbus::zvariant::Value::from(match urgency {
                Urgency::Normal => 1_u8,
                Urgency::Critical => 2_u8,
            }),
        )]
        .into_iter()
        .collect();
        let body = escape_markup(body);
        let _: u32 = proxy
            .call(
                "Notify",
                &(
                    "Jiffshot",
                    0_u32,
                    "com.devolutions.Jiffshot",
                    summary,
                    body.as_str(),
                    Vec::<&str>::new(),
                    hints,
                    -1_i32,
                ),
            )
            .await
            .map_err(|error| format!("the notification service rejected the message: {error}"))?;
        Ok(())
    })
    .await
}

enum NotificationEvent {
    Command(Option<RecordingCommand>),
    Action(Option<zbus::Message>),
    Closed(Option<zbus::Message>),
}

async fn run_recording_notification(
    initial_state: RecordingState,
    initial_hint: Option<String>,
    commands: async_channel::Receiver<RecordingCommand>,
    on_action: impl Fn(RecordingAction),
) -> Result<(), String> {
    let proxy = with_timeout(NOTIFICATION_TIMEOUT, connect_proxy()).await?;
    run_recording_notification_on(proxy, initial_state, initial_hint, commands, on_action).await
}

async fn run_recording_notification_on(
    proxy: zbus::Proxy<'static>,
    initial_state: RecordingState,
    initial_hint: Option<String>,
    commands: async_channel::Receiver<RecordingCommand>,
    on_action: impl Fn(RecordingAction),
) -> Result<(), String> {
    let (mut action_invoked, mut notification_closed) = with_timeout(NOTIFICATION_TIMEOUT, async {
        let action_invoked = proxy
            .receive_signal("ActionInvoked")
            .await
            .map_err(|error| format!("could not subscribe to notification actions: {error}"))?;
        let notification_closed =
            proxy
                .receive_signal("NotificationClosed")
                .await
                .map_err(|error| {
                    format!("could not subscribe to notification close events: {error}")
                })?;
        Ok((action_invoked, notification_closed))
    })
    .await?;

    let mut active_id =
        Some(notify_recording(&proxy, 0, initial_state, initial_hint.as_deref()).await?);

    // Handle any close or state updates that arrived while the initial Notify call was in flight.
    let mut pending_update = None;
    loop {
        match commands.try_recv() {
            Ok(RecordingCommand::Close) | Err(async_channel::TryRecvError::Closed) => {
                if let Some(id) = active_id.take() {
                    let _ = close_notification(&proxy, id).await;
                }
                return Ok(());
            }
            Ok(RecordingCommand::Update {
                state,
                shortcut_hint,
            }) => {
                pending_update = Some((state, shortcut_hint));
            }
            Err(async_channel::TryRecvError::Empty) => break,
        }
    }
    if let Some((state, shortcut_hint)) = pending_update {
        active_id = Some(
            notify_recording(
                &proxy,
                active_id.unwrap_or(0),
                state,
                shortcut_hint.as_deref(),
            )
            .await?,
        );
    }

    loop {
        let event = futures_lite::future::or(
            async { NotificationEvent::Command(commands.recv().await.ok()) },
            futures_lite::future::or(
                async { NotificationEvent::Action(action_invoked.next().await) },
                async { NotificationEvent::Closed(notification_closed.next().await) },
            ),
        )
        .await;
        match event {
            NotificationEvent::Command(Some(RecordingCommand::Update {
                state,
                shortcut_hint,
            })) => {
                match notify_recording(
                    &proxy,
                    active_id.unwrap_or(0),
                    state,
                    shortcut_hint.as_deref(),
                )
                .await
                {
                    Ok(id) => active_id = Some(id),
                    Err(error) => {
                        eprintln!("Could not update recording desktop notification: {error}");
                    }
                }
            }
            NotificationEvent::Command(Some(RecordingCommand::Close) | None) => break,
            NotificationEvent::Action(Some(message)) => {
                if let Ok((id, key)) = message.body().deserialize::<(u32, String)>() {
                    if let Some(action) = recording_action_for_signal(active_id, id, key.as_str()) {
                        on_action(action);
                    }
                }
            }
            NotificationEvent::Closed(Some(message)) => {
                if let Ok((id, _reason)) = message.body().deserialize::<(u32, u32)>() {
                    if active_id == Some(id) {
                        active_id = None;
                    }
                }
            }
            NotificationEvent::Action(None) | NotificationEvent::Closed(None) => break,
        }
    }

    if let Some(id) = active_id {
        if let Err(error) = close_notification(&proxy, id).await {
            eprintln!("Could not close recording desktop notification: {error}");
        }
    }
    Ok(())
}

async fn notify_recording(
    proxy: &zbus::Proxy<'_>,
    replaces_id: u32,
    state: RecordingState,
    shortcut_hint: Option<&str>,
) -> Result<u32, String> {
    let (summary, body, actions) = recording_notification_content(state, shortcut_hint);
    let body = escape_markup(&body);
    let hints = recording_notification_hints();
    with_timeout(NOTIFICATION_TIMEOUT, async {
        proxy
            .call(
                "Notify",
                &(
                    "Jiffshot",
                    replaces_id,
                    "com.devolutions.Jiffshot",
                    summary,
                    body.as_str(),
                    actions,
                    hints,
                    0_i32,
                ),
            )
            .await
            .map_err(|error| format!("the notification service rejected the message: {error}"))
    })
    .await
}

async fn close_notification(proxy: &zbus::Proxy<'_>, id: u32) -> Result<(), String> {
    with_timeout(NOTIFICATION_TIMEOUT, async {
        let _: () = proxy
            .call("CloseNotification", &(id,))
            .await
            .map_err(|error| format!("the notification service rejected close: {error}"))?;
        Ok(())
    })
    .await
}

fn recording_notification_content(
    state: RecordingState,
    shortcut_hint: Option<&str>,
) -> (&'static str, String, Vec<&'static str>) {
    let hint = shortcut_hint.map(str::trim).filter(|hint| !hint.is_empty());
    match state {
        RecordingState::Recording => {
            let body = match hint {
                Some(hint) => {
                    format!("{hint}. Use the buttons below or run jiffshot --record to stop.")
                }
                None => {
                    "Use Stop or Pause below, or run jiffshot --record again to stop.".to_owned()
                }
            };
            (
                "Recording screen",
                body,
                vec![ACTION_STOP, "Stop", ACTION_PAUSE, "Pause"],
            )
        }
        RecordingState::Paused => {
            let body = match hint {
                Some(hint) => {
                    format!("{hint}. Use the buttons below or run jiffshot --record to stop.")
                }
                None => {
                    "Use Resume or Stop below, or run jiffshot --record again to stop.".to_owned()
                }
            };
            (
                "Recording paused",
                body,
                vec![ACTION_STOP, "Stop", ACTION_RESUME, "Resume"],
            )
        }
    }
}

fn recording_notification_hints() -> HashMap<&'static str, zbus::zvariant::Value<'static>> {
    [
        ("urgency", zbus::zvariant::Value::from(1_u8)),
        ("resident", zbus::zvariant::Value::from(true)),
        (
            "category",
            zbus::zvariant::Value::from("x-jiffshot.recording"),
        ),
    ]
    .into_iter()
    .collect()
}

fn recording_action_for_signal(
    active_id: Option<u32>,
    signal_id: u32,
    action_key: &str,
) -> Option<RecordingAction> {
    if active_id != Some(signal_id) {
        return None;
    }
    match action_key {
        ACTION_STOP => Some(RecordingAction::Stop),
        ACTION_PAUSE | ACTION_RESUME => Some(RecordingAction::TogglePause),
        _ => None,
    }
}

fn escape_markup(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_text_cannot_inject_markup() {
        assert_eq!(
            escape_markup("Saved <image> & \"notes\" in 'captures'."),
            "Saved &lt;image&gt; &amp; &quot;notes&quot; in &apos;captures&apos;."
        );
        assert_eq!(escape_markup("plain\ntext"), "plain\ntext");
    }

    #[test]
    fn recording_notification_content_matches_state_and_shortcut_hint() {
        let (summary, body, actions) =
            recording_notification_content(RecordingState::Recording, None);
        assert_eq!(summary, "Recording screen");
        assert!(body.contains("jiffshot --record"));
        assert_eq!(actions, vec!["stop", "Stop", "pause", "Pause"]);

        let (summary, body, actions) = recording_notification_content(
            RecordingState::Paused,
            Some("Press Shift+F10 to stop, Shift+F9 to pause"),
        );
        assert_eq!(summary, "Recording paused");
        assert!(body.contains("Shift+F10"));
        assert_eq!(actions, vec!["stop", "Stop", "resume", "Resume"]);

        let (_, blank_hint_body, _) =
            recording_notification_content(RecordingState::Recording, Some("   "));
        assert!(blank_hint_body.contains("Use Stop or Pause below"));
    }

    #[test]
    fn recording_notification_hints_mark_persistent_resident() {
        let hints = recording_notification_hints();
        assert_eq!(
            hints.get("urgency"),
            Some(&zbus::zvariant::Value::from(1_u8))
        );
        assert_eq!(
            hints.get("resident"),
            Some(&zbus::zvariant::Value::from(true))
        );
        assert!(hints.contains_key("category"));
    }

    #[test]
    fn recording_action_signal_filters_by_active_notification_id() {
        assert_eq!(
            recording_action_for_signal(Some(7), 7, "stop"),
            Some(RecordingAction::Stop)
        );
        assert_eq!(
            recording_action_for_signal(Some(7), 7, "pause"),
            Some(RecordingAction::TogglePause)
        );
        assert_eq!(
            recording_action_for_signal(Some(7), 7, "resume"),
            Some(RecordingAction::TogglePause)
        );
        assert_eq!(recording_action_for_signal(Some(7), 7, "default"), None);
        assert_eq!(recording_action_for_signal(Some(7), 8, "stop"), None);
        assert_eq!(recording_action_for_signal(None, 7, "stop"), None);
    }

    #[test]
    fn recording_notification_round_trips_actions_updates_and_close_over_dbus() {
        use std::io::{BufRead, BufReader};
        use std::process::{Child, Command, Stdio};
        use std::sync::{mpsc, Arc, Mutex};
        use zbus::object_server::SignalEmitter;

        struct BusGuard(Child);
        impl Drop for BusGuard {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        let mut child = match Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => panic!("could not start private dbus-daemon: {error}"),
        };
        let mut address = String::new();
        BufReader::new(child.stdout.take().expect("dbus-daemon stdout"))
            .read_line(&mut address)
            .expect("read dbus address");
        let _bus_guard = BusGuard(child);
        let address = address.trim().to_owned();
        assert!(!address.is_empty(), "dbus-daemon printed an empty address");

        #[derive(Debug)]
        struct RecordedNotify {
            replaces_id: u32,
            summary: String,
            body: String,
            actions: Vec<String>,
            resident: bool,
            expire_timeout: i32,
        }

        struct MockNotifications {
            next_id: Mutex<u32>,
            notifies: Arc<Mutex<Vec<RecordedNotify>>>,
            closed: Arc<Mutex<Vec<u32>>>,
            notify_tx: mpsc::Sender<u32>,
            close_tx: mpsc::Sender<u32>,
        }

        #[zbus::interface(name = "org.freedesktop.Notifications")]
        impl MockNotifications {
            #[allow(clippy::too_many_arguments)]
            fn notify(
                &self,
                _app_name: &str,
                replaces_id: u32,
                _app_icon: &str,
                summary: &str,
                body: &str,
                actions: Vec<String>,
                hints: HashMap<String, zbus::zvariant::OwnedValue>,
                expire_timeout: i32,
            ) -> u32 {
                let id = if replaces_id != 0 {
                    replaces_id
                } else {
                    let mut next = self.next_id.lock().unwrap();
                    *next += 1;
                    *next
                };
                let resident = hints
                    .get("resident")
                    .and_then(|value| bool::try_from(value).ok())
                    .unwrap_or(false);
                self.notifies.lock().unwrap().push(RecordedNotify {
                    replaces_id,
                    summary: summary.to_owned(),
                    body: body.to_owned(),
                    actions,
                    resident,
                    expire_timeout,
                });
                let _ = self.notify_tx.send(id);
                id
            }

            fn close_notification(&self, id: u32) {
                self.closed.lock().unwrap().push(id);
                let _ = self.close_tx.send(id);
            }

            #[zbus(signal)]
            async fn action_invoked(
                emitter: &SignalEmitter<'_>,
                id: u32,
                action_key: &str,
            ) -> zbus::Result<()>;

            #[zbus(signal)]
            async fn notification_closed(
                emitter: &SignalEmitter<'_>,
                id: u32,
                reason: u32,
            ) -> zbus::Result<()>;
        }

        let notifies = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(Vec::new()));
        let (notify_tx, notify_rx) = mpsc::channel();
        let (close_tx, close_rx) = mpsc::channel();
        let mock = MockNotifications {
            next_id: Mutex::new(0),
            notifies: Arc::clone(&notifies),
            closed: Arc::clone(&closed),
            notify_tx,
            close_tx,
        };

        let server = futures_lite::future::block_on(async {
            zbus::connection::Builder::address(address.as_str())
                .expect("valid dbus address")
                .name(NOTIFICATIONS_NAME)
                .expect("valid well-known name")
                .serve_at(NOTIFICATIONS_PATH, mock)
                .expect("serve mock notifications")
                .build()
                .await
                .expect("connect mock notifications service")
        });

        let client = futures_lite::future::block_on(async {
            zbus::connection::Builder::address(address.as_str())
                .expect("valid dbus address")
                .build()
                .await
                .expect("connect client to private bus")
        });
        let proxy = futures_lite::future::block_on(async {
            zbus::Proxy::new(
                &client,
                NOTIFICATIONS_NAME,
                NOTIFICATIONS_PATH,
                NOTIFICATIONS_NAME,
            )
            .await
            .expect("create notifications proxy")
        });

        let (commands_tx, commands_rx) = async_channel::unbounded();
        let (action_tx, action_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            futures_lite::future::block_on(run_recording_notification_on(
                proxy,
                RecordingState::Recording,
                None,
                commands_rx,
                move |action| {
                    let _ = action_tx.send(action);
                },
            ))
            .expect("notification worker should succeed");
        });

        let first_id = notify_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("initial notification should arrive");
        assert_eq!(first_id, 1);

        let iface = server
            .object_server()
            .interface::<_, MockNotifications>(NOTIFICATIONS_PATH);
        let iface = futures_lite::future::block_on(iface).expect("mock interface");
        let emitter = iface.signal_emitter();

        // Wrong ID is ignored; matching Pause action is delivered.
        futures_lite::future::block_on(async {
            MockNotifications::action_invoked(emitter, 999, "stop")
                .await
                .unwrap();
            MockNotifications::action_invoked(emitter, first_id, "pause")
                .await
                .unwrap();
        });
        assert_eq!(
            action_rx
                .recv_timeout(Duration::from_secs(3))
                .expect("pause action"),
            RecordingAction::TogglePause
        );

        // In-place update uses replaces_id == first_id and carries shortcut hint.
        commands_tx
            .try_send(RecordingCommand::Update {
                state: RecordingState::Paused,
                shortcut_hint: Some("Press Shift+F10 to stop".to_owned()),
            })
            .unwrap();
        let updated_id = notify_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("updated notification");
        assert_eq!(updated_id, first_id);

        // If the daemon closes the notification, a subsequent update re-posts with replaces_id == 0.
        futures_lite::future::block_on(async {
            MockNotifications::notification_closed(emitter, first_id, 2)
                .await
                .unwrap();
        });
        std::thread::sleep(Duration::from_millis(50));
        commands_tx
            .try_send(RecordingCommand::Update {
                state: RecordingState::Recording,
                shortcut_hint: Some("Press Shift+F10 to stop".to_owned()),
            })
            .unwrap();
        let second_id = notify_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("re-posted notification");
        assert_eq!(second_id, 2);

        // Matching Stop action arrives, and Close calls CloseNotification(second_id).
        futures_lite::future::block_on(async {
            MockNotifications::action_invoked(emitter, second_id, "stop")
                .await
                .unwrap();
        });
        assert_eq!(
            action_rx
                .recv_timeout(Duration::from_secs(3))
                .expect("stop action"),
            RecordingAction::Stop
        );

        commands_tx.try_send(RecordingCommand::Close).unwrap();
        let closed_id = close_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("CloseNotification call");
        assert_eq!(closed_id, second_id);
        worker.join().unwrap();

        let recorded = notifies.lock().unwrap();
        assert_eq!(recorded.len(), 3);
        assert_eq!(recorded[0].replaces_id, 0);
        assert_eq!(recorded[0].summary, "Recording screen");
        assert_eq!(recorded[0].actions, vec!["stop", "Stop", "pause", "Pause"]);
        assert!(recorded[0].resident);
        assert_eq!(recorded[0].expire_timeout, 0);

        assert_eq!(recorded[1].replaces_id, 1);
        assert_eq!(recorded[1].summary, "Recording paused");
        assert!(recorded[1].body.contains("Shift+F10"));
        assert_eq!(
            recorded[1].actions,
            vec!["stop", "Stop", "resume", "Resume"]
        );

        assert_eq!(recorded[2].replaces_id, 0);
        assert_eq!(recorded[2].summary, "Recording screen");
        assert_eq!(*closed.lock().unwrap(), vec![2]);
    }
}
