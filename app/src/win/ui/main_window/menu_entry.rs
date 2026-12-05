//! One menu tree rendered as Avalonia controls or as the macOS menu bar.

use super::main_common::reactive_items;
use rustolonia::{AccessText, AnyEl, Command, El, MenuItem, MenuItemToggleType, Separator, Signal};
#[cfg(target_os = "macos")]
use std::cell::RefCell;

pub(super) enum MenuLabel {
    /// Localized catalog key; may include `_` mnemonic markers.
    Key(&'static str),
    /// Dynamic localized label (no `_` mnemonic markers; literal text).
    Dynamic(Box<dyn Fn() -> String>),
    /// Literal text (such as a file name or program name); `_` is literal.
    Literal(String),
}

impl MenuLabel {
    fn into_header_el(self) -> AnyEl {
        match self {
            Self::Key(key) => AccessText::el().text(crate::i18n::text(key)).into(),
            Self::Dynamic(f) => rustolonia::TextBlock::el().text(move || f()).into(),
            Self::Literal(text) => AnyEl::from(text),
        }
    }

    #[cfg(target_os = "macos")]
    fn native_text(&self) -> String {
        match self {
            Self::Key(key) => crate::i18n::t(key).replace('_', ""),
            Self::Dynamic(f) => f().replace('_', "__"),
            Self::Literal(text) => text.replace('_', "__"),
        }
    }
}

pub(super) enum MenuEntry {
    Action {
        label: MenuLabel,
        command: Command,
        gesture: Option<String>,
        enabled: Option<Signal<bool>>,
        checked: Option<Signal<bool>>,
    },
    Disabled(MenuLabel),
    Separator,
    Submenu(MenuLabel, Vec<MenuEntry>),
    Dynamic {
        label: MenuLabel,
        data: Box<dyn Fn() -> Vec<String>>,
        build: Box<dyn Fn(&Vec<String>) -> Vec<MenuEntry>>,
        #[cfg(target_os = "macos")]
        cached: RefCell<Option<DynamicItems>>,
    },
}

impl MenuEntry {
    pub fn action_key(key: &'static str, command: Command, gesture: Option<&str>) -> Self {
        Self::Action {
            label: MenuLabel::Key(key),
            command,
            gesture: gesture.map(crate::ui::shortcut),
            enabled: None,
            checked: None,
        }
    }

    pub fn action(text: &str, command: Command, gesture: Option<&str>) -> Self {
        Self::Action {
            label: MenuLabel::Literal(text.to_owned()),
            command,
            gesture: gesture.map(crate::ui::shortcut),
            enabled: None,
            checked: None,
        }
    }

    pub fn action_dynamic(
        label: impl Fn() -> String + 'static,
        command: Command,
        gesture: Option<&str>,
    ) -> Self {
        Self::Action {
            label: MenuLabel::Dynamic(Box::new(label)),
            command,
            gesture: gesture.map(crate::ui::shortcut),
            enabled: None,
            checked: None,
        }
    }

    pub fn disabled_key(key: &'static str) -> Self {
        Self::Disabled(MenuLabel::Key(key))
    }

    pub fn submenu_key(key: &'static str, items: Vec<MenuEntry>) -> Self {
        Self::Submenu(MenuLabel::Key(key), items)
    }

    pub fn submenu_dynamic(label: impl Fn() -> String + 'static, items: Vec<MenuEntry>) -> Self {
        Self::Submenu(MenuLabel::Dynamic(Box::new(label)), items)
    }

    pub fn enabled(mut self, value: Signal<bool>) -> Self {
        if let Self::Action { enabled, .. } = &mut self {
            *enabled = Some(value);
        }
        self
    }

    pub fn checked(mut self, value: Signal<bool>) -> Self {
        if let Self::Action { checked, .. } = &mut self {
            *checked = Some(value);
        }
        self
    }

    pub fn dynamic_key(
        key: &'static str,
        data: impl Fn() -> Vec<String> + 'static,
        build: impl Fn(&Vec<String>) -> Vec<MenuEntry> + 'static,
    ) -> Self {
        Self::Dynamic {
            label: MenuLabel::Key(key),
            data: Box::new(data),
            build: Box::new(build),
            #[cfg(target_os = "macos")]
            cached: RefCell::new(None),
        }
    }

    pub fn control(self) -> El<MenuItem> {
        match self {
            Self::Action { label, command, gesture, enabled, checked } => {
                let mut item = MenuItem::el().header(label.into_header_el()).command(command);
                if let Some(enabled) = enabled {
                    item = item.enabled(enabled);
                }
                if let Some(gesture) = gesture {
                    item = item.input_gesture(gesture.clone()).hot_key(gesture);
                }
                if let Some(checked) = checked {
                    item = item.toggle_type(MenuItemToggleType::CheckBox).checked(checked);
                }
                item
            }
            Self::Disabled(label) => MenuItem::el().header(label.into_header_el()).enabled(false),
            Self::Submenu(label, items) => {
                MenuItem::el().header(label.into_header_el()).items_iter(items.into_iter().map(AnyEl::from))
            }
            Self::Dynamic { label, data, build, .. } => reactive_items(
                MenuItem::el().header(label.into_header_el()),
                MenuItem::items,
                data,
                move |values| build(values).into_iter().map(AnyEl::from).collect(),
            ),
            Self::Separator => unreachable!("separators are not menu items"),
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) struct DynamicItems {
    data: Vec<String>,
    entries: Vec<MenuEntry>,
    scope: rustolonia::ReactiveScope,
}

impl From<MenuEntry> for AnyEl {
    fn from(entry: MenuEntry) -> Self {
        match entry {
            MenuEntry::Separator => Separator::el().into(),
            entry => entry.control().into(),
        }
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use rustolonia::{AppScope, Effect, NativeMenu, NativeMenuItem, ReactiveScope, Result, Variant};
    use std::sync::{Arc, Mutex};

    type Actions = Arc<Mutex<Vec<Command>>>;

    pub(in super::super) fn build(scope: &AppScope, entries: Vec<MenuEntry>) -> Result<NativeMenu> {
        let actions: Actions = Arc::default();
        let dispatch = actions.clone();
        let menu = scope.create_native_menu(move |id| {
            let command = id.checked_sub(1).and_then(|index| dispatch.lock().expect("native menu actions poisoned").get(index as usize).cloned());
            let command = command.ok_or_else(|| rustolonia::Error::Load(format!("unknown native menu command: {id}")))?;
            if command.is_enabled() {
                command.execute(Variant::None)?;
            }
            Ok(())
        })?;
        let update = menu.clone();
        let mut previous = Vec::<NativeMenuItem>::new();
        Effect::new(move || {
            let mut next_actions = Vec::new();
            let next = entries.iter().map(|entry| native_item(entry, &mut next_actions)).collect::<Vec<_>>();
            if previous != next {
                if !update_states(&update, &previous, &next)? {
                    update.set_items(&next)?;
                }
                previous = next;
            }
            *actions.lock().expect("native menu actions poisoned") = next_actions;
            Ok(())
        })?;
        Ok(menu)
    }

    fn native_item(entry: &MenuEntry, actions: &mut Vec<Command>) -> NativeMenuItem {
        match entry {
            MenuEntry::Action { label, command, gesture, enabled, checked } => {
                actions.push(command.clone());
                let id = actions.len() as u32;
                let text = label.native_text();
                let mut item = match checked {
                    Some(value) => NativeMenuItem::check(id, &text, value.get()),
                    None => NativeMenuItem::command(id, &text),
                }
                .enabled(enabled.map(|value| value.get()).unwrap_or(true));
                if let Some(gesture) = gesture {
                    item = item.gesture(gesture);
                }
                item
            }
            MenuEntry::Disabled(label) => {
                actions.push(Command::new(|_| Ok(())));
                NativeMenuItem::command(actions.len() as u32, label.native_text()).enabled(false)
            }
            MenuEntry::Separator => NativeMenuItem::separator(),
            MenuEntry::Submenu(label, children) => {
                NativeMenuItem::submenu(label.native_text(), children.iter().map(|child| native_item(child, actions)).collect())
            }
            MenuEntry::Dynamic { label, data, build, cached } => {
                let values = data();
                let mut cached = cached.borrow_mut();
                if cached.as_ref().is_none_or(|previous| previous.data != values) {
                    if let Some(previous) = cached.take() {
                        previous.scope.dispose();
                    }
                    let scope = ReactiveScope::new();
                    let entries = scope.run(|| build(&values));
                    *cached = Some(DynamicItems { data: values, entries, scope });
                }
                NativeMenuItem::submenu(
                    label.native_text(),
                    cached.as_ref().expect("dynamic menu was built").entries.iter().map(|child| native_item(child, actions)).collect(),
                )
            }
        }
    }

    // State changes must not rebuild an open AppKit menu.
    pub(in crate::ui) fn update_states(menu: &NativeMenu, old: &[NativeMenuItem], new: &[NativeMenuItem]) -> Result<bool> {
        use rustolonia::NativeMenuItemKind;
        if old.len() != new.len() {
            return Ok(false);
        }
        for (old, new) in old.iter().zip(new) {
            if old.header != new.header || old.gesture != new.gesture {
                return Ok(false);
            }
            match (&old.kind, &new.kind) {
                (NativeMenuItemKind::Submenu(old), NativeMenuItemKind::Submenu(new)) => {
                    if !update_states(menu, old, new)? {
                        return Ok(false);
                    }
                }
                (old_kind, new_kind) if old_kind == new_kind => {
                    if old.state != new.state {
                        let id = match new_kind {
                            NativeMenuItemKind::Command(id) | NativeMenuItemKind::Check(id) | NativeMenuItemKind::Radio(id) => *id,
                            _ => continue,
                        };
                        menu.update_item(id, None, new.state)?;
                    }
                }
                _ => return Ok(false),
            }
        }
        Ok(true)
    }
}

#[cfg(target_os = "macos")]
pub(super) use native::build as native_menu;
#[cfg(target_os = "macos")]
pub(in crate::ui) use native::update_states as update_native_states;
