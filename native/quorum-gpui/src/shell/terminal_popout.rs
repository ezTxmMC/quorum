use super::frame;
use super::terminal::{
    TerminalViewportProps, build_grid_measurer, encode_terminal_key, format_paste_payload,
    render_terminal_viewport,
};
use crate::app::{PopoutTermEvent, TermOp};
use crate::state::backend::Backend;
use crate::state::models::{ShellInfo, TerminalSettings};
use crate::state::queue::{EventReceiver, EventSender};
use crate::state::store::{TerminalState, TerminalTab};
use crate::theme::{Theme, em, rem_size_for_scale};
use crate::ui::ansi::{resolve_terminal_theme, terminal_font};
use crate::ui::icons::icon;
use crate::ui::primitives::icon_btn;
use gpui::{
    ClipboardItem, Context, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    ScrollHandle, SharedString, Window, div, prelude::*, px,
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
    measured_size: Arc<Mutex<(usize, usize)>>,
    cols: usize,
    rows: usize,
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
            measured_size: Arc::new(Mutex::new((100, 28))),
            cols: 100,
            rows: 28,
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
                    if self.state.active_tab_id.as_deref() == Some(id.as_str()) {
                        self.scroll.scroll_to_bottom();
                    }
                }
            }
            PopoutTermEvent::Exit { id, code } => {
                if let Some(tab) = self.state.tabs.iter_mut().find(|t| t.id == id) {
                    tab.exited = true;
                    tab.exit_code = code;
                    tab.buffer
                        .push_str("\r\n\x1b[2m[Prozess beendet]\x1b[0m\r\n");
                    cx.notify();
                }
            }
        }
    }

    fn add_tab(&mut self, shell_override: Option<String>, cx: &mut Context<Self>) {
        let shell = shell_override.or_else(|| self.settings.shell.clone());
        let scrollback = self.settings.scrollback.unwrap_or(2000).clamp(200, 10_000) as usize;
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

        let cwd = self.cwd.clone();
        let cols = self.cols;
        let rows = self.rows;
        let shell_val = shell.map(Value::String).unwrap_or(Value::Null);
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |_this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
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
                })
                .await;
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
        window.focus(&self.focus, cx);
        cx.notify();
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
        let scrollback = self.settings.scrollback.unwrap_or(2000).clamp(200, 10_000) as usize;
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
        cx.spawn(async move |_this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move {
                    backend.call(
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
                })
                .await;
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
        if (mods.control || mods.platform) && mods.shift {
            match key.as_str() {
                "c" => {
                    if let Some(tab) = self.state.active_tab() {
                        cx.write_to_clipboard(ClipboardItem::new_string(tab.buffer.plain_text()));
                    }
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste_clipboard(cx);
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
            && let Some(tab) = self.state.active_tab()
        {
            let _ = self.term_tx.send(TermOp::Write {
                id: tab.id.clone(),
                data: encoded,
            });
            self.scroll.scroll_to_bottom();
            cx.stop_propagation();
        }
    }

    fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let Some(text) = item.text() else {
            return;
        };
        if let Some(tab) = self.state.active_tab() {
            let payload = format_paste_payload(&text, tab.buffer.bracketed_paste);
            let _ = self.term_tx.send(TermOp::Write {
                id: tab.id.clone(),
                data: payload,
            });
            self.scroll.scroll_to_bottom();
        }
    }
}

impl Drop for PopoutTerminalWindow {
    fn drop(&mut self) {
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
        let max_visible = self.settings.scrollback.unwrap_or(2000).clamp(200, 1200) as usize;
        let focused = self.focus.is_focused(window);
        let active_tab = self.state.active_tab();
        let active_id = active_tab.map(|t| t.id.clone());
        let active_exited = active_tab.is_some_and(|t| t.exited);
        let lines = active_tab
            .map(|t| t.buffer.visible_lines_cached(max_visible))
            .unwrap_or_else(|| Arc::new(Vec::new()));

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
                                    .on_click(cx.listener(|this, _ev, win, cx| {
                                        this.add_tab(None, cx);
                                        win.focus(&this.focus, cx);
                                    }))
                                    .child(icon("plus", 13.0, theme.muted)),
                            ),
                    )
                    .child(
                        icon_btn(theme, 24.0)
                            .id("popout-restart")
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
                            .on_click(cx.listener(|_this, _ev, win, _cx| {
                                win.remove_window();
                            }))
                            .child(icon("x", 13.0, theme.muted)),
                    ),
            )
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
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, win, cx| {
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
                    })),
            );

        frame::wrap_window_frame(theme, window, content.into_any_element())
    }
}
