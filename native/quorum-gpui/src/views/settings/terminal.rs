use super::{card_title, field_caption, inline_toggle, tab_header};
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::theme::{Theme, em, rgb_u32, with_alpha};
use crate::ui::ansi::{TERMINAL_THEMES, primary_terminal_font, resolve_terminal_theme};
use crate::ui::icons::icon;
use crate::ui::motion::blinking_caret;
use crate::ui::primitives::{
    SegmentedOption, btn, btn_ghost, icon_btn, section_card, segmented_slider,
};
use gpui::{AnimationExt, AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_terminal_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let ts = &app.store.data.settings.terminal;
    let font_size = ts.font_size.unwrap_or(13.0);
    let line_height = ts.line_height.unwrap_or(1.35);
    let active_theme_id = ts.theme.as_deref().unwrap_or("app");
    let cursor_style = ts.cursor_style.as_deref().unwrap_or("block");
    let cursor_blink = ts.cursor_blink.unwrap_or(true);
    let active_shell = ts.shell.as_deref().unwrap_or("");
    let resolved = resolve_terminal_theme(Some(active_theme_id), theme);
    let cursor_idx = match cursor_style {
        "bar" => 1,
        "underline" => 2,
        _ => 0,
    };
    let shells = app.store.terminal_shells.clone();
    let shell_display = shells
        .iter()
        .find(|s| s.path == active_shell)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| {
            if active_shell.is_empty() {
                "System-Standard".to_owned()
            } else {
                active_shell
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(active_shell)
                    .to_owned()
            }
        });
    let entity_cursor = cx.entity().downgrade();

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(em(12.0))
                .child(tab_header(
                    theme,
                    tr(app.lang, "Terminal"),
                    "Shell-Auswahl, Farbschema, Schrift und Cursor für alle Chat-Terminals.",
                ))
                .child(
                    btn_ghost(theme)
                        .id("term-reset-defaults")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.store.data.settings.terminal =
                                crate::state::models::TerminalSettings::default();
                            this.settings_shell_input.update(cx, |i, cx| i.clear(cx));
                            this.store.mark_settings_dirty();
                            this.set_toast("Terminal-Einstellungen zurückgesetzt.", cx);
                        }))
                        .child(icon("rotate-ccw", 12.5, theme.muted))
                        .child("Zurücksetzen"),
                ),
        )
        .child(
            div()
                .w_full()
                .p(em(14.0))
                .rounded(theme.radius_lg)
                .bg(resolved.bg)
                .border_1()
                .border_color(theme.border_strong)
                .font_family(SharedString::from(primary_terminal_font(
                    ts.font_family.as_deref(),
                )))
                .text_size(em(font_size))
                .line_height(em(font_size * line_height))
                .text_color(resolved.fg)
                .flex()
                .flex_col()
                .gap(em(2.0))
                .child(
                    div()
                        .mb(em(4.0))
                        .text_size(em(10.5))
                        .opacity(0.60)
                        .child(SharedString::from(shell_display)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(div().text_color(resolved.ansi[2]).child("user@quorum"))
                        .child(":")
                        .child(div().text_color(resolved.ansi[4]).child("~/projekt"))
                        .child("$ git status"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(div().text_color(resolved.ansi[1]).child("modified:"))
                        .child("src/shell/terminal.rs"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(div().text_color(resolved.ansi[3]).child("warning:"))
                        .child("2 files changed")
                        .child(render_preview_cursor(
                            cursor_style,
                            cursor_blink,
                            resolved.cursor,
                            font_size,
                        )),
                ),
        )
        .child(
            section_card(theme)
                .child(card_title(
                    theme,
                    "Shell",
                    Some("Wähle eine erkannte Shell oder gib einen eigenen Pfad an."),
                ))
                .when(!shells.is_empty(), |card| {
                    card.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(em(6.0))
                            .child(shell_chip(
                                theme,
                                "term-shell-sys",
                                "System-Standard",
                                active_shell.is_empty(),
                                cx.listener(|this, _ev, _win, cx| {
                                    this.store.data.settings.terminal.shell = None;
                                    this.settings_shell_input.update(cx, |i, cx| i.clear(cx));
                                    this.store.mark_settings_dirty();
                                    cx.notify();
                                }),
                            ))
                            .children(shells.into_iter().map(|sh| {
                                let selected = active_shell == sh.path;
                                let path_owned = sh.path.clone();
                                shell_chip(
                                    theme,
                                    SharedString::from(format!("term-shell-{}", sh.id)),
                                    SharedString::from(sh.name),
                                    selected,
                                    cx.listener(move |this, _ev, _win, cx| {
                                        this.store.data.settings.terminal.shell =
                                            Some(path_owned.clone());
                                        this.settings_shell_input.update(cx, |i, cx| {
                                            i.set_text(path_owned.clone(), cx);
                                        });
                                        this.store.mark_settings_dirty();
                                        cx.notify();
                                    }),
                                )
                            })),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(div().flex_1().child(app.settings_shell_input.clone()))
                        .child(
                            btn(theme)
                                .id("term-pick-shell")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.pick_terminal_shell(cx);
                                }))
                                .child(icon("folder", 12.5, theme.muted))
                                .child("Wählen …"),
                        )
                        .when(!active_shell.is_empty(), |row| {
                            row.child(
                                btn_ghost(theme)
                                    .id("term-clear-shell")
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.store.data.settings.terminal.shell = None;
                                        this.settings_shell_input.update(cx, |i, cx| i.clear(cx));
                                        this.store.mark_settings_dirty();
                                        cx.notify();
                                    }))
                                    .child(icon("x", 12.0, theme.subtle)),
                            )
                        })
                        .child(
                            btn(theme)
                                .id("term-save-shell")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    let val =
                                        this.settings_shell_input.read(cx).text().trim().to_owned();
                                    this.store.data.settings.terminal.shell =
                                        if val.is_empty() { None } else { Some(val) };
                                    this.store.mark_settings_dirty();
                                    this.set_toast("Terminal-Shell gespeichert.", cx);
                                }))
                                .child("Speichern"),
                        ),
                ),
        )
        .child(
            section_card(theme)
                .child(card_title(
                    theme,
                    "Farbschema",
                    Some("Wird live im Terminal-Drawer übernommen."),
                ))
                .child({
                    let mut entries: Vec<(&'static str, &'static str, gpui::Hsla, gpui::Hsla)> =
                        vec![("app", "App", theme.base, theme.text)];
                    for pal in TERMINAL_THEMES {
                        entries.push((
                            pal.id,
                            pal.label,
                            rgb_u32(pal.background).into(),
                            rgb_u32(pal.foreground).into(),
                        ));
                    }
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(em(8.0))
                        .children(entries.chunks(4).map(|row| {
                            div().w_full().flex().gap(em(8.0)).children(row.iter().map(
                                |&(id, label, bg, fg)| {
                                    let selected = active_theme_id == id;
                                    div()
                                        .id(SharedString::from(format!("term-theme-{id}")))
                                        .flex_1()
                                        .px(em(10.0))
                                        .py(em(8.0))
                                        .rounded(theme.radius_sm)
                                        .bg(bg)
                                        .border_1()
                                        .border_color(if selected {
                                            theme.accent
                                        } else {
                                            theme.border
                                        })
                                        .font_family("JetBrains Mono")
                                        .text_size(em(11.5))
                                        .text_color(fg)
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(theme.accent))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.store.data.settings.terminal.theme =
                                                Some(id.to_owned());
                                            this.store.mark_settings_dirty();
                                            cx.notify();
                                        }))
                                        .child(label)
                                },
                            ))
                        }))
                }),
        )
        .child(
            section_card(theme)
                .child(card_title(theme, "Schrift & Cursor", None))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(em(16.0))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(em(6.0))
                                .child(field_caption(theme, "Cursor-Stil"))
                                .child(segmented_slider(
                                    "term-cursor-slider",
                                    theme,
                                    vec![
                                        SegmentedOption {
                                            id: "cur-block",
                                            label: "Block".into(),
                                            icon: None,
                                            dot: None,
                                        },
                                        SegmentedOption {
                                            id: "cur-bar",
                                            label: "Strich".into(),
                                            icon: None,
                                            dot: None,
                                        },
                                        SegmentedOption {
                                            id: "cur-under",
                                            label: "Unterstrich".into(),
                                            icon: None,
                                            dot: None,
                                        },
                                    ],
                                    cursor_idx,
                                    move |idx, _win, cx| {
                                        let _ = entity_cursor.update(cx, |app, cx| {
                                            let style = match idx {
                                                1 => "bar",
                                                2 => "underline",
                                                _ => "block",
                                            };
                                            app.store.data.settings.terminal.cursor_style =
                                                Some(style.to_owned());
                                            app.store.mark_settings_dirty();
                                            cx.notify();
                                        });
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(em(12.0))
                                                .text_color(theme.muted)
                                                .child(SharedString::from(format!(
                                                    "Schriftgröße: {font_size:.1} px"
                                                ))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .gap(em(4.0))
                                                .child(
                                                    icon_btn(theme, 26.0)
                                                        .id("term-font-minus")
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .bg(theme.surface)
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let cur = this
                                                                    .store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .font_size
                                                                    .unwrap_or(13.0);
                                                                this.store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .font_size =
                                                                    Some((cur - 0.5).max(9.0));
                                                                this.store.mark_dirty();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon("minus", 12.0, theme.text)),
                                                )
                                                .child(
                                                    icon_btn(theme, 26.0)
                                                        .id("term-font-plus")
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .bg(theme.surface)
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let cur = this
                                                                    .store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .font_size
                                                                    .unwrap_or(13.0);
                                                                this.store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .font_size =
                                                                    Some((cur + 0.5).min(22.0));
                                                                this.store.mark_dirty();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon("plus", 12.0, theme.text)),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(em(12.0))
                                                .text_color(theme.muted)
                                                .child(SharedString::from(format!(
                                                    "Zeilenhöhe: {line_height:.2}"
                                                ))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .gap(em(4.0))
                                                .child(
                                                    icon_btn(theme, 26.0)
                                                        .id("term-lh-minus")
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .bg(theme.surface)
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let cur = this
                                                                    .store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .line_height
                                                                    .unwrap_or(1.35);
                                                                this.store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .line_height =
                                                                    Some((cur - 0.05).max(1.0));
                                                                this.store.mark_dirty();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon("minus", 12.0, theme.text)),
                                                )
                                                .child(
                                                    icon_btn(theme, 26.0)
                                                        .id("term-lh-plus")
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .bg(theme.surface)
                                                        .on_click(cx.listener(
                                                            |this, _ev, _win, cx| {
                                                                let cur = this
                                                                    .store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .line_height
                                                                    .unwrap_or(1.35);
                                                                this.store
                                                                    .data
                                                                    .settings
                                                                    .terminal
                                                                    .line_height =
                                                                    Some((cur + 0.05).min(1.8));
                                                                this.store.mark_dirty();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon("plus", 12.0, theme.text)),
                                                ),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(field_caption(theme, "Schriftart"))
                        .child(
                            div().flex().flex_wrap().gap(em(6.0)).children(
                                [
                                    ("JetBrains Mono", "JetBrains Mono"),
                                    ("JetBrainsMono Nerd Font", "JetBrainsMono Nerd Font"),
                                    ("Fira Code", "Fira Code"),
                                    ("FiraCode Nerd Font", "FiraCode Nerd Font"),
                                    ("Cascadia Code", "Cascadia Code"),
                                    ("CaskaydiaCove Nerd Font", "CaskaydiaCove Nerd Font"),
                                    ("MesloLGS Nerd Font", "MesloLGS Nerd Font"),
                                    ("Hack", "Hack"),
                                    ("Source Code Pro", "Source Code Pro"),
                                    ("IBM Plex Mono", "IBM Plex Mono"),
                                    ("SF Mono", "SF Mono"),
                                    ("System Monospace", "monospace"),
                                ]
                                .into_iter()
                                .map(|(label, family)| {
                                    let selected = app
                                        .store
                                        .data
                                        .settings
                                        .terminal
                                        .font_family
                                        .as_deref()
                                        .unwrap_or("JetBrains Mono")
                                        == family;
                                    shell_chip(
                                        theme,
                                        SharedString::from(format!("term-ff-{family}")),
                                        label,
                                        selected,
                                        cx.listener(move |this, _ev, _win, cx| {
                                            this.store.data.settings.terminal.font_family =
                                                Some(family.to_owned());
                                            this.store.mark_settings_dirty();
                                            cx.notify();
                                        }),
                                    )
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(field_caption(theme, "Verlaufspuffer (Scrollback)"))
                        .child(
                            div().flex().flex_wrap().gap(em(6.0)).children(
                                [1000_u64, 2000, 5000, 10000, 25000, 50000].into_iter().map(
                                    |lines| {
                                        let selected = app
                                            .store
                                            .data
                                            .settings
                                            .terminal
                                            .scrollback
                                            .unwrap_or(2000)
                                            == lines;
                                        shell_chip(
                                            theme,
                                            SharedString::from(format!("term-sb-{lines}")),
                                            format!("{lines} Zeilen"),
                                            selected,
                                            cx.listener(move |this, _ev, _win, cx| {
                                                this.store.data.settings.terminal.scrollback =
                                                    Some(lines);
                                                this.store.mark_settings_dirty();
                                                cx.notify();
                                            }),
                                        )
                                    },
                                ),
                            ),
                        ),
                )
                .child(inline_toggle(
                    theme,
                    "set-term-blink",
                    "Blinkender Cursor",
                    "Lässt den Eingabe-Cursor im Terminal sanft blinken.",
                    cursor_blink,
                    false,
                    cx.listener(|this, _ev, _win, cx| {
                        let next = !this
                            .store
                            .data
                            .settings
                            .terminal
                            .cursor_blink
                            .unwrap_or(true);
                        this.store.data.settings.terminal.cursor_blink = Some(next);
                        this.store.mark_settings_dirty();
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

fn shell_chip(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px(em(10.0))
        .py(em(5.0))
        .rounded_full()
        .border_1()
        .border_color(if selected { theme.accent } else { theme.border })
        .bg(if selected {
            theme.accent_soft
        } else {
            with_alpha(theme.base, 0.55)
        })
        .text_size(em(11.5))
        .font_weight(if selected {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(if selected { theme.text } else { theme.muted })
        .cursor_pointer()
        .hover(|s| s.border_color(theme.border_strong).text_color(theme.text))
        .on_click(on_click)
        .child(label.into())
        .into_any_element()
}

fn render_preview_cursor(
    style: &str,
    blink: bool,
    color: gpui::Hsla,
    font_size: f32,
) -> AnyElement {
    if style == "bar" {
        if blink {
            return blinking_caret("term-prev-caret-bar", color).into_any_element();
        }
        return div()
            .w(em(2.0))
            .h(em(font_size * 1.1))
            .bg(color)
            .into_any_element();
    }
    let (w, h) = if style == "underline" {
        (font_size * 0.6, 2.0)
    } else {
        (font_size * 0.55, font_size * 1.08)
    };
    let block = div().w(em(w)).h(em(h)).rounded(em(1.5)).bg(color);
    if blink {
        return block
            .with_animation(
                "term-prev-caret-block",
                gpui::Animation::new(std::time::Duration::from_millis(1060))
                    .repeat()
                    .with_steps(2),
                |el, step| el.opacity(if step < 0.5 { 1.0 } else { 0.2 }),
            )
            .into_any_element();
    }
    block.into_any_element()
}
