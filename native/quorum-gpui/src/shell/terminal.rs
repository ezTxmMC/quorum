use crate::app::QuorumApp;
use crate::state::store::{Route, short_path};
use crate::theme::{Theme, em, with_alpha};
use crate::ui::ansi::{AnsiColor, ResolvedTermTheme, StyledLine, resolve_terminal_theme};
use crate::ui::icons::icon;
use crate::ui::motion::{SPRING_SMOOTH, blinking_caret, chevron_indicator, spring_phase};
use crate::ui::primitives::{
    anchored_above_popover, badge, btn, btn_ghost, h_divider, icon_btn, island_float,
};
use gpui::{
    AnimationExt, AnyElement, Context, Empty, FontWeight, KeyDownEvent, MouseButton, SharedString,
    Window, div, prelude::*, px,
};
use std::time::{Duration, Instant};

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
    let font_size = term_settings.font_size.unwrap_or(12.5);
    let line_height = term_settings.line_height.unwrap_or(1.38);
    let cursor_style = term_settings.cursor_style.as_deref().unwrap_or("block");
    let cursor_blink = term_settings.cursor_blink.unwrap_or(true);
    let active_tab = term.active_tab();
    let active_tab_id = active_tab.map(|t| t.id.clone());
    let active_exited = active_tab.is_some_and(|t| t.exited);
    let active_exit_code = active_tab.and_then(|t| t.exit_code);
    let focused = app.terminal_focus.is_focused(window);
    let cwd_short = app
        .store
        .active_session()
        .map(|s| short_path(&s.cwd))
        .unwrap_or_default();

    let lines: Vec<StyledLine> = active_tab
        .map(|tab| tab.buffer.visible_lines(220))
        .unwrap_or_default();
    let has_output = lines.iter().any(|l| !l.spans.is_empty());

    let inner = div()
        .w_full()
        .h(em(target_h))
        .bg(resolved_theme.bg)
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
            &cwd_short,
            cx,
        ))
        .child(
            div()
                .id("term-interactive-canvas")
                .flex_1()
                .min_h_0()
                .w_full()
                .relative()
                .track_focus(&app.terminal_focus)
                .border_l_2()
                .border_color(if focused {
                    theme.accent
                } else {
                    gpui::transparent_black()
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, win, cx| {
                        win.focus(&this.terminal_focus, cx);
                        cx.notify();
                    }),
                )
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _win, cx| {
                    this.handle_terminal_key_down(ev, cx);
                }))
                .child(
                    div()
                        .id("term-output-scroll")
                        .track_scroll(&app.terminal_scroll)
                        .size_full()
                        .px(em(10.0))
                        .py(em(6.0))
                        .overflow_y_scroll()
                        .font_family("JetBrains Mono")
                        .text_size(em(font_size))
                        .line_height(em(font_size * line_height))
                        .text_color(resolved_theme.fg)
                        .flex()
                        .flex_col()
                        .when(!has_output, |col| {
                            col.child(
                                div()
                                    .text_size(em(11.5))
                                    .text_color(theme.subtle)
                                    .child(
                                        "Shell bereit — hier klicken für direkte PTY-Eingabe oder Befehl unten senden.",
                                    ),
                            )
                        })
                        .when(has_output, |col| {
                            col.children(lines.into_iter().map(|line| {
                                render_styled_line(
                                    &line,
                                    &resolved_theme,
                                    focused,
                                    cursor_style,
                                    cursor_blink,
                                    font_size,
                                )
                            }))
                        }),
                ),
        )
        .child(render_terminal_command_bar(
            app,
            theme,
            focused,
            active_exited,
            cx,
        ));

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
        .w_full()
        .h(px(6.0))
        .bg(if resizing {
            with_alpha(accent, 0.35)
        } else {
            theme.border
        })
        .cursor_row_resize()
        .hover(move |s| s.bg(with_alpha(accent, 0.45)))
        .on_drag(TerminalResizeDrag, |_drag, _offset, _win, cx| {
            cx.new(|_| Empty)
        })
        .flex()
        .items_center()
        .justify_center()
        .child(div().w(em(36.0)).h(px(2.0)).rounded_full().bg(if resizing {
            accent
        } else {
            theme.border_strong
        }))
        .into_any_element()
}

fn render_terminal_header(
    app: &QuorumApp,
    term: &crate::state::store::TerminalState,
    active_tab_id: Option<&str>,
    active_exited: bool,
    active_exit_code: Option<i32>,
    cwd_short: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let shells = &app.store.terminal_shells;

    div()
        .w_full()
        .px(em(8.0))
        .py(em(4.0))
        .bg(theme.surface)
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .justify_between()
        .gap(em(6.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(em(3.0))
                .children(term.tabs.iter().map(|tab| {
                    let selected = active_tab_id == Some(tab.id.as_str());
                    let label = tab
                        .buffer
                        .title
                        .as_deref()
                        .filter(|t| !t.is_empty())
                        .unwrap_or(&tab.title)
                        .to_owned();
                    let tab_id_sel = tab.id.clone();
                    let tab_id_close = tab.id.clone();
                    let group_id = SharedString::from(format!("ttab-{}", tab.id));

                    div()
                        .group(group_id.clone())
                        .flex()
                        .items_center()
                        .gap(em(3.0))
                        .pl(em(8.0))
                        .pr(em(4.0))
                        .py(em(3.0))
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
                                .gap(em(5.0))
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
                                        theme.accent
                                    } else {
                                        theme.muted
                                    },
                                ))
                                .child(
                                    div()
                                        .text_size(em(11.5))
                                        .font_weight(if selected {
                                            FontWeight::MEDIUM
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(if selected { theme.text } else { theme.muted })
                                        .truncate()
                                        .child(SharedString::from(label)),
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
                                .opacity(if selected { 0.70 } else { 0.0 })
                                .group_hover(group_id, |s| s.opacity(1.0))
                                .hover(|s| s.bg(theme.bad_soft).opacity(1.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.close_terminal_tab(&tab_id_close, cx);
                                }))
                                .child(icon("x", 10.5, theme.subtle)),
                        )
                }))
                .child(
                    icon_btn(theme, 24.0)
                        .id("term-add-tab")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.add_terminal_tab(None, cx);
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
                .gap(em(3.0))
                .flex_shrink_0()
                .when(!cwd_short.is_empty(), |r| {
                    r.child(
                        div()
                            .px(em(7.0))
                            .py(em(2.0))
                            .rounded(theme.radius_sm)
                            .bg(with_alpha(theme.base, 0.55))
                            .flex()
                            .items_center()
                            .gap(em(5.0))
                            .text_size(em(10.5))
                            .text_color(theme.subtle)
                            .child(icon("folder", 11.0, theme.subtle))
                            .child(SharedString::from(cwd_short.to_owned())),
                    )
                })
                .child(
                    btn_ghost(theme)
                        .id("term-sigint")
                        .px(em(6.0))
                        .py(em(3.0))
                        .text_size(em(10.5))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.send_terminal_raw("\x03", cx);
                        }))
                        .child("Strg+C"),
                )
                .child(
                    icon_btn(theme, 24.0)
                        .id("term-copy-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.copy_active_terminal_output(cx);
                        }))
                        .child(icon("copy", 12.0, theme.muted)),
                )
                .child(
                    icon_btn(theme, 24.0)
                        .id("term-clear")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.clear_active_terminal(cx);
                        }))
                        .child(icon("trash-2", 12.0, theme.muted)),
                )
                .child(
                    icon_btn(theme, 24.0)
                        .id("term-restart")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.restart_active_terminal_tab(cx);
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
                        .id("term-close")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.toggle_terminal(cx);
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
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.terminal_shell_menu_open = false;
                    this.add_terminal_tab(Some(path.clone()), cx);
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

fn render_styled_line(
    line: &StyledLine,
    term_theme: &ResolvedTermTheme,
    focused: bool,
    cursor_style: &str,
    cursor_blink: bool,
    font_size: f32,
) -> AnyElement {
    let show_cursor = line.has_cursor && focused;
    if line.spans.is_empty() && !show_cursor {
        return div().h(em(font_size * 1.2)).into_any_element();
    }

    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .children(line.spans.iter().map(|span| {
            let mut fg = span.style.fg.resolve(term_theme, term_theme.fg);
            let mut bg = match span.style.bg {
                AnsiColor::Default => None,
                other => Some(other.resolve(term_theme, term_theme.bg)),
            };
            if span.style.inverse {
                let prev_fg = fg;
                fg = bg.unwrap_or(term_theme.bg);
                bg = Some(prev_fg);
            }
            if span.style.dim {
                fg = with_alpha(fg, 0.58);
            }
            div()
                .text_color(fg)
                .when_some(bg, |d, color| d.bg(color))
                .when(span.style.bold, |d| d.font_weight(FontWeight::BOLD))
                .when(span.style.italic, |d| d.italic())
                .when(span.style.underline, |d| d.underline())
                .child(SharedString::from(span.text.clone()))
        }))
        .when(show_cursor, |row| {
            row.child(render_live_cursor(
                cursor_style,
                cursor_blink,
                term_theme.cursor,
                font_size,
            ))
        })
        .into_any_element()
}

fn render_live_cursor(style: &str, blink: bool, color: gpui::Hsla, font_size: f32) -> AnyElement {
    if style == "bar" {
        if blink {
            return blinking_caret("term-live-caret-bar", color).into_any_element();
        }
        return div()
            .w(em(1.8))
            .h(em(font_size * 1.15))
            .bg(color)
            .into_any_element();
    }
    let (w, h) = if style == "underline" {
        (font_size * 0.6, 2.0)
    } else {
        (font_size * 0.56, font_size * 1.12)
    };
    let cursor = div().w(em(w)).h(em(h)).rounded(em(1.0)).bg(color);
    if blink {
        return cursor
            .with_animation(
                "term-live-caret-block",
                gpui::Animation::new(Duration::from_millis(1060))
                    .repeat()
                    .with_easing(gpui::pulsating_between(0.2, 1.0))
                    .with_max_fps(20.0),
                |el, alpha| el.opacity(alpha.clamp(0.2, 1.0)),
            )
            .into_any_element();
    }
    cursor.into_any_element()
}

fn render_terminal_command_bar(
    app: &QuorumApp,
    theme: &Theme,
    canvas_focused: bool,
    exited: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let hint_text = if exited {
        "Beendet · Klick auf Neu starten"
    } else if canvas_focused {
        "Direkte PTY-Eingabe aktiv"
    } else {
        "Befehlszeile · ↑/↓ Verlauf"
    };

    div()
        .w_full()
        .px(em(8.0))
        .py(em(5.0))
        .bg(with_alpha(theme.surface, 0.72))
        .border_t_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .gap(em(6.0))
        .child(
            div()
                .font_family("JetBrains Mono")
                .text_size(em(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.accent)
                .child("$"),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _win, cx| {
                    match ev.keystroke.key.as_str() {
                        "up" => this.recall_terminal_history(-1, cx),
                        "down" => this.recall_terminal_history(1, cx),
                        _ => {}
                    }
                }))
                .child(app.terminal_input.clone()),
        )
        .child(
            div()
                .text_size(em(10.0))
                .text_color(theme.subtle)
                .child(hint_text),
        )
        .child(
            btn(theme)
                .id("term-send-btn")
                .py(em(4.0))
                .px(em(10.0))
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    this.send_terminal_command(cx);
                }))
                .child("Enter"),
        )
        .into_any_element()
}

pub fn encode_terminal_key(ev: &KeyDownEvent) -> Option<String> {
    let key = ev.keystroke.key.as_str();
    let mods = ev.keystroke.modifiers;

    if mods.control && !mods.alt {
        if key == "c" && !mods.shift {
            return Some("\x03".to_owned());
        }
        if key == "d" && !mods.shift {
            return Some("\x04".to_owned());
        }
        if key == "l" && !mods.shift {
            return Some("\x0c".to_owned());
        }
        if key == "z" && !mods.shift {
            return Some("\x1a".to_owned());
        }
        if key == "a" && !mods.shift {
            return Some("\x01".to_owned());
        }
        if key == "e" && !mods.shift {
            return Some("\x05".to_owned());
        }
        if key == "u" && !mods.shift {
            return Some("\x15".to_owned());
        }
        if key == "w" && !mods.shift {
            return Some("\x17".to_owned());
        }
        if key == "r" && !mods.shift {
            return Some("\x12".to_owned());
        }
        return None;
    }

    match key {
        "enter" => Some("\r".to_owned()),
        "backspace" => Some("\x7f".to_owned()),
        "tab" => Some("\t".to_owned()),
        "escape" => Some("\x1b".to_owned()),
        "up" => Some("\x1b[A".to_owned()),
        "down" => Some("\x1b[B".to_owned()),
        "right" => Some("\x1b[C".to_owned()),
        "left" => Some("\x1b[D".to_owned()),
        "home" => Some("\x1b[H".to_owned()),
        "end" => Some("\x1b[F".to_owned()),
        "delete" => Some("\x1b[3~".to_owned()),
        "pageup" => Some("\x1b[5~".to_owned()),
        "pagedown" => Some("\x1b[6~".to_owned()),
        "space" => Some(" ".to_owned()),
        _ => {
            if let Some(ch) = ev.keystroke.key_char.as_deref()
                && !ch.is_empty()
                && !ch.chars().all(char::is_control)
            {
                return Some(ch.to_owned());
            }
            if !mods.alt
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
    }
}
