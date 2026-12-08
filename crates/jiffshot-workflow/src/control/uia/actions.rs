//! UI Automation pattern actions (`invoke`, `set-value`, `toggle`, `expand`,
//! `collapse`, `focus`, `select`) with bounded waits and keyboard fallbacks.

use super::worker::{walk, Ctx, Detail, WalkOptions};
use super::{is_list, Action, Node, Selector};
use crate::control::matching::Matcher;
use crate::control::{find, input, internal, journal, not_found, snippet};
use jiffshot_capture::Rect;
use jiffshot_control::{Error, ErrorCode};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{Interface, BSTR};
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::HWND;

const FOCUS_POLL_INTERVAL: Duration = Duration::from_millis(50);
const SET_VALUE_FOCUS_TIMEOUT: Duration = Duration::from_millis(1500);
const FOCUS_INNER_FALLBACK_AFTER: Duration = Duration::from_millis(400);
const FOCUS_ACTION_TIMEOUT: Duration = Duration::from_millis(1200);
const KEYBOARD_FOCUS_TIMEOUT: Duration = Duration::from_millis(1000);
const POST_ACTION_SETTLE: Duration = Duration::from_millis(100);
const POPUP_POLL_INTERVAL: Duration = Duration::from_millis(150);
const POPUP_WALK_BUDGET: Duration = Duration::from_millis(1500);
const POPUP_MAX_DEPTH: usize = 12;
const POPUP_MAX_NODES: usize = 3000;
const EXPANDABLE_READ_PATIENCE: Duration = Duration::from_millis(2500);
const LIST_READ_PATIENCE: Duration = Duration::from_millis(6000);
const KEYBOARD_SETTLE_POLL: Duration = Duration::from_millis(60);
const KEYBOARD_SETTLE_TIMEOUT: Duration = Duration::from_millis(800);
const KEYBOARD_MAX_DOWN_STEPS: usize = 300;
const KEYBOARD_MAX_UP_STEPS: usize = 600;
const FOCUS_ANCESTOR_HOPS: usize = 4;

fn pattern<T: Interface>(e: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: COM call on a live element.
    unsafe { e.GetCurrentPatternAs::<T>(id).ok() }
}

fn failed(what: &str, e: windows::core::Error) -> Error {
    internal(format!("{what} failed: {e}"))
}

/// Whether keyboard focus is on `e` or within `FOCUS_ANCESTOR_HOPS` levels
/// inside it.
fn has_focus(ctx: &Ctx, e: &IUIAutomationElement) -> bool {
    // SAFETY: COM calls on objects we hold.
    unsafe {
        let Ok(focused) = ctx.automation.GetFocusedElement() else {
            return false;
        };
        let mut current = Some(focused);
        for _ in 0..FOCUS_ANCESTOR_HOPS {
            let Some(c) = current else { break };
            if ctx
                .automation
                .CompareElements(&c, e)
                .map(|b| b.as_bool())
                .unwrap_or(false)
            {
                return true;
            }
            current = ctx.walker.GetParentElement(&c).ok();
        }
        false
    }
}

/// Error for a value that did not read back as set. Never echoes the observed
/// text in case the application masks or transforms a secret.
fn not_stuck(sel: &Selector, ctx: &Ctx, e: &IUIAutomationElement, node: &Node) -> Error {
    let hint = if node.type_id == UIA_ComboBoxControlTypeId.0 {
        " (a combo box picks from its list: use select)"
    } else {
        " (pass --no-verify if the field shows a different form of what was set)"
    };
    Error::new(
        ErrorCode::Conflict,
        format!(
            "{} does not read back the value that was set{hint}",
            sel.describe()
        ),
    )
    .with_details(json!({ "element": refreshed(ctx, e, node) }))
}

/// Whether `shown` reads back as `wanted`: equal (`Some(true)`), uniformly
/// masked with bullets/asterisks (`None`), or mismatched (`Some(false)`).
pub(super) fn reads_back(shown: &str, wanted: &str) -> Option<bool> {
    let mut chars = shown.chars();
    let masked = matches!(chars.next(), Some('●' | '•' | '*' | '∙' | '·'))
        && shown.chars().all(|c| shown.starts_with(c));
    if shown == wanted {
        Some(true)
    } else if masked {
        None
    } else {
        Some(false)
    }
}

fn refreshed(ctx: &Ctx, e: &IUIAutomationElement, node: &Node) -> Node {
    // SAFETY: COM call on a live element.
    match unsafe { e.BuildUpdatedCache(&ctx.request) } {
        Ok(fresh) => ctx.node(&fresh, node.depth, &node.path, node.window),
        Err(_) => node.clone(),
    }
}

fn invoke_element(sel: &Selector, node: &Node, e: &IUIAutomationElement) -> Result<Value, Error> {
    let has = |p: &str| node.patterns.contains(&p);
    if has("invoke") {
        if let Some(p) = pattern::<IUIAutomationInvokePattern>(e, UIA_InvokePatternId) {
            journal::sent();
            // SAFETY: COM call on a live Invoke pattern.
            unsafe { p.Invoke() }.map_err(|x| failed("Invoke", x))?;
            return Ok(json!({ "element": node, "method": "invoke" }));
        }
    }
    if has("select") {
        let p = pattern::<IUIAutomationSelectionItemPattern>(e, UIA_SelectionItemPatternId)
            .ok_or_else(|| internal("SelectionItem pattern disappeared"))?;
        journal::sent();
        // SAFETY: COM call on a live SelectionItem pattern.
        unsafe { p.Select() }.map_err(|x| failed("Select", x))?;
        return Ok(json!({ "element": node, "method": "select" }));
    }
    if has("toggle") {
        let p = pattern::<IUIAutomationTogglePattern>(e, UIA_TogglePatternId)
            .ok_or_else(|| internal("Toggle pattern disappeared"))?;
        journal::sent();
        // SAFETY: COM call on a live Toggle pattern.
        unsafe { p.Toggle() }.map_err(|x| failed("Toggle", x))?;
        return Ok(json!({ "element": node, "method": "toggle" }));
    }
    if has("legacy") {
        let p = pattern::<IUIAutomationLegacyIAccessiblePattern>(e, UIA_LegacyIAccessiblePatternId)
            .ok_or_else(|| internal("LegacyIAccessible pattern disappeared"))?;
        journal::sent();
        // SAFETY: COM call on a live LegacyIAccessible pattern.
        unsafe { p.DoDefaultAction() }.map_err(|x| failed("the default action", x))?;
        return Ok(json!({ "element": node, "method": "default_action" }));
    }
    Err(Error::new(
        ErrorCode::Conflict,
        format!(
            "{} supports no Invoke pattern or default action; use click",
            sel.describe()
        ),
    ))
}

fn verify_value(
    sel: &Selector,
    ctx: &Ctx,
    e: &IUIAutomationElement,
    node: &Node,
    value_pattern: Option<&IUIAutomationValuePattern>,
    wanted: &str,
    verify: bool,
) -> Result<Option<bool>, Error> {
    let (Some(p), false) = (value_pattern, node.password || !verify) else {
        return Ok(None);
    };
    // SAFETY: COM read on a live Value pattern.
    let result = unsafe { p.CurrentValue() }
        .map(|v| reads_back(&v.to_string(), wanted))
        .unwrap_or(Some(false));
    if result == Some(false) {
        return Err(not_stuck(sel, ctx, e, node));
    }
    Ok(result)
}

struct SetValueOptions<'a> {
    text: &'a str,
    keyboard: bool,
    verify: bool,
}

fn set_element_value(
    ctx: &Ctx,
    sel: &Selector,
    node: &Node,
    e: &IUIAutomationElement,
    opts: SetValueOptions<'_>,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<Value, Error> {
    let value = node
        .patterns
        .contains(&"value")
        .then(|| pattern::<IUIAutomationValuePattern>(e, UIA_ValuePatternId))
        .flatten()
        .filter(|p| {
            // SAFETY: COM read on a live Value pattern.
            !unsafe { p.CurrentIsReadOnly() }
                .map(|b| b.as_bool())
                .unwrap_or(true)
        });
    if let (Some(p), false) = (&value, opts.keyboard) {
        journal::sent();
        // SAFETY: COM call on a live Value pattern.
        unsafe { p.SetValue(&BSTR::from(opts.text)) }.map_err(|x| failed("SetValue", x))?;
        let verified = verify_value(sel, ctx, e, node, Some(p), opts.text, opts.verify)?;
        return Ok(
            json!({ "element": refreshed(ctx, e, node), "method": "value_pattern", "verified": verified, "length": opts.text.chars().count() }),
        );
    }
    // Focus the field, confirm focus, then select-all and type over it.
    // SAFETY: COM call on a live element.
    unsafe { e.SetFocus() }.map_err(|x| failed("SetFocus", x))?;
    let started = Instant::now();
    while !has_focus(ctx, e) {
        if cancel.load(Ordering::Relaxed)
            || Instant::now() >= deadline
            || started.elapsed() > SET_VALUE_FOCUS_TIMEOUT
        {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "{} did not take keyboard focus; nothing was typed",
                    sel.describe()
                ),
            ));
        }
        std::thread::sleep(FOCUS_POLL_INTERVAL);
    }
    if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
        return Err(Error::new(
            ErrorCode::Timeout,
            format!("timed out before typing into {}", sel.describe()),
        ));
    }
    journal::sent();
    let sent_select_all = input::press("ctrl+a", 1).unwrap_or(false);
    let ok = sent_select_all
        && if opts.text.is_empty() {
            input::press("delete", 1).unwrap_or(false)
        } else {
            input::type_text(opts.text, Duration::ZERO)
        };
    if !ok {
        return Err(internal("Windows refused the input"));
    }
    std::thread::sleep(POST_ACTION_SETTLE);
    let verified = verify_value(sel, ctx, e, node, value.as_ref(), opts.text, opts.verify)?;
    Ok(
        json!({ "element": refreshed(ctx, e, node), "method": "keyboard", "verified": verified, "length": opts.text.chars().count() }),
    )
}

fn toggle_element(
    ctx: &Ctx,
    sel: &Selector,
    node: &Node,
    e: &IUIAutomationElement,
    state: Option<bool>,
) -> Result<Value, Error> {
    let p = node
        .patterns
        .contains(&"toggle")
        .then(|| pattern::<IUIAutomationTogglePattern>(e, UIA_TogglePatternId))
        .flatten()
        .ok_or_else(|| {
            Error::new(
                ErrorCode::Conflict,
                format!("{} has no Toggle pattern", sel.describe()),
            )
        })?;
    // SAFETY: COM read on a live Toggle pattern.
    let is_on = || unsafe { p.CurrentToggleState() }.ok() == Some(ToggleState_On);
    let mut changed = false;
    match state {
        None => {
            journal::sent();
            // SAFETY: COM call on a live Toggle pattern.
            unsafe { p.Toggle() }.map_err(|x| failed("Toggle", x))?;
            changed = true;
        }
        Some(want) => {
            for _ in 0..2 {
                if is_on() == want {
                    break;
                }
                journal::sent();
                // SAFETY: COM call on a live Toggle pattern.
                unsafe { p.Toggle() }.map_err(|x| failed("Toggle", x))?;
                changed = true;
            }
            if is_on() != want {
                return Err(internal("the control did not reach the requested state"));
            }
        }
    }
    Ok(json!({ "element": refreshed(ctx, e, node), "changed": changed }))
}

fn expand_or_collapse(
    ctx: &Ctx,
    sel: &Selector,
    node: &Node,
    e: &IUIAutomationElement,
    expand: bool,
) -> Result<Value, Error> {
    let p = node
        .patterns
        .contains(&"expand")
        .then(|| pattern::<IUIAutomationExpandCollapsePattern>(e, UIA_ExpandCollapsePatternId))
        .flatten()
        .ok_or_else(|| {
            Error::new(
                ErrorCode::Conflict,
                format!("{} has no ExpandCollapse pattern", sel.describe()),
            )
        })?;
    journal::sent();
    // SAFETY: COM call on a live ExpandCollapse pattern.
    unsafe {
        if expand {
            p.Expand().map_err(|x| failed("Expand", x))?;
        } else {
            p.Collapse().map_err(|x| failed("Collapse", x))?;
        }
    }
    std::thread::sleep(POST_ACTION_SETTLE);
    Ok(json!({ "element": refreshed(ctx, e, node) }))
}

fn focus_element(
    ctx: &Ctx,
    sel: &Selector,
    node: &Node,
    e: &IUIAutomationElement,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<Value, Error> {
    journal::sent();
    // SAFETY: COM call on a live element.
    unsafe { e.SetFocus() }.map_err(|x| failed("SetFocus", x))?;
    let started = Instant::now();
    let mut inner_tried = false;
    while !has_focus(ctx, e) {
        // A wrapper that does not take focus: try its first editable child.
        if !inner_tried && started.elapsed() > FOCUS_INNER_FALLBACK_AFTER {
            inner_tried = true;
            if let Some(inner) = ctx.first_editable_child(e, FOCUS_ANCESTOR_HOPS) {
                // SAFETY: COM call on a live child element.
                let _ = unsafe { inner.SetFocus() };
            }
        }
        if cancel.load(Ordering::Relaxed)
            || Instant::now() >= deadline
            || started.elapsed() > FOCUS_ACTION_TIMEOUT
        {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "{} did not take keyboard focus (it may only be a container; try --type edit or the control inside it)",
                    sel.describe()
                ),
            )
            .with_details(json!({ "element": refreshed(ctx, e, node) })));
        }
        std::thread::sleep(FOCUS_POLL_INTERVAL);
    }
    // Focus may land inside the target (a wrapper's edit): report both.
    // SAFETY: COM call on objects we hold.
    let holder = unsafe { ctx.automation.GetFocusedElementBuildCache(&ctx.request) }
        .map(|f| ctx.node(&f, node.depth, &node.path, node.window))
        .ok();
    Ok(
        json!({ "element": holder.unwrap_or_else(|| refreshed(ctx, e, node)), "target": node, "focused": true }),
    )
}

pub(super) fn perform(
    ctx: &Ctx,
    sel: &Selector,
    node: &Node,
    e: &IUIAutomationElement,
    action: &Action,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<Value, Error> {
    if !node.enabled && !matches!(action, Action::Focus) {
        return Err(Error::new(
            ErrorCode::Conflict,
            format!("{} is disabled", sel.describe()),
        ));
    }
    match action {
        Action::Invoke => invoke_element(sel, node, e),
        Action::SetValue {
            text,
            keyboard,
            verify,
        } => set_element_value(
            ctx,
            sel,
            node,
            e,
            SetValueOptions {
                text,
                keyboard: *keyboard,
                verify: *verify,
            },
            deadline,
            cancel,
        ),
        Action::Toggle { state } => toggle_element(ctx, sel, node, e, *state),
        Action::Expand => expand_or_collapse(ctx, sel, node, e, true),
        Action::Collapse => expand_or_collapse(ctx, sel, node, e, false),
        Action::Focus => focus_element(ctx, sel, node, e, deadline, cancel),
        Action::Select { item } => select_item(ctx, sel, node, e, item, deadline, cancel),
    }
}

/// Opens a combo box or list if needed and selects the item matching `item`.
/// When UI Automation cannot read the drop-down items, falls back to stepping
/// a combo box with the keyboard while confirming focus and reading back values.
fn select_item(
    ctx: &Ctx,
    sel: &Selector,
    node: &Node,
    e: &IUIAutomationElement,
    item: &Matcher,
    action_deadline: Instant,
    cancel: &AtomicBool,
) -> Result<Value, Error> {
    let container = node.patterns.contains(&"expand")
        || is_list(node.type_id)
        || node.type_id == UIA_ComboBoxControlTypeId.0;
    if !container && node.patterns.contains(&"select") {
        if !item.is_match(&node.name) {
            return Err(not_found(format!(
                "{} is an item named {:?}, not {:?}",
                sel.describe(),
                node.name,
                item.pattern
            )));
        }
        return pick_item(ctx, node, e, (node.clone(), e.clone(), None), None);
    }
    let expander = node
        .patterns
        .contains(&"expand")
        .then(|| pattern::<IUIAutomationExpandCollapsePattern>(e, UIA_ExpandCollapsePatternId))
        .flatten();
    let patience = if expander.is_some() {
        EXPANDABLE_READ_PATIENCE
    } else {
        LIST_READ_PATIENCE
    };
    let read_deadline = (Instant::now() + patience).min(action_deadline);
    let pid = node_pid(node.window);
    let mut ocr_cache: Option<(Rect, Vec<jiffshot_capture::ocr::Line>)> = None;
    let mut look = |ctx: &Ctx,
                    include_popups: bool|
     -> (Option<(Node, IUIAutomationElement, String)>, Vec<String>) {
        let mut roots = vec![(e.clone(), node.window)];
        if include_popups && expander.is_some() {
            for hwnd in find::popup_windows(pid, node.window) {
                if let Ok(r) = ctx.root(hwnd) {
                    roots.push((r, hwnd));
                }
            }
        }
        let mut seen = Vec::new();
        let walk_by = (Instant::now() + POPUP_WALK_BUDGET).min(read_deadline);
        for (root, window) in roots {
            let opts = WalkOptions {
                detail: Detail::Full,
                max_depth: POPUP_MAX_DEPTH,
                max_nodes: POPUP_MAX_NODES,
                deadline: walk_by,
                build_paths: false,
            };
            let w = walk(ctx, &root, window, opts, cancel, None);
            let texts: Vec<&Node> = w
                .nodes
                .iter()
                .map(|(n, _)| n)
                .filter(|n| !n.name.trim().is_empty() && !n.patterns.contains(&"select"))
                .filter(|n| {
                    n.type_id == UIA_TextControlTypeId.0
                        || n.type_id == UIA_CustomControlTypeId.0
                        || n.type_id == UIA_GroupControlTypeId.0
                })
                .collect();
            let mut items: Vec<(String, (Node, IUIAutomationElement))> = w
                .nodes
                .iter()
                .filter(|(n, _)| {
                    n.patterns.iter().any(|p| matches!(*p, "select" | "invoke"))
                        || n.type_id == UIA_MenuItemControlTypeId.0
                })
                .map(|(n, el)| (item_text(n, &texts), (n.clone(), el.clone())))
                .filter(|(text, _)| !text.is_empty())
                .collect();
            read_shown_text(&mut items, &mut ocr_cache);
            seen.extend(items.iter().map(|(t, _)| t.clone()));
            let mut hits = item.select(items, |(t, _)| t.as_str());
            if !hits.is_empty() {
                let (text, (n, el)) = hits.remove(0);
                return (Some((n, el, text)), seen);
            }
        }
        (None, seen)
    };
    let (mut hit, mut seen) = look(ctx, false);
    let mut expanded = false;
    let mut unreadable = false;
    if hit.is_none() {
        if let Some(p) = &expander {
            let mut saw_any = !seen.is_empty();
            // SAFETY: COM call on a live pattern.
            unsafe { p.Expand() }.map_err(|x| failed("Expand", x))?;
            expanded = true;
            let mut last_non_empty: Vec<String> = Vec::new();
            let mut steady = 0;
            while hit.is_none() && !cancel.load(Ordering::Relaxed) && Instant::now() < read_deadline
            {
                std::thread::sleep(POPUP_POLL_INTERVAL);
                let before = std::mem::take(&mut seen);
                (hit, seen) = look(ctx, true);
                if !seen.is_empty() {
                    saw_any = true;
                    steady = if seen == before { steady + 1 } else { 0 };
                    if steady >= 1 {
                        break;
                    }
                    last_non_empty = seen.clone();
                } else if !before.is_empty() {
                    last_non_empty = before;
                }
            }
            unreadable = hit.is_none() && !saw_any;
            if !unreadable && seen.is_empty() {
                seen = last_non_empty;
            }
        }
    }
    let Some((found, element, text)) = hit else {
        if let (Some(p), true) = (&expander, expanded) {
            // SAFETY: COM call on a live pattern.
            let _ = unsafe { p.Collapse() };
        }
        if unreadable && !cancel.load(Ordering::Relaxed) && Instant::now() < action_deadline {
            std::thread::sleep(POPUP_POLL_INTERVAL);
            return select_by_keyboard(ctx, sel, node, e, item, action_deadline, cancel);
        }
        let mut once = std::collections::HashSet::new();
        seen.retain(|s| once.insert(s.clone()));
        return Err(not_found(format!(
            "{} has no item {:?}; items: {}",
            sel.describe(),
            item.pattern,
            snippet(seen.into_iter())
        )));
    };
    pick_item(ctx, node, e, (found, element, Some(text)), expander)
}

fn activate_item(found: &Node, element: &IUIAutomationElement) -> Result<&'static str, Error> {
    let has = |p: &str| found.patterns.contains(&p);
    if has("select") {
        if let Some(p) =
            pattern::<IUIAutomationSelectionItemPattern>(element, UIA_SelectionItemPatternId)
        {
            // SAFETY: COM call on a live SelectionItem pattern.
            unsafe { p.Select() }.map_err(|x| failed("Select", x))?;
            return Ok("select");
        }
    }
    if has("invoke") {
        if let Some(p) = pattern::<IUIAutomationInvokePattern>(element, UIA_InvokePatternId) {
            // SAFETY: COM call on a live Invoke pattern.
            unsafe { p.Invoke() }.map_err(|x| failed("Invoke", x))?;
            return Ok("invoke");
        }
    }
    if has("legacy") {
        if let Some(p) = pattern::<IUIAutomationLegacyIAccessiblePattern>(
            element,
            UIA_LegacyIAccessiblePatternId,
        ) {
            // SAFETY: COM call on a live LegacyIAccessible pattern.
            unsafe { p.DoDefaultAction() }.map_err(|x| failed("the default action", x))?;
            return Ok("default_action");
        }
    }
    Err(internal("the item cannot be selected"))
}

/// Selects `found` (an item of `node`) and closes the drop-down.
fn pick_item(
    ctx: &Ctx,
    node: &Node,
    e: &IUIAutomationElement,
    (found, element, text): (Node, IUIAutomationElement, Option<String>),
    expander: Option<IUIAutomationExpandCollapsePattern>,
) -> Result<Value, Error> {
    journal::sent();
    let method = activate_item(&found, &element)?;
    std::thread::sleep(POPUP_POLL_INTERVAL);
    if let Some(p) = &expander {
        // SAFETY: COM calls on a live pattern.
        unsafe {
            if p.CurrentExpandCollapseState().ok() == Some(ExpandCollapseState_Expanded) {
                let _ = p.Collapse();
            }
        }
    }
    let after = refreshed(ctx, e, node);
    let shows = text.filter(|t| *t != found.name);
    Ok(
        json!({ "element": after, "item": found, "item_text": shows, "method": method, "value": after.value }),
    )
}

/// What an item shows: its name, or the text inside it when the name is
/// empty or a class name (`App.ViewModel+CategoryItem`).
pub(super) fn item_text(n: &Node, texts: &[&Node]) -> String {
    let name = n.name.trim();
    if !name.is_empty() && !class_like(name) {
        return name.to_string();
    }
    texts
        .iter()
        .filter(|t| !std::ptr::eq(**t, n) && t.rect != n.rect)
        .filter(|t| {
            let (x, y) = t.center;
            n.rect.x <= x
                && x < n.rect.x + n.rect.width
                && n.rect.y <= y
                && y < n.rect.y + n.rect.height
        })
        .map(|t| t.name.trim())
        .find(|s| !s.is_empty() && !(s.contains('+') && !s.contains(' ')))
        .map(str::to_string)
        .unwrap_or_else(|| name.to_string())
}

/// The text a combo box shows: its value, its selected item, or its name.
fn shown(e: &IUIAutomationElement) -> String {
    // SAFETY: COM calls on a live element.
    unsafe {
        if let Some(v) = pattern::<IUIAutomationValuePattern>(e, UIA_ValuePatternId)
            .and_then(|p| p.CurrentValue().ok())
            .map(|v| v.to_string())
            .filter(|v| !v.is_empty())
        {
            return v;
        }
        if let Some(name) = pattern::<IUIAutomationSelectionPattern>(e, UIA_SelectionPatternId)
            .and_then(|p| p.GetCurrentSelection().ok())
            .and_then(|a| a.GetElement(0).ok())
            .and_then(|s| s.CurrentName().ok())
            .map(|s| s.to_string())
        {
            return name;
        }
        e.CurrentName().map(|s| s.to_string()).unwrap_or_default()
    }
}

/// Steps a combo box through its entries with the keyboard (Down to its
/// last entry, Up to its first) until it shows `item`: for drop-downs whose
/// items UI Automation cannot read. Stops if `deadline` expires, `cancel` is
/// set, or keyboard focus leaves the control.
fn select_by_keyboard(
    ctx: &Ctx,
    sel: &Selector,
    node: &Node,
    e: &IUIAutomationElement,
    item: &Matcher,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<Value, Error> {
    let done = |method: &str, steps: usize| {
        let after = refreshed(ctx, e, node);
        Ok(json!({ "element": after, "item": shown(e), "method": method, "steps": steps }))
    };
    if item.grade(&shown(e)) == Some(true) {
        return done("already", 0);
    }
    // SAFETY: COM call on a live element.
    unsafe { e.SetFocus() }.map_err(|x| failed("SetFocus", x))?;
    let started = Instant::now();
    while !has_focus(ctx, e) {
        if cancel.load(Ordering::Relaxed)
            || Instant::now() >= deadline
            || started.elapsed() > KEYBOARD_FOCUS_TIMEOUT
        {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "the items of {} cannot be read and it did not take keyboard focus",
                    sel.describe()
                ),
            ));
        }
        std::thread::sleep(FOCUS_POLL_INTERVAL);
    }
    let press = |key: &str| -> Result<(), Error> {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return Err(Error::new(
                ErrorCode::Timeout,
                format!("timed out stepping through {}", sel.describe()),
            ));
        }
        if !has_focus(ctx, e) {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "{} lost keyboard focus while stepping through its items",
                    sel.describe()
                ),
            ));
        }
        if input::press(key, 1).unwrap_or(false) {
            Ok(())
        } else {
            Err(internal("Windows refused the input"))
        }
    };
    let settle = |before: &str| -> String {
        let started = Instant::now();
        loop {
            std::thread::sleep(KEYBOARD_SETTLE_POLL);
            let now = shown(e);
            if now != before
                || cancel.load(Ordering::Relaxed)
                || Instant::now() >= deadline
                || started.elapsed() > KEYBOARD_SETTLE_TIMEOUT
            {
                return now;
            }
        }
    };
    let go = |key: &str| -> Result<(String, bool), Error> {
        let before = shown(e);
        press(key)?;
        let now = settle(&before);
        Ok((now.clone(), now != before))
    };
    let original = shown(e);
    journal::sent();
    // Not every toolkit honours Home on a closed combo: walk down to the
    // last entry, then up to the first, stopping immediately on any exact match.
    let mut below = Vec::new();
    while below.len() < KEYBOARD_MAX_DOWN_STEPS {
        let (now, moved) = go("down")?;
        if !moved {
            break;
        }
        if item.grade(&now) == Some(true) {
            return done("keyboard", below.len() + 1);
        }
        below.push(now);
    }
    let mut steps = below.len();
    let mut from_top = Vec::new();
    while from_top.len() < KEYBOARD_MAX_UP_STEPS {
        let (now, moved) = go("up")?;
        steps += 1;
        if !moved {
            break;
        }
        if item.grade(&now) == Some(true) {
            return done("keyboard", steps);
        }
        from_top.push(now);
    }
    from_top.reverse();
    let entries: Vec<String> = if from_top.is_empty() {
        vec![shown(e)]
    } else {
        let mut all = from_top;
        if let Some(last) = below.last().cloned().or_else(|| Some(original.clone())) {
            if all.last() != Some(&last) {
                all.push(last);
            }
        }
        all
    };
    let reach = |index: usize| -> Result<bool, Error> {
        for _ in 0..index {
            let (_, moved) = go("down")?;
            if !moved {
                break;
            }
        }
        Ok(shown(e) == entries[index])
    };
    let target = entries
        .iter()
        .position(|v| item.grade(v) == Some(true))
        .or_else(|| entries.iter().position(|v| item.is_match(v)));
    if let Some(i) = target {
        reach(i)?;
        return done("keyboard", steps + i);
    }
    let restored = match entries.iter().position(|v| *v == original) {
        Some(i) => reach(i)?,
        None => false,
    };
    let left = if restored {
        "it shows its original value again".to_string()
    } else {
        format!(
            "it could not be put back to {original:?} and shows {:?}",
            shown(e)
        )
    };
    Err(not_found(format!(
        "{} has no item {:?} (its drop-down cannot be read; stepping through it showed: {}); {left}",
        sel.describe(),
        item.pattern,
        snippet(entries.into_iter())
    )))
}

/// Whether token `w` looks like a misread icon before the real label word
/// `next` (no letters, symbol-prefixed non-balanced <=2-letter artifact, or
/// a single lowercase glyph before a capitalized word).
fn is_icon_token(w: &str, next: &str) -> bool {
    let is_balanced = matches!(
        (w.chars().next(), w.chars().next_back()),
        (Some('('), Some(')'))
            | (Some('['), Some(']'))
            | (Some('{'), Some('}'))
            | (Some('"'), Some('"'))
    );
    let alpha = w.chars().filter(|c| c.is_alphabetic()).count();
    let symbols = w
        .chars()
        .filter(|c| !c.is_alphanumeric() && *c != '-' && *c != '\'')
        .count();
    let starts_symbol = w
        .chars()
        .next()
        .is_some_and(|c| !c.is_alphanumeric() && c != '-' && c != '\'');
    let ends_bracket = w
        .chars()
        .next_back()
        .is_some_and(|c| matches!(c, ']' | ')' | '}' | '>'));
    let single_lower_before_title = w.chars().count() == 1
        && w.chars().all(char::is_lowercase)
        && next.chars().next().is_some_and(char::is_uppercase);
    alpha == 0
        || single_lower_before_title
        || (symbols > 0 && alpha <= 2 && !is_balanced && (starts_symbol || ends_bracket))
}

/// Cleans leading icon-misread noise (e.g. `"[$1 Information"`, `"[fi Information"`,
/// `"p Credential management"`) produced when OCR reads a small list-row icon
/// beside the item's label.
pub(super) fn clean_item_ocr(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut start = 0;
    while start + 1 < words.len() && is_icon_token(words[start], words[start + 1]) {
        start += 1;
    }
    words[start..].join(" ")
}

/// Extracts clean display text from an OCR line for item rectangle `r`, using
/// word bounding boxes to ignore leading icon glyphs inside the left icon slot.
fn line_item_text(l: &jiffshot_capture::ocr::Line, r: Rect) -> String {
    if l.words.len() >= 2 {
        let icon_right = r.x + r.height + r.height / 2;
        let mut start = 0;
        while start + 1 < l.words.len() {
            let w = &l.words[start];
            let next = &l.words[start + 1];
            let in_icon_zone = w.rect.right() <= icon_right && w.rect.width <= r.height;
            if is_icon_token(w.text.trim(), next.text.trim())
                || (in_icon_zone
                    && w.text.trim().chars().count() <= 2
                    && next.rect.x >= w.rect.right())
            {
                start += 1;
            } else {
                break;
            }
        }
        return l.words[start..]
            .iter()
            .map(|w| w.text.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
    }
    clean_item_ocr(l.text.trim())
}

/// Matches an OCR line to item rectangle `r` by best overlap (preferring lines
/// vertically centered in `r`).
pub(super) fn best_ocr_line(lines: &[jiffshot_capture::ocr::Line], r: Rect) -> Option<String> {
    lines
        .iter()
        .filter_map(|l| {
            let text = line_item_text(l, r);
            if text.is_empty() {
                return None;
            }
            let overlap = l.rect.intersect(r)?;
            let area = overlap.width as i64 * overlap.height as i64;
            let cy = l.rect.y + l.rect.height / 2;
            let centered = r.y <= cy && cy < r.y + r.height;
            Some(((centered, area), text))
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, text)| text)
}

/// Items named after their class (`App.ViewModel+CategoryItem`) with no text
/// inside them that UI Automation exposes: read what they show with OCR
/// (retrying with contrast-enhanced OCR if plain OCR misses any items).
fn read_shown_text(
    items: &mut [(String, (Node, IUIAutomationElement))],
    cache: &mut Option<(Rect, Vec<jiffshot_capture::ocr::Line>)>,
) {
    let blind: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, (t, _))| class_like(t))
        .map(|(i, _)| i)
        .collect();
    if blind.is_empty() {
        return;
    }
    let area = blind
        .iter()
        .map(|&i| items[i].1 .0.rect)
        .reduce(Rect::union)
        .filter(|a| !a.is_empty());
    let Some(area) = area else {
        return;
    };
    let mut apply = |lines: &[jiffshot_capture::ocr::Line], remaining: &mut Vec<usize>| {
        remaining.retain(|&i| {
            let r = items[i].1 .0.rect;
            if let Some(text) = best_ocr_line(lines, r) {
                items[i].0 = text;
                false
            } else {
                true
            }
        });
    };
    let mut remaining = blind;
    if let Some((_, lines)) = cache.as_ref().filter(|(a, _)| *a == area) {
        apply(lines, &mut remaining);
        return;
    }
    let Ok(frame) = jiffshot_capture::screen::grab(area) else {
        return;
    };
    let mut combined = find::recognize(&frame, area.x, area.y, false).unwrap_or_default();
    apply(&combined, &mut remaining);
    if !remaining.is_empty() {
        if let Ok(enhanced) = find::recognize(&frame, area.x, area.y, true) {
            apply(&enhanced, &mut remaining);
            combined.extend(enhanced);
        }
    }
    *cache = Some((area, combined));
}

/// A name that is a runtime type name, not display text: `App.Model+Item`.
fn class_like(name: &str) -> bool {
    let name = name.trim();
    !name.contains(' ') && (name.contains('+') || name.matches('.').count() >= 2)
}

fn node_pid(hwnd: isize) -> u32 {
    let mut pid = 0;
    // SAFETY: out-parameter.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
            hwnd as HWND,
            &mut pid,
        )
    };
    pid
}
