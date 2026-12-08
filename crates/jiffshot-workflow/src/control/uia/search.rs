//! Finding and picking UI Automation controls by selector, label, container,
//! or mark. All search paths normalize matches into consistent visual reading
//! order so `--nth` never depends on internal DFS vs. BFS traversal order.

use super::worker::{walk, Ctx, Detail, WalkOptions};
use super::{editable, is_list, Action, Matches, Node, Selector};
use crate::control::matching::{Matcher, Mode};
use crate::control::{not_found, snippet};
use jiffshot_control::{Error, ErrorCode};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::Win32::UI::Accessibility::*;

const MAX_CANDIDATES: usize = 20;
const MARK_RADIUS_PX: i64 = 60;
const READING_BAND_PX: i32 = 12;

/// Stable visual reading order: visible controls before offscreen ones, then
/// top-to-bottom (grouped into horizontal bands) and left-to-right. Ties keep
/// tree order so parent/child pairs remain predictable.
pub(super) fn sort_reading_order<T>(items: &mut [(Node, T)]) {
    items.sort_by_key(|(n, _)| {
        let hidden = !n.visible();
        (hidden, n.rect.y.div_euclid(READING_BAND_PX), n.rect.x)
    });
}

/// One of `found`, as a selector with `nth` and `unique` would pick it.
pub fn pick(found: Vec<Node>, nth: Option<usize>, unique: bool, what: &str) -> Result<Node, Error> {
    pick_one(
        found.into_iter().map(|n| (n, ())).collect(),
        nth,
        unique,
        what,
        &[],
    )
    .map(|(n, _)| n)
}

pub(super) fn pick_one<T>(
    mut found: Vec<(Node, T)>,
    nth: Option<usize>,
    unique: bool,
    what: &str,
    seen: &[String],
) -> Result<(Node, T), Error> {
    if let Some(n) = nth {
        let count = found.len();
        if n == 0 || n > count {
            return Err(not_found(format!(
                "{what}: no match number {n} ({count} matches)"
            )));
        }
        return Ok(found.swap_remove(n - 1));
    }
    match found.len() {
        0 => Err(not_found(if seen.is_empty() {
            format!("{what} not found; `elements` lists the controls")
        } else {
            format!(
                "{what} not found; controls: {}",
                snippet(seen.iter().cloned())
            )
        })),
        1 => Ok(found.remove(0)),
        n if unique => {
            let candidates: Vec<Value> = found
                .iter()
                .take(MAX_CANDIDATES)
                .map(|(c, _)| c.brief())
                .collect();
            Err(Error::new(
                ErrorCode::Ambiguous,
                format!(
                    "{what} matches {n} controls; narrow it with --automation-id, --exact, --type, --within or --nth: {}",
                    snippet(found.iter().map(|(c, _)| {
                        format!(
                            "{} ({}) at {},{}",
                            c.name, c.control_type, c.center.0, c.center.1
                        )
                    }))
                ),
            )
            .with_details(json!({ "count": n, "candidates": candidates })))
        }
        _ => Ok(found.remove(0)),
    }
}

/// A small sample of visible control names for `not_found` diagnostics.
fn names_seen(nodes: &[(Node, IUIAutomationElement)]) -> Vec<String> {
    nodes
        .iter()
        .filter(|(n, _)| n.visible() && (!n.name.is_empty() || !n.automation_id.is_empty()))
        .take(MAX_CANDIDATES)
        .map(|(n, _)| {
            if n.name.is_empty() {
                format!("#{} ({})", n.automation_id, n.control_type)
            } else {
                format!("{} ({})", n.name, n.control_type)
            }
        })
        .collect()
}

/// The nearest editable control to the right of, or below, `label`.
fn beside(label: &Node, nodes: &[(Node, IUIAutomationElement)]) -> Option<usize> {
    let (cx, cy) = label.center;
    let label_right = label.rect.x + label.rect.width;
    let label_bottom = label.rect.y + label.rect.height;
    let x_slack = (label.rect.height / 2).max(8);
    let y_slack = (label.rect.height / 4).max(4);
    let align_slack = label.rect.height.max(24);
    let below_penalty = (label.rect.height * 20).max(400);
    nodes
        .iter()
        .enumerate()
        .filter(|(_, (n, _))| editable(n.type_id) && n.visible())
        .filter_map(|(i, (n, _))| {
            let r = n.rect;
            let right = r.x >= label_right - x_slack && r.y <= cy && cy <= r.y + r.height;
            let below = (r.y >= label_bottom - y_slack && r.x <= cx && cx <= r.x + r.width)
                || (r.y >= label_bottom - y_slack && (r.x - label.rect.x).abs() <= align_slack);
            if right {
                Some((r.x - label_right, i))
            } else if below {
                // Prefer a field beside the label over one stacked below it.
                Some((r.y - label_bottom + below_penalty, i))
            } else {
                None
            }
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, i)| i)
}

/// Upgrades slim-walked matches to full `Node`s and populates paths for the
/// first `MAX_CANDIDATES` matches.
fn upgrade_matches(
    ctx: &Ctx,
    root: &IUIAutomationElement,
    hwnd: isize,
    found: Vec<(Node, IUIAutomationElement)>,
) -> Vec<(Node, IUIAutomationElement)> {
    found
        .into_iter()
        .enumerate()
        .map(|(i, (n, e))| {
            let path_root = (i < MAX_CANDIDATES).then_some(root);
            (ctx.upgrade(&e, n, hwnd, path_root), e)
        })
        .collect()
}

/// Re-finds a control previously captured by `screenshot --marks`.
fn match_mark(
    ctx: &Ctx,
    root: &IUIAutomationElement,
    sel: &Selector,
    mark: &Node,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Matches {
    let near = |n: &Node| {
        let dx = (n.center.0 - mark.center.0) as i64;
        let dy = (n.center.1 - mark.center.1) as i64;
        dx * dx + dy * dy
    };
    let max_dist_sq = MARK_RADIUS_PX * MARK_RADIUS_PX;
    let is_same = |n: &Node| {
        n.type_id == mark.type_id
            && n.name == mark.name
            && n.automation_id == mark.automation_id
            && near(n) <= max_dist_sq
    };
    let fast_prop = if !mark.automation_id.is_empty() {
        Some((UIA_AutomationIdPropertyId, mark.automation_id.as_str()))
    } else if !mark.name.is_empty() {
        Some((UIA_NamePropertyId, mark.name.as_str()))
    } else {
        None
    };
    if let Some((prop, val)) = fast_prop {
        if let Ok(elements) = ctx.find_by(root, prop, val) {
            let mut found: Vec<_> = elements
                .into_iter()
                .map(|e| (ctx.node(&e, 0, "", sel.hwnd), e))
                .filter(|(n, _)| is_same(n))
                .collect();
            if !found.is_empty() {
                found.sort_by_key(|(n, _)| near(n));
                found.truncate(1);
                if let Some((n, e)) = found.first_mut() {
                    n.path = ctx.path_of(e, root);
                }
                return Matches {
                    found,
                    seen: Vec::new(),
                    partial: None,
                };
            }
        }
    }
    let w = walk(
        ctx,
        root,
        sel.hwnd,
        WalkOptions::slim_search(deadline),
        cancel,
        None,
    );
    let mut found: Vec<_> = w.nodes.into_iter().filter(|(n, _)| is_same(n)).collect();
    found.sort_by_key(|(n, _)| near(n));
    found.truncate(1);
    Matches {
        found: upgrade_matches(ctx, root, sel.hwnd, found),
        seen: Vec::new(),
        partial: w.stopped,
    }
}

/// Resolves `--within CONTAINER` to a subtree element.
fn resolve_scope(
    ctx: &Ctx,
    root: &IUIAutomationElement,
    sel: &Selector,
    within: &Matcher,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<(IUIAutomationElement, Option<&'static str>), Error> {
    let what = format!("container {:?}", within.pattern);
    let trimmed = within.pattern.trim();
    let fast = ctx
        .find_by(root, UIA_AutomationIdPropertyId, trimmed)
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| {
            matches!(within.mode, Mode::Default | Mode::Exact)
                .then(|| ctx.find_by(root, UIA_NamePropertyId, trimmed).ok())
                .flatten()
                .filter(|v| !v.is_empty())
        });
    if let Some(elements) = fast {
        let mut containers: Vec<_> = elements
            .into_iter()
            .map(|e| (ctx.node(&e, 0, "", sel.hwnd), e))
            .collect();
        sort_reading_order(&mut containers);
        return Ok((pick_one(containers, None, sel.unique, &what, &[])?.1, None));
    }
    let w = walk(
        ctx,
        root,
        sel.hwnd,
        WalkOptions::slim_search(deadline),
        cancel,
        None,
    );
    let seen = names_seen(&w.nodes);
    let by_id: Vec<_> = w
        .nodes
        .iter()
        .filter(|(n, _)| n.automation_id.eq_ignore_ascii_case(trimmed))
        .cloned()
        .collect();
    let mut containers = if by_id.is_empty() {
        within.select(w.nodes, |(n, _)| n.name.as_str())
    } else {
        by_id
    };
    sort_reading_order(&mut containers);
    Ok((
        pick_one(containers, None, sel.unique, &what, &seen)?.1,
        w.stopped,
    ))
}

/// Finds controls referenced by `--labeled-by` via UIA's `LabeledBy` property
/// or by layout proximity beside/below matching labels.
fn match_labeled_by(
    ctx: &Ctx,
    root: &IUIAutomationElement,
    scope: &IUIAutomationElement,
    sel: &Selector,
    label: &Matcher,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Matches {
    let opts = WalkOptions {
        detail: Detail::SlimWithLabel,
        ..WalkOptions::slim_search(deadline)
    };
    let w = walk(ctx, scope, sel.hwnd, opts, cancel, None);
    let mut partial = w.stopped;
    let mut found = Vec::new();
    for (node, element) in w.nodes.iter().filter(|(n, _)| editable(n.type_id)) {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            partial = Some("deadline");
            break;
        }
        // SAFETY: cached LabeledBy read on a live element; falls back to empty when unset.
        let names = unsafe {
            element
                .CachedLabeledBy()
                .and_then(|l| l.CurrentName())
                .map(|s| s.to_string())
                .unwrap_or_default()
        };
        if !names.is_empty() && label.is_match(&names) && sel.fits(node) {
            found.push((node.clone(), element.clone()));
        }
    }
    if found.is_empty() {
        let labels = label.select(
            w.nodes
                .iter()
                .filter(|(n, _)| !editable(n.type_id) && n.visible())
                .collect::<Vec<_>>(),
            |(n, _)| n.name.as_str(),
        );
        for (l, _) in labels {
            if let Some(i) = beside(l, &w.nodes) {
                let (n, e) = &w.nodes[i];
                if sel.fits(n) && !found.iter().any(|(f, _): &(Node, _)| f.rect == n.rect) {
                    found.push((n.clone(), e.clone()));
                }
            }
        }
    }
    sort_reading_order(&mut found);
    let seen = if found.is_empty() {
        names_seen(&w.nodes)
    } else {
        Vec::new()
    };
    Matches {
        found: upgrade_matches(ctx, root, sel.hwnd, found),
        seen,
        partial,
    }
}

/// Single UIA lookup by `LocalizedControlType` when `--type` is specified.
fn match_localized_type(
    ctx: &Ctx,
    root: &IUIAutomationElement,
    scope: &IUIAutomationElement,
    sel: &Selector,
    control_type: &str,
    partial: Option<&'static str>,
) -> Option<Matches> {
    let want_slim = sel.name.is_some();
    let detail = if want_slim {
        Detail::Slim
    } else {
        Detail::Full
    };
    let elements = ctx
        .find_by_with(
            scope,
            UIA_LocalizedControlTypePropertyId,
            control_type.trim(),
            ctx.cache_request(detail),
        )
        .ok()?;
    let typed: Vec<_> = elements
        .into_iter()
        .map(|e| (ctx.read_node(&e, detail, 0, "", sel.hwnd), e))
        .filter(|(n, _)| sel.fits(n))
        .collect();
    let mut found = match &sel.name {
        Some(m) => m.select(typed, |(n, _)| n.name.as_str()),
        None => typed,
    };
    sort_reading_order(&mut found);
    if want_slim {
        found = upgrade_matches(ctx, root, sel.hwnd, found);
    } else {
        for (n, e) in found.iter_mut().take(MAX_CANDIDATES) {
            n.path = ctx.path_of(e, root);
        }
    }
    Some(Matches {
        found,
        seen: Vec::new(),
        partial,
    })
}

/// Every control the selector matches (visible ones unless
/// `include_offscreen`), in consistent visual reading order.
pub fn matches(
    ctx: &Ctx,
    sel: &Selector,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<Matches, Error> {
    let root = ctx.root(sel.hwnd)?;
    if let Some(mark) = &sel.mark {
        return Ok(match_mark(ctx, &root, sel, mark, deadline, cancel));
    }
    let (scope, mut partial) = match &sel.within {
        None => (root.clone(), None),
        Some(within) => resolve_scope(ctx, &root, sel, within, deadline, cancel)?,
    };
    if let Some(label) = &sel.labeled_by {
        let mut m = match_labeled_by(ctx, &root, &scope, sel, label, deadline, cancel);
        m.partial = partial.or(m.partial);
        return Ok(m);
    }

    // Direct property lookup when an exact automation id or name is given.
    let exact_name = sel
        .name
        .as_ref()
        .filter(|m| matches!(m.mode, Mode::Default | Mode::Exact));
    let fast = match (&sel.automation_id, exact_name) {
        (Some(id), _) => Some((UIA_AutomationIdPropertyId, id.as_str(), true)),
        (None, Some(m)) => Some((UIA_NamePropertyId, m.pattern.trim(), false)),
        _ => None,
    };
    if let Some((property, value, authoritative)) = fast {
        let mut found: Vec<_> = ctx
            .find_by(&scope, property, value)?
            .into_iter()
            .map(|e| (ctx.node(&e, 0, "", sel.hwnd), e))
            .filter(|(n, _)| sel.fits(n))
            .collect();
        if !found.is_empty() || authoritative {
            sort_reading_order(&mut found);
            for (n, e) in found.iter_mut().take(MAX_CANDIDATES) {
                n.path = ctx.path_of(e, &root);
            }
            return Ok(Matches {
                found,
                seen: Vec::new(),
                partial,
            });
        }
    }

    if let Some(control_type) = sel.control_type.as_deref().filter(|s| !s.trim().is_empty()) {
        if let Some(m) = match_localized_type(ctx, &root, &scope, sel, control_type, partial) {
            return Ok(m);
        }
    }

    // Fallback: slim tree walk, upgrading only matched controls.
    let w = walk(
        ctx,
        &scope,
        sel.hwnd,
        WalkOptions::slim_search(deadline),
        cancel,
        None,
    );
    partial = partial.or(w.stopped);
    let mut sample = Vec::new();
    let typed: Vec<_> = w
        .nodes
        .into_iter()
        .filter(|(n, _)| {
            if sample.len() < MAX_CANDIDATES
                && n.visible()
                && (!n.name.is_empty() || !n.automation_id.is_empty())
            {
                sample.push(if n.name.is_empty() {
                    format!("#{} ({})", n.automation_id, n.control_type)
                } else {
                    format!("{} ({})", n.name, n.control_type)
                });
            }
            sel.fits(n)
        })
        .collect();
    let mut found = match &sel.name {
        Some(m) => m.select(typed, |(n, _)| n.name.as_str()),
        None => typed,
    };
    sort_reading_order(&mut found);
    let seen = if found.is_empty() { sample } else { Vec::new() };
    Ok(Matches {
        seen,
        found: upgrade_matches(ctx, &root, sel.hwnd, found),
        partial,
    })
}

/// How `resolve_for` narrows multiple matches before `pick_one`.
pub(super) enum Preference<'a> {
    /// Any matching control (e.g. `--within-element`, which targets containers).
    Any,
    /// Prefer interactive controls over passive containers (used by pointer
    /// `click`, `move`, `scroll` when `--type` and `--nth` are not explicit).
    Interactive,
    /// Prefer controls that support a specific UI Automation pattern action.
    Action(&'a Action),
}

/// The one control the selector picks.
pub fn resolve(
    ctx: &Ctx,
    sel: &Selector,
    deadline: Instant,
    cancel: &AtomicBool,
    pref: Preference<'_>,
) -> Result<(Node, IUIAutomationElement), Error> {
    resolve_for(ctx, sel, deadline, cancel, pref)
}

/// Filters `found` according to `pref` when more than one control matched,
/// falling back to the full list if none match the preference.
pub(super) fn apply_preference<T: Clone>(
    found: Vec<(Node, T)>,
    sel: &Selector,
    pref: &Preference<'_>,
) -> Vec<(Node, T)> {
    if found.len() <= 1 {
        return found;
    }
    let narrowed: Vec<_> = match pref {
        Preference::Any => return found,
        Preference::Interactive => {
            if sel.control_type.is_some() || sel.nth.is_some() {
                return found;
            }
            found
                .iter()
                .filter(|(n, _)| crate::control::marks::interactive(n))
                .cloned()
                .collect()
        }
        Preference::Action(action) => found
            .iter()
            .filter(|(n, _)| capable(n, action))
            .cloned()
            .collect(),
    };
    if narrowed.is_empty() {
        found
    } else {
        narrowed
    }
}

/// Whether `node` can take `action` directly (filters out non-interactive
/// wrappers that share an automation id with the control inside them).
pub(super) fn capable(node: &Node, action: &Action) -> bool {
    let has = |p: &str| node.patterns.contains(&p);
    match action {
        Action::Invoke => has("invoke") || has("select") || has("toggle"),
        Action::SetValue { .. } => has("value") || editable(node.type_id),
        Action::Toggle { .. } => has("toggle"),
        Action::Expand | Action::Collapse => has("expand"),
        Action::Select { .. } => {
            has("expand")
                || has("select")
                || is_list(node.type_id)
                || node.type_id == UIA_ComboBoxControlTypeId.0
        }
        Action::Focus => {
            node.enabled
                && (editable(node.type_id)
                    || ["value", "invoke", "toggle", "select", "expand"]
                        .iter()
                        .any(|p| has(p)))
        }
    }
}

/// The control the selector picks for `pref`: among several matches (e.g. a
/// passive workspace/wrapper and an interactive control sharing a name or
/// automation id), prefers those matching `pref`. A label naming several
/// fields is ambiguous unless `nth` selects one.
pub(super) fn resolve_for(
    ctx: &Ctx,
    sel: &Selector,
    deadline: Instant,
    cancel: &AtomicBool,
    pref: Preference<'_>,
) -> Result<(Node, IUIAutomationElement), Error> {
    let mut m = matches(ctx, sel, deadline, cancel)?;
    m.found = apply_preference(m.found, sel, &pref);
    let what = sel.describe();
    let unique = sel.unique || sel.labeled_by.is_some();
    match pick_one(m.found, sel.nth, unique, &what, &m.seen) {
        Err(e) if e.code == ErrorCode::NotFound && m.partial.is_some() => Err(Error::new(
            ErrorCode::Timeout,
            format!(
                "{} (the search stopped early: {}; give more --deadline-ms, --within or --automation-id)",
                e.message,
                m.partial.unwrap_or_default()
            ),
        )),
        other => other,
    }
}
