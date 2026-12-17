use crate::state::catalog::{enabled_providers, models_for_provider, provider_meta};
use crate::state::models::{ModelInfo, ProviderStatus};
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::provider_dot;
use crate::ui::icons::icon;
use crate::ui::motion::{backdrop_in, pop_in};
use crate::ui::primitives::{icon_btn, island_float, status_dot};
use crate::ui::text_input::TextInput;
use gpui::{AnyElement, Entity, FontWeight, SharedString, div, prelude::*, relative};
use std::collections::HashMap;

pub struct ModelPickerProps<'a> {
    pub theme: &'a Theme,
    pub selected_provider: &'a str,
    pub active_provider: &'a str,
    pub active_model: Option<&'a str>,
    pub provider_order: &'a [String],
    pub disabled_providers: &'a [String],
    pub hidden_models: &'a HashMap<String, Vec<String>>,
    pub statuses: &'a HashMap<String, ProviderStatus>,
    pub show_older: bool,
    pub show_hidden: bool,
    pub search_input: Entity<TextInput>,
    pub query: &'a str,
}

#[allow(clippy::too_many_arguments)]
pub fn render_model_picker(
    props: &ModelPickerProps<'_>,
    on_close: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_pick_provider: impl Fn(String, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    on_pick_model: impl Fn(String, String, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    on_toggle_hide_model: impl Fn(String, String, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    on_toggle_older: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_toggle_show_hidden: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_open_manage: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let theme = props.theme;
    let providers = enabled_providers(props.provider_order, props.disabled_providers);
    let needle = props.query.trim().to_lowercase();

    let all_models =
        all_models_including_hidden(props.selected_provider, props.statuses, props.show_older);
    let hidden_for_provider = props.hidden_models.get(props.selected_provider);
    let hidden_count = all_models
        .iter()
        .filter(|m| hidden_for_provider.is_some_and(|list| list.iter().any(|h| h == &m.id)))
        .count();

    let filtered_models: Vec<(ModelInfo, bool)> = all_models
        .into_iter()
        .map(|m| {
            let hidden = hidden_for_provider.is_some_and(|list| list.iter().any(|h| h == &m.id));
            (m, hidden)
        })
        .filter(|(m, hidden)| {
            if *hidden && !props.show_hidden && needle.is_empty() {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            m.label.to_lowercase().contains(&needle) || m.id.to_lowercase().contains(&needle)
        })
        .collect();

    let selected_meta = provider_meta(props.selected_provider);

    backdrop_in(
        "model-picker-bg",
        div()
            .id("model-picker-backdrop")
            .absolute()
            .inset_0()
            .bg(with_alpha(theme.base, 0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_click(move |_ev, win, cx| on_close(win, cx))
            .child(pop_in(
                "model-picker-pop",
                island_float(theme)
                    .id("model-picker-dialog")
                    .w(em(460.0))
                    .max_w(relative(0.92))
                    .rounded(theme.radius)
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_ev, _win, cx| cx.stop_propagation())
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(em(8.0))
                            .px(em(12.0))
                            .py(em(8.0))
                            .border_b_1()
                            .border_color(theme.border)
                            .child(icon("search", 14.0, theme.subtle))
                            .child(div().flex_1().min_w_0().child(props.search_input.clone())),
                    )
                    .child(
                        div()
                            .h(em(336.0))
                            .w_full()
                            .flex()
                            .min_h_0()
                            .child(
                                div()
                                    .id("picker-provider-col")
                                    .w(em(164.0))
                                    .h_full()
                                    .bg(with_alpha(theme.surface, 0.40))
                                    .border_r_1()
                                    .border_color(theme.border)
                                    .p(em(6.0))
                                    .flex()
                                    .flex_col()
                                    .gap(em(2.0))
                                    .overflow_y_scroll()
                                    .children(providers.into_iter().map(|pid| {
                                        let meta = provider_meta(pid);
                                        let selected = pid == props.selected_provider;
                                        let is_active_prov = pid == props.active_provider;
                                        let installed = props
                                            .statuses
                                            .get(pid)
                                            .map(|s| s.installed)
                                            .unwrap_or(true);
                                        let count = models_for_provider(
                                            pid,
                                            props.statuses,
                                            props.hidden_models,
                                            props.show_older,
                                        )
                                        .len();
                                        let cb = on_pick_provider.clone();
                                        let pid_owned = pid.to_owned();
                                        div()
                                            .id(SharedString::from(format!("pick-prov-{pid}")))
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(em(6.0))
                                            .px(em(8.0))
                                            .py(em(6.0))
                                            .rounded(theme.radius_sm)
                                            .cursor_pointer()
                                            .bg(if selected {
                                                theme.active
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .hover(|s| s.bg(theme.hover))
                                            .when(!installed, |d| d.opacity(0.5))
                                            .on_click(move |_ev, win, cx| {
                                                cb(pid_owned.clone(), win, cx);
                                            })
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(em(7.0))
                                                    .min_w_0()
                                                    .child(provider_dot(pid, 7.0))
                                                    .child(
                                                        div()
                                                            .text_size(em(12.0))
                                                            .font_weight(if selected {
                                                                FontWeight::MEDIUM
                                                            } else {
                                                                FontWeight::NORMAL
                                                            })
                                                            .text_color(if selected {
                                                                theme.text
                                                            } else {
                                                                theme.muted
                                                            })
                                                            .truncate()
                                                            .child(meta.name),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(em(4.0))
                                                    .flex_shrink_0()
                                                    .when(is_active_prov, |r| {
                                                        r.child(status_dot(theme.accent, em(5.0)))
                                                    })
                                                    .child(
                                                        div()
                                                            .text_size(em(10.5))
                                                            .text_color(theme.subtle)
                                                            .child(SharedString::from(
                                                                count.to_string(),
                                                            )),
                                                    ),
                                            )
                                    })),
                            )
                            .child(
                                div()
                                    .id("picker-model-col")
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .p(em(6.0))
                                    .flex()
                                    .flex_col()
                                    .gap(em(2.0))
                                    .overflow_y_scroll()
                                    .child(
                                        div()
                                            .px(em(8.0))
                                            .pt(em(3.0))
                                            .pb(em(6.0))
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(em(11.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.text)
                                                    .child(selected_meta.name),
                                            )
                                            .child(
                                                div()
                                                    .text_size(em(10.5))
                                                    .text_color(theme.subtle)
                                                    .truncate()
                                                    .child(selected_meta.vendor),
                                            ),
                                    )
                                    .when(filtered_models.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .p(em(14.0))
                                                .text_size(em(12.0))
                                                .text_color(theme.subtle)
                                                .child("Keine Modelle gefunden."),
                                        )
                                    })
                                    .children(filtered_models.into_iter().map(
                                        |(model, is_hidden)| {
                                            let is_active = props.selected_provider
                                                == props.active_provider
                                                && props.active_model == Some(model.id.as_str());
                                            let is_legacy = model.legacy.unwrap_or(false);
                                            let select_cb = on_pick_model.clone();
                                            let hide_cb = on_toggle_hide_model.clone();
                                            let prov = props.selected_provider.to_owned();
                                            let mid = model.id.clone();
                                            let prov_h = prov.clone();
                                            let mid_h = mid.clone();
                                            div()
                                                .w_full()
                                                .flex()
                                                .items_center()
                                                .gap(em(4.0))
                                                .rounded(theme.radius_sm)
                                                .bg(if is_active {
                                                    theme.active
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .when(is_hidden, |d| d.opacity(0.5))
                                                .hover(|s| s.bg(theme.hover))
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "pick-model-{prov}-{mid}"
                                                        )))
                                                        .flex_1()
                                                        .min_w_0()
                                                        .px(em(8.0))
                                                        .py(em(6.0))
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(em(6.0))
                                                        .cursor_pointer()
                                                        .on_click(move |_ev, win, cx| {
                                                            select_cb(
                                                                prov.clone(),
                                                                mid.clone(),
                                                                win,
                                                                cx,
                                                            );
                                                        })
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(em(6.0))
                                                                .min_w_0()
                                                                .child(
                                                                    div()
                                                                        .text_size(em(12.5))
                                                                        .font_weight(if is_active {
                                                                            FontWeight::MEDIUM
                                                                        } else {
                                                                            FontWeight::NORMAL
                                                                        })
                                                                        .text_color(if is_active {
                                                                            theme.text
                                                                        } else {
                                                                            theme.muted
                                                                        })
                                                                        .truncate()
                                                                        .child(SharedString::from(
                                                                            model.label.clone(),
                                                                        )),
                                                                )
                                                                .when(is_legacy, |row| {
                                                                    row.child(
                                                                        div()
                                                                            .px(em(5.0))
                                                                            .py(em(1.0))
                                                                            .rounded(em(4.0))
                                                                            .bg(theme.surface)
                                                                            .text_size(em(10.0))
                                                                            .text_color(
                                                                                theme.subtle,
                                                                            )
                                                                            .child("Älter"),
                                                                    )
                                                                }),
                                                        )
                                                        .when(is_active, |d| {
                                                            d.child(icon(
                                                                "check",
                                                                13.0,
                                                                theme.accent,
                                                            ))
                                                        }),
                                                )
                                                .child(
                                                    icon_btn(theme, 24.0)
                                                        .id(SharedString::from(format!(
                                                            "hide-model-{prov_h}-{mid_h}"
                                                        )))
                                                        .mr(em(2.0))
                                                        .on_click(move |_ev, win, cx| {
                                                            hide_cb(
                                                                prov_h.clone(),
                                                                mid_h.clone(),
                                                                win,
                                                                cx,
                                                            );
                                                        })
                                                        .child(icon(
                                                            if is_hidden {
                                                                "eye"
                                                            } else {
                                                                "eye-off"
                                                            },
                                                            12.0,
                                                            theme.subtle,
                                                        )),
                                                )
                                        },
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .border_t_1()
                            .border_color(theme.border)
                            .bg(with_alpha(theme.surface, 0.35))
                            .px(em(10.0))
                            .py(em(6.0))
                            .flex()
                            .items_center()
                            .gap(em(6.0))
                            .child(
                                div()
                                    .id("picker-older-toggle")
                                    .px(em(8.0))
                                    .py(em(3.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .gap(em(5.0))
                                    .cursor_pointer()
                                    .text_size(em(11.0))
                                    .bg(if props.show_older {
                                        theme.accent_soft
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .text_color(if props.show_older {
                                        theme.accent
                                    } else {
                                        theme.subtle
                                    })
                                    .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                    .on_click(move |_ev, win, cx| on_toggle_older(win, cx))
                                    .child(icon(
                                        "history",
                                        11.5,
                                        if props.show_older {
                                            theme.accent
                                        } else {
                                            theme.subtle
                                        },
                                    ))
                                    .child("Ältere"),
                            )
                            .when(hidden_count > 0 || props.show_hidden, |row| {
                                row.child(
                                    div()
                                        .id("picker-hidden-toggle")
                                        .px(em(8.0))
                                        .py(em(3.0))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .cursor_pointer()
                                        .text_size(em(11.0))
                                        .bg(if props.show_hidden {
                                            theme.accent_soft
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .text_color(if props.show_hidden {
                                            theme.accent
                                        } else {
                                            theme.subtle
                                        })
                                        .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                        .on_click(move |_ev, win, cx| {
                                            on_toggle_show_hidden(win, cx)
                                        })
                                        .child(icon(
                                            "eye-off",
                                            11.5,
                                            if props.show_hidden {
                                                theme.accent
                                            } else {
                                                theme.subtle
                                            },
                                        ))
                                        .child(SharedString::from(format!(
                                            "Ausgeblendete ({hidden_count})"
                                        ))),
                                )
                            })
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id("picker-manage-btn")
                                    .px(em(8.0))
                                    .py(em(3.0))
                                    .rounded(em(6.0))
                                    .flex()
                                    .items_center()
                                    .gap(em(5.0))
                                    .cursor_pointer()
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                    .on_click(move |_ev, win, cx| on_open_manage(win, cx))
                                    .child(icon("sliders-horizontal", 11.5, theme.subtle))
                                    .child("Verwalten"),
                            ),
                    ),
            )),
    )
    .into_any_element()
}

fn all_models_including_hidden(
    provider: &str,
    statuses: &HashMap<String, ProviderStatus>,
    show_older: bool,
) -> Vec<ModelInfo> {
    let empty = HashMap::new();
    models_for_provider(provider, statuses, &empty, show_older)
}
