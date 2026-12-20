use super::frame;
use super::terminal::{
    TerminalViewportProps, build_grid_measurer, encode_terminal_key, format_paste_payload,
    render_terminal_viewport,
};
use super::window_state::{self, SavedWindowGeometry};
use crate::app::{PopoutTermEvent, TermOp};
use crate::state::backend::Backend;
use crate::state::models::{ShellInfo, TerminalSettings};
use crate::state::queue::{EventReceiver, EventSender};
use crate::state::store::{TerminalState, TerminalTab};
use crate::theme::{Theme, em, rem_size_for_scale};
use crate::ui::ansi::{StyledLine, resolve_terminal_theme, terminal_font};
use crate::ui::icons::icon;
use crate::ui::primitives::{icon_btn, island_float, simple_tooltip};
use gpui::{
    ClipboardItem, Context, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    ScrollEvent, ScrollHandle, SharedString, Window, div, prelude::*, px,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use uuid::Uuid;

pub struct PopoutTerminalConfig {
    pub cwd: String,
    pub theme: Theme,
    pub settings: TerminalSettings,
    pub shells: Vec<ShellInfo>,
    pub backend: Arc<Backend>,
    pub term_tx: mpsc::Sender<TermOp>,
    pub sinks: Arc<Mutex<HashMap<String, EventSender<PopoutTermEvent>>>>,
    pub event_tx: EventSender<PopoutTermEvent>,
    pub event_rx: EventReceiver<PopoutTermEvent>,
    pub initial_geometry: SavedWindowGeometry,
}

pub struct PopoutTerminalWindow {
    cwd: String,
    theme: Theme,
    settings: TerminalSettings,
    shells: Vec<ShellInfo>,
    backend: Arc<Backend>,
    term_tx: mpsc::Sender<TermOp>,
    sinks: Arc<Mutex<HashMap<String, EventSender<PopoutTermEvent>>>>,
    event_tx: EventSender<PopoutTermEvent>,
    state: TerminalState,
    focus: FocusHandle,
    scroll: ScrollHandle,
    follow_bottom: bool,
    shell_menu_open: bool,
    pending_close: bool,
    sel_anchor: Option<usize>,
    sel_head: Option<usize>,
    measured_size: Arc<Mutex<(usize, usize)>>,
    cols: usize,
    rows: usize,
    window_geometry: SavedWindowGeometry,
}

impl PopoutTerminalWindow {
    pub fn new(config: PopoutTerminalConfig, cx: &mut Context<Self>) -> Self {
        let event_rx = config.event_rx;
        let mut popout = Self {
            cwd: config.cwd,
            theme: config.theme,
            settings: config.settings,
            shells: config.shells,
            backend: config.backend,
            term_tx: config.term_tx,
            sinks: config.sinks,
            event_tx: config.event_tx,
            state: TerminalState::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            follow_bottom: true,
            shell_menu_open: false,
            pending_close: false,
            sel_anchor: None,
            sel_head: None,
            measured_size: Arc::new(Mutex::new((100, 28))),
            cols: 100,
            rows: 28,
            window_geometry: config.initial_geometry,
        };
        popout.add_tab(None, cx);
        cx.spawn(async move |this, cx| {
            while let Some(batch) = event_rx.recv_batch().await {
                let alive = this
                    .update(cx, |win, cx| {
                        for ev in batch {
                            win.apply_event(ev, cx);
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
        popout
    }

    pub fn focus_handle_ref(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub fn attach_window_bounds_observer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_bounds(window, |this, window, _cx| {
            this.record_window_bounds(window);
        })
        .detach();
    }

    pub fn record_window_bounds(&mut self, window: &Window) {
        let next = window_state::merge_observed_window_bounds(
            self.window_geometry,
            window.window_bounds(),
            window.is_maximized(),
            window.is_fullscreen(),
            window_state::terminal_popout_spec(),
        );
        if window_state::geometry_changed(self.window_geometry, next) {
            self.window_geometry = next;
        }
    }

    pub fn save_window_geometry_now(&mut self, window: &Window) {
        self.record_window_bounds(window);
        window_state::save_terminal_popout_geometry(self.window_geometry);
    }

    fn selection_range(&self) -> Option<(usize, usize)> {
        let a = self.sel_anchor?;
        let b = self.sel_head.unwrap_or(a);
        Some((a.min(b), a.max(b)))
    }

    fn apply_event(&mut self, ev: PopoutTermEvent, cx: &mut Context<Self>) {
        match ev {
            PopoutTermEvent::Data { id, data } => {
                if let Some(tab) = self.state.tabs.iter_mut().find(|t| t.id == id) {
                    tab.buffer.push_str(&data);
                    for reply in tab.buffer.take_replies() {
                        let _ = self.term_tx.send(TermOp::Write {
                            id: id.clone(),
                            data: reply,
                        });
                    }
                    if self.state.active_tab_id.as_deref() == Some(id.as_str())
                        && self.follow_bottom
                    {
                        self.scroll.scroll_to_bottom();
                    }
                }
            }
            PopoutTermEvent::Exit { id, code } => {
                let clean = code.is_none() || code == Some(0);
                if clean {
                    if let Ok(mut guard) = self.sinks.lock() {
                        guard.remove(&id);
                    }
                    let pos = self.state.tabs.iter().position(|t| t.id == id);
                    self.state.tabs.retain(|t| t.id != id);
                    if self.state.tabs.is_empty() {
                        self.pending_close = true;
                    } else if self.state.active_tab_id.as_deref() == Some(id.as_str()) {
                        let next = pos
                            .unwrap_or(0)
                            .saturating_sub(1)
                            .min(self.state.tabs.len() - 1);
                        self.state.active_tab_id = self.state.tabs.get(next).map(|t| t.id.clone());
                    }
                    cx.notify();
                } else if let Some(tab) = self.state.tabs.iter_mut().find(|t| t.id == id) {
                    tab.exited = true;
                    tab.exit_code = code;
                    tab.buffer
                        .push_str("\r\n\x1b[2m[Prozess beendet]\x1b[0m\r\n");
                    cx.notify();
                }
            }
            PopoutTermEvent::SyncStyle { theme, settings } => {
                self.theme = *theme;
                self.settings = *settings;
                cx.notify();
            }
        }
    }

    fn add_tab(&mut self, shell_override: Option<String>, cx: &mut Context<Self>) {
        let shell = shell_override.or_else(|| self.settings.shell.clone());
        let scrollback = self.settings.scrollback.unwrap_or(2000).clamp(200, 50_000) as usize;
        let label = shell.as_deref().and_then(|path| {
            self.shells
                .iter()
                .find(|s| s.path == path)
                .map(|s| s.name.clone())
        });
        self.state.next_seq += 1;
        let seq = self.state.next_seq;
        let title = match label {
            Some(name) => format!("{name} {seq}"),
            None => format!("Terminal {seq}"),
        };
        let id = Uuid::new_v4().to_string();
        if let Ok(mut guard) = self.sinks.lock() {
            guard.insert(id.clone(), self.event_tx.clone());
        }
        let mut tab = TerminalTab::new(id.clone(), title, shell.clone(), scrollback);
        tab.buffer.resize(self.cols, self.rows);
        self.state.tabs.push(tab);
        self.state.active_tab_id = Some(id.clone());
        self.sel_anchor = None;
        self.sel_head = None;

        let cwd = self.cwd.clone();
        let cols = self.cols;
        let rows = self.rows;
        let shell_val = shell.map(Value::String).unwrap_or(Value::Null);
        let backend = Arc::clone(&self.backend);
        let id_for_mode = id.clone();
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async(
                    "term:create",
                    &[
                        Value::String(id),
                        Value::String(cwd),
                        json!(cols),
                        json!(rows),
                        Value::Null,
                        shell_val,
                    ],
                )
                .await;
            if let Ok(val) = res
                && val["mode"].as_str() == Some("pipe")
            {
                let _ = this.update(cx, |win, _cx| {
                    if let Some(tab) = win.state.tabs.iter_mut().find(|t| t.id == id_for_mode) {
                        tab.pipe_mode = true;
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn close_tab(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(mut guard) = self.sinks.lock() {
            guard.remove(tab_id);
        }
        let _ = self.term_tx.send(TermOp::Kill {
            id: tab_id.to_owned(),
        });
        let prev = self.state.tabs.iter().position(|t| t.id == tab_id);
        self.state.tabs.retain(|t| t.id != tab_id);
        if self.state.tabs.is_empty() {
            self.save_window_geometry_now(window);
            window.remove_window();
            return;
        }
        if self.state.active_tab_id.as_deref() == Some(tab_id) {
            let idx = prev
                .unwrap_or(0)
                .saturating_sub(1)
                .min(self.state.tabs.len() - 1);
            self.state.active_tab_id = self.state.tabs.get(idx).map(|t| t.id.clone());
        }
        self.sel_anchor = None;
        self.sel_head = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn cycle_tab(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.state.tabs.len();
        if count <= 1 {
            return;
        }
        let cur = self
            .state
            .active_tab_id
            .as_deref()
            .and_then(|id| self.state.tabs.iter().position(|t| t.id == id))
            .unwrap_or(0);
        let next = (cur as isize + delta).rem_euclid(count as isize) as usize;
        self.state.active_tab_id = self.state.tabs.get(next).map(|t| t.id.clone());
        self.sel_anchor = None;
        self.sel_head = None;
        cx.notify();
    }

    fn clear_active(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.state.active_tab_mut() {
            tab.buffer.clear_scrollback_and_screen();
            self.sel_anchor = None;
            self.sel_head = None;
            cx.notify();
        }
    }

    fn copy_output(&mut self, cx: &mut Context<Self>) {
        let max_visible = self.settings.scrollback.unwrap_or(2000).clamp(200, 50_000) as usize;
        let text = if let Some((lo, hi)) = self.selection_range()
            && let Some(tab) = self.state.active_tab()
        {
            let lines = tab.buffer.visible_lines_cached(max_visible);
            selected_lines_plain_text(&lines, lo, hi)
        } else if let Some(tab) = self.state.active_tab() {
            tab.buffer.plain_text()
        } else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn restart_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = self
            .state
            .active_tab()
            .map(|t| (t.id.clone(), t.shell.clone()))
        else {
            self.add_tab(None, cx);
            window.focus(&self.focus, cx);
            return;
        };
        if let Ok(mut guard) = self.sinks.lock() {
            guard.remove(&old.0);
        }
        let _ = self.term_tx.send(TermOp::Kill { id: old.0.clone() });
        let new_id = Uuid::new_v4().to_string();
        if let Ok(mut guard) = self.sinks.lock() {
            guard.insert(new_id.clone(), self.event_tx.clone());
        }
        let scrollback = self.settings.scrollback.unwrap_or(2000).clamp(200, 50_000) as usize;
        if let Some(tab) = self.state.active_tab_mut() {
            let mut fresh =
                TerminalTab::new(new_id.clone(), tab.title.clone(), old.1.clone(), scrollback);
            fresh.buffer.resize(self.cols, self.rows);
            *tab = fresh;
            self.state.active_tab_id = Some(new_id.clone());
        }
        let cwd = self.cwd.clone();
        let cols = self.cols;
        let rows = self.rows;
        let shell_val = old.1.map(Value::String).unwrap_or(Value::Null);
        let backend = Arc::clone(&self.backend);
        let id_for_mode = new_id.clone();
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async(
                    "term:create",
                    &[
                        Value::String(new_id),
                        Value::String(cwd),
                        json!(cols),
                        json!(rows),
                        Value::Null,
                        shell_val,
                    ],
                )
                .await;
            if let Ok(val) = res
                && val["mode"].as_str() == Some("pipe")
            {
                let _ = this.update(cx, |win, _cx| {
                    if let Some(tab) = win.state.tabs.iter_mut().find(|t| t.id == id_for_mode) {
                        tab.pipe_mode = true;
                    }
                });
            }
        })
        .detach();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn apply_grid_size(&mut self, cols: usize, rows: usize, cx: &mut Context<Self>) {
        if self.cols == cols && self.rows == rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        for tab in &mut self.state.tabs {
            tab.buffer.resize(cols, rows);
            let _ = self.term_tx.send(TermOp::Resize {
                id: tab.id.clone(),
                cols,
                rows,
            });
        }
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.to_ascii_lowercase();
        let mods = ev.keystroke.modifiers;
        let primary = mods.control || mods.platform;
        if primary && mods.shift {
            match key.as_str() {
                "c" => {
                    self.copy_output(cx);
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste_clipboard(cx);
                    cx.stop_propagation();
                    return;
                }
                "k" => {
                    self.clear_active(cx);
                    cx.stop_propagation();
                    return;
                }
                "t" => {
                    self.add_tab(None, cx);
                    window.focus(&self.focus, cx);
                    cx.stop_propagation();
                    return;
                }
                "w" => {
                    if let Some(id) = self.state.active_tab_id.clone() {
                        self.close_tab(&id, window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if primary && !mods.alt && matches!(key.as_str(), "pageup" | "pagedown") {
            let delta = if key == "pageup" { -1 } else { 1 };
            self.cycle_tab(delta, cx);
            cx.stop_propagation();
            return;
        }
        if mods.shift && key == "insert" {
            self.paste_clipboard(cx);
            cx.stop_propagation();
            return;
        }
        let app_cursor = self
            .state
            .active_tab()
            .is_some_and(|t| t.buffer.app_cursor_keys);
        if let Some(encoded) = encode_terminal_key(ev, app_cursor)
            && let Some(tab) = self.state.active_tab_mut()
        {
            self.sel_anchor = None;
            self.sel_head = None;
            self.follow_bottom = true;
            if tab.pipe_mode {
                echo_pipe_input(&mut tab.buffer, &encoded);
            }
            let _ = self.term_tx.send(TermOp::Write {
                id: tab.id.clone(),
                data: encoded,
            });
            self.scroll.scroll_to_bottom();
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let Some(text) = item.text() else {
            return;
        };
        if let Some(tab) = self.state.active_tab_mut() {
            let payload = format_paste_payload(&text, tab.buffer.bracketed_paste);
            if tab.pipe_mode {
                echo_pipe_input(&mut tab.buffer, &payload);
            }
            let _ = self.term_tx.send(TermOp::Write {
                id: tab.id.clone(),
                data: payload,
            });
            self.follow_bottom = true;
            self.scroll.scroll_to_bottom();
            cx.notify();
        }
    }
}

pub(crate) fn echo_pipe_input(buf: &mut crate::ui::ansi::AnsiTerminalBuffer, data: &str) {
    let mut out = String::new();
    for ch in data.chars() {
        match ch {
            '\r' => out.push_str("\r\n"),
            '\x7f' | '\x08' => out.push_str("\x08 \x08"),
            c if !c.is_control() || c == '\t' => out.push(c),
            _ => {}
        }
    }
    if !out.is_empty() {
        buf.push_str(&out);
    }
}

pub(crate) fn selected_lines_plain_text(lines: &[StyledLine], lo: usize, hi: usize) -> String {
    lines
        .iter()
        .enumerate()
        .filter(|(idx, _)| *idx >= lo && *idx <= hi)
        .map(|(_, line)| {
            let mut s = String::new();
            for sp in &line.before_cursor {
                s.push_str(&sp.text);
            }
            if let Some(c) = line.cursor_cell {
                s.push(c.ch);
            }
            for sp in &line.after_cursor {
                s.push_str(&sp.text);
            }
            s.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Drop for PopoutTerminalWindow {
    fn drop(&mut self) {
        window_state::save_terminal_popout_geometry(self.window_geometry);
        if let Ok(mut guard) = self.sinks.lock() {
            for tab in &self.state.tabs {
                guard.remove(&tab.id);
                let _ = self.term_tx.send(TermOp::Kill { id: tab.id.clone() });
            }
        }
    }
}

impl Focusable for PopoutTerminalWindow {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PopoutTerminalWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_close {
            self.pending_close = false;
            self.save_window_geometry_now(window);
            window.remove_window();
            return div().into_any_element();
        }
        let target_rem = rem_size_for_scale(cx.text_scale_factor());
        if window.rem_size() != target_rem {
            window.set_rem_size(target_rem);
        }
        let theme = &self.theme;
        let resolved = resolve_terminal_theme(self.settings.theme.as_deref(), theme);
        let font = terminal_font(self.settings.font_family.as_deref());
        let font_size = self.settings.font_size.unwrap_or(13.0);
        let line_height = self.settings.line_height.unwrap_or(1.35);
        let cursor_style = self.settings.cursor_style.as_deref().unwrap_or("block");
        let cursor_blink = self.settings.cursor_blink.unwrap_or(true) && window.is_window_active();
        let max_visible = self.settings.scrollback.unwrap_or(2000).clamp(200, 50_000) as usize;
        let focused = self.focus.is_focused(window);
        let active_tab = self.state.active_tab();
        let active_id = active_tab.map(|t| t.id.clone());
        let active_exited = active_tab.is_some_and(|t| t.exited);
        let lines = active_tab
            .map(|t| t.buffer.visible_lines_cached(max_visible))
            .unwrap_or_else(|| Arc::new(Vec::new()));
        let shells = self.shells.clone();

        let measurer = build_grid_measurer(
            font.clone(),
            font_size,
            line_height,
            Arc::clone(&self.measured_size),
            {
                let weak = cx.entity().downgrade();
                Arc::new(move |cols, rows, window, cx| {
                    let weak_inner = weak.clone();
                    window.defer(cx, move |_win, cx| {
                        let _ = weak_inner.update(cx, |win, cx| {
                            win.apply_grid_size(cols, rows, cx);
                        });
                    });
                })
            },
        );

        let content = div()
            .relative()
            .size_full()
            .bg(resolved.bg)
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .h(em(34.0))
                    .px(em(10.0))
                    .bg(theme.surface)
                    .border_b_1()
                    .border_color(theme.border)
                    .window_control_area(gpui::WindowControlArea::Drag)
                    .flex()
                    .items_center()
                    .gap(em(6.0))
                    .child(icon("terminal", 13.0, theme.muted))
                    .child(
                        div()
                            .text_size(em(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child("Terminal"),
                    )
                    .child(div().mx(em(2.0)).h(em(16.0)).w(px(1.0)).bg(theme.border))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(em(3.0))
                            .children(self.state.tabs.iter().map(|tab| {
                                let selected = active_id.as_deref() == Some(tab.id.as_str());
                                let tid_sel = tab.id.clone();
                                let tid_close = tab.id.clone();
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(4.0))
                                    .pl(em(8.0))
                                    .pr(em(4.0))
                                    .py(em(2.5))
                                    .rounded(theme.radius_sm)
                                    .bg(if selected {
                                        theme.active
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .hover(|s| s.bg(theme.hover))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("ptab-{}", tab.id)))
                                            .flex()
                                            .items_center()
                                            .gap(em(5.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _ev, win, cx| {
                                                this.state.active_tab_id = Some(tid_sel.clone());
                                                this.sel_anchor = None;
                                                this.sel_head = None;
                                                win.focus(&this.focus, cx);
                                                cx.notify();
                                            }))
                                            .child(icon("square-terminal", 12.0, theme.muted))
                                            .child(
                                                div()
                                                    .text_size(em(11.5))
                                                    .text_color(if selected {
                                                        theme.text
                                                    } else {
                                                        theme.muted
                                                    })
                                                    .child(SharedString::from(tab.title.clone())),
                                            ),
                                    )
                                    .child(
                                        icon_btn(theme, 16.0)
                                            .id(SharedString::from(format!("pclose-{}", tab.id)))
                                            .on_click(cx.listener(move |this, _ev, win, cx| {
                                                this.close_tab(&tid_close, win, cx);
                                            }))
                                            .child(icon("x", 10.5, theme.muted)),
                                    )
                            }))
                            .child(
                                icon_btn(theme, 24.0)
                                    .id("popout-add-tab")
                                    .tooltip(simple_tooltip(
                                        *theme,
                                        "Neues Terminal-Tab",
                                        Some("Ctrl+Shift+T"),
                                    ))
                                    .on_click(cx.listener(|this, _ev, win, cx| {
                                        this.add_tab(None, cx);
                                        win.focus(&this.focus, cx);
                                    }))
                                    .child(icon("plus", 13.0, theme.muted)),
                            )
                            .when(shells.len() > 1, |row| {
                                row.child(
                                    icon_btn(theme, 24.0)
                                        .id("popout-shell-menu")
                                        .tooltip(simple_tooltip(*theme, "Shell wählen", None))
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.shell_menu_open = !this.shell_menu_open;
                                            cx.notify();
                                        }))
                                        .child(icon("chevron-down", 12.0, theme.muted)),
                                )
                            }),
                    )
                    .child(
                        icon_btn(theme, 24.0)
                            .id("popout-copy")
                            .tooltip(simple_tooltip(*theme, "Kopieren", Some("Ctrl+Shift+C")))
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.copy_output(cx);
                            }))
                            .child(icon("copy", 12.0, theme.muted)),
                    )
                    .child(
                        icon_btn(theme, 24.0)
                            .id("popout-paste")
                            .tooltip(simple_tooltip(*theme, "Einfügen", Some("Ctrl+Shift+V")))
                            .on_click(cx.listener(|this, _ev, win, cx| {
                                win.focus(&this.focus, cx);
                                this.paste_clipboard(cx);
                            }))
                            .child(icon("clipboard-check", 12.0, theme.muted)),
                    )
                    .child(
                        icon_btn(theme, 24.0)
                            .id("popout-clear")
                            .tooltip(simple_tooltip(*theme, "Leeren", Some("Ctrl+Shift+K")))
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.clear_active(cx);
                            }))
                            .child(icon("trash-2", 12.0, theme.muted)),
                    )
                    .child(
                        icon_btn(theme, 24.0)
                            .id("popout-restart")
                            .tooltip(simple_tooltip(*theme, "Neu starten", None))
                            .on_click(cx.listener(|this, _ev, win, cx| {
                                this.restart_active(win, cx);
                            }))
                            .child(icon(
                                if active_exited {
                                    "rotate-ccw"
                                } else {
                                    "refresh-cw"
                                },
                                12.0,
                                theme.muted,
                            )),
                    )
                    .child(
                        icon_btn(theme, 24.0)
                            .id("popout-win-close")
                            .on_click(cx.listener(|this, _ev, win, _cx| {
                                this.save_window_geometry_now(win);
                                win.remove_window();
                            }))
                            .child(icon("x", 13.0, theme.muted)),
                    ),
            )
            .when(self.shell_menu_open, |d| {
                d.child(
                    div().absolute().top(em(36.0)).left(em(120.0)).child(
                        island_float(theme)
                            .w(em(210.0))
                            .p(em(5.0))
                            .flex()
                            .flex_col()
                            .gap(em(2.0))
                            .children(shells.into_iter().map(|sh| {
                                let p = sh.path.clone();
                                div()
                                    .id(SharedString::from(format!("psh-{}", sh.id)))
                                    .px(em(8.0))
                                    .py(em(5.0))
                                    .rounded(theme.radius_sm)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.hover))
                                    .text_size(em(12.0))
                                    .text_color(theme.text)
                                    .on_click(cx.listener(move |this, _ev, win, cx| {
                                        this.shell_menu_open = false;
                                        this.add_tab(Some(p.clone()), cx);
                                        win.focus(&this.focus, cx);
                                    }))
                                    .child(SharedString::from(sh.name))
                            })),
                    ),
                )
            })
            .child(
                div()
                    .id("popout-term-canvas")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(resolved.bg)
                    .cursor_text()
                    .track_focus(&self.focus)
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _win, _cx| {
                        let dy: f32 = ev.delta.pixel_delta(px(20.0)).y.into();
                        let max_off: f32 = this.scroll.max_offset().y.into();
                        let cur_off: f32 = this.scroll.offset().y.into();
                        this.follow_bottom = if dy > 0.5 && max_off > 10.0 {
                            false
                        } else {
                            max_off <= 4.0 || (max_off + cur_off - dy) <= 48.0
                        };
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, win, cx| {
                            this.shell_menu_open = false;
                            win.focus(&this.focus, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(|this, _ev, win, cx| {
                            win.focus(&this.focus, cx);
                            this.paste_clipboard(cx);
                        }),
                    )
                    .on_key_down(cx.listener(Self::handle_key_down))
                    .child(measurer)
                    .child(render_terminal_viewport(TerminalViewportProps {
                        scroll_id: "popout-term-scroll",
                        scroll_handle: &self.scroll,
                        lines,
                        term_theme: &resolved,
                        font: &font,
                        font_size,
                        line_height,
                        focused,
                        cursor_style,
                        cursor_blink,
                        selected_range: self.selection_range(),
                        on_line_click: Some({
                            let weak = cx.entity().downgrade();
                            std::rc::Rc::new(move |idx, shift, win, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if shift && this.sel_anchor.is_some() {
                                        this.sel_head = Some(idx);
                                    } else {
                                        this.sel_anchor = Some(idx);
                                        this.sel_head = Some(idx);
                                    }
                                    win.focus(&this.focus, cx);
                                    cx.notify();
                                });
                            })
                        }),
                    })),
            );

        frame::wrap_window_frame(theme, window, content.into_any_element())
    }
}
