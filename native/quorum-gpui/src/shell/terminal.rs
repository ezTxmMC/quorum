use crate::app::{PopoutTermEvent, QuorumApp, TermOp};
use crate::shell::frame;
use crate::state::backend::Backend;
use crate::state::models::{ShellInfo, TerminalSettings};
use crate::state::queue::EventReceiver;
use crate::state::store::{Route, TerminalState, TerminalTab};
use crate::theme::{Theme, em, rem_size_for_scale, with_alpha};
use crate::ui::ansi::{
    AnsiColor, Cell, ResolvedTermTheme, StyledLine, StyledSpan, resolve_terminal_theme,
    terminal_font,
};
use crate::ui::icons::icon;
use crate::ui::motion::{SPRING_SMOOTH, chevron_indicator, spring_phase};
use crate::ui::primitives::{anchored_above_popover, badge, h_divider, icon_btn, island_float};
use gpui::{
    AnimationExt, AnyElement, ClipboardItem, Context, Empty, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, MouseButton, ScrollHandle, SharedString, Window, canvas, div, prelude::*, px,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct TerminalResizeDrag;

pub fn render_terminal_drawer(
    app: &QuorumApp,
    window: &Window,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let sid_term = app
        .store
        .active_session_id
        .as_ref()
        .and_then(|sid| app.store.terminal_by_chat.get(sid));
    let open = app.store.route == Route::Chat && sid_term.is_some_and(|t| t.open);
    let animating_close = !open
        && app.store.route == Route::Chat
        && app
            .terminal_anim_until
            .is_some_and(|until| Instant::now() < until);
    let target_h = app.terminal_height;

    if !open && !animating_close {
        return div()
            .w_full()
            .flex_shrink_0()
            .overflow_hidden()
            .with_spring(
                "terminal-drawer-slide",
                spring_phase(SPRING_SMOOTH, false),
                move |el, p| el.h(em(target_h * p.0.max(0.0))),
            )
            .into_any_element();
    }
    let Some(term) = sid_term else {
        return div().into_any_element();
    };

    let theme = &app.theme;
    let term_settings = &app.store.data.settings.terminal;
    let resolved_theme = resolve_terminal_theme(term_settings.theme.as_deref(), theme);
    let font = terminal_font(term_settings.font_family.as_deref());
    let font_size = term_settings.font_size.unwrap_or(13.0);
    let line_height = term_settings.line_height.unwrap_or(1.35);
    let cursor_style = term_settings.cursor_style.as_deref().unwrap_or("block");
    let cursor_blink = term_settings.cursor_blink.unwrap_or(true);
    let active_tab = term.active_tab();
    let active_tab_id = active_tab.map(|t| t.id.clone());
    let active_exited = active_tab.is_some_and(|t| t.exited);
    let active_exit_code = active_tab.and_then(|t| t.exit_code);
    let focused = app.terminal_focus.is_focused(window);
    let lines: Vec<StyledLine> = active_tab
        .map(|tab| tab.buffer.visible_lines(300))
        .unwrap_or_default();

    let measurer = build_grid_measurer(
        font.clone(),
        font_size,
        line_height,
        Arc::clone(&app.terminal_measured_size),
        {
            let weak = cx.entity().downgrade();
            Arc::new(move |cols, rows, window, cx| {
                let weak_inner = weak.clone();
                window.defer(cx, move |_win, cx| {
                    let _ = weak_inner.update(cx, |app, cx| {
                        app.apply_terminal_grid_size(cols, rows, cx);
                    });
                });
            })
        },
    );

    let inner = div()
        .relative()
        .w_full()
        .h(em(target_h))
        .bg(resolved_theme.bg)
        .border_t_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .flex_shrink_0()
        .child(render_resize_handle(theme, app.terminal_resizing))
        .child(render_terminal_header(
            app,
            term,
            active_tab_id.as_deref(),
            active_exited,
            active_exit_code,
            cx,
        ))
        .child(
            div()
                .id("term-interactive-canvas")
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .bg(resolved_theme.bg)
                .cursor_text()
                .track_focus(&app.terminal_focus)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, win, cx| {
                        this.terminal_shell_menu_open = false;
                        win.focus(&this.terminal_focus, cx);
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, _ev, win, cx| {
                        win.focus(&this.terminal_focus, cx);
                        this.paste_into_active_terminal(cx);
                    }),
                )
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, win, cx| {
                    this.handle_terminal_key_down(ev, win, cx);
                }))
                .child(measurer)
                .child(render_terminal_viewport(
                    "term-output-scroll",
                    &app.terminal_scroll,
                    lines,
                    &resolved_theme,
                    &font,
                    font_size,
                    line_height,
                    focused,
                    cursor_style,
                    cursor_blink,
                )),
        );

    div()
        .w_full()
        .flex_shrink_0()
        .overflow_hidden()
        .child(inner)
        .with_spring(
            "terminal-drawer-slide",
            spring_phase(SPRING_SMOOTH, open),
            move |el, p| {
                let phase = p.0.clamp(0.0, 1.0);
                el.h(em(target_h * phase)).opacity(phase)
            },
        )
        .into_any_element()
}

fn render_resize_handle(theme: &Theme, resizing: bool) -> AnyElement {
    let accent = theme.accent;
    div()
        .id("term-resize-handle")
        .group("term-resize-edge")
        .absolute()
        .top(px(-3.0))
        .left_0()
        .right_0()
        .h(px(7.0))
        .cursor_row_resize()
        .on_drag(TerminalResizeDrag, |_drag, _offset, _win, cx| {
            cx.new(|_| Empty)
        })
        .flex()
        .items_center()
        .child(
            div()
                .w_full()
                .h(px(1.5))
                .bg(if resizing {
                    with_alpha(accent, 0.75)
                } else {
                    gpui::transparent_black()
                })
                .group_hover("term-resize-edge", move |s| s.bg(with_alpha(accent, 0.65))),
        )
        .into_any_element()
}

fn render_terminal_header(
    app: &QuorumApp,
    term: &TerminalState,
    active_tab_id: Option<&str>,
    active_exited: bool,
    active_exit_code: Option<i32>,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let shells = &app.store.terminal_shells;

    div()
        .w_full()
        .h(em(32.0))
        .px(em(10.0))
        .bg(theme.surface)
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .gap(em(6.0))
        .flex_shrink_0()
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
                .children(term.tabs.iter().map(|tab| {
                    let selected = active_tab_id == Some(tab.id.as_str());
                    let tab_id_sel = tab.id.clone();
                    let tab_id_close = tab.id.clone();
                    let group_id = SharedString::from(format!("ttab-{}", tab.id));

                    div()
                        .group(group_id.clone())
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
                                .id(SharedString::from(format!("term-tab-sel-{}", tab.id)))
                                .flex()
                                .items_center()
                                .gap(em(5.5))
                                .max_w(em(148.0))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _ev, win, cx| {
                                    this.select_terminal_tab(&tab_id_sel, win, cx);
                                }))
                                .child(icon(
                                    "square-terminal",
                                    12.0,
                                    if tab.exited {
                                        theme.subtle
                                    } else if selected {
                                        theme.text
                                    } else {
                                        theme.muted
                                    },
                                ))
                                .child(
                                    div()
                                        .text_size(em(11.5))
                                        .text_color(if selected { theme.text } else { theme.muted })
                                        .truncate()
                                        .child(SharedString::from(tab.title.clone())),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("term-tab-close-{}", tab.id)))
                                .w(em(16.0))
                                .h(em(16.0))
                                .rounded(em(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .opacity(if selected { 0.65 } else { 0.0 })
                                .group_hover(group_id, |s| s.opacity(1.0))
                                .hover(|s| s.bg(theme.hover).opacity(1.0))
                                .on_click(cx.listener(move |this, _ev, win, cx| {
                                    this.close_terminal_tab(&tab_id_close, win, cx);
                                }))
                                .child(icon("x", 10.5, theme.muted)),
                        )
                }))
                .child(
                    icon_btn(theme, 24.0)
                        .id("term-add-tab")
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.add_terminal_tab(None, win, cx);
                        }))
                        .child(icon("plus", 13.0, theme.muted)),
                )
                .when(shells.len() > 1, |row| {
                    row.child(
                        div()
                            .relative()
                            .child(
                                icon_btn(theme, 24.0)
                                    .id("term-shell-menu-btn")
                                    .bg(if app.terminal_shell_menu_open {
                                        theme.hover
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.terminal_shell_menu_open =
                                            !this.terminal_shell_menu_open;
                                        cx.notify();
                                    }))
                                    .child(chevron_indicator(
                                        app.terminal_shell_menu_open,
                                        theme.muted,
                                    )),
                            )
                            .when(app.terminal_shell_menu_open, |anchor| {
                                anchor.child(anchored_above_popover(
                                    "term-shell-popover",
                                    render_shell_picker_card(app, cx),
                                ))
                            }),
                    )
                })
                .when(active_exited, |row| {
                    let msg = match active_exit_code {
                        Some(code) if code != 0 => format!("beendet ({code})"),
                        _ => "beendet".to_owned(),
                    };
                    row.child(badge(theme, msg, theme.warn, theme.warn_soft))
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(2.0))
                .flex_shrink_0()
                .child(
                    icon_btn(theme, 24.0)
                        .id("term-restart")
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.restart_active_terminal_tab(win, cx);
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
                        .id("term-popout")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.open_terminal_popout_window(cx);
                        }))
                        .child(icon("app-window", 13.0, theme.muted)),
                )
                .child(
                    icon_btn(theme, 24.0)
                        .id("term-close")
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.toggle_terminal(win, cx);
                        }))
                        .child(icon("x", 13.0, theme.muted)),
                ),
        )
        .into_any_element()
}

fn render_shell_picker_card(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let default_shell = app.store.data.settings.terminal.shell.as_deref();
    let shells = app.store.terminal_shells.clone();

    island_float(theme)
        .w(em(224.0))
        .p(em(5.0))
        .rounded(theme.radius)
        .flex()
        .flex_col()
        .gap(em(2.0))
        .child(
            div()
                .px(em(8.0))
                .pt(em(4.0))
                .pb(em(3.0))
                .text_size(em(10.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.subtle)
                .child("NEUES TERMINAL MIT …"),
        )
        .children(shells.into_iter().map(|sh| {
            let is_default = default_shell == Some(sh.path.as_str());
            let path = sh.path.clone();
            div()
                .id(SharedString::from(format!("term-new-sh-{}", sh.id)))
                .w_full()
                .px(em(8.0))
                .py(em(6.0))
                .rounded(theme.radius_sm)
                .flex()
                .items_center()
                .justify_between()
                .gap(em(8.0))
                .cursor_pointer()
                .bg(if is_default {
                    theme.active
                } else {
                    gpui::transparent_black()
                })
                .hover(|s| s.bg(theme.hover))
                .on_click(cx.listener(move |this, _ev, win, cx| {
                    this.terminal_shell_menu_open = false;
                    this.add_terminal_tab(Some(path.clone()), win, cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(7.0))
                        .min_w_0()
                        .child(icon("square-terminal", 13.0, theme.muted))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(em(12.0))
                                        .text_color(theme.text)
                                        .child(SharedString::from(sh.name)),
                                )
                                .child(
                                    div()
                                        .text_size(em(10.0))
                                        .text_color(theme.subtle)
                                        .truncate()
                                        .child(SharedString::from(sh.path)),
                                ),
                        ),
                )
                .when(is_default, |row| {
                    row.child(icon("check", 12.5, theme.accent))
                })
        }))
        .child(div().my(em(3.0)).child(h_divider(theme)))
        .child(
            div()
                .id("term-pin-current-shell")
                .w_full()
                .px(em(8.0))
                .py(em(6.0))
                .rounded(theme.radius_sm)
                .flex()
                .items_center()
                .gap(em(7.0))
                .cursor_pointer()
                .text_size(em(11.5))
                .text_color(theme.muted)
                .hover(|s| s.bg(theme.hover).text_color(theme.text))
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    this.terminal_shell_menu_open = false;
                    let active_shell = this
                        .store
                        .active_session_id
                        .as_ref()
                        .and_then(|sid| this.store.terminal_by_chat.get(sid))
                        .and_then(|t| t.active_tab())
                        .and_then(|tab| tab.shell.clone())
                        .or_else(|| this.store.terminal_shells.first().map(|s| s.path.clone()));
                    if let Some(sh) = active_shell {
                        this.store.data.settings.terminal.shell = Some(sh.clone());
                        this.settings_shell_input
                            .update(cx, |i, cx| i.set_text(sh, cx));
                        this.store.mark_dirty();
                        this.set_toast("Aktuelle Shell als Standard gesetzt.", cx);
                    }
                }))
                .child(icon("pin", 12.5, theme.muted))
                .child("Aktuelle Shell als Standard"),
        )
        .into_any_element()
}

type GridResizeCallback = Arc<dyn Fn(usize, usize, &mut Window, &mut gpui::App)>;

fn build_grid_measurer(
    font: gpui::Font,
    font_size: f32,
    line_height: f32,
    measured: Arc<Mutex<(usize, usize)>>,
    on_resize: GridResizeCallback,
) -> AnyElement {
    canvas(
        move |bounds, window, cx| {
            let width_px: f32 = bounds.size.width.into();
            let height_px: f32 = bounds.size.height.into();
            if width_px < 40.0 || height_px < 24.0 {
                return;
            }
            let rem_px: f32 = window.rem_size().into();
            let scale = (rem_px / 16.0).clamp(0.75, 3.0);
            let font_px = px(font_size * scale);
            let font_id = window.text_system().resolve_font(&font);
            let cell_w = window
                .text_system()
                .advance(font_id, font_px, 'M')
                .map(|sz| f32::from(sz.width))
                .unwrap_or(font_size * scale * 0.6)
                .max(4.0);
            let cell_h = (font_size * line_height * scale).max(8.0);
            let pad_x = 18.0 * scale;
            let pad_y = 10.0 * scale;
            let cols = (((width_px - pad_x).max(40.0)) / cell_w).floor() as usize;
            let rows = (((height_px - pad_y).max(20.0)) / cell_h).floor() as usize;
            let cols = cols.clamp(20, 300);
            let rows = rows.clamp(4, 120);

            let changed = if let Ok(mut guard) = measured.lock() {
                if *guard != (cols, rows) {
                    *guard = (cols, rows);
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if changed {
                on_resize(cols, rows, window, cx);
            }
        },
        |_bounds, _state, _window, _cx| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_terminal_viewport(
    scroll_id: &'static str,
    scroll_handle: &ScrollHandle,
    lines: Vec<StyledLine>,
    term_theme: &ResolvedTermTheme,
    font: &gpui::Font,
    font_size: f32,
    line_height: f32,
    focused: bool,
    cursor_style: &str,
    cursor_blink: bool,
) -> AnyElement {
    let row_h = font_size * line_height;
    div()
        .id(scroll_id)
        .track_scroll(scroll_handle)
        .size_full()
        .px(em(9.0))
        .py(em(5.0))
        .overflow_y_scroll()
        .font(font.clone())
        .text_size(em(font_size))
        .line_height(em(row_h))
        .text_color(term_theme.fg)
        .flex()
        .flex_col()
        .children(lines.into_iter().map(|line| {
            render_styled_line(
                &line,
                term_theme,
                focused,
                cursor_style,
                cursor_blink,
                row_h,
            )
        }))
        .into_any_element()
}

fn render_styled_line(
    line: &StyledLine,
    term_theme: &ResolvedTermTheme,
    focused: bool,
    cursor_style: &str,
    cursor_blink: bool,
    row_h: f32,
) -> AnyElement {
    if line.is_empty() {
        return div().h(em(row_h)).flex_shrink_0().into_any_element();
    }

    div()
        .w_full()
        .h(em(row_h))
        .flex_shrink_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .children(
            line.before_cursor
                .iter()
                .map(|span| render_span(span, term_theme)),
        )
        .when_some(line.cursor_cell, |row, cell| {
            row.child(render_cursor_cell(
                cell,
                term_theme,
                focused,
                cursor_style,
                cursor_blink,
                row_h,
            ))
        })
        .children(
            line.after_cursor
                .iter()
                .map(|span| render_span(span, term_theme)),
        )
        .into_any_element()
}

fn render_span(span: &StyledSpan, term_theme: &ResolvedTermTheme) -> AnyElement {
    let (fg, bg) = resolve_cell_colors(span.style, term_theme);
    div()
        .whitespace_nowrap()
        .text_color(fg)
        .when_some(bg, |d, color| d.bg(color))
        .when(span.style.bold, |d| d.font_weight(FontWeight::BOLD))
        .when(span.style.italic, |d| d.italic())
        .when(span.style.underline, |d| d.underline())
        .child(SharedString::from(span.text.clone()))
        .into_any_element()
}

fn resolve_cell_colors(
    style: crate::ui::ansi::CellStyle,
    term_theme: &ResolvedTermTheme,
) -> (gpui::Hsla, Option<gpui::Hsla>) {
    let mut fg = style.fg.resolve(term_theme, term_theme.fg);
    let mut bg = match style.bg {
        AnsiColor::Default => None,
        other => Some(other.resolve(term_theme, term_theme.bg)),
    };
    if style.inverse {
        let prev_fg = fg;
        fg = bg.unwrap_or(term_theme.bg);
        bg = Some(prev_fg);
    }
    if style.dim {
        fg = with_alpha(fg, 0.58);
    }
    (fg, bg)
}

fn render_cursor_cell(
    cell: Cell,
    term_theme: &ResolvedTermTheme,
    focused: bool,
    cursor_style: &str,
    cursor_blink: bool,
    row_h: f32,
) -> AnyElement {
    let ch_str = SharedString::from(cell.ch.to_string());
    let (cell_fg, cell_bg) = resolve_cell_colors(cell.style, term_theme);

    if !focused {
        return div()
            .h(em(row_h))
            .whitespace_nowrap()
            .border_1()
            .border_color(term_theme.cursor)
            .text_color(cell_fg)
            .when_some(cell_bg, |d, color| d.bg(color))
            .child(ch_str)
            .into_any_element();
    }

    let base = match cursor_style {
        "bar" => div()
            .h(em(row_h))
            .whitespace_nowrap()
            .border_l_2()
            .border_color(term_theme.cursor)
            .text_color(cell_fg)
            .when_some(cell_bg, |d, color| d.bg(color))
            .child(ch_str),
        "underline" => div()
            .h(em(row_h))
            .whitespace_nowrap()
            .border_b_2()
            .border_color(term_theme.cursor)
            .text_color(cell_fg)
            .when_some(cell_bg, |d, color| d.bg(color))
            .child(ch_str),
        _ => div()
            .h(em(row_h))
            .whitespace_nowrap()
            .bg(term_theme.cursor)
            .text_color(term_theme.bg)
            .when(cell.style.bold, |d| d.font_weight(FontWeight::BOLD))
            .child(ch_str),
    };

    if cursor_blink {
        return base
            .with_animation(
                "term-live-cursor",
                gpui::Animation::new(Duration::from_millis(1060))
                    .repeat()
                    .with_easing(gpui::pulsating_between(0.28, 1.0))
                    .with_max_fps(20.0),
                |el, alpha| el.opacity(alpha.clamp(0.28, 1.0)),
            )
            .into_any_element();
    }
    base.into_any_element()
}

pub fn format_paste_payload(text: &str, bracketed_paste: bool) -> String {
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed_paste {
        return format!("\x1b[200~{normalized}\x1b[201~");
    }
    normalized
}

pub fn encode_terminal_key(ev: &KeyDownEvent, app_cursor_keys: bool) -> Option<String> {
    let key = ev.keystroke.key.as_str();
    let mods = ev.keystroke.modifiers;

    if mods.control
        && !mods.alt
        && !mods.platform
        && let Some(seq) = encode_ctrl_key(key, mods.shift)
    {
        return Some(seq);
    }

    if let Some(seq) = encode_special_key(key, mods, app_cursor_keys) {
        return Some(seq);
    }

    if let Some(ch) = ev.keystroke.key_char.as_deref()
        && !ch.is_empty()
        && !ch.chars().all(char::is_control)
    {
        // AltGr on European layouts delivers the composed symbol in `key_char` (distinct from `key`).
        if mods.alt && ch == key && !mods.control && !mods.platform {
            return Some(format!("\x1b{ch}"));
        }
        return Some(ch.to_owned());
    }

    if mods.alt
        && !mods.control
        && !mods.platform
        && key.chars().count() == 1
        && !key.chars().all(char::is_control)
    {
        let ch = if mods.shift {
            key.to_uppercase()
        } else {
            key.to_owned()
        };
        return Some(format!("\x1b{ch}"));
    }

    if !mods.control
        && !mods.alt
        && !mods.platform
        && !mods.function
        && key.chars().count() == 1
        && !key.chars().all(char::is_control)
    {
        return Some(if mods.shift {
            key.to_uppercase()
        } else {
            key.to_owned()
        });
    }

    None
}

fn encode_ctrl_key(key: &str, shift: bool) -> Option<String> {
    if key == "space" || key == "@" || (key == "2" && shift) {
        return Some("\x00".to_owned());
    }
    match key {
        "[" => return Some("\x1b".to_owned()),
        "\\" => return Some("\x1c".to_owned()),
        "]" => return Some("\x1d".to_owned()),
        "^" | "6" if shift || key == "^" => return Some("\x1e".to_owned()),
        "_" | "-" if shift || key == "_" => return Some("\x1f".to_owned()),
        "backspace" => return Some("\x17".to_owned()),
        "left" => return Some("\x1b[1;5D".to_owned()),
        "right" => return Some("\x1b[1;5C".to_owned()),
        "up" => return Some("\x1b[1;5A".to_owned()),
        "down" => return Some("\x1b[1;5B".to_owned()),
        "home" => return Some("\x1b[1;5H".to_owned()),
        "end" => return Some("\x1b[1;5F".to_owned()),
        "delete" => return Some("\x1b[3;5~".to_owned()),
        _ => {}
    }
    if !shift && key.len() == 1 {
        let byte = key.as_bytes()[0].to_ascii_lowercase();
        if byte.is_ascii_lowercase() {
            let ctrl = (byte - b'a') + 1;
            return Some((ctrl as char).to_string());
        }
    }
    None
}

fn encode_special_key(key: &str, mods: gpui::Modifiers, app_cursor_keys: bool) -> Option<String> {
    let mod_param = xterm_modifier_param(mods);
    match key {
        "enter" => Some(if mods.alt { "\x1b\r" } else { "\r" }.to_owned()),
        "backspace" => Some(if mods.alt { "\x1b\x7f" } else { "\x7f" }.to_owned()),
        "tab" => Some(if mods.shift { "\x1b[Z" } else { "\t" }.to_owned()),
        "escape" => Some("\x1b".to_owned()),
        "space" => Some(if mods.alt { "\x1b " } else { " " }.to_owned()),
        "up" => Some(encode_cursor_key('A', mod_param, app_cursor_keys)),
        "down" => Some(encode_cursor_key('B', mod_param, app_cursor_keys)),
        "right" => Some(encode_cursor_key('C', mod_param, app_cursor_keys)),
        "left" => Some(encode_cursor_key('D', mod_param, app_cursor_keys)),
        "home" => Some(encode_cursor_key('H', mod_param, app_cursor_keys)),
        "end" => Some(encode_cursor_key('F', mod_param, app_cursor_keys)),
        "insert" => Some(encode_tilde_key(2, mod_param)),
        "delete" => Some(encode_tilde_key(3, mod_param)),
        "pageup" => Some(encode_tilde_key(5, mod_param)),
        "pagedown" => Some(encode_tilde_key(6, mod_param)),
        "f1" => Some(encode_ss3_or_csi('P', mod_param)),
        "f2" => Some(encode_ss3_or_csi('Q', mod_param)),
        "f3" => Some(encode_ss3_or_csi('R', mod_param)),
        "f4" => Some(encode_ss3_or_csi('S', mod_param)),
        "f5" => Some(encode_tilde_key(15, mod_param)),
        "f6" => Some(encode_tilde_key(17, mod_param)),
        "f7" => Some(encode_tilde_key(18, mod_param)),
        "f8" => Some(encode_tilde_key(19, mod_param)),
        "f9" => Some(encode_tilde_key(20, mod_param)),
        "f10" => Some(encode_tilde_key(21, mod_param)),
        "f11" => Some(encode_tilde_key(23, mod_param)),
        "f12" => Some(encode_tilde_key(24, mod_param)),
        _ => None,
    }
}

fn xterm_modifier_param(mods: gpui::Modifiers) -> Option<u8> {
    let mut code: u8 = 1;
    if mods.shift {
        code += 1;
    }
    if mods.alt {
        code += 2;
    }
    if mods.control {
        code += 4;
    }
    if code > 1 { Some(code) } else { None }
}

fn encode_cursor_key(letter: char, mod_param: Option<u8>, app_cursor_keys: bool) -> String {
    if let Some(m) = mod_param {
        return format!("\x1b[1;{m}{letter}");
    }
    if app_cursor_keys {
        return format!("\x1bO{letter}");
    }
    format!("\x1b[{letter}")
}

fn encode_ss3_or_csi(letter: char, mod_param: Option<u8>) -> String {
    if let Some(m) = mod_param {
        return format!("\x1b[1;{m}{letter}");
    }
    format!("\x1bO{letter}")
}

fn encode_tilde_key(code: u8, mod_param: Option<u8>) -> String {
    if let Some(m) = mod_param {
        return format!("\x1b[{code};{m}~");
    }
    format!("\x1b[{code}~")
}

pub struct PopoutTerminalWindow {
    cwd: String,
    theme: Theme,
    settings: TerminalSettings,
    shells: Vec<ShellInfo>,
    backend: Arc<Backend>,
    term_tx: mpsc::Sender<TermOp>,
    sinks: Arc<Mutex<HashMap<String, crate::state::queue::EventSender<PopoutTermEvent>>>>,
    event_tx: crate::state::queue::EventSender<PopoutTermEvent>,
    state: TerminalState,
    focus: FocusHandle,
    scroll: ScrollHandle,
    measured_size: Arc<Mutex<(usize, usize)>>,
    cols: usize,
    rows: usize,
}

impl PopoutTerminalWindow {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cwd: String,
        theme: Theme,
        settings: TerminalSettings,
        shells: Vec<ShellInfo>,
        backend: Arc<Backend>,
        term_tx: mpsc::Sender<TermOp>,
        sinks: Arc<Mutex<HashMap<String, crate::state::queue::EventSender<PopoutTermEvent>>>>,
        event_tx: crate::state::queue::EventSender<PopoutTermEvent>,
        event_rx: EventReceiver<PopoutTermEvent>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut popout = Self {
            cwd,
            theme,
            settings,
            shells,
            backend,
            term_tx,
            sinks,
            event_tx,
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
        let cursor_blink = self.settings.cursor_blink.unwrap_or(true);
        let focused = self.focus.is_focused(window);
        let active_tab = self.state.active_tab();
        let active_id = active_tab.map(|t| t.id.clone());
        let active_exited = active_tab.is_some_and(|t| t.exited);
        let lines = active_tab
            .map(|t| t.buffer.visible_lines(300))
            .unwrap_or_default();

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
                    .child(render_terminal_viewport(
                        "popout-term-scroll",
                        &self.scroll,
                        lines,
                        &resolved,
                        &font,
                        font_size,
                        line_height,
                        focused,
                        cursor_style,
                        cursor_blink,
                    )),
            );

        frame::wrap_window_frame(theme, window, content.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, Modifiers};

    fn key_event(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers,
                key: key.to_owned(),
                key_char: key_char.map(ToOwned::to_owned),
            },
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn encodes_ctrl_altgr_and_application_cursor_keys() {
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        assert_eq!(
            encode_terminal_key(&key_event("c", None, ctrl), false).as_deref(),
            Some("\x03")
        );
        assert_eq!(
            encode_terminal_key(&key_event("left", None, ctrl), false).as_deref(),
            Some("\x1b[1;5D")
        );

        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        // AltGr+Q on German layouts supplies `@` in `key_char` while `key` is `q`.
        assert_eq!(
            encode_terminal_key(&key_event("q", Some("@"), alt), false).as_deref(),
            Some("@")
        );
        // Left-Alt+b for Readline backward-word emits ESC b.
        assert_eq!(
            encode_terminal_key(&key_event("b", Some("b"), alt), false).as_deref(),
            Some("\x1bb")
        );

        let none = Modifiers::default();
        assert_eq!(
            encode_terminal_key(&key_event("up", None, none), false).as_deref(),
            Some("\x1b[A")
        );
        assert_eq!(
            encode_terminal_key(&key_event("up", None, none), true).as_deref(),
            Some("\x1bOA")
        );
    }

    #[test]
    fn wraps_bracketed_paste_and_normalizes_newlines() {
        assert_eq!(format_paste_payload("a\r\nb\nc", false), "a\rb\rc");
        assert_eq!(
            format_paste_payload("echo 1\necho 2", true),
            "\x1b[200~echo 1\recho 2\x1b[201~"
        );
    }
}
