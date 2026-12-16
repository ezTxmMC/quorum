use crate::theme::{Theme, with_alpha};
use gpui::{
    ClipboardItem, Context, FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, SharedString, Window, div, prelude::*, px,
};

type InputCallback = Box<dyn Fn(&str, &mut Window, &mut Context<TextInput>)>;

pub struct TextInput {
    focus: FocusHandle,
    value: String,
    cursor: usize,
    selection_anchor: Option<usize>,
    placeholder: SharedString,
    multiline: bool,
    password: bool,
    borderless: bool,
    font_size: Pixels,
    min_height: Pixels,
    max_height: Option<Pixels>,
    on_submit: Option<InputCallback>,
    on_change: Option<InputCallback>,
    theme: Theme,
}

impl TextInput {
    pub fn new(cx: &mut Context<Self>, theme: Theme, placeholder: impl Into<SharedString>) -> Self {
        Self {
            focus: cx.focus_handle(),
            value: String::new(),
            cursor: 0,
            selection_anchor: None,
            placeholder: placeholder.into(),
            multiline: false,
            password: false,
            borderless: false,
            font_size: px(13.0),
            min_height: px(32.0),
            max_height: None,
            on_submit: None,
            on_change: None,
            theme,
        }
    }

    pub fn multiline(mut self, multiline: bool) -> Self {
        self.multiline = multiline;
        if multiline {
            self.min_height = px(44.0);
            self.max_height = Some(px(210.0));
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

    pub fn font_size(mut self, size: Pixels) -> Self {
        self.font_size = size;
        self
    }

    pub fn min_height(mut self, height: Pixels) -> Self {
        self.min_height = height;
        self
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    pub fn on_submit(
        mut self,
        handler: impl Fn(&str, &mut Window, &mut Context<Self>) + 'static,
    ) -> Self {
        self.on_submit = Some(Box::new(handler));
        self
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(&str, &mut Window, &mut Context<Self>) + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    pub fn text(&self) -> &str {
        &self.value
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.value = text.into();
        self.cursor = self.value.len();
        self.selection_anchor = None;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.value.clear();
        self.cursor = 0;
        self.selection_anchor = None;
        cx.notify();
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
        self.delete_selection();
        let filtered: String = if self.multiline {
            text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            text.replace(['\r', '\n'], " ")
        };
        self.value.insert_str(self.cursor, &filtered);
        self.cursor += filtered.len();
    }

    fn move_cursor(&mut self, next: usize, extend: bool) {
        if extend {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.cursor);
            }
        } else {
            self.selection_anchor = None;
        }
        self.cursor = next.min(self.value.len());
    }

    fn prev_char_boundary(&self, idx: usize) -> usize {
        if idx == 0 {
            return 0;
        }
        self.value[..idx]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_char_boundary(&self, idx: usize) -> usize {
        if idx >= self.value.len() {
            return self.value.len();
        }
        self.value[idx..]
            .chars()
            .next()
            .map(|c| idx + c.len_utf8())
            .unwrap_or(self.value.len())
    }

    fn prev_word_boundary(&self, idx: usize) -> usize {
        let mut pos = self.prev_char_boundary(idx);
        while pos > 0 {
            let ch = self.value[..pos].chars().next_back();
            if ch.is_none_or(|c| !c.is_whitespace()) {
                break;
            }
            pos = self.prev_char_boundary(pos);
        }
        while pos > 0 {
            let ch = self.value[..pos].chars().next_back();
            if ch.is_none_or(char::is_whitespace) {
                break;
            }
            pos = self.prev_char_boundary(pos);
        }
        pos
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let primary = mods.control || mods.platform;
        let mut changed = false;

        if primary {
            match key {
                "a" => {
                    self.selection_anchor = Some(0);
                    self.cursor = self.value.len();
                    cx.notify();
                    return;
                }
                "c" => {
                    if let Some((start, end)) = self.selected_range()
                        && !self.password
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            self.value[start..end].to_owned(),
                        ));
                    }
                    return;
                }
                "x" => {
                    if let Some((start, end)) = self.selected_range() {
                        if !self.password {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                self.value[start..end].to_owned(),
                            ));
                        }
                        self.delete_selection();
                        self.emit_change(window, cx);
                        cx.notify();
                    }
                    return;
                }
                "v" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        self.insert_str(&text);
                        self.emit_change(window, cx);
                        cx.notify();
                    }
                    return;
                }
                "backspace" => {
                    if !self.delete_selection() && self.cursor > 0 {
                        let start = self.prev_word_boundary(self.cursor);
                        self.value.replace_range(start..self.cursor, "");
                        self.cursor = start;
                    }
                    self.emit_change(window, cx);
                    cx.notify();
                    return;
                }
                _ => return,
            }
        }

        match key {
            "enter" => {
                if self.multiline && mods.shift {
                    self.insert_str("\n");
                    changed = true;
                } else {
                    let snapshot = self.value.clone();
                    if let Some(cb) = self.on_submit.take() {
                        cb(&snapshot, window, cx);
                        self.on_submit = Some(cb);
                    }
                    return;
                }
            }
            "backspace" => {
                if self.delete_selection() {
                    changed = true;
                } else if self.cursor > 0 {
                    let prev = self.prev_char_boundary(self.cursor);
                    self.value.replace_range(prev..self.cursor, "");
                    self.cursor = prev;
                    changed = true;
                }
            }
            "delete" => {
                if self.delete_selection() {
                    changed = true;
                } else if self.cursor < self.value.len() {
                    let next = self.next_char_boundary(self.cursor);
                    self.value.replace_range(self.cursor..next, "");
                    changed = true;
                }
            }
            "left" => {
                let target = self.prev_char_boundary(self.cursor);
                self.move_cursor(target, mods.shift);
            }
            "right" => {
                let target = self.next_char_boundary(self.cursor);
                self.move_cursor(target, mods.shift);
            }
            "home" => self.move_cursor(0, mods.shift),
            "end" => self.move_cursor(self.value.len(), mods.shift),
            "escape" => {
                self.selection_anchor = None;
            }
            "tab" => {
                if self.multiline {
                    self.insert_str("  ");
                    changed = true;
                }
            }
            _ => {
                if let Some(ch) = event.keystroke.key_char.as_deref()
                    && !ch.is_empty()
                    && !ch.chars().all(char::is_control)
                {
                    self.insert_str(ch);
                    changed = true;
                }
            }
        }

        if changed {
            self.emit_change(window, cx);
        }
        cx.notify();
    }

    fn emit_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let snapshot = self.value.clone();
        if let Some(cb) = self.on_change.take() {
            cb(&snapshot, window, cx);
            self.on_change = Some(cb);
        }
    }

    fn display_parts(&self) -> (String, String, String) {
        let masked: String;
        let source = if self.password {
            masked = "•".repeat(self.value.chars().count());
            &masked
        } else {
            &self.value
        };

        let cursor_chars = self.value[..self.cursor.min(self.value.len())]
            .chars()
            .count();
        let split_byte = source
            .char_indices()
            .nth(cursor_chars)
            .map(|(idx, _)| idx)
            .unwrap_or(source.len());

        if let Some((start, end)) = self.selected_range() {
            let start_chars = self.value[..start].chars().count();
            let end_chars = self.value[..end].chars().count();
            let s_byte = source
                .char_indices()
                .nth(start_chars)
                .map(|(i, _)| i)
                .unwrap_or(source.len());
            let e_byte = source
                .char_indices()
                .nth(end_chars)
                .map(|(i, _)| i)
                .unwrap_or(source.len());
            return (
                source[..s_byte].to_owned(),
                source[s_byte..e_byte].to_owned(),
                source[e_byte..].to_owned(),
            );
        }

        (
            source[..split_byte].to_owned(),
            String::new(),
            source[split_byte..].to_owned(),
        )
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let theme = self.theme;
        let (before, selected, after) = self.display_parts();
        let is_empty = self.value.is_empty();

        let mut container = div()
            .w_full()
            .min_h(self.min_height)
            .when_some(self.max_height, |d, mh| d.max_h(mh))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.cursor = this.value.len();
                    this.selection_anchor = None;
                    cx.notify();
                }),
            )
            .cursor_text()
            .text_size(self.font_size)
            .line_height(px(20.0))
            .overflow_hidden();

        if !self.borderless {
            let border = if focused { theme.accent } else { theme.border };
            container = container
                .px(px(10.0))
                .py(px(6.0))
                .rounded(theme.radius_sm)
                .bg(theme.input)
                .border_1()
                .border_color(border);
        }

        if is_empty {
            return container.child(
                div()
                    .flex()
                    .items_center()
                    .text_color(theme.subtle)
                    .when(focused, |d| {
                        d.child(
                            div()
                                .w(px(1.5))
                                .h(px(16.0))
                                .mr(px(1.0))
                                .bg(theme.accent)
                                .flex_shrink_0(),
                        )
                    })
                    .child(self.placeholder.clone()),
            );
        }

        if self.multiline && self.value.contains('\n') {
            return container.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .text_color(theme.text)
                    .children(
                        format!("{before}{}{after}", if focused { "│" } else { "" })
                            .split('\n')
                            .map(|line| {
                                div()
                                    .w_full()
                                    .min_h(px(18.0))
                                    .child(SharedString::from(line.to_owned()))
                            }),
                    ),
            );
        }

        container.child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .text_color(theme.text)
                .when(!before.is_empty(), |d| d.child(SharedString::from(before)))
                .when(!selected.is_empty(), |d| {
                    d.child(
                        div()
                            .bg(with_alpha(theme.accent, 0.30))
                            .rounded(px(3.0))
                            .child(SharedString::from(selected)),
                    )
                })
                .when(focused, |d| {
                    d.child(
                        div()
                            .w(px(1.5))
                            .h(px(16.0))
                            .bg(theme.accent)
                            .flex_shrink_0(),
                    )
                })
                .when(!after.is_empty(), |d| d.child(SharedString::from(after))),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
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
}
