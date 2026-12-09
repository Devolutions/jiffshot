//! UI Automation for agents: finding one control reliably (by automation id,
//! name with a matching mode, inside a container, or by its label), reading
//! its state, and acting on it through UI Automation patterns instead of
//! screen coordinates.
//!
//! Every lookup runs on a pooled MTA worker thread with a deadline. Trees are
//! read one level at a time with cached properties, so a slow or busy app
//! yields a partial result (`partial: true`) instead of hanging the request,
//! and a single call that never returns is cancelled and detached after a
//! grace period.

mod actions;
mod search;
mod worker;

pub use search::pick;
pub use worker::ComGuard;

use super::invalid;
use super::journal;
use super::matching::Matcher;
use jiffshot_capture::Rect;
use jiffshot_control::Error;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetAncestor, IsHungAppWindow, SendMessageTimeoutW, GA_ROOT, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    WM_NULL,
};

/// A single UI Automation call may take this much longer than the deadline
/// before the request gives up on it.
pub(super) const GRACE: Duration = Duration::from_millis(2000);
/// The default budget for one lookup.
pub const DEFAULT_DEADLINE: Duration = Duration::from_millis(15_000);
/// At most this many controls are read in one walk.
pub(super) const MAX_NODES: usize = 20_000;

// Responsiveness -------------------------------------------------------------

/// Whether the window answers messages within `wait` (false when Windows
/// already reports it hung).
pub fn responsive(hwnd: isize, wait: Duration) -> bool {
    let hwnd = hwnd as HWND;
    // SAFETY: plain calls on a window handle (harmless if it has closed).
    unsafe {
        if IsHungAppWindow(hwnd) != 0 {
            return false;
        }
        let mut result = 0usize;
        SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            wait.as_millis().min(u32::MAX as u128) as u32,
            &mut result,
        ) != 0
    }
}

pub(super) fn root_window(hwnd: isize) -> isize {
    if hwnd == 0 {
        return 0;
    }
    // SAFETY: plain call.
    let root = unsafe { GetAncestor(hwnd as HWND, GA_ROOT) } as isize;
    if root == 0 {
        hwnd
    } else {
        root
    }
}

// Nodes & States -------------------------------------------------------------

/// One control and its state, as `elements` reports it.
#[derive(Clone, Debug, Serialize)]
pub struct Node {
    pub name: String,
    /// Localized control type, e.g. `button`.
    pub control_type: String,
    pub automation_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub class_name: String,
    pub rect: Rect,
    /// Where a click goes.
    pub center: (i32, i32),
    pub enabled: bool,
    pub focused: bool,
    pub offscreen: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toggle_state: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expand_state: Option<&'static str>,
    /// The Value pattern's text (never for password fields).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub password: bool,
    /// Patterns it supports: invoke, value, toggle, select, expand, legacy.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_action: Option<String>,
    /// The top-level window it belongs to.
    pub window: isize,
    /// Its ancestors, outermost first: `pane > group 'Editor'`.
    pub path: String,
    pub depth: usize,
    #[serde(skip)]
    pub type_id: i32,
}

/// A validated control state predicate, parsed once at the API boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeState {
    Focused,
    Unfocused,
    Enabled,
    Disabled,
    Selected,
    Unselected,
    On,
    Off,
    Expanded,
    Collapsed,
    Visible,
    Hidden,
}

impl NodeState {
    pub fn parse(state: &str) -> Result<Self, Error> {
        match state {
            "focused" => Ok(Self::Focused),
            "unfocused" => Ok(Self::Unfocused),
            "enabled" => Ok(Self::Enabled),
            "disabled" => Ok(Self::Disabled),
            "selected" => Ok(Self::Selected),
            "unselected" => Ok(Self::Unselected),
            "on" | "checked" => Ok(Self::On),
            "off" | "unchecked" => Ok(Self::Off),
            "expanded" => Ok(Self::Expanded),
            "collapsed" => Ok(Self::Collapsed),
            "visible" => Ok(Self::Visible),
            "hidden" | "offscreen" => Ok(Self::Hidden),
            other => Err(invalid(format!(
                "unknown state {other:?}; use focused, enabled, disabled, selected, unselected, on, off, expanded, collapsed, visible or hidden"
            ))),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Focused => "focused",
            Self::Unfocused => "unfocused",
            Self::Enabled => "enabled",
            Self::Disabled => "disabled",
            Self::Selected => "selected",
            Self::Unselected => "unselected",
            Self::On => "on",
            Self::Off => "off",
            Self::Expanded => "expanded",
            Self::Collapsed => "collapsed",
            Self::Visible => "visible",
            Self::Hidden => "hidden",
        }
    }
}

impl Node {
    pub fn visible(&self) -> bool {
        !self.offscreen && !self.rect.is_empty()
    }

    /// How this control appears in a parent path.
    pub(super) fn label(&self) -> String {
        match (self.name.is_empty(), self.automation_id.is_empty()) {
            (false, _) => format!("{} '{}'", self.control_type, short(&self.name, 40)),
            (true, false) => format!("{} #{}", self.control_type, short(&self.automation_id, 40)),
            (true, true) => self.control_type.clone(),
        }
    }

    /// A short description for candidate lists.
    pub fn brief(&self) -> Value {
        json!({
            "name": self.name,
            "control_type": self.control_type,
            "automation_id": self.automation_id,
            "rect": self.rect,
            "center": self.center,
            "path": self.path,
        })
    }

    /// Whether the control satisfies `state`.
    pub fn has_state(&self, state: NodeState) -> bool {
        match state {
            NodeState::Focused => self.focused,
            NodeState::Unfocused => !self.focused,
            NodeState::Enabled => self.enabled,
            NodeState::Disabled => !self.enabled,
            NodeState::Selected => self.selected == Some(true),
            NodeState::Unselected => self.selected == Some(false),
            NodeState::On => self.toggle_state == Some("on"),
            NodeState::Off => self.toggle_state == Some("off"),
            NodeState::Expanded => self.expand_state == Some("expanded"),
            NodeState::Collapsed => self.expand_state == Some("collapsed"),
            NodeState::Visible => self.visible(),
            NodeState::Hidden => !self.visible(),
        }
    }
}

pub(super) fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect::<String>() + "…"
    }
}

pub(super) fn editable(type_id: i32) -> bool {
    [
        UIA_EditControlTypeId.0,
        UIA_ComboBoxControlTypeId.0,
        UIA_SpinnerControlTypeId.0,
        UIA_DocumentControlTypeId.0,
    ]
    .contains(&type_id)
}

/// Control types whose children are never worth a call.
pub(super) fn leaf(type_id: i32) -> bool {
    [
        UIA_TextControlTypeId.0,
        UIA_ImageControlTypeId.0,
        UIA_SeparatorControlTypeId.0,
        UIA_ThumbControlTypeId.0,
        UIA_ScrollBarControlTypeId.0,
    ]
    .contains(&type_id)
}

pub(super) fn is_list(type_id: i32) -> bool {
    [
        UIA_ListControlTypeId,
        UIA_DataGridControlTypeId,
        UIA_TreeControlTypeId,
        UIA_TabControlTypeId,
        UIA_MenuControlTypeId,
    ]
    .iter()
    .any(|t| t.0 == type_id)
}

// Public data types & entry points -------------------------------------------

/// What `elements` reports.
pub struct Listing {
    pub nodes: Vec<Node>,
    pub partial: Option<&'static str>,
    pub depth_limited: bool,
}

/// The candidates a selector finds, before one is picked.
pub struct Matches {
    pub found: Vec<(Node, IUIAutomationElement)>,
    pub seen: Vec<String>,
    pub partial: Option<&'static str>,
}

/// Which control to act on. Built from the request's arguments, then used
/// on a worker thread.
#[derive(Clone, Debug, Default)]
pub struct Selector {
    pub hwnd: isize,
    pub name: Option<Matcher>,
    pub automation_id: Option<String>,
    pub control_type: Option<String>,
    /// A container (by name or automation id) to search inside.
    pub within: Option<Matcher>,
    /// The label the control is named by.
    pub labeled_by: Option<Matcher>,
    /// A control marked by `screenshot --marks`, re-found by identity.
    pub mark: Option<Node>,
    pub nth: Option<usize>,
    pub unique: bool,
    pub include_offscreen: bool,
}

impl Selector {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.automation_id.is_none()
            && self.labeled_by.is_none()
            && self.mark.is_none()
            && self.control_type.is_none()
    }

    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(m) = &self.name {
            parts.push(format!("named {:?} ({})", m.pattern, m.mode.name()));
        }
        if let Some(id) = &self.automation_id {
            parts.push(format!("with automation id {id:?}"));
        }
        if let Some(t) = &self.control_type {
            parts.push(format!("of type {t:?}"));
        }
        if let Some(l) = &self.labeled_by {
            parts.push(format!("labeled {:?}", l.pattern));
        }
        if let Some(w) = &self.within {
            parts.push(format!("inside {:?}", w.pattern));
        }
        if let Some(m) = &self.mark {
            parts.push(format!("marked {:?} ({})", m.name, m.control_type));
        }
        format!("control {}", parts.join(" "))
    }

    fn fits_fields(&self, node: &Node, ignore_visibility: bool) -> bool {
        self.name.as_ref().is_none_or(|m| m.is_match(&node.name))
            && self
                .automation_id
                .as_ref()
                .is_none_or(|id| node.automation_id.eq_ignore_ascii_case(id))
            && self
                .control_type
                .as_ref()
                .is_none_or(|t| node.control_type.eq_ignore_ascii_case(t))
            && (ignore_visibility || self.include_offscreen || node.visible())
    }

    /// Whether `node` fits the name, automation id and type (not the
    /// container or label, which need the tree).
    pub fn fits(&self, node: &Node) -> bool {
        self.fits_fields(node, false)
    }

    /// Whether the selector needs no tree context (container, label, mark).
    pub fn simple(&self) -> bool {
        self.within.is_none() && self.labeled_by.is_none() && self.mark.is_none()
    }

    /// Whether the focused control `node` is this one (in the targeted window,
    /// by name, automation id and type; focus implies it is shown).
    pub fn fits_focus(&self, node: &Node) -> bool {
        (self.hwnd == 0 || node.window == self.hwnd) && self.fits_fields(node, true)
    }
}

#[derive(Clone, Debug)]
pub enum Action {
    Invoke,
    SetValue {
        text: String,
        keyboard: bool,
        /// Read the field back and fail when it differs.
        verify: bool,
    },
    Select {
        item: Matcher,
    },
    Toggle {
        state: Option<bool>,
    },
    Expand,
    Collapse,
    Focus,
}

/// Every control of window `hwnd` (to `max_depth`, at most `max_nodes`),
/// within `limit`.
pub fn list(
    hwnd: isize,
    max_depth: usize,
    limit: Duration,
    max_nodes: usize,
) -> Result<Listing, Error> {
    let sink = Arc::new(Mutex::new(Vec::new()));
    let shared = sink.clone();
    let deadline = Instant::now() + limit;
    let outcome = worker::on_worker(
        limit,
        true,
        move |ctx, cancel| {
            let root = ctx.root(hwnd)?;
            let opts = worker::WalkOptions {
                detail: worker::Detail::Full,
                max_depth,
                max_nodes,
                deadline,
                build_paths: true,
            };
            let w = worker::walk(ctx, &root, hwnd, opts, cancel, Some(&shared));
            Ok((w.stopped, w.depth_limited))
        },
        Err,
    );
    let nodes = std::mem::take(&mut *sink.lock().unwrap_or_else(|e| e.into_inner()));
    match outcome {
        Some(Ok((stopped, depth_limited))) => Ok(Listing {
            nodes,
            partial: stopped,
            depth_limited,
        }),
        Some(Err(e)) => Err(e),
        None if !nodes.is_empty() => Ok(Listing {
            nodes,
            partial: Some("hung_call"),
            depth_limited: false,
        }),
        None => Err(worker::stuck("listing controls", limit)),
    }
}

/// Every control the selector matches, for waits and filtered listings.
pub fn find_all(
    sel: Arc<Selector>,
    limit: Duration,
) -> Result<(Vec<Node>, Option<&'static str>), Error> {
    let deadline = Instant::now() + limit;
    worker::on_worker(
        limit,
        false,
        move |ctx, cancel| {
            let m = search::matches(ctx, &sel, deadline, cancel)?;
            Ok((m.found.into_iter().map(|(n, _)| n).collect(), m.partial))
        },
        Err,
    )
    .unwrap_or_else(|| Err(worker::stuck("looking for a control", limit)))
}

/// The control the selector picks, without filtering containers (for
/// `--within-element` OCR areas).
pub fn locate(sel: Selector, limit: Duration) -> Result<Node, Error> {
    let deadline = Instant::now() + limit;
    worker::on_worker(
        limit,
        true,
        move |ctx, cancel| {
            search::resolve(ctx, &sel, deadline, cancel, search::Preference::Any).map(|(n, _)| n)
        },
        Err,
    )
    .unwrap_or_else(|| Err(worker::stuck("looking for a control", limit)))
}

/// The control the selector picks for pointer actions (`click`, `move`,
/// `scroll`), preferring interactive controls over passive containers that
/// share the same name (such as a workspace pane titled after the active item).
pub fn locate_clickable(sel: Selector, limit: Duration) -> Result<Node, Error> {
    let deadline = Instant::now() + limit;
    worker::on_worker(
        limit,
        true,
        move |ctx, cancel| {
            search::resolve(ctx, &sel, deadline, cancel, search::Preference::Interactive)
                .map(|(n, _)| n)
        },
        Err,
    )
    .unwrap_or_else(|| Err(worker::stuck("looking for a control", limit)))
}

/// The control with keyboard focus and the window it is in.
pub fn focused(limit: Duration) -> Result<Node, Error> {
    worker::on_worker(limit, true, |ctx, _| ctx.focused_node(), Err)
        .unwrap_or_else(|| Err(worker::stuck("reading the focused control", limit)))
}

enum Message {
    Found(Box<Node>),
    Done(Result<Value, Error>),
}

/// Finds the control and performs `action` on it. When the action has not
/// returned `wait` after starting (typically an Invoke that opened a modal
/// dialog), replies with `pending: true`.
pub fn act(sel: Selector, action: Action, limit: Duration, wait: Duration) -> Result<Value, Error> {
    let (tx, rx) = mpsc::sync_channel(2);
    let cancel = Arc::new(AtomicBool::new(false));
    let job_cancel = cancel.clone();
    let find_deadline = Instant::now() + limit;
    let is_select = matches!(action, Action::Select { .. });
    let req = worker::WorkerRequest {
        op: journal::current(),
        retry_searches: true,
        job: Box::new(move |ctx| {
            let result = search::resolve_for(
                ctx,
                &sel,
                find_deadline,
                &job_cancel,
                search::Preference::Action(&action),
            )
            .and_then(|(node, element)| {
                let _ = tx.send(Message::Found(Box::new(node.clone())));
                let action_deadline = Instant::now() + wait;
                actions::perform(
                    ctx,
                    &sel,
                    &node,
                    &element,
                    &action,
                    action_deadline,
                    &job_cancel,
                )
            });
            let _ = tx.send(Message::Done(result));
        }),
    };
    let w = worker::dispatch_worker(req)?;
    let node = match rx.recv_timeout(limit + GRACE) {
        Ok(Message::Found(node)) => *node,
        Ok(Message::Done(result)) => {
            worker::return_worker(w);
            return result;
        }
        Err(_) => {
            cancel.store(true, Ordering::Relaxed);
            return Err(worker::stuck("looking for the control", limit));
        }
    };
    match rx.recv_timeout(wait) {
        Ok(Message::Done(result)) => {
            worker::return_worker(w);
            result
        }
        _ => {
            if is_select {
                cancel.store(true, Ordering::Relaxed);
            }
            Ok(json!({
                "element": node,
                "pending": true,
                "note": "the action has not returned yet; a modal dialog it opened is the usual cause. Check with `windows` or `wait window`",
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::matching::{contains_ascii_icase, Mode};
    use jiffshot_control::ErrorCode;

    fn node(name: &str, type_id: i32, rect: Rect) -> Node {
        Node {
            name: name.into(),
            control_type: if editable(type_id) { "edit" } else { "text" }.into(),
            automation_id: String::new(),
            class_name: String::new(),
            center: (rect.x + rect.width / 2, rect.y + rect.height / 2),
            rect,
            enabled: true,
            focused: false,
            offscreen: false,
            selected: None,
            toggle_state: None,
            expand_state: None,
            value: None,
            read_only: None,
            password: false,
            patterns: Vec::new(),
            default_action: None,
            window: 0,
            path: String::new(),
            depth: 1,
            type_id,
        }
    }

    #[test]
    fn picking_reports_ambiguity_only_when_asked() {
        let found = vec![
            (node("Host", 0, Rect::new(0, 0, 10, 10)), ()),
            (node("Host", 0, Rect::new(0, 50, 10, 10)), ()),
        ];
        assert_eq!(
            search::pick_one(found.clone(), None, false, "x", &[])
                .unwrap()
                .0
                .rect
                .y,
            0
        );
        let e = search::pick_one(found.clone(), None, true, "x", &[]).unwrap_err();
        assert_eq!(e.code, ErrorCode::Ambiguous);
        assert_eq!(e.details.unwrap()["count"], 2);
        assert_eq!(
            search::pick_one(found.clone(), Some(2), true, "x", &[])
                .unwrap()
                .0
                .rect
                .y,
            50
        );
        assert_eq!(
            search::pick_one(found, Some(3), false, "x", &[])
                .unwrap_err()
                .code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn reading_order_sorts_visible_top_to_bottom_left_to_right() {
        let mut hidden = node("Off", 0, Rect::new(0, 0, 10, 10));
        hidden.offscreen = true;
        let mut items = vec![
            (hidden, 0),
            (node("BottomRight", 0, Rect::new(200, 100, 50, 20)), 1),
            (node("TopRight", 0, Rect::new(200, 14, 50, 20)), 2),
            (node("TopLeft", 0, Rect::new(20, 12, 50, 20)), 3),
        ];
        search::sort_reading_order(&mut items);
        let order: Vec<&str> = items.iter().map(|(n, _)| n.name.as_str()).collect();
        assert_eq!(order, vec!["TopLeft", "TopRight", "BottomRight", "Off"]);
    }

    #[test]
    fn clickable_preference_picks_interactive_control_over_passive_workspace() {
        let mut workspace = node(
            "AWS Production",
            UIA_CustomControlTypeId.0,
            Rect::new(690, 129, 870, 766),
        );
        workspace.control_type = "workspace".into();
        workspace.patterns = vec!["legacy"];
        let mut row = node(
            "AWS Production",
            UIA_TreeItemControlTypeId.0,
            Rect::new(400, 399, 289, 22),
        );
        row.control_type = "tree item".into();
        row.patterns = vec!["select", "expand", "legacy"];
        let mut found = vec![(workspace.clone(), 0), (row.clone(), 1)];
        search::sort_reading_order(&mut found);
        // Reading order alone puts the giant workspace (y=129) before the row (y=399).
        assert_eq!(found[0].0.control_type, "workspace");

        let sel = Selector::default();
        let narrowed =
            search::apply_preference(found.clone(), &sel, &search::Preference::Interactive);
        assert_eq!(narrowed.len(), 1);
        assert_eq!(narrowed[0].0.control_type, "tree item");

        // Explicit --type or --nth bypasses interactive narrowing.
        let typed = Selector {
            control_type: Some("workspace".into()),
            ..Default::default()
        };
        assert_eq!(
            search::apply_preference(found.clone(), &typed, &search::Preference::Interactive).len(),
            2
        );
        let indexed = Selector {
            nth: Some(1),
            ..Default::default()
        };
        assert_eq!(
            search::apply_preference(found.clone(), &indexed, &search::Preference::Interactive)
                .len(),
            2
        );
        // `--within-element` (`Preference::Any`) keeps containers untouched.
        assert_eq!(
            search::apply_preference(found, &sel, &search::Preference::Any).len(),
            2
        );
    }

    #[test]
    fn masked_values_neither_pass_nor_fail_verification() {
        assert_eq!(actions::reads_back("abc", "abc"), Some(true));
        assert_eq!(actions::reads_back("abd", "abc"), Some(false));
        assert_eq!(actions::reads_back("●●●●●●●●", "abc"), None);
        assert_eq!(actions::reads_back("***", "abc"), None);
        assert_eq!(actions::reads_back("", "abc"), Some(false));
    }

    #[test]
    fn actions_prefer_the_control_that_supports_them() {
        let mut wrapper = node("", UIA_CustomControlTypeId.0, Rect::new(0, 0, 200, 30));
        wrapper.patterns = vec!["legacy"];
        let mut edit = node("", UIA_EditControlTypeId.0, Rect::new(2, 2, 196, 26));
        edit.patterns = vec!["value", "legacy"];
        let set = Action::SetValue {
            text: "x".into(),
            keyboard: false,
            verify: true,
        };
        assert!(!search::capable(&wrapper, &set));
        assert!(search::capable(&edit, &set));
        assert!(!search::capable(&wrapper, &Action::Invoke));
        let mut combo = node("Host", UIA_ComboBoxControlTypeId.0, Rect::new(0, 0, 1, 1));
        combo.patterns = vec!["expand"];
        let pick = Action::Select {
            item: Matcher::new("x", Mode::Default).unwrap(),
        };
        assert!(search::capable(&combo, &pick));
        assert!(!search::capable(&combo, &Action::Toggle { state: None }));
    }

    #[test]
    fn items_named_after_their_class_show_their_text() {
        let item = node(
            "App.ViewModel+CategoryItem",
            UIA_ListItemControlTypeId.0,
            Rect::new(0, 0, 100, 20),
        );
        let text = node(
            "Remote desktops",
            UIA_TextControlTypeId.0,
            Rect::new(5, 2, 80, 16),
        );
        let elsewhere = node("Other", UIA_TextControlTypeId.0, Rect::new(5, 40, 80, 16));
        assert_eq!(
            actions::item_text(&item, &[&elsewhere, &text]),
            "Remote desktops"
        );
        let plain = node(
            "RDP (Microsoft Remote Desktop)",
            UIA_ListItemControlTypeId.0,
            Rect::new(0, 0, 1, 1),
        );
        assert_eq!(
            actions::item_text(&plain, &[&text]),
            "RDP (Microsoft Remote Desktop)"
        );
    }

    #[test]
    fn states_are_read_from_nodes() {
        let mut n = node("Remember", 0, Rect::new(0, 0, 10, 10));
        n.toggle_state = Some("on");
        n.focused = true;
        assert!(n.has_state(NodeState::parse("on").unwrap()));
        assert!(n.has_state(NodeState::parse("focused").unwrap()));
        assert!(!n.has_state(NodeState::parse("disabled").unwrap()));
        assert!(NodeState::parse("expanded").is_ok());
        assert!(NodeState::parse("bogus").is_err());
    }

    #[test]
    fn ascii_icase_detects_password_without_allocating() {
        assert!(contains_ascii_icase("PasswordViewTextBox", "password"));
        assert!(contains_ascii_icase("txt_PASSWORD_1", "password"));
        assert!(!contains_ascii_icase("UserNameBox", "password"));
    }

    #[test]
    fn fits_focus_respects_target_window_and_ignores_visibility() {
        let mut n = node("OK", UIA_ButtonControlTypeId.0, Rect::new(0, 0, 10, 10));
        n.window = 0x100;
        n.offscreen = true;
        let sel = Selector {
            hwnd: 0x100,
            name: Some(Matcher::new("OK", Mode::Exact).unwrap()),
            ..Default::default()
        };
        assert!(sel.fits_focus(&n));
        let other = Selector { hwnd: 0x200, ..sel };
        assert!(!other.fits_focus(&n));
    }

    #[test]
    fn best_ocr_line_strips_leading_icon_noise_and_picks_overlapping_row_text() {
        assert_eq!(actions::clean_item_ocr("[$1 Information"), "Information");
        assert_eq!(actions::clean_item_ocr("[fi Information"), "Information");
        assert_eq!(actions::clean_item_ocr("(i Information"), "Information");
        assert_eq!(
            actions::clean_item_ocr("p Credential management"),
            "Credential management"
        );
        assert_eq!(actions::clean_item_ocr("© Session"), "Session");
        assert_eq!(actions::clean_item_ocr("1Password"), "1Password");
        assert_eq!(actions::clean_item_ocr("2FA Tools"), "2FA Tools");
        assert_eq!(actions::clean_item_ocr("C# Scripts"), "C# Scripts");
        assert_eq!(actions::clean_item_ocr("(Beta) Tools"), "(Beta) Tools");
        assert_eq!(
            actions::clean_item_ocr("RDP (Microsoft Remote Desktop)"),
            "RDP (Microsoft Remote Desktop)"
        );
        // Word-box geometry strips a short icon misread inside the left icon slot.
        let icon_line = jiffshot_capture::ocr::Line {
            rect: Rect::new(4, 30, 150, 16),
            text: "p Credential management".into(),
            words: vec![
                jiffshot_capture::ocr::Word {
                    rect: Rect::new(4, 31, 14, 14),
                    text: "p".into(),
                },
                jiffshot_capture::ocr::Word {
                    rect: Rect::new(28, 30, 62, 16),
                    text: "Credential".into(),
                },
                jiffshot_capture::ocr::Word {
                    rect: Rect::new(94, 30, 60, 16),
                    text: "management".into(),
                },
            ],
        };
        assert_eq!(
            actions::best_ocr_line(&[icon_line], Rect::new(0, 26, 200, 24)).as_deref(),
            Some("Credential management")
        );
        let lines = [
            jiffshot_capture::ocr::Line {
                rect: Rect::new(10, 8, 90, 14),
                text: "[$1 Information".into(),
                words: Vec::new(),
            },
            jiffshot_capture::ocr::Line {
                rect: Rect::new(10, 32, 80, 14),
                text: "Credential".into(),
                words: Vec::new(),
            },
        ];
        assert_eq!(
            actions::best_ocr_line(&lines, Rect::new(0, 4, 120, 24)).as_deref(),
            Some("Information")
        );
        assert_eq!(
            actions::best_ocr_line(&lines, Rect::new(0, 28, 120, 24)).as_deref(),
            Some("Credential")
        );
    }

    #[test]
    fn live_localized_control_type_matches_full_walk() {
        let windows = super::super::find::windows(&super::super::find::Query {
            class: Some("Shell_TrayWnd".into()),
            all: true,
            ..Default::default()
        });
        let Some(tray) = windows.first() else {
            return;
        };
        let all = list(tray.hwnd, usize::MAX, Duration::from_secs(5), 5000).unwrap();
        let Some(target_type) = all
            .nodes
            .iter()
            .map(|n| n.control_type.as_str())
            .find(|t| !t.is_empty())
        else {
            return;
        };
        let walk_count = all
            .nodes
            .iter()
            .filter(|n| n.control_type.eq_ignore_ascii_case(target_type))
            .count();
        let sel = Arc::new(Selector {
            hwnd: tray.hwnd,
            control_type: Some(target_type.to_string()),
            include_offscreen: true,
            ..Default::default()
        });
        let (fast, _) = find_all(sel, Duration::from_secs(5)).unwrap();
        assert!(walk_count > 0);
        assert_eq!(
            fast.len(),
            walk_count,
            "UIA LocalizedControlType query for {target_type:?} must match full walk count"
        );
        assert!(
            fast.iter()
                .all(|n| n.control_type.eq_ignore_ascii_case(target_type)),
            "every result must have control_type == {target_type:?}"
        );
    }
}
