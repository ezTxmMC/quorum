use crate::i18n::{Lang, tr};
use crate::state::catalog::{
    all_models_for_provider_with_images, canonical_model, default_visible_model, is_model_hidden,
    model_display_label, ordered_providers, provider_meta,
};
use crate::state::models::{ModelInfo, ProviderStatus};
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::provider_dot_dimmed;
use crate::ui::icons::icon;
use crate::ui::primitives::{btn, icon_btn, island_float, kbd_chip, simple_tooltip, status_dot};
use crate::ui::text_input::TextInput;
use gpui::{AnyElement, App, Entity, FontWeight, SharedString, Window, div, prelude::*};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ModelPickerKind {
    #[default]
    Text,
    Image,
}

pub struct ModelPickerFilter<'a> {
    pub selected_provider: &'a str,
    pub active_provider: &'a str,
    pub active_model: Option<&'a str>,
    pub provider_order: &'a [String],
    pub disabled_providers: &'a [String],
    pub hidden_models: &'a HashMap<String, Vec<String>>,
    pub custom_models: &'a HashMap<String, Vec<String>>,
    pub statuses: &'a HashMap<String, ProviderStatus>,
    pub show_older: bool,
    pub show_hidden: bool,
    pub kind: ModelPickerKind,
    pub only_provider: Option<&'a str>,
    pub query: &'a str,
}

pub struct ModelPickerProps<'a> {
    pub theme: &'a Theme,
    pub lang: Lang,
    pub filter: ModelPickerFilter<'a>,
    pub search_input: Entity<TextInput>,
    pub selected_index: usize,
}

pub type PickerAction = Rc<dyn Fn(&mut Window, &mut App)>;
pub type ProviderAction = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub type ModelAction = Rc<dyn Fn(String, String, &mut Window, &mut App)>;

pub struct ModelPickerCallbacks {
    pub on_clear_search: PickerAction,
    pub on_pick_provider: ProviderAction,
    pub on_pick_model: ModelAction,
    pub on_toggle_hide_model: ModelAction,
    pub on_toggle_older: PickerAction,
    pub on_toggle_show_hidden: PickerAction,
    pub on_open_manage: PickerAction,
}

struct PickerGroup {
    provider: &'static str,
    disabled: bool,
    models: Vec<ModelInfo>,
    legacy_count: usize,
    hidden_count: usize,
}

struct PickerData {
    groups: Vec<PickerGroup>,
    resolved_provider: Option<&'static str>,
    two_pane: bool,
    needle: String,
    selected_canonical: Option<String>,
}

pub fn selectable_models(filter: &ModelPickerFilter<'_>) -> Vec<(String, String)> {
    let data = build_picker_data(filter);
    let mut out = Vec::new();
    for group in visible_groups(&data) {
        for (_section, list) in group_subsections(&group.models) {
            for model in list {
                out.push((group.provider.to_owned(), model.id.clone()));
            }
        }
    }
    out
}

pub fn picker_two_pane_providers(filter: &ModelPickerFilter<'_>) -> Vec<&'static str> {
    let data = build_picker_data(filter);
    if !data.two_pane {
        return Vec::new();
    }
    data.groups.iter().map(|g| g.provider).collect()
}

pub fn render_model_picker_popover(
    props: &ModelPickerProps<'_>,
    callbacks: ModelPickerCallbacks,
) -> AnyElement {
    let theme = props.theme;
    let filter = &props.filter;
    let data = build_picker_data(filter);
    let visible = visible_groups(&data);
    let scope_groups: Vec<&PickerGroup> = if data.two_pane {
        visible.clone()
    } else {
        data.groups.iter().collect()
    };
    let legacy_total: usize = scope_groups.iter().map(|g| g.legacy_count).sum();
    let hidden_total: usize = scope_groups.iter().map(|g| g.hidden_count).sum();
    let total_visible_models: usize = visible.iter().map(|g| g.models.len()).sum();
    let has_query = !filter.query.is_empty();

    island_float(theme)
        .id("model-picker-dialog")
        .w(em(448.0))
        .max_w(gpui::relative(0.92))
        .rounded(theme.radius)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(render_search_header(
            theme,
            props.search_input.clone(),
            has_query,
            total_visible_models,
            Rc::clone(&callbacks.on_clear_search),
        ))
        .child(render_picker_body(
            props,
            &data,
            &visible,
            total_visible_models,
            &callbacks,
        ))
        .child(render_picker_footer(
            theme,
            props.lang,
            legacy_total,
            hidden_total,
            filter.show_older,
            filter.show_hidden,
            &callbacks,
        ))
        .into_any_element()
}

fn build_picker_data(filter: &ModelPickerFilter<'_>) -> PickerData {
    let needle = filter.query.trim().to_lowercase();
    let query_tokens: Vec<&str> = needle.split_whitespace().collect();
    let selected_canonical = filter
        .active_model
        .map(|m| canonical_model(filter.active_provider, m));
    let has_statuses = !filter.statuses.is_empty();

    let mut groups = Vec::new();
    for pid in ordered_providers(filter.provider_order) {
        if let Some(only) = filter.only_provider
            && pid != only
        {
            continue;
        }
        let disabled = filter.disabled_providers.iter().any(|d| d == pid);
        let installed = filter.statuses.get(pid).is_some_and(|s| s.installed);
        let keep_candidate =
            pid == filter.active_provider || (!disabled && (installed || !has_statuses));
        if !keep_candidate {
            continue;
        }

        let custom = filter.custom_models.get(pid).map(Vec::as_slice);
        let include_images = filter.kind == ModelPickerKind::Image;
        let base: Vec<ModelInfo> =
            all_models_for_provider_with_images(pid, filter.statuses, custom, include_images)
                .into_iter()
                .filter(|m| {
                    if filter.kind == ModelPickerKind::Image {
                        m.image.unwrap_or(false) || m.image_engine.is_some()
                    } else {
                        !m.image.unwrap_or(false) && m.image_engine.is_none()
                    }
                })
                .collect();
        if filter.kind == ModelPickerKind::Image && base.is_empty() {
            continue;
        }
        let legacy_count = base.iter().filter(|m| m.legacy.unwrap_or(false)).count();
        let hidden_count = base
            .iter()
            .filter(|m| is_model_hidden(pid, &m.id, filter.hidden_models))
            .count();
        let meta = provider_meta(pid);

        let models: Vec<ModelInfo> = base
            .into_iter()
            .filter(|entry| {
                let match_id = entry.image_engine.as_deref().unwrap_or(entry.id.as_str());
                let is_selected = pid == filter.active_provider
                    && (selected_canonical.as_deref() == Some(entry.id.as_str())
                        || filter.active_model == Some(match_id));
                let hidden = is_model_hidden(pid, &entry.id, filter.hidden_models);
                if !filter.show_hidden && hidden && !is_selected {
                    return false;
                }
                if !filter.show_older && entry.legacy.unwrap_or(false) && !is_selected {
                    return false;
                }
                if query_tokens.is_empty() {
                    return true;
                }
                let label = model_display_label(entry);
                let group = entry.group.as_deref().unwrap_or("");
                let haystack = format!(
                    "{} {} {} {} {}",
                    meta.name, meta.vendor, entry.id, label, group
                )
                .to_lowercase();
                query_tokens.iter().all(|tok| haystack.contains(tok))
            })
            .collect();

        if !needle.is_empty() && models.is_empty() {
            continue;
        }
        groups.push(PickerGroup {
            provider: pid,
            disabled,
            models,
            legacy_count,
            hidden_count,
        });
    }

    let resolved_provider = groups
        .iter()
        .find(|g| g.provider == filter.selected_provider)
        .or_else(|| groups.first())
        .map(|g| g.provider);
    let two_pane = needle.is_empty() && groups.len() > 1;

    PickerData {
        groups,
        resolved_provider,
        two_pane,
        needle,
        selected_canonical,
    }
}

fn visible_groups(data: &PickerData) -> Vec<&PickerGroup> {
    if !data.two_pane {
        return data.groups.iter().collect();
    }
    data.groups
        .iter()
        .filter(|g| Some(g.provider) == data.resolved_provider)
        .collect()
}

fn subgroup_title(key: &str) -> String {
    match key {
        "opencode" => "OpenCode Zen".to_owned(),
        "Custom" => "Eigene Modelle".to_owned(),
        "__images__" => "Bildgenerierung".to_owned(),
        other => other.to_owned(),
    }
}

fn group_subsections(models: &[ModelInfo]) -> Vec<(String, Vec<&ModelInfo>)> {
    let mut keys: Vec<String> = Vec::new();
    let mut buckets: HashMap<String, Vec<&ModelInfo>> = HashMap::new();
    for model in models {
        let key = model.group.clone().unwrap_or_default();
        if !buckets.contains_key(&key) {
            keys.push(key.clone());
        }
        buckets.entry(key).or_default().push(model);
    }
    keys.into_iter()
        .filter_map(|k| buckets.remove(&k).map(|list| (k, list)))
        .collect()
}

fn render_search_header(
    theme: &Theme,
    search_input: Entity<TextInput>,
    has_query: bool,
    result_count: usize,
    on_clear: PickerAction,
) -> AnyElement {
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
        .child(div().flex_1().min_w_0().child(search_input))
        .when(has_query, |row| {
            row.child(
                div()
                    .px(em(6.0))
                    .py(em(1.5))
                    .rounded_full()
                    .bg(theme.surface)
                    .text_size(em(10.0))
                    .text_color(theme.subtle)
                    .child(SharedString::from(result_count.to_string())),
            )
            .child(
                icon_btn(theme, 20.0)
                    .id("picker-clear-search")
                    .on_click(move |_ev, win, cx| on_clear(win, cx))
                    .child(icon("x", 12.0, theme.subtle)),
            )
        })
        .when(!has_query, |row| row.child(kbd_chip(theme, "↑↓")))
        .into_any_element()
}

fn render_picker_body(
    props: &ModelPickerProps<'_>,
    data: &PickerData,
    visible: &[&PickerGroup],
    total_models: usize,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let theme = props.theme;
    let lang = props.lang;
    let clamped_cursor = if total_models == 0 {
        None
    } else {
        Some(props.selected_index.min(total_models - 1))
    };
    if data.groups.is_empty() {
        let manage = Rc::clone(&callbacks.on_open_manage);
        let clear = Rc::clone(&callbacks.on_clear_search);
        let msg = if data.needle.is_empty() {
            tr(lang, "Keine aktiven Anbieter verfügbar.")
        } else {
            tr(lang, "Keine Modelle gefunden")
        };
        return div()
            .w_full()
            .px(em(16.0))
            .py(em(30.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(em(10.0))
            .child(div().text_size(em(12.5)).text_color(theme.muted).child(msg))
            .when(!data.needle.is_empty(), |col| {
                col.child(
                    btn(theme)
                        .id("picker-empty-clear-btn")
                        .text_size(em(12.0))
                        .on_click(move |_ev, win, cx| clear(win, cx))
                        .child(icon("x", 12.5, theme.muted))
                        .child(tr(lang, "Suche zurücksetzen")),
                )
            })
            .when(data.needle.is_empty(), |col| {
                col.child(
                    btn(theme)
                        .id("picker-empty-setup-btn")
                        .text_size(em(12.0))
                        .on_click(move |_ev, win, cx| manage(win, cx))
                        .child(icon("sliders-horizontal", 13.0, theme.muted))
                        .child(tr(lang, "Anbieter einrichten")),
                )
            })
            .into_any_element();
    }

    let mut row_cursor = 0usize;
    if data.two_pane {
        let rendered_groups: Vec<AnyElement> = visible
            .iter()
            .map(|group| {
                render_model_group(
                    props,
                    data,
                    group,
                    true,
                    &mut row_cursor,
                    clamped_cursor,
                    callbacks,
                )
            })
            .collect();
        return div()
            .h(em(320.0))
            .max_h(em(340.0))
            .w_full()
            .flex()
            .min_h_0()
            .child(render_provider_column(props, data, callbacks))
            .child(
                div()
                    .id("picker-model-col")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .p(em(6.0))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .children(rendered_groups),
            )
            .into_any_element();
    }

    let rendered_groups: Vec<AnyElement> = visible
        .iter()
        .map(|group| {
            render_model_group(
                props,
                data,
                group,
                false,
                &mut row_cursor,
                clamped_cursor,
                callbacks,
            )
        })
        .collect();
    div()
        .id("picker-single-col")
        .w_full()
        .max_h(em(320.0))
        .p(em(6.0))
        .flex()
        .flex_col()
        .gap(em(8.0))
        .overflow_y_scroll()
        .children(rendered_groups)
        .into_any_element()
}

fn render_provider_column(
    props: &ModelPickerProps<'_>,
    data: &PickerData,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let theme = props.theme;
    div()
        .id("picker-provider-col")
        .w(em(160.0))
        .flex_shrink_0()
        .h_full()
        .bg(with_alpha(theme.surface, 0.40))
        .border_r_1()
        .border_color(theme.border)
        .p(em(6.0))
        .flex()
        .flex_col()
        .gap(em(2.0))
        .overflow_y_scroll()
        .children(data.groups.iter().map(|group| {
            let pid = group.provider;
            let meta = provider_meta(pid);
            let selected = Some(pid) == data.resolved_provider;
            let owns_current = pid == props.filter.active_provider;
            let cb = Rc::clone(&callbacks.on_pick_provider);
            let pid_owned = pid.to_owned();

            div()
                .id(SharedString::from(format!("pick-prov-{pid}")))
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(em(6.0))
                .px(em(9.0))
                .py(em(7.0))
                .rounded(theme.radius_sm)
                .cursor_pointer()
                .bg(if selected {
                    theme.active
                } else {
                    gpui::transparent_black()
                })
                .when(!selected, |d| d.hover(|s| s.bg(theme.hover)))
                .when(group.disabled, |d| d.opacity(0.60))
                .on_click(move |_ev, win, cx| cb(pid_owned.clone(), win, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(7.0))
                        .min_w_0()
                        .flex_1()
                        .child(provider_dot_dimmed(pid, 7.0, group.disabled))
                        .child(
                            div()
                                .text_size(em(12.0))
                                .font_weight(if selected {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if selected { theme.text } else { theme.muted })
                                .truncate()
                                .child(meta.name),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(5.0))
                        .flex_shrink_0()
                        .when(owns_current, |r| r.child(status_dot(theme.accent, em(5.5))))
                        .child(
                            div()
                                .text_size(em(10.5))
                                .text_color(theme.subtle)
                                .child(SharedString::from(group.models.len().to_string())),
                        ),
                )
        }))
        .into_any_element()
}

fn render_model_group(
    props: &ModelPickerProps<'_>,
    data: &PickerData,
    group: &PickerGroup,
    two_pane: bool,
    row_cursor: &mut usize,
    highlighted_cursor: Option<usize>,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let theme = props.theme;
    let lang = props.lang;
    let filter = &props.filter;
    let meta = provider_meta(group.provider);
    let custom = filter.custom_models.get(group.provider).map(Vec::as_slice);
    let provider_default = default_visible_model(
        group.provider,
        filter.statuses,
        custom,
        filter.hidden_models,
        filter.show_older,
    );

    let header = if two_pane {
        div()
            .mb(em(4.0))
            .px(em(8.0))
            .py(em(4.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(em(8.0))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(em(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .truncate()
                            .child(meta.name),
                    )
                    .child(
                        div()
                            .text_size(em(10.5))
                            .text_color(theme.subtle)
                            .truncate()
                            .child(meta.vendor),
                    ),
            )
            .when(group.disabled, |row| {
                row.child(
                    div()
                        .px(em(7.0))
                        .py(em(2.0))
                        .rounded_full()
                        .bg(theme.warn_soft)
                        .text_size(em(10.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.warn)
                        .child("Deaktiviert"),
                )
            })
            .into_any_element()
    } else {
        div()
            .px(em(9.0))
            .pt(em(4.0))
            .pb(em(4.0))
            .flex()
            .items_center()
            .gap(em(7.0))
            .child(provider_dot_dimmed(group.provider, 6.0, group.disabled))
            .child(
                div()
                    .text_size(em(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.subtle)
                    .truncate()
                    .child(SharedString::from(meta.name.to_uppercase())),
            )
            .when(group.disabled, |row| {
                row.child(
                    div()
                        .text_size(em(10.5))
                        .text_color(theme.warn)
                        .child("· Deaktiviert"),
                )
            })
            .into_any_element()
    };

    if group.models.is_empty() {
        let show_hidden_cb = Rc::clone(&callbacks.on_toggle_show_hidden);
        let show_older_cb = Rc::clone(&callbacks.on_toggle_older);
        let all_hidden = group.hidden_count > 0 && !filter.show_hidden;
        let only_legacy = group.hidden_count == 0 && group.legacy_count > 0 && !filter.show_older;

        return div()
            .w_full()
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .px(em(12.0))
                    .py(em(22.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(em(8.0))
                    .child(div().text_size(em(12.0)).text_color(theme.subtle).child(
                        if all_hidden {
                            "Alle Modelle dieses Anbieters sind ausgeblendet."
                        } else {
                            "Keine Modelle verfügbar"
                        },
                    ))
                    .when(all_hidden, |col| {
                        col.child(
                            btn(theme)
                                .id(SharedString::from(format!(
                                    "picker-unhide-all-{}",
                                    group.provider
                                )))
                                .py(em(4.0))
                                .text_size(em(11.5))
                                .on_click(move |_ev, win, cx| show_hidden_cb(win, cx))
                                .child(icon("eye", 12.0, theme.muted))
                                .child("Ausgeblendete zeigen"),
                        )
                    })
                    .when(only_legacy, |col| {
                        col.child(
                            btn(theme)
                                .id(SharedString::from(format!(
                                    "picker-older-all-{}",
                                    group.provider
                                )))
                                .py(em(4.0))
                                .text_size(em(11.5))
                                .on_click(move |_ev, win, cx| show_older_cb(win, cx))
                                .child(icon("history", 12.0, theme.muted))
                                .child("Ältere Modelle anzeigen"),
                        )
                    }),
            )
            .into_any_element();
    }

    let subsections = group_subsections(&group.models);
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(header)
        .children(subsections.into_iter().map(|(section_key, list)| {
            let section_label = if section_key.is_empty() {
                None
            } else {
                Some(subgroup_title(&section_key).to_uppercase())
            };
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(em(1.0))
                .when_some(section_label, |col, title| {
                    col.child(
                        div()
                            .px(em(9.0))
                            .pt(em(8.0))
                            .pb(em(3.0))
                            .text_size(em(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.subtle)
                            .child(SharedString::from(title)),
                    )
                })
                .children(list.into_iter().map(|model| {
                    let row_idx = *row_cursor;
                    *row_cursor += 1;
                    let match_id = model.image_engine.as_deref().unwrap_or(model.id.as_str());
                    let is_active = group.provider == filter.active_provider
                        && (data.selected_canonical.as_deref().or_else(|| {
                            (filter.kind == ModelPickerKind::Text)
                                .then_some(provider_default.as_deref())
                                .flatten()
                        }) == Some(model.id.as_str())
                            || filter.active_model == Some(match_id));
                    let is_kbd_focus = highlighted_cursor == Some(row_idx);
                    let hidden = is_model_hidden(group.provider, &model.id, filter.hidden_models);
                    render_model_row(
                        ModelRowProps {
                            theme,
                            lang,
                            provider: group.provider,
                            model,
                            is_active,
                            is_kbd_focus,
                            is_hidden: hidden,
                        },
                        callbacks,
                    )
                }))
        }))
        .into_any_element()
}

struct ModelRowProps<'a> {
    theme: &'a Theme,
    lang: Lang,
    provider: &'a str,
    model: &'a ModelInfo,
    is_active: bool,
    is_kbd_focus: bool,
    is_hidden: bool,
}

fn render_model_row(props: ModelRowProps<'_>, callbacks: &ModelPickerCallbacks) -> AnyElement {
    let ModelRowProps {
        theme,
        lang,
        provider,
        model,
        is_active,
        is_kbd_focus,
        is_hidden,
    } = props;
    let is_legacy = model.legacy.unwrap_or(false);
    let label = model_display_label(model);
    let row_group = SharedString::from(format!("mrow-{provider}-{}", model.id));
    let select_cb = Rc::clone(&callbacks.on_pick_model);
    let hide_cb = Rc::clone(&callbacks.on_toggle_hide_model);
    let prov = provider.to_owned();
    let mid = model.id.clone();
    let prov_h = prov.clone();
    let mid_h = mid.clone();

    let hide_btn = div()
        .id(SharedString::from(format!("hide-model-{prov_h}-{mid_h}")))
        .w(em(24.0))
        .h(em(24.0))
        .mr(em(3.0))
        .rounded(theme.radius_sm)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .opacity(if is_hidden { 0.75 } else { 0.0 })
        .group_hover(row_group.clone(), |s| s.opacity(1.0))
        .hover(|s| s.bg(theme.hover).opacity(1.0))
        .on_click(move |_ev, win, cx| hide_cb(prov_h.clone(), mid_h.clone(), win, cx))
        .child(icon(
            if is_hidden { "eye" } else { "eye-off" },
            12.0,
            theme.subtle,
        ));

    div()
        .group(row_group)
        .w_full()
        .flex()
        .items_center()
        .gap(em(2.0))
        .rounded(theme.radius_sm)
        .border_1()
        .border_color(if is_kbd_focus {
            with_alpha(theme.accent, 0.55)
        } else {
            gpui::transparent_black()
        })
        .bg(if is_active {
            theme.active
        } else if is_kbd_focus {
            theme.hover
        } else {
            gpui::transparent_black()
        })
        .when(is_hidden, |d| d.opacity(0.55))
        .when(!is_active, |d| d.hover(|s| s.bg(theme.hover)))
        .child(
            div()
                .id(SharedString::from(format!("pick-model-{prov}-{mid}")))
                .flex_1()
                .min_w_0()
                .px(em(9.0))
                .py(em(6.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(6.0))
                .cursor_pointer()
                .tooltip(simple_tooltip(*theme, model.id.clone(), None))
                .on_click(move |_ev, win, cx| select_cb(prov.clone(), mid.clone(), win, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_size(em(12.5))
                                .font_weight(if is_active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(label)),
                        )
                        .when(is_legacy, |row| {
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .px(em(5.0))
                                    .py(em(1.0))
                                    .rounded(em(4.0))
                                    .bg(theme.surface)
                                    .text_size(em(9.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.subtle)
                                    .child(tr(lang, "Älter")),
                            )
                        })
                        .when(is_hidden, |row| {
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .px(em(5.0))
                                    .py(em(1.0))
                                    .rounded(em(4.0))
                                    .bg(theme.surface)
                                    .text_size(em(9.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.subtle)
                                    .child(tr(lang, "Ausgeblendet")),
                            )
                        }),
                )
                .when(is_active, |d| d.child(icon("check", 14.0, theme.accent))),
        )
        .child(hide_btn)
        .into_any_element()
}

fn render_picker_footer(
    theme: &Theme,
    lang: Lang,
    legacy_total: usize,
    hidden_total: usize,
    show_older: bool,
    show_hidden: bool,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let toggle_older = Rc::clone(&callbacks.on_toggle_older);
    let toggle_hidden = Rc::clone(&callbacks.on_toggle_show_hidden);
    let open_manage = Rc::clone(&callbacks.on_open_manage);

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
        .when(legacy_total > 0, |row| {
            row.child(
                div()
                    .id("picker-older-toggle")
                    .px(em(8.0))
                    .py(em(2.5))
                    .rounded_full()
                    .border_1()
                    .border_color(if show_older {
                        with_alpha(theme.accent, 0.60)
                    } else {
                        theme.border
                    })
                    .bg(if show_older {
                        theme.accent_soft
                    } else {
                        gpui::transparent_black()
                    })
                    .flex()
                    .items_center()
                    .gap(em(4.0))
                    .cursor_pointer()
                    .text_size(em(11.0))
                    .text_color(if show_older { theme.text } else { theme.muted })
                    .hover(|s| s.border_color(theme.border_strong).text_color(theme.text))
                    .on_click(move |_ev, win, cx| toggle_older(win, cx))
                    .child(icon(
                        "history",
                        11.0,
                        if show_older {
                            theme.accent
                        } else {
                            theme.muted
                        },
                    ))
                    .child(tr(lang, "Ältere")),
            )
        })
        .when(hidden_total > 0 || show_hidden, |row| {
            row.child(
                div()
                    .id("picker-hidden-toggle")
                    .px(em(8.0))
                    .py(em(2.5))
                    .rounded_full()
                    .border_1()
                    .border_color(if show_hidden {
                        with_alpha(theme.accent, 0.60)
                    } else {
                        theme.border
                    })
                    .bg(if show_hidden {
                        theme.accent_soft
                    } else {
                        gpui::transparent_black()
                    })
                    .flex()
                    .items_center()
                    .gap(em(4.0))
                    .cursor_pointer()
                    .text_size(em(11.0))
                    .text_color(if show_hidden { theme.text } else { theme.muted })
                    .hover(|s| s.border_color(theme.border_strong).text_color(theme.text))
                    .on_click(move |_ev, win, cx| toggle_hidden(win, cx))
                    .child(icon(
                        if show_hidden { "eye" } else { "eye-off" },
                        11.0,
                        if show_hidden {
                            theme.accent
                        } else {
                            theme.muted
                        },
                    ))
                    .child(SharedString::from(format!(
                        "{} ({hidden_total})",
                        tr(lang, "Ausgeblendete")
                    ))),
            )
        })
        .child(div().flex_1())
        .child(
            div()
                .id("picker-manage-btn")
                .px(em(8.0))
                .py(em(2.5))
                .rounded(theme.radius_sm)
                .flex()
                .items_center()
                .gap(em(4.0))
                .cursor_pointer()
                .text_size(em(11.0))
                .text_color(theme.subtle)
                .hover(|s| s.bg(theme.hover).text_color(theme.text))
                .on_click(move |_ev, win, cx| open_manage(win, cx))
                .child(icon("sliders-horizontal", 11.0, theme.subtle))
                .child(tr(lang, "Verwalten")),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(installed: bool, models: Vec<(&str, &str)>) -> ProviderStatus {
        ProviderStatus {
            installed,
            models: models
                .into_iter()
                .map(|(id, label)| ModelInfo {
                    id: id.to_owned(),
                    label: label.to_owned(),
                    legacy: Some(false),
                    image: Some(false),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn filters_uninstalled_providers_and_searches_across_all_installed() {
        let mut statuses = HashMap::new();
        statuses.insert("claude".to_owned(), status(true, vec![]));
        statuses.insert(
            "codex".to_owned(),
            status(true, vec![("gpt-5.4", "GPT-5.4")]),
        );
        statuses.insert("ollama".to_owned(), status(false, vec![]));

        let order = Vec::new();
        let disabled = Vec::new();
        let hidden = HashMap::new();
        let custom = HashMap::new();

        let idle = ModelPickerFilter {
            selected_provider: "claude",
            active_provider: "claude",
            active_model: Some("claude-sonnet-5-5"),
            provider_order: &order,
            disabled_providers: &disabled,
            hidden_models: &hidden,
            custom_models: &custom,
            statuses: &statuses,
            show_older: false,
            show_hidden: false,
            kind: ModelPickerKind::Text,
            only_provider: None,
            query: "",
        };
        let data = build_picker_data(&idle);
        assert!(data.two_pane);
        let ids: Vec<&str> = data.groups.iter().map(|g| g.provider).collect();
        assert_eq!(ids, vec!["claude", "codex"]);

        // Searching "gpt" while Claude is selected must switch to single-pane and find Codex.
        let search = ModelPickerFilter {
            query: "gpt",
            ..idle
        };
        let search_data = build_picker_data(&search);
        assert!(!search_data.two_pane);
        assert_eq!(
            selectable_models(&search).into_iter().next(),
            Some(("codex".to_owned(), "gpt-5.4".to_owned()))
        );
    }
}
