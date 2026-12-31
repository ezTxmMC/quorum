use super::RemoteSubTab;
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::store::{ToastTone, short_path};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::{disclosure_chevron, disclosure_enter, pulsing_dot, smooth_scroll_y};
use crate::ui::primitives::{
    badge, btn, btn_ghost, btn_primary, h_divider, icon_btn, icon_btn_danger, icon_for_btn,
    icon_for_danger_btn, simple_tooltip, status_dot,
};
use gpui::{
    AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, SharedString, div, prelude::*,
};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn render_remote_sidebar(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let sessions = app
        .remote_ui
        .client_state
        .as_ref()
        .and_then(|s| s["sessions"].as_array())
        .cloned()
        .unwrap_or_default();
    let selected_id = app.remote_ui.client_session_id.clone().or_else(|| {
        sessions
            .first()
            .and_then(|s| s["id"].as_str().map(ToOwned::to_owned))
    });
    let query = app.remote_ui.sidebar_search.read(cx).text().to_owned();
    let needle = query.trim();
    let needle_lower = needle.to_lowercase();

    let filtered: Vec<Value> = sessions
        .into_iter()
        .filter(|s| {
            if needle_lower.is_empty() {
                return true;
            }
            let title = s["title"].as_str().unwrap_or_default().to_lowercase();
            let cwd = s["cwd"].as_str().unwrap_or_default().to_lowercase();
            let prov = s["provider"].as_str().unwrap_or_default().to_lowercase();
            title.contains(&needle_lower)
                || cwd.contains(&needle_lower)
                || prov.contains(&needle_lower)
        })
        .collect();

    let pinned: Vec<Value> = filtered
        .iter()
        .filter(|s| s["pinned"].as_bool().unwrap_or(false))
        .cloned()
        .collect();

    let mut groups: BTreeMap<String, (String, Vec<Value>)> = BTreeMap::new();
    for s in filtered
        .iter()
        .filter(|s| !s["pinned"].as_bool().unwrap_or(false))
    {
        let full_cwd = s["cwd"].as_str().unwrap_or_default().trim().to_owned();
        let (group_key, label) = if full_cwd.is_empty() {
            ("__none__".to_owned(), tr(lang, "Ohne Ordner").to_owned())
        } else {
            let short = short_path(&full_cwd);
            let lbl = if short.is_empty() {
                full_cwd.clone()
            } else {
                short
            };
            (full_cwd, lbl)
        };
        groups
            .entry(group_key)
            .or_insert_with(|| (label, Vec::new()))
            .1
            .push(s.clone());
    }

    let match_total = filtered.len();
    let pinned_collapsed = app.remote_ui.collapsed_groups.contains("__pinned__");
    let main_collapsed = app.remote_ui.collapsed_groups.contains("__main_section__");
    let pending_pairs = app.store.remote_host.pending_pairs.len();
    let (host_name, via) = app
        .remote_ui
        .connected_host_info()
        .map_or(("Remote-Host".to_owned(), "LAN".to_owned()), |(h, v)| {
            (h.to_owned(), v.to_owned())
        });

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(em(10.0))
                .pt(em(10.0))
                .pb(em(6.0))
                .flex()
                .items_center()
                .gap(em(6.0))
                .child(
                    btn_primary(theme)
                        .id("rc-sb-new-chat")
                        .flex_1()
                        .gap(em(7.0))
                        .on_click(cx.listener(|this, _ev, _win, _cx| {
                            this.send_remote_new_session();
                        }))
                        .child(icon("plus", 15.0, theme.accent_fg))
                        .child(tr(lang, "Neuer Chat")),
                )
                .child(
                    btn(theme)
                        .id("rc-sb-host-tab")
                        .px(em(10.0))
                        .gap(em(6.0))
                        .text_size(em(12.0))
                        .tooltip(simple_tooltip(*theme, tr(lang, "Dieser PC (Host)"), None))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.remote_ui.sub_tab = RemoteSubTab::Host;
                            this.refresh_remote_host(cx);
                            cx.notify();
                        }))
                        .child(icon("radio", 14.0, theme.accent))
                        .child("Host")
                        .when(pending_pairs > 0, |row| {
                            row.child(status_dot(theme.warn, em(6.0)))
                        }),
                ),
        )
        .child(
            div().px(em(10.0)).pb(em(8.0)).child(
                div()
                    .w_full()
                    .px(em(9.0))
                    .py(em(5.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.input)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .gap(em(6.0))
                    .child(icon("search", 13.0, theme.subtle))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(app.remote_ui.sidebar_search.clone()),
                    )
                    .when(!needle.is_empty(), |row| {
                        row.child(
                            div()
                                .px(em(5.0))
                                .py(em(1.0))
                                .rounded_full()
                                .bg(theme.surface)
                                .text_size(em(10.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(match_total.to_string())),
                        )
                        .child(
                            icon_btn(theme, 20.0)
                                .id("rc-sb-search-clear")
                                .tooltip(simple_tooltip(*theme, tr(lang, "Suche leeren"), None))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.remote_ui
                                        .sidebar_search
                                        .update(cx, |i, cx| i.clear(cx));
                                    cx.notify();
                                }))
                                .child(icon_for_btn("x", 12.0, theme)),
                        )
                    }),
            ),
        )
        .child(
            smooth_scroll_y("rc-sidebar-sessions-scroll")
                .flex_1()
                .min_h_0()
                .px(em(8.0))
                .pb(em(8.0))
                .flex()
                .flex_col()
                .gap(em(4.0))
                .when(!pinned.is_empty(), |d| {
                    d.child(
                        div()
                            .w_full()
                            .pb(em(4.0))
                            .flex()
                            .flex_col()
                            .gap(em(1.0))
                            .child(
                                div()
                                    .id("rc-sb-group-pinned")
                                    .px(em(6.0))
                                    .py(em(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.toggle_remote_group_collapse("__pinned__", cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(4.0))
                                            .child(disclosure_chevron(
                                                "rc-sb-chev-pinned",
                                                !pinned_collapsed,
                                                11.0,
                                                theme.subtle,
                                            ))
                                            .child(
                                                div()
                                                    .text_size(em(10.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.subtle)
                                                    .child(SharedString::from(
                                                        tr(lang, "Angeheftet").to_uppercase(),
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(em(10.5))
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(pinned.len().to_string())),
                                    ),
                            )
                            .when(!pinned_collapsed || !needle.is_empty(), |list| {
                                list.child(disclosure_enter(
                                    "rc-sb-list-pinned",
                                    div().w_full().flex().flex_col().children(pinned.iter().map(
                                        |s| {
                                            render_remote_chat_row(
                                                app,
                                                s,
                                                selected_id.as_deref(),
                                                cx,
                                            )
                                        },
                                    )),
                                ))
                            }),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .px(em(6.0))
                        .pt(em(2.0))
                        .pb(em(3.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("rc-sb-main-toggle")
                                .flex()
                                .items_center()
                                .gap(em(4.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.toggle_remote_group_collapse("__main_section__", cx);
                                }))
                                .child(disclosure_chevron(
                                    "rc-sb-chev-main",
                                    !main_collapsed,
                                    11.0,
                                    theme.subtle,
                                ))
                                .child(
                                    div()
                                        .text_size(em(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(format!(
                                            "{} ({})",
                                            tr(lang, "Projekte").to_uppercase(),
                                            groups.len()
                                        ))),
                                ),
                        ),
                )
                .when(!main_collapsed && groups.is_empty() && pinned.is_empty(), |body| {
                    let has_query = !needle.is_empty();
                    body.child(
                        div()
                            .w_full()
                            .px(em(12.0))
                            .py(em(22.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(em(8.0))
                            .child(icon(
                                if has_query {
                                    "search"
                                } else {
                                    "message-square-dashed"
                                },
                                18.0,
                                theme.subtle,
                            ))
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.subtle)
                                    .child(if has_query {
                                        tr(lang, "Keine passenden Chats gefunden.")
                                    } else {
                                        tr(lang, "Noch keine Chats vorhanden.")
                                    }),
                            )
                            .when(has_query, |col| {
                                col.child(
                                    btn_ghost(theme)
                                        .id("rc-sb-empty-clear-search")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.remote_ui
                                                .sidebar_search
                                                .update(cx, |i, cx| i.clear(cx));
                                            cx.notify();
                                        }))
                                        .child(tr(lang, "Suche leeren")),
                                )
                            }),
                    )
                })
                .when(!main_collapsed || !needle.is_empty(), |body| {
                    body.children(groups.into_iter().map(|(group_key, (group_label, items))| {
                        let collapsed = needle.is_empty()
                            && app.remote_ui.collapsed_groups.contains(&group_key);
                        let toggle_key = group_key.clone();
                        let row_group = SharedString::from(format!("rc-grp-g-{group_key}"));
                        let is_real_project = group_key != "__none__";
                        let new_cwd = is_real_project.then(|| group_key.clone());
                        let count = items.len();
                        let active_in_collapsed: Vec<Value> = if collapsed {
                            items
                                .iter()
                                .filter(|s| {
                                    selected_id.as_deref() == s["id"].as_str()
                                })
                                .cloned()
                                .collect()
                        } else {
                            Vec::new()
                        };

                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(em(1.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("rc-grp-row-{group_key}")))
                                    .group(row_group.clone())
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(em(4.0))
                                    .px(em(6.0))
                                    .py(em(5.0))
                                    .rounded(theme.radius_sm)
                                    .hover(|s| s.bg(theme.hover))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("rc-grp-{group_key}")))
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(em(6.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.toggle_remote_group_collapse(&toggle_key, cx);
                                            }))
                                            .child(disclosure_chevron(
                                                SharedString::from(format!(
                                                    "rc-chev-grp-{group_key}"
                                                )),
                                                !collapsed,
                                                12.0,
                                                theme.subtle,
                                            ))
                                            .child(icon("folder", 14.0, theme.muted))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(em(12.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.text)
                                                    .truncate()
                                                    .child(SharedString::from(group_label)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(em(2.0))
                                            .flex_shrink_0()
                                            .when_some(new_cwd, |slot, cwd_val| {
                                                slot.child(
                                                    div()
                                                        .opacity(0.0)
                                                        .group_hover(row_group, |s| s.opacity(1.0))
                                                        .child(
                                                            icon_btn(theme, 20.0)
                                                                .id(SharedString::from(format!(
                                                                    "rc-grp-new-{group_key}"
                                                                )))
                                                                .tooltip(simple_tooltip(
                                                                    *theme,
                                                                    tr(lang, "Neuer Chat"),
                                                                    None,
                                                                ))
                                                                .on_click(cx.listener(
                                                                    move |this, _ev, _win, _cx| {
                                                                        this.send_remote_new_session_in(
                                                                            Some(&cwd_val),
                                                                        );
                                                                    },
                                                                ))
                                                                .child(icon_for_btn(
                                                                    "plus", 12.0, theme,
                                                                )),
                                                        ),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .pr(em(2.0))
                                                    .text_size(em(10.5))
                                                    .text_color(theme.subtle)
                                                    .child(SharedString::from(count.to_string())),
                                            ),
                                    ),
                            )
                            .when(!collapsed || !active_in_collapsed.is_empty(), |list| {
                                let render_slice: &[Value] = if collapsed {
                                    &active_in_collapsed
                                } else {
                                    &items
                                };
                                let inner = div()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .gap(em(1.0))
                                    .ml(em(12.0))
                                    .pl(em(4.0))
                                    .border_l_1()
                                    .border_color(theme.border)
                                    .children(render_slice.iter().map(|s| {
                                        render_remote_chat_row(app, s, selected_id.as_deref(), cx)
                                    }));
                                list.child(if !collapsed {
                                    disclosure_enter(
                                        SharedString::from(format!("rc-grp-body-{group_key}")),
                                        inner,
                                    )
                                } else {
                                    inner.into_any_element()
                                })
                            })
                    }))
                }),
        )
        .child(h_divider(theme))
        .child(
            div()
                .p(em(8.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(em(8.0))
                        .py(em(5.5))
                        .rounded(theme.radius_sm)
                        .bg(with_alpha(theme.ok_soft, 0.55))
                        .border_1()
                        .border_color(with_alpha(theme.ok, 0.25))
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(status_dot(theme.ok, em(7.0)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(em(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(host_name)),
                        )
                        .child(badge(theme, via, theme.muted, theme.surface)),
                )
                .child(
                    icon_btn_danger(theme, 30.0)
                        .id("rc-sb-disconnect")
                        .tooltip(simple_tooltip(
                            *theme,
                            tr(lang, "Remote-Verbindung trennen"),
                            None,
                        ))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.disconnect_remote_client(cx);
                        }))
                        .child(icon_for_danger_btn("unplug", 14.0, theme)),
                ),
        )
        .into_any_element()
}

fn render_remote_chat_row(
    app: &QuorumApp,
    sess: &Value,
    selected_id: Option<&str>,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let id = sess["id"].as_str().unwrap_or_default().to_owned();
    let title = sess["title"].as_str().unwrap_or("Chat").to_owned();
    let prov = sess["provider"].as_str().unwrap_or("claude").to_owned();
    let pinned = sess["pinned"].as_bool().unwrap_or(false);
    let running = sess["running"].as_bool().unwrap_or(false);
    let goal_active = sess["goal"]["status"].as_str() == Some("active");
    let active = selected_id == Some(id.as_str());
    let is_renaming = app.remote_ui.rename_session_id.as_deref() == Some(id.as_str());
    let row_group = SharedString::from(format!("rc-chat-g-{id}"));

    if is_renaming {
        return div()
            .id(SharedString::from(format!("rc-rename-{id}")))
            .w_full()
            .flex()
            .items_center()
            .gap(em(6.0))
            .px(em(8.0))
            .py(em(4.5))
            .rounded(theme.radius_sm)
            .bg(theme.input)
            .border_1()
            .border_color(theme.accent)
            .child(provider_mark(&prov, 12.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(app.remote_ui.rename_input.clone()),
            )
            .child(
                icon_btn(theme, 20.0)
                    .id(SharedString::from(format!("rc-rename-ok-{id}")))
                    .tooltip(simple_tooltip(*theme, tr(lang, "Speichern"), None))
                    .on_click(cx.listener(|this, _ev, win, cx| {
                        let next_title = this.remote_ui.rename_input.read(cx).text().to_owned();
                        this.commit_remote_rename(&next_title, win, cx);
                    }))
                    .child(icon("check", 12.0, theme.ok)),
            )
            .child(
                icon_btn(theme, 20.0)
                    .id(SharedString::from(format!("rc-rename-cancel-{id}")))
                    .tooltip(simple_tooltip(*theme, tr(lang, "Abbrechen"), Some("Esc")))
                    .on_click(cx.listener(|this, _ev, win, cx| {
                        this.cancel_remote_rename(win, cx);
                    }))
                    .child(icon_for_btn("x", 12.0, theme)),
            )
            .into_any_element();
    }

    let click_id = id.clone();
    let dbl_id = id.clone();
    let dbl_title = title.clone();
    let pin_id = id.clone();
    let rename_id = id.clone();
    let rename_title = title.clone();
    let dup_id = id.clone();
    let del_id = id.clone();

    div()
        .id(SharedString::from(format!("rc-chat-item-{id}")))
        .group(row_group.clone())
        .relative()
        .w_full()
        .flex()
        .items_center()
        .gap(em(6.0))
        .px(em(8.0))
        .py(em(theme.density.sidebar_row_py()))
        .rounded(theme.radius_sm)
        .bg(if active {
            theme.active
        } else {
            gpui::transparent_black()
        })
        .hover(|s| s.bg(if active { theme.active } else { theme.hover }))
        .child(
            div()
                .id(SharedString::from(format!("rc-chat-row-{id}")))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(em(8.0))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, win, cx| {
                        if ev.click_count >= 2 {
                            this.start_remote_rename(&dbl_id, &dbl_title, win, cx);
                        } else {
                            this.select_remote_session(&click_id, cx);
                        }
                    }),
                )
                .child(provider_mark(&prov, 12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(em(12.5))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { theme.text } else { theme.muted })
                        .truncate()
                        .child(SharedString::from(title)),
                ),
        )
        .when(goal_active, |row| {
            row.child(icon("flag", 11.0, theme.accent))
        })
        .when(running, |row| {
            row.child(pulsing_dot(
                SharedString::from(format!("rc-run-{id}")),
                theme.accent,
                em(6.5),
            ))
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(1.0))
                .opacity(if pinned { 1.0 } else { 0.0 })
                .group_hover(row_group, |s| s.opacity(1.0))
                .child(
                    icon_btn(theme, 20.0)
                        .id(SharedString::from(format!("rc-pin-{id}")))
                        .tooltip(simple_tooltip(
                            *theme,
                            if pinned {
                                tr(lang, "Lösen")
                            } else {
                                tr(lang, "Anheften")
                            },
                            None,
                        ))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.send_remote_pin(&pin_id, !pinned);
                        }))
                        .child(icon(
                            if pinned { "pin-off" } else { "pin" },
                            11.0,
                            if pinned { theme.accent } else { theme.subtle },
                        )),
                )
                .child(
                    icon_btn(theme, 20.0)
                        .id(SharedString::from(format!("rc-ren-btn-{id}")))
                        .tooltip(simple_tooltip(*theme, tr(lang, "Umbenennen"), Some("F2")))
                        .on_click(cx.listener(move |this, _ev, win, cx| {
                            cx.stop_propagation();
                            this.start_remote_rename(&rename_id, &rename_title, win, cx);
                        }))
                        .child(icon_for_btn("pencil", 11.0, theme)),
                )
                .child(
                    icon_btn(theme, 20.0)
                        .id(SharedString::from(format!("rc-dup-{id}")))
                        .tooltip(simple_tooltip(*theme, tr(lang, "Duplizieren"), None))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.send_remote_duplicate(&dup_id);
                            this.set_toast_tone("Remote-Chat dupliziert.", ToastTone::Ok, cx);
                        }))
                        .child(icon_for_btn("git-branch", 11.0, theme)),
                )
                .child(
                    icon_btn_danger(theme, 20.0)
                        .id(SharedString::from(format!("rc-del-{id}")))
                        .tooltip(simple_tooltip(*theme, tr(lang, "Löschen"), None))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            cx.stop_propagation();
                            this.send_remote_delete(&del_id);
                            cx.notify();
                        }))
                        .child(icon_for_danger_btn("trash-2", 11.0, theme)),
                ),
        )
        .into_any_element()
}
