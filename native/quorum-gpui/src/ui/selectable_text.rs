use gpui::{
    AnyElement, Bounds, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, SharedString, TextLayout, canvas, div, fill, point, prelude::*, px, size,
};
use std::cell::RefCell;

#[derive(Clone, Debug)]
struct ActiveSelection {
    id: String,
    text: String,
    anchor: usize,
    cursor: usize,
    dragging: bool,
}

impl ActiveSelection {
    fn range(&self) -> (usize, usize) {
        if self.anchor <= self.cursor {
            (self.anchor, self.cursor)
        } else {
            (self.cursor, self.anchor)
        }
    }
}

thread_local! {
    static ACTIVE_SELECTION: RefCell<Option<ActiveSelection>> = const { RefCell::new(None) };
}

pub fn active_selected_text() -> Option<String> {
    ACTIVE_SELECTION.with(|cell| {
        let sel = cell.borrow();
        let active = sel.as_ref()?;
        let (lo, hi) = active.range();
        let lo = clamp_char_boundary(&active.text, lo);
        let hi = clamp_char_boundary(&active.text, hi);
        if lo >= hi {
            return None;
        }
        Some(active.text[lo..hi].to_owned())
    })
}

pub fn clear_selection() -> bool {
    ACTIVE_SELECTION.with(|cell| cell.borrow_mut().take().is_some())
}

fn selection_range_for(id: &str) -> Option<(usize, usize)> {
    ACTIVE_SELECTION.with(|cell| {
        let sel = cell.borrow();
        let active = sel.as_ref()?;
        if active.id != id {
            return None;
        }
        let (lo, hi) = active.range();
        (lo < hi).then_some((lo, hi))
    })
}

fn is_dragging_id(id: &str) -> bool {
    ACTIVE_SELECTION.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|s| s.id == id && s.dragging)
    })
}

pub fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut clamped = idx.min(s.len());
    while clamped > 0 && !s.is_char_boundary(clamped) {
        clamped -= 1;
    }
    clamped
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let idx = clamp_char_boundary(s, idx);
    if idx >= s.len() {
        return s.len();
    }
    s[idx..]
        .chars()
        .next()
        .map_or(s.len(), |ch| idx + ch.len_utf8())
}

pub fn word_bounds_at(s: &str, idx: usize) -> (usize, usize) {
    if s.is_empty() {
        return (0, 0);
    }
    let idx = clamp_char_boundary(s, idx);
    let probe = if idx < s.len() {
        idx
    } else {
        s.char_indices().last().map_or(0, |(i, _)| i)
    };
    let Some(ch) = s[probe..].chars().next() else {
        return (0, 0);
    };
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let target_word = is_word(ch);

    let mut start = probe;
    for (i, c) in s[..probe].char_indices().rev() {
        if is_word(c) == target_word && (target_word || c.is_whitespace() == ch.is_whitespace()) {
            start = i;
        } else {
            break;
        }
    }

    let mut end = probe + ch.len_utf8();
    for (rel, c) in s[end..].char_indices() {
        if is_word(c) == target_word && (target_word || c.is_whitespace() == ch.is_whitespace()) {
            end = probe + ch.len_utf8() + rel + c.len_utf8();
        } else {
            break;
        }
    }
    (start, end)
}

fn index_from_position(layout: &TextLayout, text: &str, pos: Point<Pixels>) -> usize {
    let raw = match layout.index_for_position(pos) {
        Ok(ix) | Err(ix) => ix,
    };
    clamp_char_boundary(text, raw)
}

/// Wraps a `StyledText` (or `InteractiveText` built from it) with native click-drag,
/// double-click word, and triple-click block text selection.
pub fn wrap_selectable_text(
    id: impl Into<SharedString>,
    text: SharedString,
    layout: TextLayout,
    content: AnyElement,
    selection_color: Hsla,
) -> AnyElement {
    let id: SharedString = id.into();
    let id_down = id.clone();
    let id_move = id.clone();
    let id_up = id.clone();
    let id_paint = id.clone();

    let text_down = text.clone();
    let text_move = text.clone();
    let text_paint = text;

    let layout_down = layout.clone();
    let layout_move = layout.clone();
    let layout_paint = layout;

    div()
        .relative()
        .w_full()
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            move |ev: &MouseDownEvent, window, _cx| {
                let src = text_down.as_ref();
                let ix = index_from_position(&layout_down, src, ev.position);
                ACTIVE_SELECTION.with(|cell| {
                    let mut slot = cell.borrow_mut();
                    if ev.click_count >= 3 {
                        *slot = Some(ActiveSelection {
                            id: id_down.to_string(),
                            text: src.to_owned(),
                            anchor: 0,
                            cursor: src.len(),
                            dragging: false,
                        });
                    } else if ev.click_count == 2 {
                        let (start, end) = word_bounds_at(src, ix);
                        *slot = Some(ActiveSelection {
                            id: id_down.to_string(),
                            text: src.to_owned(),
                            anchor: start,
                            cursor: end,
                            dragging: false,
                        });
                    } else {
                        *slot = Some(ActiveSelection {
                            id: id_down.to_string(),
                            text: src.to_owned(),
                            anchor: ix,
                            cursor: ix,
                            dragging: true,
                        });
                    }
                });
                window.refresh();
            },
        )
        .on_mouse_move(move |ev: &MouseMoveEvent, window, _cx| {
            if !is_dragging_id(id_move.as_ref()) {
                return;
            }
            if ev.pressed_button != Some(MouseButton::Left) {
                ACTIVE_SELECTION.with(|cell| {
                    let mut slot = cell.borrow_mut();
                    if let Some(ref mut active) = *slot
                        && active.id == id_move.as_ref()
                    {
                        active.dragging = false;
                        if active.anchor == active.cursor {
                            *slot = None;
                        }
                    }
                });
                return;
            }
            let src = text_move.as_ref();
            let ix = index_from_position(&layout_move, src, ev.position);
            let changed = ACTIVE_SELECTION.with(|cell| {
                if let Some(ref mut active) = *cell.borrow_mut()
                    && active.id == id_move.as_ref()
                    && active.cursor != ix
                {
                    active.cursor = ix;
                    return true;
                }
                false
            });
            if changed {
                window.refresh();
            }
        })
        .on_mouse_up(MouseButton::Left, move |_ev: &MouseUpEvent, window, _cx| {
            let changed = ACTIVE_SELECTION.with(|cell| {
                let mut slot = cell.borrow_mut();
                if let Some(ref mut active) = *slot
                    && active.id == id_up.as_ref()
                {
                    active.dragging = false;
                    if active.anchor == active.cursor {
                        *slot = None;
                    }
                    return true;
                }
                false
            });
            if changed {
                window.refresh();
            }
        })
        .child(
            div().absolute().inset_0().child(
                canvas(
                    move |_bounds, _window, _cx| {},
                    move |bounds, (), window, _cx| {
                        let Some((lo, hi)) = selection_range_for(id_paint.as_ref()) else {
                            return;
                        };
                        paint_selection_rects(
                            &layout_paint,
                            text_paint.as_ref(),
                            bounds,
                            lo,
                            hi,
                            selection_color,
                            window,
                        );
                    },
                )
                .size_full(),
            ),
        )
        .child(content)
        .into_any_element()
}

fn paint_selection_rects(
    layout: &TextLayout,
    text: &str,
    bounds: Bounds<Pixels>,
    lo: usize,
    hi: usize,
    color: Hsla,
    window: &mut gpui::Window,
) {
    let lo = clamp_char_boundary(text, lo);
    let hi = clamp_char_boundary(text, hi);
    if lo >= hi {
        return;
    }
    let line_h = layout.line_height().max(px(14.0));
    let tol = line_h * 0.45;
    let mut seg_start = lo;

    let mut guard = 0usize;
    while seg_start < hi && guard < 256 {
        guard += 1;
        let Some(p_start) = layout.position_for_index(seg_start) else {
            break;
        };
        let row_y = p_start.y;
        let Some(p_hi) = layout.position_for_index(hi) else {
            break;
        };

        if (p_hi.y - row_y).abs() <= tol {
            let x0 = p_start.x.max(bounds.left());
            let x1 = p_hi.x.max(x0 + px(2.0));
            window.paint_quad(fill(
                Bounds::new(point(x0, row_y), size(x1 - x0, line_h)),
                color,
            ));
            break;
        }

        // Binary search for the last character boundary still on `row_y`.
        let mut left = seg_start;
        let mut right = hi;
        while left < right {
            let mid = clamp_char_boundary(text, left + (right - left) / 2);
            let next = next_char_boundary(text, mid);
            if next <= left || next > right {
                break;
            }
            if let Some(p_mid) = layout.position_for_index(next)
                && (p_mid.y - row_y).abs() <= tol
            {
                left = next;
            } else {
                right = mid;
            }
        }

        let x0 = p_start.x.max(bounds.left());
        let x1 = bounds.right().max(x0 + px(4.0));
        window.paint_quad(fill(
            Bounds::new(point(x0, row_y), size(x1 - x0, line_h)),
            color,
        ));

        let next_row_start = next_char_boundary(text, left);
        if next_row_start <= seg_start {
            break;
        }
        seg_start = next_row_start;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_char_boundary_handles_multibyte() {
        let s = "Größe 🚀 Test";
        assert_eq!(clamp_char_boundary(s, 0), 0);
        assert_eq!(clamp_char_boundary(s, 3), 2); // 'ö' starts at 2, len 2
        assert_eq!(clamp_char_boundary(s, 100), s.len());
    }

    #[test]
    fn word_bounds_selects_word_and_punctuation() {
        let s = "Hallo Welt, Rust_2026!";
        let (a, b) = word_bounds_at(s, 1);
        assert_eq!(&s[a..b], "Hallo");
        let (c, d) = word_bounds_at(s, 14);
        assert_eq!(&s[c..d], "Rust_2026");
    }
}
