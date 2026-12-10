//! Numbered marks: a screenshot with a numbered box on each interactive
//! control, and the map from number to control, so an agent can act on
//! exactly what it sees (`click --mark 17`).

use super::not_found;
use super::uia::Node;
use jiffshot_capture::{Frame, Rect};
use jiffshot_control::Error;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use windows::Win32::UI::Accessibility::*;

/// The controls of the last marked screenshot.
struct Marks {
    id: u64,
    hwnd: isize,
    items: Vec<Node>,
}

static LAST: Mutex<Option<Marks>> = Mutex::new(None);

/// At most this many marks in one screenshot.
const MAX_MARKS: usize = 400;

/// Stores a newly marked screenshot's controls and returns its monotonic ID.
pub fn store(hwnd: isize, items: Vec<Node>) -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Marks { id, hwnd, items });
    id
}

/// The window handle of the last marked screenshot.
pub fn last_hwnd() -> Result<isize, Error> {
    LAST.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|m| m.hwnd)
        .ok_or_else(|| not_found("no marked screenshot yet; take one with screenshot --marks"))
}

/// Looks up 1-based mark `number`, rejecting stale `expected_id`s.
pub fn resolve(number: usize, expected_id: Option<u64>) -> Result<Node, Error> {
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let marks = last
        .as_ref()
        .ok_or_else(|| not_found("no marked screenshot yet; take one with screenshot --marks"))?;
    if let Some(want) = expected_id {
        if want != marks.id {
            return Err(not_found(format!(
                "marks {want} are stale: the last marked screenshot is {}; take a new one",
                marks.id
            )));
        }
    }
    marks
        .items
        .get(number.saturating_sub(1))
        .filter(|_| number >= 1)
        .cloned()
        .ok_or_else(|| {
            not_found(format!(
                "there is no mark {number} in the last marked screenshot"
            ))
        })
}

/// Whether an agent would want to act on `n`.
pub fn interactive(n: &Node) -> bool {
    let interactive_type = matches!(
        n.type_id,
        x if x == UIA_ButtonControlTypeId.0
            || x == UIA_SplitButtonControlTypeId.0
            || x == UIA_CheckBoxControlTypeId.0
            || x == UIA_RadioButtonControlTypeId.0
            || x == UIA_ComboBoxControlTypeId.0
            || x == UIA_EditControlTypeId.0
            || x == UIA_HyperlinkControlTypeId.0
            || x == UIA_ListItemControlTypeId.0
            || x == UIA_MenuItemControlTypeId.0
            || x == UIA_TabItemControlTypeId.0
            || x == UIA_TreeItemControlTypeId.0
            || x == UIA_DataItemControlTypeId.0
            || x == UIA_SliderControlTypeId.0
            || x == UIA_SpinnerControlTypeId.0
    );
    n.enabled
        && n.visible()
        && n.rect.width >= 4
        && n.rect.height >= 4
        && (interactive_type
            || n.patterns
                .iter()
                .any(|p| matches!(*p, "invoke" | "value" | "toggle" | "select" | "expand")))
}

/// The controls to mark inside `area`, in reading order, without repeats of
/// the same rectangle.
pub fn choose(nodes: &[Node], area: Rect) -> Vec<Node> {
    let mut chosen: Vec<Node> = Vec::new();
    let mut seen: HashSet<(i32, i32, i32, i32)> = HashSet::new();
    for n in nodes.iter().filter(|n| interactive(n)) {
        if n.rect.intersect(area).is_none() {
            continue;
        }
        if !seen.insert((n.rect.x, n.rect.y, n.rect.width, n.rect.height)) {
            continue;
        }
        chosen.push(n.clone());
        if chosen.len() >= MAX_MARKS {
            break;
        }
    }
    chosen.sort_by_key(|n| (n.rect.y / 8, n.rect.x));
    chosen
}

/// 3x5 digits, one row per byte (bit 2 is the left column).
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

const COLORS: [(u8, u8, u8); 4] = [(255, 0, 200), (0, 160, 255), (255, 140, 0), (0, 190, 90)];

fn fill(frame: &mut Frame, r: Rect, (red, green, blue): (u8, u8, u8)) {
    let Some(r) = r.intersect(frame.bounds()) else {
        return;
    };
    let stride = frame.stride();
    let bgra = [blue, green, red, 255];
    let x0 = r.x as usize * 4;
    let x1 = (r.x + r.width) as usize * 4;
    for y in r.y..r.y + r.height {
        let row_start = y as usize * stride;
        for px in frame.pixels[row_start + x0..row_start + x1]
            .as_chunks_mut::<4>()
            .0
        {
            *px = bgra;
        }
    }
}

fn outline(frame: &mut Frame, r: Rect, color: (u8, u8, u8)) {
    let t = 2;
    fill(frame, Rect::new(r.x, r.y, r.width, t), color);
    fill(frame, Rect::new(r.x, r.y + r.height - t, r.width, t), color);
    fill(frame, Rect::new(r.x, r.y, t, r.height), color);
    fill(frame, Rect::new(r.x + r.width - t, r.y, t, r.height), color);
}

#[inline]
fn digit_count(mut number: usize) -> i32 {
    let mut digits = 1;
    while number >= 10 {
        number /= 10;
        digits += 1;
    }
    digits
}

/// The size of the label for `number` at `scale` pixels per font pixel.
#[inline]
fn label_size(number: usize, scale: i32) -> (i32, i32) {
    (digit_count(number) * 4 * scale + scale, 7 * scale)
}

fn label_at(frame: &mut Frame, x: i32, y: i32, number: usize, color: (u8, u8, u8), scale: i32) {
    let mut buf = [0u8; 20];
    let mut n = number;
    let mut len = 0;
    loop {
        buf[len] = (n % 10) as u8;
        len += 1;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    buf[..len].reverse();
    let (w, h) = (len as i32 * 4 * scale + scale, 7 * scale);
    fill(frame, Rect::new(x, y, w, h), color);
    for (i, &digit) in buf[..len].iter().enumerate() {
        let glyph = DIGITS[digit as usize];
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    fill(
                        frame,
                        Rect::new(
                            x + scale + (i as i32 * 4 + col) * scale,
                            y + scale + row as i32 * scale,
                            scale,
                            scale,
                        ),
                        (255, 255, 255),
                    );
                }
            }
        }
    }
}

/// Draws the marks onto `frame`, in frame-local pixel coordinates.
/// Mark numbers are 1-based positions in `boxes`.
pub fn draw(frame: &mut Frame, boxes: &[Rect]) {
    for (i, r) in boxes.iter().enumerate() {
        outline(frame, *r, COLORS[i % COLORS.len()]);
    }
    let bounds = Rect::new(0, 0, frame.width as i32, frame.height as i32);
    for (i, (spot, scale)) in place_labels(boxes, bounds).into_iter().enumerate() {
        label_at(
            frame,
            spot.x,
            spot.y,
            i + 1,
            COLORS[i % COLORS.len()],
            scale,
        );
    }
}

#[derive(Clone, Copy, Default)]
struct Candidate {
    rect: Rect,
    scale: i32,
    /// Trailing right-end slot inside a wide row or large card.
    trailing: bool,
}

fn rect_area(r: Option<Rect>) -> i64 {
    r.map(|r| r.width as i64 * r.height as i64).unwrap_or(0)
}

/// Containment with a 2px tolerance for tight row/child borders.
fn loosely_contains(outer: &Rect, inner: &Rect) -> bool {
    outer.x - 2 <= inner.x
        && outer.y - 2 <= inner.y
        && outer.x + outer.width + 2 >= inner.x + inner.width
        && outer.y + outer.height + 2 >= inner.y + inner.height
}

/// Candidate positions for `r`'s label, ordered from most preferred to fallback.
/// All geometry thresholds are derived from the label's own size `(w, h)` and
/// control aspect ratios so placement scales cleanly across DPI settings.
fn candidate_spots(r: Rect, bounds: Rect, number: usize) -> ([Candidate; 22], usize) {
    let v = r.intersect(bounds).unwrap_or(r);
    let mut spots = [Candidate::default(); 22];
    let mut count = 0usize;
    let mut push = |x: i32, y: i32, w: i32, h: i32, scale: i32, trailing: bool| {
        spots[count] = Candidate {
            rect: Rect::new(x, y, w, h),
            scale,
            trailing,
        };
        count += 1;
    };
    for scale in [3, 2] {
        let (w, h) = label_size(number, scale);
        // Wide strip controls (list/tree rows, wide headers: >= 7:1 aspect
        // ratio) and large cards (>= 20% of the window in both dimensions) have
        // empty trailing space; buttons and status items at any DPI do not.
        let wide_row = v.width >= v.height * 7 && v.width >= w * 4 && v.height >= h;
        let tall_card = v.width * 5 >= bounds.width
            && v.height * 5 >= bounds.height
            && v.width >= w * 4
            && v.height >= h * 4;
        if wide_row || tall_card {
            let y = if tall_card {
                v.y + 2
            } else {
                v.y + (v.height - h) / 2
            };
            push(v.x + v.width - w - 2, y, w, h, scale, true);
            if wide_row {
                // Leave the leading third of the row clear for icons and text.
                let min_x = v.x + v.width / 3;
                for shift in 1..=2 {
                    let tx = v.x + v.width - (w + 4) * (shift + 1);
                    if tx >= min_x {
                        push(tx, y, w, h, scale, true);
                    }
                }
            }
        }
        let mid = r.y + (r.height - h) / 2;
        for (x, y) in [
            (r.x, r.y - h),
            (r.x + r.width - w, r.y - h),
            (r.x - w, mid),
            (r.x + r.width, mid),
            (r.x, r.y + r.height),
            (r.x + r.width - w, r.y + r.height),
            // On the control itself: hides it, not its neighbours.
            (r.x + r.width - w, r.y),
            (r.x, r.y),
        ] {
            push(x, y, w, h, scale, false);
        }
    }
    (spots, count)
}

/// Scores `cand` for box `i`, returning `None` if it falls outside `bounds` or
/// cannot beat `best_cost`.
fn score_candidate(
    cand: Candidate,
    order: usize,
    i: usize,
    boxes: &[Rect],
    placed: &[(Rect, i32)],
    bounds: Rect,
    best_cost: i64,
) -> Option<i64> {
    let spot = cand.rect;
    let inside = spot.x >= bounds.x
        && spot.y >= bounds.y
        && spot.x + spot.width <= bounds.x + bounds.width
        && spot.y + spot.height <= bounds.y + bounds.height;
    if !inside {
        return None;
    }
    let r = boxes[i];
    let size = (spot.width as i64 * spot.height as i64).max(1);
    let bounds_area = rect_area(Some(bounds)).max(1);
    let (_, ref_h) = label_size(i + 1, 2);
    let mut cost = if cand.scale == 2 { 5i64 } else { 0 };
    for &(p, _) in placed {
        if p.intersect(spot).is_some() {
            cost += 100_000;
            if cost * 100 >= best_cost {
                return None;
            }
        }
    }
    let own = rect_area(r.intersect(spot));
    if own > 0 && !cand.trailing {
        // Scale-independent classification so scale=3 never gets a discount
        // over scale=2: tiny expanders prefer covering themselves over
        // covering adjacent row text, while compact controls prefer scale=2.
        let tiny_control = r.width <= ref_h * 2 && r.height <= ref_h * 2;
        cost += if tiny_control { 35 } else { 65 };
        if cand.scale == 3 && r.width < spot.width * 3 {
            cost += 12;
        }
    }
    for (j, b) in boxes.iter().enumerate() {
        if j == i || b.intersect(spot).is_none() {
            continue;
        }
        if loosely_contains(b, &r) {
            let outside = rect_area(b.intersect(spot)) - own;
            if outside * 10 > size * 3 {
                let spacious =
                    b.height >= r.height * 2 + spot.height && b.width >= r.width + spot.width * 2;
                if spacious {
                    cost += 12;
                } else if spot.x >= r.x + r.width {
                    cost += 120;
                } else {
                    cost += 60;
                }
            }
        } else if rect_area(Some(*b)) * 10 >= bounds_area
            && b.width >= spot.width * 3
            && b.height >= spot.height * 3
        {
            // Large background panes (main canvas or full-height sidebar, >= 10%
            // of window area) have ample margin beside toolbar/status controls.
            cost += 20;
        } else {
            cost += 100;
        }
        if cost * 100 >= best_cost {
            return None;
        }
    }
    let total = cost * 100 + order as i64;
    (total < best_cost).then_some(total)
}

/// Where each box's number goes, and its scale: never covering another number
/// if avoidable, preferring clean whitespace outside compact controls, keeping
/// row-child marks off row text, and using the trailing end of wide rows.
fn place_labels(boxes: &[Rect], bounds: Rect) -> Vec<(Rect, i32)> {
    let mut placed: Vec<(Rect, i32)> = Vec::with_capacity(boxes.len());
    for (i, &r) in boxes.iter().enumerate() {
        let number = i + 1;
        let (spots, count) = candidate_spots(r, bounds, number);
        let mut best_cost = i64::MAX;
        let mut best: Option<(Rect, i32)> = None;
        for (order, &cand) in spots[..count].iter().enumerate() {
            if let Some(total) = score_candidate(cand, order, i, boxes, &placed, bounds, best_cost)
            {
                best_cost = total;
                best = Some((cand.rect, cand.scale));
                if total < 100 {
                    break;
                }
            }
        }
        placed.push(best.unwrap_or_else(|| {
            let (w, h) = label_size(number, 2);
            (Rect::new(r.x.max(bounds.x), r.y.max(bounds.y), w, h), 2)
        }));
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crowded_labels_do_not_cover_each_other() {
        // Twelve small boxes side by side: no number may cover another.
        let boxes: Vec<Rect> = (0..12)
            .map(|i| Rect::new(10 + i * 14, 40, 12, 12))
            .collect();
        let spots = place_labels(&boxes, Rect::new(0, 0, 220, 100));
        for (i, (a, _)) in spots.iter().enumerate() {
            for (b, _) in &spots[i + 1..] {
                assert!(a.intersect(*b).is_none(), "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn stacked_rows_get_their_numbers_at_the_right_end() {
        // Tree rows touching each other: numbers must not cover a row's start.
        // The tree first, then its rows.
        let mut boxes = vec![Rect::new(0, 0, 240, 200)];
        boxes.extend((0..6).map(|i| Rect::new(20, 30 + i * 20, 200, 20)));
        let spots = place_labels(&boxes, Rect::new(0, 0, 400, 300));
        for (i, (spot, _)) in spots.iter().enumerate().skip(2) {
            assert!(spot.x > boxes[i].x + 100, "row {i}: {spot:?}");
        }
        for (i, (a, _)) in spots.iter().enumerate() {
            for (b, _) in &spots[i + 1..] {
                assert!(a.intersect(*b).is_none(), "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn small_controls_in_a_row_keep_their_number_off_the_row_text() {
        // A tree: a row containing an expander at its start, rows above
        // and below. The expander's number must stay off the row's text.
        let tree = Rect::new(40, 0, 300, 200);
        let above = Rect::new(42, 40, 290, 22);
        let row = Rect::new(42, 62, 290, 22);
        let below = Rect::new(42, 84, 290, 22);
        let expander = Rect::new(44, 64, 16, 18);
        let text_start = Rect::new(62, 64, 60, 18);
        let boxes = vec![tree, above, row, below, expander];
        let spots = place_labels(&boxes, Rect::new(0, 0, 400, 300));
        let (spot, _) = spots[4];
        assert!(
            spot.intersect(text_start).is_none(),
            "{spot:?} covers the row text"
        );
        for (i, (a, _)) in spots.iter().enumerate() {
            for (b, _) in &spots[i + 1..] {
                assert!(a.intersect(*b).is_none(), "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn labels_draw_inside_the_frame_without_panicking() {
        let mut frame = Frame::new(40, 30);
        label_at(&mut frame, 30, 25, 1234, (255, 0, 0), 3);
        outline(&mut frame, Rect::new(-5, -5, 100, 100), (0, 255, 0));
        // Red background at the label's corner.
        assert_eq!(
            &frame.pixels[(25 * 40 + 30) * 4..(25 * 40 + 30) * 4 + 4],
            &[0, 0, 255, 255]
        );
    }

    #[test]
    fn interactive_uses_locale_independent_type_id_and_choose_deduplicates() {
        let make = |rect: Rect, localized: &str, type_id: i32| Node {
            name: "OK".into(),
            control_type: localized.into(),
            automation_id: String::new(),
            class_name: String::new(),
            rect,
            center: (rect.x + rect.width / 2, rect.y + rect.height / 2),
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
        };
        // Non-English localized control type still matches by type_id.
        let a = make(
            Rect::new(10, 10, 40, 20),
            "bouton",
            UIA_ButtonControlTypeId.0,
        );
        let dup = make(
            Rect::new(10, 10, 40, 20),
            "bouton",
            UIA_ButtonControlTypeId.0,
        );
        let text = make(Rect::new(60, 10, 40, 20), "texte", UIA_TextControlTypeId.0);
        assert!(interactive(&a));
        assert!(!interactive(&text));
        let picked = choose(&[a, dup, text], Rect::new(0, 0, 200, 200));
        assert_eq!(picked.len(), 1);
    }

    #[test]
    fn button_inside_card_places_label_outside_the_button() {
        let pane = Rect::new(0, 0, 600, 400);
        let card = Rect::new(40, 40, 270, 220);
        // Medium-wide button like "Add a workspace" inside a 270px card.
        let button = Rect::new(100, 210, 150, 32);
        let spots = place_labels(&[pane, card, button], pane);
        let (btn_spot, _) = spots[2];
        assert!(
            btn_spot.intersect(button).is_none(),
            "button label {btn_spot:?} should sit in card whitespace, not cover {button:?}"
        );
    }

    #[test]
    fn status_bar_item_places_label_above_into_large_pane() {
        let bounds = Rect::new(0, 0, 1200, 830);
        // Full-height narrow sidebar (~25% width, 85% height = ~21% area)
        // plus main pane above tightly packed status-bar items.
        let sidebar = Rect::new(35, 60, 300, 740);
        let main_pane = Rect::new(335, 60, 865, 740);
        let before_left = Rect::new(175, 804, 63, 22);
        let left_status = Rect::new(240, 804, 65, 22);
        let after_left = Rect::new(307, 804, 60, 22);
        let before_right = Rect::new(945, 804, 63, 22);
        let right_status = Rect::new(1010, 804, 150, 22);
        let after_right = Rect::new(1162, 804, 34, 22);
        let boxes = [
            sidebar,
            main_pane,
            before_left,
            left_status,
            after_left,
            before_right,
            right_status,
            after_right,
        ];
        let spots = place_labels(&boxes, bounds);
        assert!(
            spots[3].0.intersect(left_status).is_none() && spots[3].0.y < left_status.y,
            "left status label {:?} should sit above sidebar edge, not cover {left_status:?}",
            spots[3].0
        );
        assert!(
            spots[6].0.intersect(right_status).is_none() && spots[6].0.y < right_status.y,
            "right status label {:?} should sit above status bar, not cover {right_status:?}",
            spots[6].0
        );
    }

    #[test]
    fn wide_header_uses_secondary_trailing_slot_when_right_end_is_taken() {
        let bounds = Rect::new(0, 0, 400, 200);
        // Right-end box occupies the far right of the "Name" header row.
        let right_child = Rect::new(200, 100, 20, 22);
        let name_header = Rect::new(20, 100, 210, 22);
        let spots = place_labels(&[right_child, name_header], bounds);
        let (header_spot, _) = spots[1];
        // Must sit to the right of the "Name" text (x >= 90), not at x=20.
        assert!(
            header_spot.x >= 90,
            "header label {header_spot:?} should leave 'Name' visible"
        );
        assert!(spots[0].0.intersect(header_spot).is_none());
    }

    #[test]
    fn store_and_resolve_enforces_marks_id_and_bounds() {
        let node = Node {
            name: "Save".into(),
            control_type: "button".into(),
            automation_id: "SaveBtn".into(),
            class_name: String::new(),
            rect: Rect::new(10, 10, 80, 24),
            center: (50, 22),
            enabled: true,
            focused: false,
            offscreen: false,
            selected: None,
            toggle_state: None,
            expand_state: None,
            value: None,
            read_only: None,
            password: false,
            patterns: vec!["invoke"],
            default_action: None,
            window: 0x42,
            path: String::new(),
            depth: 1,
            type_id: UIA_ButtonControlTypeId.0,
        };
        let id = store(0x42, vec![node]);
        assert_eq!(last_hwnd().unwrap(), 0x42);
        assert_eq!(resolve(1, Some(id)).unwrap().name, "Save");
        assert!(resolve(1, Some(id + 1)).is_err());
        assert!(resolve(0, Some(id)).is_err());
        assert!(resolve(2, Some(id)).is_err());
    }

    #[test]
    fn placement_scales_cleanly_at_hidpi() {
        // 200% DPI version of card + button + status bar: aspect-ratio and
        // proportion-based rules must still keep labels off buttons/status.
        let bounds = Rect::new(0, 0, 1600, 1000);
        let main_pane = Rect::new(0, 0, 1600, 940);
        let card = Rect::new(80, 80, 540, 440);
        let button = Rect::new(200, 420, 300, 64);
        let status = Rect::new(1240, 948, 300, 44);
        let spots = place_labels(&[main_pane, card, button, status], bounds);
        assert!(spots[2].0.intersect(button).is_none());
        assert!(spots[3].0.intersect(status).is_none());
    }
}
