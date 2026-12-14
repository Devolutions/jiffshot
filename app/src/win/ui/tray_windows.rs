//! Windows notification-area integration. Explorer delivers the clicks
//! to a hidden window on the same UI thread as the tray model.

use super::{clicked, menu, TrayBinding, RECENT};
use crate::ui::UiOnly;
use jiffshot_capture::wide;
use rustolonia::{
    AccessText, AnyEl, AppScope, Border, Command, Control, Error, EventSubscription, MenuFlyout,
    MenuItem, MenuItemToggleType, PlacementMode, Result, Separator, TextBlock, TrayEvent,
    TrayMenuItem, Upcast, Window, WindowDecorations,
};
use std::cell::Cell;
use std::io;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW,
    NOTIFYICONIDENTIFIER, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, GetCursorPos, GetMessageTime,
    LoadImageW, RegisterClassW, RegisterWindowMessageW, HICON, IMAGE_ICON, LR_DEFAULTSIZE,
    LR_LOADFROMFILE, WM_APP, WM_CONTEXTMENU, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WNDCLASSW,
    WS_POPUP,
};

const NOTIFY: u32 = WM_APP + 1;
const ICON_ID: u32 = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1; // NINF_KEY from shellapi.h.

#[derive(Clone, Copy, PartialEq, Eq)]
enum RightButton {
    Idle,
    Pressed,
    Released(i32),
    ContextHandled(i32),
}

pub(in crate::ui) struct Tray {
    hwnd: HWND,
    scope: AppScope,
    icon: Cell<HICON>,
    dark_icon: Cell<bool>,
    taskbar_created: u32,
    registered: Cell<bool>,
    right_button: Cell<RightButton>,
    popup: TrayMenu,
}

fn load_error(operation: &str) -> Error {
    Error::Load(format!("{operation}: {}", io::Error::last_os_error()))
}

fn load_icon(dark: bool) -> Result<HICON> {
    let path = wide(&super::super::tray_icon_file(dark)?);
    // SAFETY: path is a NUL-terminated UTF-16 filename valid for this call.
    let icon = unsafe {
        LoadImageW(
            null_mut(),
            path.as_ptr(),
            IMAGE_ICON,
            0,
            0,
            LR_LOADFROMFILE | LR_DEFAULTSIZE,
        )
    };
    if icon.is_null() {
        return Err(load_error("could not load the tray icon"));
    }
    Ok(icon)
}

impl Tray {
    pub(super) fn new(scope: AppScope) -> Result<Self> {
        let popup = TrayMenu::new(&scope)?;
        let class_name = wide("JiffshotTray");
        let instance = unsafe { GetModuleHandleW(null()) };
        static REGISTERED: OnceLock<()> = OnceLock::new();
        if REGISTERED.get().is_none() {
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: class_name.as_ptr(),
                ..unsafe { zeroed() }
            };
            if unsafe { RegisterClassW(&class) } == 0 {
                return Err(load_error("could not register the tray window class"));
            }
            let _ = REGISTERED.set(());
        }
        let taskbar_created = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        if taskbar_created == 0 {
            return Err(load_error("could not register the taskbar restart message"));
        }
        // A hidden top-level window receives Explorer's TaskbarCreated broadcast.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(load_error("could not create the tray window"));
        }
        let icon = load_icon(false).inspect_err(|_| {
            // SAFETY: this window was just created on this thread and is not mounted.
            unsafe { DestroyWindow(hwnd) };
        })?;
        Ok(Self {
            hwnd,
            scope,
            icon: Cell::new(icon),
            dark_icon: Cell::new(false),
            taskbar_created,
            registered: Cell::new(false),
            right_button: Cell::new(RightButton::Idle),
            popup,
        })
    }

    pub(in crate::ui) fn ensure_icon(&self) -> Result<()> {
        if !self.registered.get() {
            add_icon(self.hwnd, self.icon.get())?;
            self.registered.set(true);
        }
        Ok(())
    }

    pub(in crate::ui) fn set_dark_icon(&self, dark: bool) -> Result<()> {
        if self.dark_icon.get() == dark {
            return Ok(());
        }
        let icon = load_icon(dark)?;
        if self.registered.get() {
            let mut data = notification(self.hwnd);
            data.uFlags = NIF_ICON;
            data.hIcon = icon;
            // SAFETY: data identifies our registered icon and holds a live icon handle.
            if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
                // SAFETY: this unshared handle was not installed or stored.
                unsafe { DestroyIcon(icon) };
                return Err(Error::Load(
                    "Explorer could not update the tray icon".into(),
                ));
            }
        }
        let previous = self.icon.replace(icon);
        self.dark_icon.set(dark);
        // SAFETY: the previous unshared handle is no longer used by this tray.
        unsafe { DestroyIcon(previous) };
        Ok(())
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &notification(self.hwnd));
            DestroyWindow(self.hwnd);
            DestroyIcon(self.icon.get());
        }
    }
}

fn notification(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..unsafe { zeroed() }
    }
}

fn add_icon(hwnd: HWND, icon: HICON) -> Result<()> {
    let mut data = notification(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = NOTIFY;
    data.hIcon = icon;
    let tooltip = wide("Jiffshot");
    data.szTip[..tooltip.len()].copy_from_slice(&tooltip);
    // Explorer requires the notification version after each registration.
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
        return Err(Error::Load("Explorer could not add the tray icon".into()));
    }
    if unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) } == 0 {
        unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
        return Err(Error::Load(
            "Explorer could not set the tray icon notification version".into(),
        ));
    }
    Ok(())
}

fn opens_menu(
    notification: u32,
    message_time: i32,
    right_button: &Cell<RightButton>,
    swap: impl FnOnce() -> bool,
) -> Option<bool> {
    match notification {
        WM_RBUTTONDOWN => {
            right_button.set(RightButton::Pressed);
            None
        }
        WM_RBUTTONUP => {
            let previous = right_button.replace(RightButton::Released(message_time));
            (previous != RightButton::ContextHandled(message_time)).then(|| !swap())
        }
        WM_CONTEXTMENU => {
            // Only suppress a companion notification for the same input time.
            // A later keyboard context request must still open the menu.
            match right_button.replace(RightButton::Idle) {
                RightButton::Released(time) if time == message_time => None,
                RightButton::Pressed => {
                    right_button.set(RightButton::ContextHandled(message_time));
                    Some(!swap())
                }
                _ => Some(true),
            }
        }
        WM_LBUTTONUP | NIN_KEYSELECT => {
            right_button.set(RightButton::Idle);
            Some(notification == WM_LBUTTONUP && swap())
        }
        _ => None,
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Copy the UI-thread handle before calling Explorer, which can re-enter this window.
    let tray = super::super::TRAY
        .try_with(|slot| slot.try_borrow().ok()?.clone())
        .ok()
        .flatten();
    if let Some(tray) = tray.filter(|tray| tray.native.hwnd == hwnd) {
        let native = &tray.native;
        if message == NOTIFY {
            let notification = lparam as u32 & 0xffff;
            // SAFETY: this reads the current thread's last dequeued message time.
            let message_time = unsafe { GetMessageTime() };
            if let Some(show_menu) =
                opens_menu(notification, message_time, &native.right_button, || {
                    tray.binding.sink.swap_tray_buttons.get_untracked()
                })
            {
                let point = show_menu.then(|| menu_position(hwnd, wparam, notification));
                let target = UiOnly::new(std::rc::Rc::downgrade(&tray));
                let _ = native.scope.post(move || {
                    let Some(tray) = target.get().upgrade() else {
                        return;
                    };
                    let popup = &tray.native.popup;
                    let outcome = match point {
                        Some(point) => popup.toggle(&tray.native.scope, &tray.binding, point),
                        None => {
                            let result = popup.flyout.hide();
                            clicked(&tray.binding, TrayEvent::Activate);
                            result
                        }
                    };
                    if let Err(error) = outcome {
                        eprintln!("could not update the tray menu: {error}");
                    }
                });
            }
            return 0;
        }
        if message == native.taskbar_created {
            native.registered.set(false);
            native.right_button.set(RightButton::Idle);
            let dark = tray.binding.sink.dark_tray_icon.get_untracked();
            if let Err(error) = native
                .set_dark_icon(dark)
                .and_then(|()| native.ensure_icon())
            {
                eprintln!("could not restore the tray icon after Explorer restarted: {error}");
            }
            return 0;
        }
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn menu_position(hwnd: HWND, wparam: WPARAM, notification: u32) -> POINT {
    if notification == WM_LBUTTONUP {
        return POINT {
            x: wparam as i16 as i32,
            y: (wparam >> 16) as i16 as i32,
        };
    }
    let identifier = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..unsafe { zeroed() }
    };
    let mut rect: RECT = unsafe { zeroed() };
    if unsafe { Shell_NotifyIconGetRect(&identifier, &mut rect) } >= 0 {
        POINT {
            x: (rect.left + rect.right) / 2,
            y: rect.top,
        }
    } else {
        let mut point: POINT = unsafe { zeroed() };
        unsafe { GetCursorPos(&mut point) };
        point
    }
}

/// Avalonia supplies the same Fluent menu presenter as the original tray.
/// The transparent, taskbar-free window gives the popup a screen anchor
/// even when the Capture window and Editor are both closed.
struct TrayMenu {
    owner: Window,
    anchor: Border,
    flyout: MenuFlyout,
    _closed: EventSubscription,
}

impl TrayMenu {
    fn new(scope: &AppScope) -> Result<Self> {
        let anchor = Border::new()?;
        let owner = Window::el()
            .title("Jiffshot tray menu")
            .window_decorations(WindowDecorations::None)
            .show_in_taskbar(false)
            .can_resize(false)
            .width(1.0)
            .height(1.0)
            .background(super::super::capture_view::parts::TRANSPARENT)
            .build(scope)?;
        owner.set_content(&anchor)?;
        scope.set_transparent(&owner, true)?;
        scope.set_topmost(&owner, true)?;

        let flyout = MenuFlyout::new()?;
        flyout.set_placement(PlacementMode::BottomEdgeAlignedLeft)?;
        let closing_owner = UiOnly::new(owner.clone());
        let closing_menu = UiOnly::new(flyout.clone());
        let closing_scope = scope.clone();
        let closed = flyout.subscribe_closed(move |_| {
            let owner = closing_owner.clone();
            let menu = closing_menu.clone();
            // Finish dismissing the popup before hiding its top-level window.
            let _ = closing_scope.post(move || {
                if !menu.get().is_open().unwrap_or(false) {
                    let _ = owner.get().hide();
                    if let Ok(items) = menu.get().items() {
                        let _ = items.clear();
                    }
                }
            });
        })?;
        Ok(Self {
            owner,
            anchor,
            flyout,
            _closed: closed,
        })
    }

    fn toggle(&self, scope: &AppScope, binding: &TrayBinding, point: POINT) -> Result<()> {
        if self.flyout.is_open()? {
            return self.flyout.hide();
        }
        let recent = binding.sink.recent_captures.get_untracked();
        let items = self.flyout.items()?;
        items.clear()?;
        for entry in menu(&binding.sink, &recent) {
            items.add(menu_control(scope, &entry, binding, &recent)?)?;
        }
        self.owner.set_position((point.x, point.y))?;
        self.owner.show()?;
        if let Err(error) = self.flyout.show_at_with_control(&self.anchor) {
            let _ = self.owner.hide();
            return Err(error);
        }
        Ok(())
    }
}

fn menu_control(
    scope: &AppScope,
    entry: &TrayMenuItem,
    binding: &TrayBinding,
    recent: &[String],
) -> Result<Control> {
    let (id, header, enabled, checked) = match entry {
        TrayMenuItem::Separator => return Ok(Separator::new()?.upcast()),
        TrayMenuItem::Command {
            id,
            header,
            enabled,
        } => (*id, header, *enabled, None),
        TrayMenuItem::Check {
            id,
            header,
            enabled,
            checked,
        } => (*id, header, *enabled, Some(*checked)),
        TrayMenuItem::Submenu { header, items }
        | TrayMenuItem::SubmenuWithId { header, items, .. } => {
            let item = MenuItem::el()
                .header(menu_label(header, true))
                .build(scope)?;
            let children = item.items()?;
            for child in items {
                children.add(menu_control(scope, child, binding, recent)?)?;
            }
            return Ok(item.upcast());
        }
    };

    let mut item = MenuItem::el()
        .header(menu_label(header, id < RECENT))
        .enabled(enabled);
    if let Some(checked) = checked {
        item = item
            .toggle_type(MenuItemToggleType::CheckBox)
            .checked(checked);
    }
    if enabled {
        let binding = UiOnly::new(binding.clone());
        // Capture the displayed file URI so a refresh cannot retarget a menu entry.
        let recent_uri = id
            .checked_sub(RECENT)
            .and_then(|index| recent.get(index as usize))
            .cloned();
        item = item.command(Command::new(move |_| {
            if let Some(uri) = &recent_uri {
                binding
                    .get()
                    .model
                    .run(|model| model.open_recent_capture(uri.clone()));
            } else {
                clicked(binding.get(), TrayEvent::MenuItem(id));
            }
            Ok(())
        }));
    }
    Ok(item.build(scope)?.upcast())
}

fn menu_label(header: &str, has_mnemonic: bool) -> AnyEl {
    if has_mnemonic {
        AccessText::el().text(header.to_owned()).into()
    } else {
        TextBlock::el().text(header.to_owned()).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_button_release_works_without_a_context_notification() {
        for swap in [false, true] {
            let button = Cell::new(RightButton::Idle);
            let menu = |message, time| opens_menu(message, time, &button, || swap);
            assert_eq!(menu(WM_RBUTTONUP, 10), Some(!swap));
            assert_eq!(menu(WM_CONTEXTMENU, 20), Some(true), "later keyboard menu");
        }
    }

    #[test]
    fn right_button_release_and_context_at_the_same_time_dispatch_once() {
        for swap in [false, true] {
            for (first, second) in [
                (WM_RBUTTONUP, WM_CONTEXTMENU),
                (WM_CONTEXTMENU, WM_RBUTTONUP),
            ] {
                let button = Cell::new(RightButton::Idle);
                let menu = |message, time| opens_menu(message, time, &button, || swap);
                assert_eq!(menu(WM_RBUTTONDOWN, 10), None);
                assert_eq!(menu(first, 20), Some(!swap));
                assert_eq!(menu(second, 20), None, "duplicate right-click notification");
                assert_eq!(menu(WM_CONTEXTMENU, 30), Some(true), "keyboard menu");
            }
        }
    }

    #[test]
    fn swapping_buttons_reverses_the_default_tray_actions() {
        for swap in [false, true] {
            let button = Cell::new(RightButton::Idle);
            let menu = |message, time| opens_menu(message, time, &button, || swap);
            assert_eq!(menu(WM_LBUTTONUP, 10), Some(swap));
            assert_eq!(menu(NIN_SELECT, 10), None, "avoid duplicate activation");
            assert_eq!(menu(WM_RBUTTONDOWN, 20), None);
            assert_eq!(
                menu(WM_CONTEXTMENU, 30),
                Some(!swap),
                "context-only right click"
            );
            assert_eq!(menu(WM_CONTEXTMENU, 40), Some(true), "keyboard menu");
            assert_eq!(menu(NIN_KEYSELECT, 50), Some(false), "keyboard activation");
        }
    }

    #[test]
    #[ignore = "requires the Windows Avalonia host and an interactive desktop"]
    fn tray_popup_follows_the_application_theme() {
        use rustolonia::{App, ShutdownMode, ThemeVariant};
        use std::sync::{Arc, Mutex};
        use std::time::Duration;
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;

        let outcome = Arc::new(Mutex::new(None));
        let recorded = outcome.clone();
        App::load_from_env()
            .unwrap()
            .run(move |scope| {
                crate::vm_support::install(scope);
                scope.set_shutdown_mode(ShutdownMode::OnExplicitShutdown)?;
                let owner_scope = scope.clone();
                let recorded = recorded.clone();
                scope.spawn(async move {
                    let result = async {
                        crate::ui::mount_tray(&owner_scope, crate::tray::TrayModel)?;
                        crate::ui::ensure_tray_icon()?;
                        let tray = UiOnly::new(crate::ui::TRAY.with_borrow(Clone::clone).unwrap());
                        let native = &tray.get().native;
                        let hwnd = native.hwnd;
                        // Remove only this test icon and simulate Explorer's restart broadcast.
                        unsafe {
                            Shell_NotifyIconW(NIM_DELETE, &notification(hwnd));
                            SendMessageW(hwnd, native.taskbar_created, 0, 0);
                        }
                        if !native.registered.get() {
                            return Err(Error::Load("tray icon did not recover".into()));
                        }
                        let menu = || &tray.get().native.popup;
                        let mnemonic = menu_label("Open _Editor", true).build(&owner_scope)?;
                        let literal = menu_label("A&B_001.png", false).build(&owner_scope)?;
                        if mnemonic.cast::<AccessText>().is_none()
                            || literal
                                .cast::<TextBlock>()
                                .and_then(|label| label.text().ok())
                                .flatten()
                                .as_deref()
                                != Some("A&B_001.png")
                        {
                            return Err(Error::Load(
                                "tray labels mishandled mnemonic or filename underscores".into(),
                            ));
                        }
                        for (theme, expected, swap) in [
                            (ThemeVariant::Dark, "Dark", false),
                            (ThemeVariant::Light, "Light", true),
                        ] {
                            owner_scope.set_requested_theme_variant(theme)?;
                            tray.get().binding.sink.set_swap_tray_buttons(swap)?;
                            let notify = |event: u32| unsafe {
                                SendMessageW(
                                    tray.get().native.hwnd,
                                    NOTIFY,
                                    80 | (80 << 16),
                                    event as LPARAM,
                                )
                            };
                            if swap {
                                notify(WM_LBUTTONUP);
                            } else {
                                notify(WM_RBUTTONUP);
                            }
                            owner_scope.delay(Duration::from_millis(200))?.await?;
                            let presenter = menu().flyout.popup()?.child()?.ok_or_else(|| {
                                Error::Load("tray popup has no menu presenter".into())
                            })?;
                            if !menu().flyout.is_open()?
                                || presenter.actual_theme_variant()?.as_deref() != Some(expected)
                            {
                                return Err(Error::Load(format!(
                                    "tray popup did not open in {expected}"
                                )));
                            }
                            menu().flyout.hide()?;
                            owner_scope.delay(Duration::from_millis(100))?.await?;
                            if menu().owner.is_visible()? {
                                return Err(Error::Load(
                                    "tray popup left its owner visible".into(),
                                ));
                            }
                        }
                        menu().owner.close()
                    }
                    .await;
                    crate::ui::TRAY.take();
                    *recorded.lock().unwrap() = Some(result);
                    let _ = owner_scope.shutdown();
                })?;
                Ok(())
            })
            .unwrap();
        outcome
            .lock()
            .unwrap()
            .take()
            .expect("tray popup check ran")
            .unwrap();
    }
}
