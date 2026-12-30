use crate::theme::{Theme, em, with_alpha};
use crate::ui::motion::blinking_caret;
use gpui::{
    Animation, AnimationExt, App, Bounds, ClipboardEntry, ClipboardItem, Context, FocusHandle,
    Focusable, HighlightStyle, Image, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Rems, ScrollHandle, SharedString, StyledText, TextLayout, Window, canvas, div,
    fill, point, prelude::*, px, size,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

const MAX_UNDO_HISTORY: usize = 64;

type InputCallback = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type KeyInterceptCallback = Rc<dyn Fn(&KeyDownEvent, &str, usize, &mut Window, &mut App) -> bool>;
type ImagePasteCallback = Rc<dyn Fn(&Image, &mut Window, &mut App)>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct EditSnapshot {
    value: String,
    cursor: usize,
    selection_anchor: Option<usize>,
}

pub struct TextInput {
    focus: FocusHandle,
    value: String,
    cursor: usize,
    selection_anchor: Option<usize>,
    dragging: bool,
    undo_stack: Vec<EditSnapshot>,
    redo_stack: Vec<EditSnapshot>,
    caret_epoch: u64,
    scroll_handle: ScrollHandle,
    layout_cell: Rc<RefCell<Option<(TextLayout, usize)>>>,
    placeholder: SharedString,
    multiline: bool,
    password: bool,
    borderless: bool,
    font_size: Rems,
    min_height: Rems,
    max_height: Option<Rems>,
    on_submit: Option<InputCallback>,
    on_change: Option<InputCallback>,
    on_key_intercept: Option<KeyInterceptCallback>,
    on_paste_image: Option<ImagePasteCallback>,
    theme: Theme,
}

impl TextInput {
    pub fn new(cx: &mut Context<Self>, theme: Theme, placeholder: impl Into<SharedString>) -> Self {
        Self {
            focus: cx.focus_handle(),
            value: String::new(),
            cursor: 0,
            selection_anchor: None,
            dragging: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            caret_epoch: 0,
            scroll_handle: ScrollHandle::new(),
            layout_cell: Rc::new(RefCell::new(None)),
            placeholder: placeholder.into(),
            multiline: false,
            password: false,
            borderless: false,
            font_size: em(13.0),
            min_height: em(32.0),
            max_height: None,
            on_submit: None,
            on_change: None,
            on_key_intercept: None,
            on_paste_image: None,
            theme,
        }
    }

    pub fn multiline(mut self, multiline: bool) -> Self {
        self.multiline = multiline;
        if multiline {
            self.min_height = em(44.0);
            self.max_height = Some(em(210.0));
        }
        self
    }

    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    pub fn borderless(mut self, borderless: bool) -> Self {
        self.borderless = borderless;
        self
    }

    pub fn font_size(mut self, size: Rems) -> Self {
        self.font_size = size;
        self
    }

    pub fn min_height(mut self, height: Rems) -> Self {
        self.min_height = height;
        self
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    pub fn on_submit(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_submit = Some(Rc::new(handler));
        self
    }

    pub fn on_change(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    pub fn on_key_intercept(
        mut self,
        handler: impl Fn(&KeyDownEvent, &str, usize, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.on_key_intercept = Some(Rc::new(handler));
        self
    }

    pub fn on_paste_image(
        mut self,
        handler: impl Fn(&Image, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_paste_image = Some(Rc::new(handler));
        self
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    pub fn set_font_size(&mut self, size: Rems) {
        self.font_size = size;
    }

    pub fn set_password(&mut self, mask: bool) {
        self.password = mask;
    }

    pub fn text(&self) -> &str {
        &self.value
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.value = text.into();
        self.cursor = self.value.len();
        self.selection_anchor = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.caret_epoch = self.caret_epoch.wrapping_add(1);
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection_anchor = Some(0);
        self.cursor = self.value.len();
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.value.clear();
        self.cursor = 0;
        self.selection_anchor = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.caret_epoch = self.caret_epoch.wrapping_add(1);
        cx.notify();
    }

    fn snapshot(&self) -> EditSnapshot {
        EditSnapshot {
            value: self.value.clone(),
            cursor: self.cursor,
            selection_anchor: self.selection_anchor,
        }
    }

    fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self
            .undo_stack
            .last()
            .is_some_and(|last| last.value == snap.value)
        {
            return;
        }
        if self.undo_stack.len() >= MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.snapshot());
        self.value = prev.value;
        self.cursor = prev.cursor.min(self.value.len());
        self.selection_anchor = prev.selection_anchor.map(|a| a.min(self.value.len()));
        true
    }

    fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.snapshot());
        self.value = next.value;
        self.cursor = next.cursor.min(self.value.len());
        self.selection_anchor = next.selection_anchor.map(|a| a.min(self.value.len()));
        true
    }

    fn selected_range(&self) -> Option<(usize, usize)> {
        let anchor = self.selection_anchor?;
        if anchor == self.cursor {
            return None;
        }
        if anchor < self.cursor {
            return Some((anchor, self.cursor));
        }
        Some((self.cursor, anchor))
    }

    fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selected_range() else {
            return false;
        };
        self.value.replace_range(start..end, "");
        self.cursor = start;
        self.selection_anchor = None;
        true
    }

    pub fn insert_str(&mut self, text: &str) {
        self.push_undo();
        self.delete_selection();
        if !text.contains(['\r', '\n']) {
            self.value.insert_str(self.cursor, text);
            self.cursor += text.len();
            return;
        }
        let filtered: String = if self.multiline {
            text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            text.replace(['\r', '\n'], " ")
        };
        self.value.insert_str(self.cursor, &filtered);
        self.cursor += filtered.len();
    }

    fn move_cursor(&mut self, next: usize, extend: bool) -> bool {
        let clamped = next.min(self.value.len());
        let prev_cursor = self.cursor;
        let prev_anchor = self.selection_anchor;
        if extend {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.cursor);
            }
        } else {
            self.selection_anchor = None;
        }
        self.cursor = clamped;
        self.cursor != prev_cursor || self.selection_anchor != prev_anchor
    }

    fn prev_char_boundary(&self, idx: usize) -> usize {
        if idx == 0 {
            return 0;
        }
        self.value[..idx]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn next_char_boundary(&self, idx: usize) -> usize {
        if idx >= self.value.len() {
            return self.value.len();
        }
        self.value[idx..]
            .chars()
            .next()
            .map_or(self.value.len(), |c| idx + c.len_utf8())
    }

    fn prev_word_boundary(&self, idx: usize) -> usize {
        prev_word_boundary_in(&self.value, idx)
    }

    fn next_word_boundary(&self, idx: usize) -> usize {
        next_word_boundary_in(&self.value, idx)
    }

    fn line_start(&self, idx: usize) -> usize {
        let clamped = idx.min(self.value.len());
        self.value[..clamped].rfind('\n').map_or(0, |pos| pos + 1)
    }

    fn line_end(&self, idx: usize) -> usize {
        let clamped = idx.min(self.value.len());
        self.value[clamped..]
            .find('\n')
            .map_or(self.value.len(), |rel| clamped + rel)
    }

    fn move_vertical(&mut self, delta: isize, extend: bool) -> bool {
        if !self.multiline {
            let target = if delta < 0 { 0 } else { self.value.len() };
            return self.move_cursor(target, extend);
        }
        let cur_start = self.line_start(self.cursor);
        let col_chars = self.value[cur_start..self.cursor].chars().count();
        if delta < 0 {
            if cur_start == 0 {
                return self.move_cursor(0, extend);
            }
            let prev_end = cur_start - 1;
            let prev_start = self.line_start(prev_end);
            let target =
                byte_offset_for_col(&self.value[prev_start..prev_end], col_chars) + prev_start;
            return self.move_cursor(target, extend);
        }
        let cur_end = self.line_end(self.cursor);
        if cur_end >= self.value.len() {
            return self.move_cursor(self.value.len(), extend);
        }
        let next_start = cur_end + 1;
        let next_end = self.line_end(next_start);
        let target = byte_offset_for_col(&self.value[next_start..next_end], col_chars) + next_start;
        self.move_cursor(target, extend)
    }

    fn value_index_from_position(&self, position: gpui::Point<gpui::Pixels>) -> usize {
        let guard = self.layout_cell.borrow();
        let Some((layout, display_len)) = guard.as_ref() else {
            return self.value.len();
        };
        let raw_idx = match layout.index_for_position(position) {
            Ok(i) | Err(i) => i,
        };
        let clamped_display = raw_idx.min(*display_len);
        if !self.password {
            return clamped_display.min(self.value.len());
        }
        let bullet_len = '•'.len_utf8();
        let char_idx = clamped_display / bullet_len;
        self.value
            .char_indices()
            .nth(char_idx)
            .map_or(self.value.len(), |(i, _)| i)
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        if self.value.is_empty() {
            self.cursor = 0;
            self.selection_anchor = None;
            self.dragging = false;
            cx.notify();
            return;
        }
        crate::ui::selectable_text::clear_selection();
        let idx = self.value_index_from_position(event.position);
        if event.click_count >= 3 {
            if self.multiline {
                self.selection_anchor = Some(self.line_start(idx));
                self.cursor = self.line_end(idx);
            } else {
                self.selection_anchor = Some(0);
                self.cursor = self.value.len();
            }
            self.dragging = false;
            cx.notify();
            return;
        }
        if event.click_count == 2 {
            let (start, end) = word_range_at(&self.value, idx);
            self.selection_anchor = Some(start);
            self.cursor = end;
            self.dragging = false;
            cx.notify();
            return;
        }
        if event.modifiers.shift {
            self.move_cursor(idx, true);
        } else {
            self.cursor = idx;
            self.selection_anchor = Some(idx);
            self.dragging = true;
        }
        self.caret_epoch = self.caret_epoch.wrapping_add(1);
        cx.notify();
    }

    fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.dragging = false;
            return;
        }
        let idx = self.value_index_from_position(event.position);
        if idx == self.cursor {
            return;
        }
        self.cursor = idx;
        cx.notify();
    }

    fn handle_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.dragging = false;
        if self.selection_anchor == Some(self.cursor) {
            self.selection_anchor = None;
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(intercept) = self.on_key_intercept.clone() {
            let consumed = intercept(event, &self.value, self.cursor, window, cx);
            if consumed {
                cx.stop_propagation();
                return;
            }
        }

        let key_lower = event.keystroke.key.to_ascii_lowercase();
        let key = key_lower.as_str();
        let mods = event.keystroke.modifiers;
        let primary = mods.control || mods.platform;

        if primary {
            self.handle_primary_shortcut(key, mods.shift, window, cx);
            return;
        }

        let mut changed = false;
        let mut moved = false;

        match key {
            "enter" => {
                if self.multiline && mods.shift {
                    self.insert_str("\n");
                    changed = true;
                } else {
                    if let Some(cb) = self.on_submit.clone() {
                        let snapshot = self.value.clone();
                        // Defer callback until TextInput's mutable borrow is released.
                        window.defer(cx, move |window, cx| cb(&snapshot, window, cx));
                    }
                    return;
                }
            }
            "backspace" => {
                if self.selected_range().is_some() {
                    self.push_undo();
                    self.delete_selection();
                    changed = true;
                } else if self.cursor > 0 {
                    self.push_undo();
                    let prev = self.prev_char_boundary(self.cursor);
                    self.value.replace_range(prev..self.cursor, "");
                    self.cursor = prev;
                    changed = true;
                }
            }
            "delete" => {
                if self.selected_range().is_some() {
                    self.push_undo();
                    self.delete_selection();
                    changed = true;
                } else if self.cursor < self.value.len() {
                    self.push_undo();
                    let next = self.next_char_boundary(self.cursor);
                    self.value.replace_range(self.cursor..next, "");
                    changed = true;
                }
            }
            "left" => {
                if !mods.shift
                    && let Some((start, _)) = self.selected_range()
                {
                    moved = self.move_cursor(start, false);
                } else {
                    let target = self.prev_char_boundary(self.cursor);
                    moved = self.move_cursor(target, mods.shift);
                }
            }
            "right" => {
                if !mods.shift
                    && let Some((_, end)) = self.selected_range()
                {
                    moved = self.move_cursor(end, false);
                } else {
                    let target = self.next_char_boundary(self.cursor);
                    moved = self.move_cursor(target, mods.shift);
                }
            }
            "up" => {
                moved = self.move_vertical(-1, mods.shift);
            }
            "down" => {
                moved = self.move_vertical(1, mods.shift);
            }
            "home" => {
                let target = if self.multiline {
                    self.line_start(self.cursor)
                } else {
                    0
                };
                moved = self.move_cursor(target, mods.shift);
            }
            "end" => {
                let target = if self.multiline {
                    self.line_end(self.cursor)
                } else {
                    self.value.len()
                };
                moved = self.move_cursor(target, mods.shift);
            }
            "escape" => {
                if self.selection_anchor.take().is_some() {
                    moved = true;
                }
            }
            "tab" => {
                if self.multiline {
                    self.insert_str("  ");
                    changed = true;
                }
            }
            _ => {
                let inserted = extract_printable_text(event, key);
                if let Some(ch) = inserted {
                    self.insert_str(&ch);
                    changed = true;
                }
            }
        }

        if changed {
            self.caret_epoch = self.caret_epoch.wrapping_add(1);
            self.emit_change(window, cx);
            cx.notify();
            return;
        }
        if moved {
            self.caret_epoch = self.caret_epoch.wrapping_add(1);
            cx.notify();
        }
    }

    fn handle_primary_shortcut(
        &mut self,
        key: &str,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            "a" => {
                self.selection_anchor = Some(0);
                self.cursor = self.value.len();
                cx.notify();
            }
            "c" => {
                if let Some((start, end)) = self.selected_range()
                    && !self.password
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.value[start..end].to_owned(),
                    ));
                }
            }
            "x" => {
                if let Some((start, end)) = self.selected_range() {
                    if !self.password {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            self.value[start..end].to_owned(),
                        ));
                    }
                    self.push_undo();
                    self.delete_selection();
                    self.caret_epoch = self.caret_epoch.wrapping_add(1);
                    self.emit_change(window, cx);
                    cx.notify();
                }
            }
            "v" => {
                let Some(item) = cx.read_from_clipboard() else {
                    return;
                };
                if let Some(text) = item.text()
                    && !text.is_empty()
                {
                    self.insert_str(&text);
                    self.caret_epoch = self.caret_epoch.wrapping_add(1);
                    self.emit_change(window, cx);
                    cx.notify();
                    return;
                }
                if let Some(cb) = self.on_paste_image.clone()
                    && let Some(image) = item.entries().iter().find_map(|entry| match entry {
                        ClipboardEntry::Image(img) => Some(img.clone()),
                        _ => None,
                    })
                {
                    window.defer(cx, move |window, cx| cb(&image, window, cx));
                }
            }
            "z" => {
                let changed = if shift { self.redo() } else { self.undo() };
                if changed {
                    self.caret_epoch = self.caret_epoch.wrapping_add(1);
                    self.emit_change(window, cx);
                    cx.notify();
                }
            }
            "y" => {
                if self.redo() {
                    self.caret_epoch = self.caret_epoch.wrapping_add(1);
                    self.emit_change(window, cx);
                    cx.notify();
                }
            }
            "backspace" => {
                if self.selected_range().is_some() {
                    self.push_undo();
                    self.delete_selection();
                } else if self.cursor > 0 {
                    self.push_undo();
                    let start = self.prev_word_boundary(self.cursor);
                    self.value.replace_range(start..self.cursor, "");
                    self.cursor = start;
                } else {
                    return;
                }
                self.caret_epoch = self.caret_epoch.wrapping_add(1);
                self.emit_change(window, cx);
                cx.notify();
            }
            "delete" => {
                if self.selected_range().is_some() {
                    self.push_undo();
                    self.delete_selection();
                } else if self.cursor < self.value.len() {
                    self.push_undo();
                    let end = self.next_word_boundary(self.cursor);
                    self.value.replace_range(self.cursor..end, "");
                } else {
                    return;
                }
                self.caret_epoch = self.caret_epoch.wrapping_add(1);
                self.emit_change(window, cx);
                cx.notify();
            }
            "left" => {
                let target = self.prev_word_boundary(self.cursor);
                if self.move_cursor(target, shift) {
                    self.caret_epoch = self.caret_epoch.wrapping_add(1);
                    cx.notify();
                }
            }
            "right" => {
                let target = self.next_word_boundary(self.cursor);
                if self.move_cursor(target, shift) {
                    self.caret_epoch = self.caret_epoch.wrapping_add(1);
                    cx.notify();
                }
            }
            "home" => {
                if self.move_cursor(0, shift) {
                    self.caret_epoch = self.caret_epoch.wrapping_add(1);
                    cx.notify();
                }
            }
            "end" if self.move_cursor(self.value.len(), shift) => {
                self.caret_epoch = self.caret_epoch.wrapping_add(1);
                cx.notify();
            }
            _ => {}
        }
    }

    fn emit_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cb) = self.on_change.clone() {
            let snapshot = self.value.clone();
            window.defer(cx, move |window, cx| cb(&snapshot, window, cx));
        }
    }

    fn display_text_and_offsets(&self) -> (String, usize, usize, Option<(usize, usize)>) {
        if !self.password {
            let len = self.value.len();
            let cursor = self.cursor.min(len);
            let sel = self.selected_range().map(|(s, e)| (s.min(len), e.min(len)));
            let mut display = self.value.clone();
            if display.ends_with('\n') {
                display.push(' ');
            }
            return (display, len, cursor, sel);
        }

        let bullet_len = '•'.len_utf8();
        let total_chars = self.value.chars().count();
        let display = "•".repeat(total_chars);
        let len = display.len();
        let cursor_chars = self.value[..self.cursor.min(self.value.len())]
            .chars()
            .count();
        let cursor = (cursor_chars * bullet_len).min(len);
        let sel = self.selected_range().map(|(start, end)| {
            let s = self.value[..start.min(self.value.len())].chars().count() * bullet_len;
            let e = self.value[..end.min(self.value.len())].chars().count() * bullet_len;
            (s.min(len), e.min(len))
        });
        (display, len, cursor, sel)
    }
}

fn extract_printable_text(event: &KeyDownEvent, key_lower: &str) -> Option<String> {
    let mods = event.keystroke.modifiers;
    if let Some(ch) = event.keystroke.key_char.as_deref()
        && !ch.is_empty()
        && !ch.chars().all(char::is_control)
    {
        return Some(ch.to_owned());
    }
    if mods.control || mods.alt || mods.platform || mods.function {
        return None;
    }
    if key_lower == "space" {
        return Some(" ".to_owned());
    }
    let raw_key = event.keystroke.key.as_str();
    if raw_key.chars().count() == 1 && !raw_key.chars().all(char::is_control) {
        if mods.shift {
            return Some(raw_key.to_uppercase());
        }
        return Some(raw_key.to_owned());
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Space,
    Word,
    Punct,
}

fn classify_char(c: char) -> CharClass {
    if c.is_whitespace() {
        return CharClass::Space;
    }
    if c.is_alphanumeric() || c == '_' {
        return CharClass::Word;
    }
    CharClass::Punct
}

fn prev_word_boundary_in(text: &str, idx: usize) -> usize {
    let mut pos = idx.min(text.len());
    while pos > 0 {
        let Some((prev, ch)) = text[..pos].char_indices().next_back() else {
            break;
        };
        if classify_char(ch) != CharClass::Space {
            break;
        }
        pos = prev;
    }
    let Some((_, first)) = text[..pos].char_indices().next_back() else {
        return 0;
    };
    let class = classify_char(first);
    while pos > 0 {
        let Some((prev, ch)) = text[..pos].char_indices().next_back() else {
            break;
        };
        if classify_char(ch) != class {
            break;
        }
        pos = prev;
    }
    pos
}

fn next_word_boundary_in(text: &str, idx: usize) -> usize {
    let mut pos = idx.min(text.len());
    while pos < text.len() {
        let Some(ch) = text[pos..].chars().next() else {
            break;
        };
        if classify_char(ch) != CharClass::Space {
            break;
        }
        pos += ch.len_utf8();
    }
    let Some(first) = text[pos..].chars().next() else {
        return text.len();
    };
    let class = classify_char(first);
    while pos < text.len() {
        let Some(ch) = text[pos..].chars().next() else {
            break;
        };
        if classify_char(ch) != class {
            break;
        }
        pos += ch.len_utf8();
    }
    pos
}

fn word_range_at(text: &str, idx: usize) -> (usize, usize) {
    if text.is_empty() {
        return (0, 0);
    }
    let probe = if idx < text.len() {
        idx
    } else {
        text.char_indices().next_back().map_or(0, |(i, _)| i)
    };
    let Some(ch) = text[probe..].chars().next() else {
        return (0, 0);
    };
    let class = classify_char(ch);
    let mut start = probe;
    while start > 0 {
        let Some((prev, c)) = text[..start].char_indices().next_back() else {
            break;
        };
        if classify_char(c) != class {
            break;
        }
        start = prev;
    }
    let mut end = probe + ch.len_utf8();
    while end < text.len() {
        let Some(c) = text[end..].chars().next() else {
            break;
        };
        if classify_char(c) != class {
            break;
        }
        end += c.len_utf8();
    }
    (start, end)
}

fn byte_offset_for_col(line: &str, col_chars: usize) -> usize {
    line.char_indices()
        .nth(col_chars)
        .map_or(line.len(), |(idx, _)| idx)
}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let active_blink = focused && window.is_window_active();
        let theme = self.theme;
        let is_empty = self.value.is_empty();

        let mut container = div()
            .id(SharedString::from(format!(
                "ti-{}",
                cx.entity_id().as_u64()
            )))
            .w_full()
            .min_h(self.min_height)
            .when_some(self.max_height, |d, mh| d.max_h(mh))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .cursor_text()
            .text_size(self.font_size)
            .line_height(em(20.0));

        let entity_key = format!("text-input-{:?}", cx.entity_id());
        let finish_container = |c: gpui::Stateful<gpui::Div>| -> gpui::AnyElement {
            if self.multiline {
                crate::ui::motion::attach_smooth_scroll_y_nested(
                    c,
                    entity_key.clone(),
                    &self.scroll_handle,
                )
                .into_any_element()
            } else {
                c.overflow_hidden().into_any_element()
            }
        };

        if !self.borderless {
            let border = if focused { theme.accent } else { theme.border };
            container = container
                .px(em(10.0))
                .py(em(6.0))
                .rounded(theme.radius_sm)
                .bg(theme.input)
                .border_1()
                .border_color(border);
        }

        if is_empty {
            *self.layout_cell.borrow_mut() = None;
            let caret_id = SharedString::from(format!(
                "ti-empty-{}-{}",
                cx.entity_id().as_u64(),
                self.caret_epoch
            ));
            return finish_container(
                container.child(
                    div()
                        .flex()
                        .items_center()
                        .text_color(theme.subtle)
                        .when(active_blink, |d| {
                            d.child(
                                div()
                                    .mr(em(1.0))
                                    .child(blinking_caret(caret_id, theme.accent)),
                            )
                        })
                        .when(focused && !active_blink, |d| {
                            d.child(
                                div()
                                    .mr(em(1.0))
                                    .w(em(1.5))
                                    .h(em(16.0))
                                    .rounded(px(1.0))
                                    .bg(with_alpha(theme.accent, 0.45)),
                            )
                        })
                        .child(self.placeholder.clone()),
                ),
            );
        }

        let (display, display_len, display_cursor, selection) = self.display_text_and_offsets();
        let mut styled = StyledText::new(SharedString::from(display));
        if let Some((start, end)) = selection
            && start < end
        {
            styled = styled.with_highlights(vec![(
                start..end,
                HighlightStyle {
                    background_color: Some(with_alpha(theme.accent, 0.32)),
                    ..Default::default()
                },
            )]);
        }

        let layout = styled.layout().clone();
        let layout_cell = Rc::clone(&self.layout_cell);
        let caret_color = theme.accent;
        let line_h_px = window.rem_size() * (20.0 / 16.0);
        let entity_uid = cx.entity_id().as_u64();
        let caret_epoch = self.caret_epoch;

        let build_caret_canvas = move |color: gpui::Hsla| {
            let layout = layout.clone();
            let layout_cell = Rc::clone(&layout_cell);
            canvas(
                move |_bounds, _window, _cx| {},
                move |bounds, (), window, _cx| {
                    *layout_cell.borrow_mut() = Some((layout.clone(), display_len));
                    if !focused {
                        return;
                    }
                    let Some(pos) = layout.position_for_index(display_cursor) else {
                        return;
                    };
                    let caret_x = pos.x.max(bounds.left());
                    let caret_y = pos.y + px(1.5);
                    let caret_h = (line_h_px - px(3.0)).max(px(12.0));
                    window.paint_quad(fill(
                        Bounds::new(point(caret_x, caret_y), size(px(1.5), caret_h)),
                        color,
                    ));
                },
            )
            .size_full()
        };

        let overlay_wrapper = if active_blink {
            div()
                .absolute()
                .inset_0()
                .with_animation(
                    SharedString::from(format!("ti-caret-{entity_uid}-{caret_epoch}")),
                    Animation::new(Duration::from_millis(1060))
                        .repeat()
                        .with_steps(2),
                    move |el, step| {
                        let color = if step < 0.5 {
                            caret_color
                        } else {
                            with_alpha(caret_color, 0.12)
                        };
                        el.child(build_caret_canvas(color))
                    },
                )
                .into_any_element()
        } else {
            div()
                .absolute()
                .inset_0()
                .child(build_caret_canvas(with_alpha(caret_color, 0.45)))
                .into_any_element()
        };

        finish_container(
            container.child(
                div()
                    .relative()
                    .w_full()
                    .text_color(theme.text)
                    .child(styled)
                    .child(overlay_wrapper),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_char_boundaries_remain_valid() {
        let s = "Äpfel & Öl";
        let prev = s[..s.len()]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap();
        assert_eq!(&s[prev..], "l");
        let umlaut_end = s.chars().next().unwrap().len_utf8();
        assert_eq!(&s[..umlaut_end], "Ä");
    }

    #[test]
    fn smart_word_boundaries_respect_paths_and_punctuation() {
        let path = "src/ui/text_input.rs";
        assert_eq!(prev_word_boundary_in(path, path.len()), 18); // "rs"
        assert_eq!(prev_word_boundary_in(path, 18), 17); // "."
        assert_eq!(prev_word_boundary_in(path, 17), 7); // "text_input"
        assert_eq!(next_word_boundary_in(path, 0), 3); // "src"
        assert_eq!(next_word_boundary_in(path, 3), 4); // "/"
    }

    #[test]
    fn word_range_selects_full_identifier() {
        let line = "hello world_42 test";
        assert_eq!(word_range_at(line, 9), (6, 14));
        assert_eq!(&line[6..14], "world_42");
    }

    #[test]
    fn byte_offset_for_col_handles_multibyte_chars() {
        let line = "Übung macht Spaß";
        let off = byte_offset_for_col(line, 5);
        assert_eq!(&line[..off], "Übung");
    }
}
