use crate::i18n::{Lang, tr};
use crate::state::catalog::{
    all_models_for_provider_with_images, canonical_model, default_visible_model, is_model_hidden,
    model_display_label, model_efforts, ordered_providers, provider_meta,
};
use crate::state::models::{ModelInfo, ProviderStatus};
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::{provider_color, provider_icon_name, provider_mark};
use crate::ui::icons::icon;
use crate::ui::motion::smooth_scroll_y;
use crate::ui::primitives::{btn, icon_btn, island_float, simple_tooltip, status_dot};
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
    pub on_toggle_older: PickerAction,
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
    tabbed: bool,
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

pub fn picker_providers(filter: &ModelPickerFilter<'_>) -> Vec<&'static str> {
    let data = build_picker_data(filter);
    if !data.tabbed {
        return Vec::new();
    }
    data.groups.iter().map(|g| g.provider).collect()
}

pub fn short_provider_name(provider_id: &str) -> &'static str {
    match provider_id {
        "claude" => "Claude",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "kimi" => "Kimi",
        "opencode" => "OpenCode",
        "acp" => "ACP",
        "ollama" => "Ollama",
        "local" => "Lokal",
        "api" => "API",
        other => provider_meta(other).name,
    }
}

pub fn render_model_picker_popover(
    props: &ModelPickerProps<'_>,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let theme = props.theme;
    let filter = &props.filter;
    let data = build_picker_data(filter);
    let visible = visible_groups(&data);
    let scope_groups: Vec<&PickerGroup> = if data.tabbed {
        visible.clone()
    } else {
        data.groups.iter().collect()
    };
    let legacy_total: usize = scope_groups.iter().map(|g| g.legacy_count).sum();
    let total_visible_models: usize = visible.iter().map(|g| g.models.len()).sum();
    let has_query = !filter.query.is_empty();

    island_float(theme)
        .id("model-picker-dialog")
        .w(em(336.0))
        .max_w(gpui::relative(0.92))
        .rounded(theme.radius)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(render_search_bar(
            theme,
            props.search_input.clone(),
            has_query,
            Rc::clone(&callbacks.on_clear_search),
        ))
        .when(data.tabbed, |card| {
            card.child(render_provider_strip(props, &data, callbacks))
        })
        .child(render_model_list(
            props,
            &data,
            &visible,
            total_visible_models,
            callbacks,
        ))
        .child(render_footer(
            theme,
            props.lang,
            legacy_total,
            filter.show_older,
            callbacks,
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
                if hidden && !is_selected {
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
    let tabbed = needle.is_empty() && groups.len() > 1;

    PickerData {
        groups,
        resolved_provider,
        tabbed,
        needle,
        selected_canonical,
    }
}

fn visible_groups(data: &PickerData) -> Vec<&PickerGroup> {
    if !data.tabbed {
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

fn render_search_bar(
    theme: &Theme,
    search_input: Entity<TextInput>,
    has_query: bool,
    on_clear: PickerAction,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(em(7.0))
        .px(em(10.0))
        .py(em(6.0))
        .border_b_1()
        .border_color(theme.border)
        .child(icon("search", 13.0, theme.subtle))
        .child(div().flex_1().min_w_0().child(search_input))
        .when(has_query, |row| {
            row.child(
                icon_btn(theme, 20.0)
                    .id("picker-clear-search")
                    .on_click(move |_ev, win, cx| on_clear(win, cx))
                    .child(icon("x", 11.5, theme.subtle)),
            )
        })
        .into_any_element()
}

fn render_provider_strip(
    props: &ModelPickerProps<'_>,
    data: &PickerData,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let theme = props.theme;

    div()
        .w_full()
        .px(em(8.0))
        .py(em(6.0))
        .bg(with_alpha(theme.surface, 0.42))
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .flex_wrap()
        .gap(em(4.0))
        .children(data.groups.iter().map(|group| {
            let pid = group.provider;
            let meta = provider_meta(pid);
            let color = provider_color(pid);
            let selected = Some(pid) == data.resolved_provider;
            let owns_current = pid == props.filter.active_provider;
            let cb = Rc::clone(&callbacks.on_pick_provider);
            let pid_owned = pid.to_owned();
            let tip = format!("{} · {}", meta.name, meta.vendor);

            div()
                .id(SharedString::from(format!("pick-prov-{pid}")))
                .px(em(8.0))
                .py(em(4.0))
                .rounded_full()
                .border_1()
                .border_color(if selected {
                    with_alpha(color, 0.55)
                } else {
                    with_alpha(theme.border, 0.7)
                })
                .bg(if selected {
                    with_alpha(color, 0.16)
                } else {
                    with_alpha(theme.base, 0.35)
                })
                .flex()
                .items_center()
                .gap(em(5.0))
                .cursor_pointer()
                .when(group.disabled, |d| d.opacity(0.55))
                .when(!selected, |d| {
                    d.hover(|s| s.bg(theme.hover).border_color(theme.border_strong))
                })
                .tooltip(simple_tooltip(*theme, tip, None))
                .on_click(move |_ev, win, cx| cb(pid_owned.clone(), win, cx))
                .child(icon(
                    provider_icon_name(pid),
                    11.5,
                    if selected {
                        color
                    } else {
                        with_alpha(color, 0.85)
                    },
                ))
                .child(
                    div()
                        .text_size(em(11.5))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if selected { theme.text } else { theme.muted })
                        .child(short_provider_name(pid)),
                )
                .when(owns_current && !selected, |pill| {
                    pill.child(status_dot(color, em(4.5)))
                })
        }))
        .into_any_element()
}

fn render_model_list(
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
        return render_empty_picker(theme, lang, &data.needle, callbacks);
    }

    let show_provider_inline = !data.needle.is_empty() && data.groups.len() > 1;
    let mut row_cursor = 0usize;
    let rendered_groups: Vec<AnyElement> = visible
        .iter()
        .map(|group| {
            render_model_group(
                props,
                data,
                group,
                show_provider_inline,
                &mut row_cursor,
                clamped_cursor,
                callbacks,
            )
        })
        .collect();

    smooth_scroll_y("picker-model-list")
        .w_full()
        .max_h(em(248.0))
        .p(em(5.0))
        .flex()
        .flex_col()
        .gap(em(2.0))
        .children(rendered_groups)
        .into_any_element()
}

fn render_empty_picker(
    theme: &Theme,
    lang: Lang,
    needle: &str,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let manage = Rc::clone(&callbacks.on_open_manage);
    let clear = Rc::clone(&callbacks.on_clear_search);
    let msg = if needle.is_empty() {
        tr(lang, "Keine aktiven Anbieter verfügbar.")
    } else {
        tr(lang, "Keine Modelle gefunden")
    };

    div()
        .w_full()
        .px(em(14.0))
        .py(em(20.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(em(8.0))
        .child(div().text_size(em(12.0)).text_color(theme.muted).child(msg))
        .when(!needle.is_empty(), |col| {
            col.child(
                btn(theme)
                    .id("picker-empty-clear-btn")
                    .py(em(4.0))
                    .text_size(em(11.5))
                    .on_click(move |_ev, win, cx| clear(win, cx))
                    .child(icon("x", 12.0, theme.muted))
                    .child(tr(lang, "Suche zurücksetzen")),
            )
        })
        .when(needle.is_empty(), |col| {
            col.child(
                btn(theme)
                    .id("picker-empty-setup-btn")
                    .py(em(4.0))
                    .text_size(em(11.5))
                    .on_click(move |_ev, win, cx| manage(win, cx))
                    .child(icon("sliders-horizontal", 12.0, theme.muted))
                    .child(tr(lang, "Anbieter einrichten")),
            )
        })
        .into_any_element()
}

fn render_model_group(
    props: &ModelPickerProps<'_>,
    data: &PickerData,
    group: &PickerGroup,
    show_provider_inline: bool,
    row_cursor: &mut usize,
    highlighted_cursor: Option<usize>,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let theme = props.theme;
    let lang = props.lang;
    let filter = &props.filter;
    let custom = filter.custom_models.get(group.provider).map(Vec::as_slice);
    let provider_default = default_visible_model(
        group.provider,
        filter.statuses,
        custom,
        filter.hidden_models,
        filter.show_older,
    );

    if group.models.is_empty() {
        return render_empty_group(theme, lang, group, filter.show_older, callbacks);
    }

    let subsections = group_subsections(&group.models);
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(em(1.0))
        .children(subsections.into_iter().map(|(section_key, list)| {
            let section_label = if section_key.is_empty() || show_provider_inline {
                None
            } else {
                Some(subgroup_title(&section_key))
            };
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(em(1.0))
                .when_some(section_label, |col, title| {
                    col.child(
                        div()
                            .px(em(8.0))
                            .pt(em(6.0))
                            .pb(em(2.0))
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
                    render_model_row(
                        ModelRowProps {
                            theme,
                            lang,
                            provider: group.provider,
                            model,
                            is_active,
                            is_kbd_focus,
                            show_provider_inline,
                        },
                        callbacks,
                    )
                }))
        }))
        .into_any_element()
}

fn render_empty_group(
    theme: &Theme,
    lang: Lang,
    group: &PickerGroup,
    show_older: bool,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let show_older_cb = Rc::clone(&callbacks.on_toggle_older);
    let manage_cb = Rc::clone(&callbacks.on_open_manage);
    let only_legacy = group.hidden_count == 0 && group.legacy_count > 0 && !show_older;
    let all_hidden = group.hidden_count > 0;

    div()
        .w_full()
        .px(em(12.0))
        .py(em(18.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(em(8.0))
        .child(
            div()
                .text_size(em(11.5))
                .text_color(theme.subtle)
                .child(if all_hidden {
                    "Alle Modelle sind ausgeblendet."
                } else {
                    "Keine Modelle verfügbar."
                }),
        )
        .when(only_legacy, |col| {
            col.child(
                btn(theme)
                    .id(SharedString::from(format!(
                        "picker-older-all-{}",
                        group.provider
                    )))
                    .py(em(3.5))
                    .text_size(em(11.5))
                    .on_click(move |_ev, win, cx| show_older_cb(win, cx))
                    .child(icon("history", 11.5, theme.muted))
                    .child(tr(lang, "Ältere")),
            )
        })
        .when(all_hidden, |col| {
            col.child(
                btn(theme)
                    .id(SharedString::from(format!(
                        "picker-manage-{}",
                        group.provider
                    )))
                    .py(em(3.5))
                    .text_size(em(11.5))
                    .on_click(move |_ev, win, cx| manage_cb(win, cx))
                    .child(icon("sliders-horizontal", 11.5, theme.muted))
                    .child(tr(lang, "Verwalten")),
            )
        })
        .into_any_element()
}

#[derive(Clone, Copy)]
struct ModelRowProps<'a> {
    theme: &'a Theme,
    lang: Lang,
    provider: &'a str,
    model: &'a ModelInfo,
    is_active: bool,
    is_kbd_focus: bool,
    show_provider_inline: bool,
}

fn render_model_row(props: ModelRowProps<'_>, callbacks: &ModelPickerCallbacks) -> AnyElement {
    let ModelRowProps {
        theme,
        lang,
        provider,
        model,
        is_active,
        is_kbd_focus,
        show_provider_inline,
    } = props;
    let is_legacy = model.legacy.unwrap_or(false);
    let has_reasoning = !model_efforts(provider, Some(model)).is_empty();
    let has_speed = !model.speed_tiers.is_empty();
    let label = model_display_label(model);
    let color = provider_color(provider);
    let select_cb = Rc::clone(&callbacks.on_pick_model);
    let prov = provider.to_owned();
    let mid = model.id.clone();

    div()
        .id(SharedString::from(format!("pick-model-{prov}-{mid}")))
        .w_full()
        .px(em(8.0))
        .py(em(5.5))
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
        .when(!is_active, |d| d.hover(|s| s.bg(theme.hover)))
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
                .gap(em(7.0))
                .min_w_0()
                .flex_1()
                .child(if show_provider_inline {
                    provider_mark(provider, 9.0)
                } else {
                    status_dot(
                        if is_active {
                            color
                        } else {
                            with_alpha(color, 0.45)
                        },
                        em(6.0),
                    )
                    .into_any_element()
                })
                .child(
                    div()
                        .text_size(em(12.5))
                        .font_weight(if is_active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(theme.text)
                        .truncate()
                        .child(SharedString::from(label)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(5.0))
                .flex_shrink_0()
                .when(is_legacy, |row| {
                    row.child(
                        div()
                            .px(em(4.5))
                            .py(em(0.5))
                            .rounded(em(4.0))
                            .bg(theme.surface)
                            .text_size(em(9.5))
                            .text_color(theme.subtle)
                            .child(tr(lang, "Älter")),
                    )
                })
                .when(show_provider_inline, |row| {
                    row.child(
                        div()
                            .text_size(em(10.0))
                            .text_color(theme.subtle)
                            .child(short_provider_name(provider)),
                    )
                })
                .when(!show_provider_inline && has_speed, |row| {
                    row.child(icon("zap", 11.0, theme.warn))
                })
                .when(!show_provider_inline && has_reasoning, |row| {
                    row.child(icon("brain", 11.0, with_alpha(theme.subtle, 0.8)))
                })
                .when(is_active, |row| {
                    row.child(icon("check", 13.0, theme.accent))
                }),
        )
        .into_any_element()
}

fn render_footer(
    theme: &Theme,
    lang: Lang,
    legacy_total: usize,
    show_older: bool,
    callbacks: &ModelPickerCallbacks,
) -> AnyElement {
    let toggle_older = Rc::clone(&callbacks.on_toggle_older);
    let open_manage = Rc::clone(&callbacks.on_open_manage);

    div()
        .w_full()
        .border_t_1()
        .border_color(theme.border)
        .bg(with_alpha(theme.surface, 0.30))
        .px(em(8.0))
        .py(em(4.5))
        .flex()
        .items_center()
        .justify_between()
        .gap(em(6.0))
        .child(if legacy_total > 0 {
            div()
                .id("picker-older-toggle")
                .px(em(6.0))
                .py(em(2.0))
                .rounded(theme.radius_sm)
                .bg(if show_older {
                    theme.accent_soft
                } else {
                    gpui::transparent_black()
                })
                .flex()
                .items_center()
                .gap(em(4.0))
                .cursor_pointer()
                .text_size(em(10.5))
                .text_color(if show_older { theme.text } else { theme.subtle })
                .hover(|s| s.bg(theme.hover).text_color(theme.text))
                .on_click(move |_ev, win, cx| toggle_older(win, cx))
                .child(icon(
                    "history",
                    10.5,
                    if show_older {
                        theme.accent
                    } else {
                        theme.subtle
                    },
                ))
                .child(tr(lang, "Ältere"))
                .into_any_element()
        } else {
            div().into_any_element()
        })
        .child(
            div()
                .id("picker-manage-btn")
                .px(em(6.0))
                .py(em(2.0))
                .rounded(theme.radius_sm)
                .flex()
                .items_center()
                .gap(em(4.0))
                .cursor_pointer()
                .text_size(em(10.5))
                .text_color(theme.subtle)
                .hover(|s| s.bg(theme.hover).text_color(theme.text))
                .on_click(move |_ev, win, cx| open_manage(win, cx))
                .child(icon("sliders-horizontal", 10.5, theme.subtle))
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
            kind: ModelPickerKind::Text,
            only_provider: None,
            query: "",
        };
        let data = build_picker_data(&idle);
        assert!(data.tabbed);
        assert_eq!(picker_providers(&idle), vec!["claude", "codex"]);
        assert_eq!(short_provider_name("claude"), "Claude");
        assert_eq!(short_provider_name("codex"), "Codex");
        assert_eq!(short_provider_name("kimi"), "Kimi");

        // Searching "gpt" while Claude is selected must search across all installed providers.
        let search = ModelPickerFilter {
            query: "gpt",
            ..idle
        };
        let search_data = build_picker_data(&search);
        assert!(!search_data.tabbed);
        assert!(picker_providers(&search).is_empty());
        assert_eq!(
            selectable_models(&search).into_iter().next(),
            Some(("codex".to_owned(), "gpt-5.4".to_owned()))
        );
    }
}
