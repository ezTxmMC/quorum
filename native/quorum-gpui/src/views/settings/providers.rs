use super::tab_header;
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{ordered_providers, provider_meta};
use crate::theme::{em, with_alpha};
use crate::ui::brand::provider_mark;
use crate::ui::icons::icon;
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{
    badge, btn, btn_ghost, icon_btn, simple_tooltip, toggle_switch_animated,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

pub(super) fn render_providers_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let order = ordered_providers(&app.store.data.settings.provider_order);
    let disabled = &app.store.data.settings.disabled_providers;

    div()
        .flex()
        .flex_col()
        .gap(em(14.0))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(em(12.0))
                .child(tab_header(
                    theme,
                    tr(app.lang, "Anbieter"),
                    "Reihenfolge festlegen, Anbieter aktivieren oder deaktivieren.",
                ))
                .child(
                    btn(theme)
                        .id("set-prov-redetect")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.detect_providers(cx);
                        }))
                        .child(if app.providers_detecting > 0 {
                            spinning_icon("prov-refresh-spin", "refresh-cw", 13.0, theme.muted)
                                .into_any_element()
                        } else {
                            icon("refresh-cw", 13.0, theme.muted)
                        })
                        .child(if app.providers_detecting > 0 {
                            "Prüft …"
                        } else {
                            "Anbieter prüfen"
                        }),
                ),
        )
        .children(order.iter().enumerate().map(|(idx, &pid)| {
            let meta = provider_meta(pid);
            let is_disabled = disabled.iter().any(|d| d == pid);
            let status = app.store.statuses.get(pid);
            let installed = status.is_some_and(|s| s.installed);
            let version_text = status
                .and_then(|s| s.version.as_deref())
                .filter(|v| !v.is_empty())
                .map(|v| {
                    if v.starts_with(|c: char| c.is_ascii_digit()) {
                        format!("v{v}")
                    } else {
                        v.to_owned()
                    }
                })
                .unwrap_or_else(|| "–".to_owned());
            let total = order.len();
            let pid_toggle = pid.to_owned();
            let pid_up = pid.to_owned();
            let pid_down = pid.to_owned();
            let pid_def = pid.to_owned();
            let is_default = app.store.data.settings.default_provider == pid;

            div()
                .w_full()
                .px(em(14.0))
                .py(em(10.0))
                .rounded(theme.radius_lg)
                .bg(with_alpha(theme.surface, 0.55))
                .border_1()
                .border_color(theme.border)
                .when(is_disabled, |d| d.opacity(0.55))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(10.0))
                        .min_w_0()
                        .child(provider_mark(pid, 16.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .child(
                                            div()
                                                .text_size(em(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .child(meta.name),
                                        )
                                        .child(badge(
                                            theme,
                                            if installed { "Bereit" } else { "Fehlt" },
                                            if installed { theme.ok } else { theme.subtle },
                                            if installed {
                                                theme.ok_soft
                                            } else {
                                                theme.overlay
                                            },
                                        )),
                                )
                                .child(div().text_size(em(11.0)).text_color(theme.subtle).child(
                                    SharedString::from(format!(
                                        "{} · {}",
                                        meta.vendor, version_text
                                    )),
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(4.0))
                        .child(
                            btn_ghost(theme)
                                .id(SharedString::from(format!("prov-def-{pid}")))
                                .bg(if is_default {
                                    theme.accent_soft
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if is_default {
                                    theme.accent
                                } else {
                                    theme.subtle
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.store
                                        .data
                                        .settings
                                        .disabled_providers
                                        .retain(|d| d != &pid_def);
                                    this.store.data.settings.default_provider = pid_def.clone();
                                    this.store.mark_settings_dirty();
                                    cx.notify();
                                }))
                                .child("Standard"),
                        )
                        .when(idx > 0, |d| {
                            d.child(
                                icon_btn(theme, 26.0)
                                    .id(SharedString::from(format!("prov-up-{pid}")))
                                    .tooltip(simple_tooltip(*theme, "Nach oben", None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.move_provider(&pid_up, -1, cx);
                                    }))
                                    .child(icon("arrow-up", 13.0, theme.muted)),
                            )
                        })
                        .when(idx + 1 < total, |d| {
                            d.child(
                                icon_btn(theme, 26.0)
                                    .id(SharedString::from(format!("prov-dn-{pid}")))
                                    .tooltip(simple_tooltip(*theme, "Nach unten", None))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.move_provider(&pid_down, 1, cx);
                                    }))
                                    .child(icon("arrow-down", 13.0, theme.muted)),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("prov-en-{pid}")))
                                .ml(em(4.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.toggle_provider_enabled(&pid_toggle, cx);
                                }))
                                .child(toggle_switch_animated(
                                    SharedString::from(format!("prov-switch-{pid}")),
                                    theme,
                                    !is_disabled,
                                    false,
                                )),
                        ),
                )
        }))
        .into_any_element()
}
