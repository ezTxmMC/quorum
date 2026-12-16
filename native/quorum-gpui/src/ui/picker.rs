use crate::state::catalog::{enabled_providers, models_for_provider, provider_meta};
use crate::state::models::{ModelInfo, ProviderStatus};
use crate::theme::{Theme, with_alpha};
use crate::ui::brand::provider_dot;
use crate::ui::primitives::{btn_ghost, island_float};
use crate::ui::text_input::TextInput;
use gpui::{AnyElement, Entity, FontWeight, SharedString, div, prelude::*, px};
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
) -> AnyElement {
    let theme = props.theme;
    let providers = enabled_providers(props.provider_order, props.disabled_providers);
    let needle = props.query.trim().to_lowercase();

    let all_models =
        all_models_including_hidden(props.selected_provider, props.statuses, props.show_older);
    let hidden_for_provider = props.hidden_models.get(props.selected_provider);
    let filtered_models: Vec<(ModelInfo, bool)> = all_models
        .into_iter()
        .map(|m| {
            let hidden = hidden_for_provider.is_some_and(|list| list.iter().any(|h| h == &m.id));
            (m, hidden)
        })
        .filter(|(m, _)| {
            if needle.is_empty() {
                return true;
            }
            m.label.to_lowercase().contains(&needle) || m.id.to_lowercase().contains(&needle)
        })
        .collect();

    div()
        .id("model-picker-backdrop")
        .absolute()
        .inset_0()
        .bg(with_alpha(theme.base, 0.55))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_ev, win, cx| on_close(win, cx))
        .child(
            island_float(theme)
                .id("model-picker-dialog")
                .w(px(640.0))
                .h(px(460.0))
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_click(|_ev, _win, cx| cx.stop_propagation())
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(12.0))
                        .py(px(10.0))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(div().flex_1().child(props.search_input.clone()))
                        .child(
                            btn_ghost(theme)
                                .id("picker-older-toggle")
                                .px(px(8.0))
                                .py(px(5.0))
                                .bg(if props.show_older {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .text_color(if props.show_older {
                                    theme.accent
                                } else {
                                    theme.muted
                                })
                                .on_click(move |_ev, win, cx| on_toggle_older(win, cx))
                                .child("Ältere Modelle"),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(
                            div()
                                .id("picker-provider-col")
                                .w(px(205.0))
                                .h_full()
                                .border_r_1()
                                .border_color(theme.border)
                                .p(px(8.0))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .overflow_y_scroll()
                                .children(providers.into_iter().map(|pid| {
                                    let meta = provider_meta(pid);
                                    let selected = pid == props.selected_provider;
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
                                        .gap(px(8.0))
                                        .px(px(9.0))
                                        .py(px(7.0))
                                        .rounded(theme.radius_sm)
                                        .cursor_pointer()
                                        .bg(if selected {
                                            theme.active
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .hover(|s| s.bg(theme.hover))
                                        .when(!installed, |d| d.opacity(0.55))
                                        .on_click(move |_ev, win, cx| {
                                            cb(pid_owned.clone(), win, cx);
                                        })
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .min_w_0()
                                                .child(provider_dot(pid, 7.0))
                                                .child(
                                                    div()
                                                        .text_size(px(12.5))
                                                        .font_weight(if selected {
                                                            FontWeight::SEMIBOLD
                                                        } else {
                                                            FontWeight::NORMAL
                                                        })
                                                        .text_color(theme.text)
                                                        .truncate()
                                                        .child(meta.name),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(theme.subtle)
                                                .child(SharedString::from(count.to_string())),
                                        )
                                })),
                        )
                        .child(
                            div()
                                .id("picker-model-col")
                                .flex_1()
                                .h_full()
                                .p(px(8.0))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .overflow_y_scroll()
                                .when(filtered_models.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .p(px(16.0))
                                            .text_size(px(12.5))
                                            .text_color(theme.subtle)
                                            .child("Keine Modelle gefunden."),
                                    )
                                })
                                .children(filtered_models.into_iter().map(|(model, is_hidden)| {
                                    let is_active = props.selected_provider
                                        == props.active_provider
                                        && props.active_model == Some(model.id.as_str());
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
                                        .gap(px(6.0))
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
                                                .px(px(10.0))
                                                .py(px(7.0))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.0))
                                                .cursor_pointer()
                                                .on_click(move |_ev, win, cx| {
                                                    select_cb(prov.clone(), mid.clone(), win, cx);
                                                })
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .min_w_0()
                                                        .child(
                                                            div()
                                                                .text_size(px(12.5))
                                                                .font_weight(if is_active {
                                                                    FontWeight::SEMIBOLD
                                                                } else {
                                                                    FontWeight::NORMAL
                                                                })
                                                                .text_color(theme.text)
                                                                .truncate()
                                                                .child(SharedString::from(
                                                                    model.label.clone(),
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .text_color(theme.subtle)
                                                                .truncate()
                                                                .child(SharedString::from(
                                                                    model.id.clone(),
                                                                )),
                                                        ),
                                                )
                                                .when(is_active, |d| {
                                                    d.child(
                                                        div()
                                                            .text_size(px(12.0))
                                                            .text_color(theme.accent)
                                                            .child("✓"),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "hide-model-{prov_h}-{mid_h}"
                                                )))
                                                .px(px(7.0))
                                                .py(px(5.0))
                                                .mr(px(4.0))
                                                .rounded(px(5.0))
                                                .text_size(px(10.5))
                                                .text_color(theme.subtle)
                                                .cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(theme.surface).text_color(theme.text)
                                                })
                                                .on_click(move |_ev, win, cx| {
                                                    hide_cb(prov_h.clone(), mid_h.clone(), win, cx);
                                                })
                                                .child(if is_hidden { "Zeigen" } else { "Ausbl." }),
                                        )
                                })),
                        ),
                ),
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
