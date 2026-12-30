use super::QuorumApp;
use crate::shell::{
    frame, terminal,
    terminal_popout::{PopoutTerminalConfig, PopoutTerminalWindow},
    window_state,
};
use crate::state::{
    backend::Backend,
    models::ShellInfo,
    queue::event_channel,
    store::{Route, TerminalTab},
};
use crate::theme::rem_size_for_scale;
use gpui::{
    AppContext, ClipboardItem, Context, Focusable, KeyDownEvent, TitlebarOptions, Window,
    WindowDecorations, WindowOptions, px, size,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub enum TermOp {
    Write {
        id: String,
        data: String,
    },
    Resize {
        id: String,
        cols: usize,
        rows: usize,
    },
    Kill {
        id: String,
    },
}

pub enum PopoutTermEvent {
    Data {
        id: String,
        data: String,
    },
    Exit {
        id: String,
        code: Option<i32>,
    },
    SyncStyle {
        theme: Box<crate::theme::Theme>,
        settings: Box<crate::state::models::TerminalSettings>,
    },
}

impl QuorumApp {
    pub fn broadcast_popout_terminal_style(&self) {
        let Ok(sinks) = self.popout_term_sinks.lock() else {
            return;
        };
        let theme = self.theme;
        let settings = self.store.data.settings.terminal.clone();
        for tx in sinks.values() {
            tx.send(PopoutTermEvent::SyncStyle {
                theme: Box::new(theme),
                settings: Box::new(settings.clone()),
            });
        }
    }

    pub fn terminal_selection_range(&self) -> Option<(usize, usize)> {
        let a = self.terminal_sel_anchor?;
        let b = self.terminal_sel_head.unwrap_or(a);
        Some((a.min(b), a.max(b)))
    }

    pub fn select_terminal_line(&mut self, idx: usize, shift: bool, cx: &mut Context<Self>) {
        if shift && self.terminal_sel_anchor.is_some() {
            self.terminal_sel_head = Some(idx);
        } else {
            self.terminal_sel_anchor = Some(idx);
            self.terminal_sel_head = Some(idx);
        }
        cx.notify();
    }

    pub fn sync_active_chat_terminal_size(&mut self) {
        let cols = self.terminal_cols;
        let rows = self.terminal_rows;
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let Some(state) = self.store.terminal_by_chat.get_mut(&sid) else {
            return;
        };
        for tab in &mut state.tabs {
            if tab.buffer.dimensions() != (cols, rows) {
                tab.buffer.resize(cols, rows);
                let _ = self.term_tx.send(TermOp::Resize {
                    id: tab.id.clone(),
                    cols,
                    rows,
                });
            }
        }
    }

    pub fn refresh_terminal_shells(&mut self, cx: &mut Context<Self>) {
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("term:shells", &[]).await;
            if let Ok(val) = res
                && let Ok(shells) = serde_json::from_value::<Vec<ShellInfo>>(val)
            {
                let _ = this.update(cx, |app, cx| {
                    app.store.terminal_shells = shells;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn toggle_terminal_state(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(sid) = self.store.active_session_id.clone() else {
            return false;
        };
        let state = self.store.terminal_by_chat.entry(sid).or_default();
        state.open = !state.open;
        let opening = state.open;
        let has_tabs = !state.tabs.is_empty();
        self.terminal_anim_until = Some(Instant::now() + Duration::from_millis(380));
        self.terminal_shell_menu_open = false;
        if opening && self.store.terminal_shells.is_empty() {
            self.refresh_terminal_shells(cx);
        }
        if opening && !has_tabs {
            self.add_terminal_tab_inner(None, cx);
            return true;
        }
        cx.notify();
        opening
    }

    pub fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self.toggle_terminal_state(cx);
        if opened {
            window.focus(&self.terminal_focus, cx);
        } else {
            let composer_focus = self.composer.read(cx).focus_handle(cx);
            window.focus(&composer_focus, cx);
        }
    }

    fn add_terminal_tab_inner(&mut self, shell_override: Option<String>, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let cwd = self.store.active_session().map_or_else(
            || self.store.data.settings.default_cwd.clone(),
            |s| s.cwd.clone(),
        );
        let shell = shell_override.or_else(|| self.store.data.settings.terminal.shell.clone());
        let scrollback = self
            .store
            .data
            .settings
            .terminal
            .scrollback
            .unwrap_or(2000)
            .clamp(200, 50_000) as usize;
        let shell_label = shell.as_deref().and_then(|path| {
            self.store
                .terminal_shells
                .iter()
                .find(|s| s.path == path)
                .map(|s| s.name.clone())
        });

        let cols = self.terminal_cols;
        let rows = self.terminal_rows;
        let state = self.store.terminal_by_chat.entry(sid).or_default();
        state.open = true;
        state.next_seq += 1;
        let seq = state.next_seq;
        let title = match shell_label {
            Some(name) => format!("{name} {seq}"),
            None => format!("Terminal {seq}"),
        };
        let term_id = Uuid::new_v4().to_string();
        let mut tab = TerminalTab::new(term_id.clone(), title, shell.clone(), scrollback);
        tab.buffer.resize(cols, rows);
        state.tabs.push(tab);
        state.active_tab_id = Some(term_id.clone());

        self.spawn_pty(term_id, cwd, cols, rows, shell, cx);
        cx.notify();
    }

    pub fn open_provider_terminal_tab(
        &mut self,
        id_prefix: &str,
        title: String,
        rpc_method: &'static str,
        provider: &str,
        pass_cwd: bool,
        cx: &mut Context<Self>,
    ) {
        self.store.settings_tab = None;
        self.store.route = Route::Chat;
        if self.store.active_session_id.is_none() {
            if let Some(first_id) = self.store.data.sessions.first().map(|s| s.id.clone()) {
                self.store.active_session_id = Some(first_id);
            } else {
                self.new_chat(None, None, cx);
            }
        }
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let cwd = self.store.active_session().map_or_else(
            || self.store.data.settings.default_cwd.clone(),
            |s| s.cwd.clone(),
        );
        let scrollback = self
            .store
            .data
            .settings
            .terminal
            .scrollback
            .unwrap_or(2000)
            .clamp(200, 50_000) as usize;
        let cols = self.terminal_cols;
        let rows = self.terminal_rows;
        let term_id = format!("{id_prefix}-{provider}-{}", Uuid::new_v4());

        let state = self.store.terminal_by_chat.entry(sid).or_default();
        state.open = true;
        let mut tab = TerminalTab::new(term_id.clone(), title, None, scrollback);
        tab.buffer.resize(cols, rows);
        state.tabs.push(tab);
        state.active_tab_id = Some(term_id.clone());
        self.terminal_anim_until = Some(Instant::now() + Duration::from_millis(380));

        let backend = Arc::clone(&self.backend);
        let settings = self.store.data.settings.clone();
        let pid = provider.to_owned();
        let id_for_mode = term_id.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(val) = serde_json::to_value(&settings) {
                let _ = backend
                    .call_async("store:adopt", &[json!({ "settings": val })])
                    .await;
            }
            let mut args = vec![
                Value::String(term_id),
                Value::String(pid),
                json!(cols),
                json!(rows),
            ];
            if pass_cwd {
                args.push(Value::String(cwd));
            }
            match backend.call_async(rpc_method, &args).await {
                Ok(val) if val["mode"].as_str() == Some("pipe") => {
                    let _ = this.update(cx, |app, _cx| {
                        for term in app.store.terminal_by_chat.values_mut() {
                            if let Some(tab) = term.tabs.iter_mut().find(|t| t.id == id_for_mode) {
                                tab.pipe_mode = true;
                            }
                        }
                    });
                }
                Ok(val) if val["mode"].as_str() == Some("missing") => {
                    let _ = this.update(cx, |app, cx| {
                        app.set_toast_tone(
                            "CLI für dieses Terminal wurde nicht gefunden.",
                            crate::state::store::ToastTone::Bad,
                            cx,
                        );
                    });
                }
                Err(err) => {
                    let _ = this.update(cx, |app, cx| {
                        app.set_toast_tone(
                            format!("Terminal: {err}"),
                            crate::state::store::ToastTone::Bad,
                            cx,
                        );
                    });
                }
                _ => {}
            }
        })
        .detach();
        cx.notify();
    }

    pub fn add_terminal_tab(
        &mut self,
        shell_override: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_terminal_tab_inner(shell_override, cx);
        window.focus(&self.terminal_focus, cx);
    }

    fn spawn_pty(
        &self,
        term_id: String,
        cwd: String,
        cols: usize,
        rows: usize,
        shell: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let shell_val = shell.map_or(Value::Null, Value::String);
        let backend = Arc::clone(&self.backend);
        let id_for_mode = term_id.clone();
        cx.spawn(async move |this, cx| {
            let res = backend
                .call_async(
                    "term:create",
                    &[
                        Value::String(term_id),
                        Value::String(cwd),
                        json!(cols),
                        json!(rows),
                        Value::Null,
                        shell_val,
                    ],
                )
                .await;
            match res {
                Ok(val) if val["mode"].as_str() == Some("pipe") => {
                    let _ = this.update(cx, |app, _cx| {
                        for term in app.store.terminal_by_chat.values_mut() {
                            if let Some(tab) = term.tabs.iter_mut().find(|t| t.id == id_for_mode) {
                                tab.pipe_mode = true;
                            }
                        }
                    });
                }
                Err(err) => {
                    let _ = this.update(cx, |app, cx| {
                        app.set_toast(format!("Terminal: {err}"), cx);
                    });
                }
                _ => {}
            }
        })
        .detach();
    }

    pub fn select_terminal_tab(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sid) = self.store.active_session_id.as_ref() else {
            return;
        };
        if let Some(state) = self.store.terminal_by_chat.get_mut(sid)
            && state.tabs.iter().any(|t| t.id == tab_id)
        {
            state.active_tab_id = Some(tab_id.to_owned());
            self.terminal_scroll.scroll_to_bottom();
            window.focus(&self.terminal_focus, cx);
            cx.notify();
        }
    }

    pub fn close_terminal_tab(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let _ = self.term_tx.send(TermOp::Kill {
            id: tab_id.to_owned(),
        });

        let Some(state) = self.store.terminal_by_chat.get_mut(&sid) else {
            return;
        };
        let prev_idx = state.tabs.iter().position(|t| t.id == tab_id);
        state.tabs.retain(|t| t.id != tab_id);
        if state.tabs.is_empty() {
            state.open = false;
            state.active_tab_id = None;
            self.terminal_anim_until = Some(Instant::now() + Duration::from_millis(380));
            let composer_focus = self.composer.read(cx).focus_handle(cx);
            window.focus(&composer_focus, cx);
            cx.notify();
            return;
        }
        if state.active_tab_id.as_deref() == Some(tab_id) {
            let next_idx = prev_idx
                .unwrap_or(0)
                .saturating_sub(1)
                .min(state.tabs.len() - 1);
            state.active_tab_id = state.tabs.get(next_idx).map(|t| t.id.clone());
        }
        window.focus(&self.terminal_focus, cx);
        cx.notify();
    }

    pub fn restart_active_terminal_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let cwd = self.store.active_session().map_or_else(
            || self.store.data.settings.default_cwd.clone(),
            |s| s.cwd.clone(),
        );
        let scrollback = self
            .store
            .data
            .settings
            .terminal
            .scrollback
            .unwrap_or(2000)
            .clamp(200, 50_000) as usize;
        let cols = self.terminal_cols;
        let rows = self.terminal_rows;

        let Some(state) = self.store.terminal_by_chat.get_mut(&sid) else {
            self.add_terminal_tab(None, window, cx);
            return;
        };
        let Some(tab) = state.active_tab_mut() else {
            self.add_terminal_tab(None, window, cx);
            return;
        };
        let old_id = tab.id.clone();
        let title = tab.title.clone();
        let shell = tab.shell.clone();
        let new_id = Uuid::new_v4().to_string();
        let mut fresh = TerminalTab::new(new_id.clone(), title, shell.clone(), scrollback);
        fresh.buffer.resize(cols, rows);
        *tab = fresh;
        state.active_tab_id = Some(new_id.clone());

        let _ = self.term_tx.send(TermOp::Kill { id: old_id });
        self.spawn_pty(new_id, cwd, cols, rows, shell, cx);
        window.focus(&self.terminal_focus, cx);
        cx.notify();
    }

    pub fn send_terminal_raw(&mut self, raw: &str, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let Some(tab) = self
            .store
            .terminal_by_chat
            .get_mut(&sid)
            .and_then(|t| t.active_tab_mut())
        else {
            return;
        };
        self.terminal_sel_anchor = None;
        self.terminal_sel_head = None;
        if tab.pipe_mode {
            crate::shell::terminal_popout::echo_pipe_input(&mut tab.buffer, raw);
            cx.notify();
        }
        let _ = self.term_tx.send(TermOp::Write {
            id: tab.id.clone(),
            data: raw.to_owned(),
        });
    }

    pub fn paste_into_active_terminal(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let Some(text) = item.text() else {
            return;
        };
        let bracketed = self
            .store
            .active_session_id
            .as_ref()
            .and_then(|sid| self.store.terminal_by_chat.get(sid))
            .and_then(|t| t.active_tab())
            .is_some_and(|tab| tab.buffer.bracketed_paste);
        let payload = terminal::format_paste_payload(&text, bracketed);
        self.send_terminal_raw(&payload, cx);
        self.terminal_scroll.scroll_to_bottom();
    }

    pub fn handle_terminal_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.to_ascii_lowercase();
        let mods = ev.keystroke.modifiers;
        let primary = mods.control || mods.platform;

        if primary && !mods.shift && !mods.alt && matches!(key.as_str(), "`" | "^" | "dead" | "°")
        {
            self.toggle_terminal(window, cx);
            cx.stop_propagation();
            return;
        }
        if primary && mods.shift {
            match key.as_str() {
                "c" => {
                    self.copy_active_terminal_output(cx);
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste_into_active_terminal(cx);
                    cx.stop_propagation();
                    return;
                }
                "t" => {
                    self.add_terminal_tab(None, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "k" => {
                    self.clear_active_terminal(cx);
                    cx.stop_propagation();
                    return;
                }
                "w" => {
                    if let Some(tid) = self
                        .store
                        .active_session_id
                        .as_ref()
                        .and_then(|sid| self.store.terminal_by_chat.get(sid))
                        .and_then(|t| t.active_tab_id.clone())
                    {
                        self.close_terminal_tab(&tid, window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if primary && !mods.alt && matches!(key.as_str(), "pageup" | "pagedown") {
            let delta = if key == "pageup" { -1 } else { 1 };
            self.cycle_terminal_tab(delta, cx);
            cx.stop_propagation();
            return;
        }
        if mods.shift && key == "insert" {
            self.paste_into_active_terminal(cx);
            cx.stop_propagation();
            return;
        }
        let app_cursor = self
            .store
            .active_session_id
            .as_ref()
            .and_then(|sid| self.store.terminal_by_chat.get(sid))
            .and_then(|t| t.active_tab())
            .is_some_and(|tab| tab.buffer.app_cursor_keys);
        if let Some(encoded) = terminal::encode_terminal_key(ev, app_cursor) {
            self.terminal_follow_bottom = true;
            self.send_terminal_raw(&encoded, cx);
            self.terminal_scroll.scroll_to_bottom();
            cx.stop_propagation();
        }
    }

    pub fn clear_active_terminal(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        if let Some(tab) = self
            .store
            .terminal_by_chat
            .get_mut(&sid)
            .and_then(|t| t.active_tab_mut())
        {
            tab.buffer.clear_scrollback_and_screen();
            cx.notify();
        }
    }

    pub fn cycle_terminal_tab(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let Some(term) = self.store.terminal_by_chat.get_mut(&sid) else {
            return;
        };
        let count = term.tabs.len();
        if count <= 1 {
            return;
        }
        let cur = term
            .active_tab_id
            .as_deref()
            .and_then(|id| term.tabs.iter().position(|t| t.id == id))
            .unwrap_or(0);
        let next = (cur as isize + delta).rem_euclid(count as isize) as usize;
        term.active_tab_id = term.tabs.get(next).map(|t| t.id.clone());
        cx.notify();
    }

    pub fn save_custom_shell_from_input(&mut self, cx: &mut Context<Self>) {
        let val = self.settings_shell_input.read(cx).text().trim().to_owned();
        if !val.is_empty() && !std::path::Path::new(&val).exists() {
            self.set_toast_tone(
                format!("Shell-Pfad nicht gefunden: {val}"),
                crate::state::store::ToastTone::Warn,
                cx,
            );
            return;
        }
        self.store.data.settings.terminal.shell = if val.is_empty() { None } else { Some(val) };
        self.store.mark_settings_dirty();
        self.broadcast_popout_terminal_style();
        self.set_toast_tone(
            "Terminal-Shell gespeichert.",
            crate::state::store::ToastTone::Ok,
            cx,
        );
    }

    pub fn copy_active_terminal_output(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.store.active_session_id.as_ref() else {
            return;
        };
        let max_visible = self
            .store
            .data
            .settings
            .terminal
            .scrollback
            .unwrap_or(2000)
            .clamp(200, 50_000) as usize;
        let sel = self.terminal_selection_range();
        let Some(text) = self
            .store
            .terminal_by_chat
            .get(sid)
            .and_then(|t| t.active_tab())
            .map(|tab| {
                if let Some((lo, hi)) = sel {
                    let lines = tab.buffer.visible_lines_cached(max_visible);
                    crate::shell::terminal_popout::selected_lines_plain_text(&lines, lo, hi)
                } else {
                    tab.buffer.plain_text()
                }
            })
        else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.set_toast(
            if sel.is_some() {
                "Auswahl kopiert."
            } else {
                "Terminal-Ausgabe kopiert."
            },
            cx,
        );
    }

    pub fn apply_terminal_grid_size(&mut self, cols: usize, rows: usize, cx: &mut Context<Self>) {
        if self.terminal_cols == cols && self.terminal_rows == rows {
            return;
        }
        self.terminal_cols = cols;
        self.terminal_rows = rows;
        let Some(sid) = self.store.active_session_id.clone() else {
            return;
        };
        let Some(state) = self.store.terminal_by_chat.get_mut(&sid) else {
            return;
        };
        for tab in &mut state.tabs {
            tab.buffer.resize(cols, rows);
            let _ = self.term_tx.send(TermOp::Resize {
                id: tab.id.clone(),
                cols,
                rows,
            });
        }
        cx.notify();
    }

    pub fn open_terminal_popout_window(&mut self, cx: &mut Context<Self>) {
        let cwd = self.store.active_session().map_or_else(
            || self.store.data.settings.default_cwd.clone(),
            |s| s.cwd.clone(),
        );
        let theme = self.theme;
        let settings = self.store.data.settings.terminal.clone();
        let shells = self.store.terminal_shells.clone();
        let backend = Arc::clone(&self.backend);
        let term_tx = self.term_tx.clone();
        let sinks = Arc::clone(&self.popout_term_sinks);
        let (event_tx, event_rx) = event_channel::<PopoutTermEvent>();

        let popout_spec = window_state::terminal_popout_spec();
        let initial_geometry = window_state::resolve_initial_geometry(
            window_state::load_terminal_popout_geometry(),
            popout_spec,
            window_state::max_display_size(cx),
        );
        let options = WindowOptions {
            window_bounds: Some(window_state::build_window_bounds(initial_geometry, cx)),
            window_min_size: Some(size(px(popout_spec.min_width), px(popout_spec.min_height))),
            window_decorations: Some(WindowDecorations::Client),
            is_resizable: true,
            app_id: Some("de.eztxm.quorum".to_owned()),
            titlebar: Some(TitlebarOptions {
                title: Some("Quorum Terminal".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            ..Default::default()
        };

        let open_task = cx.open_window(options, move |window, cx| {
            window.set_client_inset(frame::CLIENT_INSET);
            window.set_rem_size(rem_size_for_scale(cx.text_scale_factor()));
            let entity = cx.new(|cx| {
                let mut popout = PopoutTerminalWindow::new(
                    PopoutTerminalConfig {
                        cwd,
                        theme,
                        settings,
                        shells,
                        backend,
                        term_tx,
                        sinks,
                        event_tx,
                        event_rx,
                        initial_geometry,
                    },
                    cx,
                );
                popout.attach_window_bounds_observer(window, cx);
                popout
            });
            let weak_close = entity.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                let _ = weak_close.update(cx, |win, _cx| {
                    win.save_window_geometry_now(window);
                });
                true
            });
            let focus = entity.read(cx).focus_handle_ref();
            window.focus(&focus, cx);
            entity
        });
        cx.spawn(async move |_this, _cx| {
            if let Err(err) = open_task.await {
                eprintln!("Quorum GPUI terminal popout open_window failed: {err:#}");
            }
        })
        .detach();
    }
}

pub(super) fn spawn_terminal_worker(backend: Arc<Backend>) -> mpsc::Sender<TermOp> {
    let (tx, rx) = mpsc::channel::<TermOp>();
    thread::spawn(move || {
        while let Ok(op) = rx.recv() {
            match op {
                TermOp::Write { id, data } => {
                    let _ = backend.call("term:write", &[Value::String(id), Value::String(data)]);
                }
                TermOp::Resize { id, cols, rows } => {
                    let _ = backend.call(
                        "term:resize",
                        &[Value::String(id), json!(cols), json!(rows)],
                    );
                }
                TermOp::Kill { id } => {
                    let _ = backend.call("term:kill", &[Value::String(id)]);
                }
            }
        }
    });
    tx
}
