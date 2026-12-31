use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::theme::{em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::markdown::{cached_image_dimensions, cached_image_exists, fit_image_box};
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{
    badge, btn, btn_danger, btn_ghost, btn_primary, section_card, view_header,
};
use crate::ui::text_input::TextInput;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, div, img, prelude::*, px};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;

pub struct ModelsUiState {
    pub hf_filter: String,
    pub inspected_repo: Option<Value>,
    pub selected_files: HashSet<String>,
    pub inspect_loading: bool,
    pub loaded_ids: HashSet<String>,
    pub config_open_id: Option<String>,
    pub test_model_id: Option<String>,
    pub test_prompt_input: Entity<TextInput>,
    pub test_running_id: Option<String>,
    pub test_output: String,
    pub test_image_path: Option<String>,
    pub py_logs_open: bool,
}

pub fn hf_hit_repo(item: &Value) -> String {
    item["repo"]
        .as_str()
        .or_else(|| item["id"].as_str())
        .unwrap_or_default()
        .to_owned()
}

fn fmt_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn render_models_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let py = app.py_status.as_ref();
    let py_ready = py.and_then(|v| v["ready"].as_bool()).unwrap_or(false);
    let py_ver = py.and_then(|v| v["pythonVersion"].as_str());
    let torch_ver = py.and_then(|v| v["torch"]["version"].as_str());
    let gpu_name = py.and_then(|v| v["torch"]["device"].as_str());
    let py_err = py.and_then(|v| v["error"].as_str());
    let py_details = [
        py_ver.map(|v| format!("Python {v}")),
        torch_ver.map(|v| format!("PyTorch {v}")),
        gpu_name.map(|d| format!("GPU: {d}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    let active_downloads: Vec<Value> = app.model_downloads.values().cloned().collect();
    let filters = [
        ("all", "Alle"),
        ("gguf", "GGUF"),
        ("text-generation", "Text / LLM"),
        ("text-to-image", "Bild / Diffusers"),
    ];

    crate::ui::motion::smooth_scroll_y("models-view-scroll")
        .size_full()
        .p(em(24.0))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .max_w(em(900.0))
                .flex()
                .flex_col()
                .gap(em(16.0))
                .child(view_header(
                    theme,
                    "cpu",
                    tr(lang, "Lokale Modelle"),
                    tr(lang, "Lokale KI-Modelle & Python-Laufzeit verwalten"),
                ))
                .child(
                    section_card(theme)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(8.0))
                                        .child(icon("cpu", 16.0, theme.accent))
                                        .child(
                                            div()
                                                .text_size(em(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .child(tr(
                                                    lang,
                                                    "Lokale KI-Laufzeit (Python · llama.cpp · Diffusers)",
                                                )),
                                        )
                                        .child(badge(
                                            theme,
                                            if py_ready {
                                                tr(lang, "Bereit")
                                            } else {
                                                tr(lang, "Nicht eingerichtet")
                                            },
                                            if py_ready { theme.ok } else { theme.warn },
                                            if py_ready {
                                                theme.ok_soft
                                            } else {
                                                theme.warn_soft
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(em(6.0))
                                        .child(
                                            btn(theme)
                                                .id("models-refresh-btn")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.refresh_local_models(cx);
                                                }))
                                                .child(if app.models_busy {
                                                    spinning_icon(
                                                        "models-refresh-spin",
                                                        "refresh-cw",
                                                        13.0,
                                                        theme.muted,
                                                    )
                                                    .into_any_element()
                                                } else {
                                                    icon("refresh-cw", 13.0, theme.muted)
                                                })
                                                .child(if app.models_busy {
                                                    tr(lang, "Lädt …")
                                                } else {
                                                    tr(lang, "Aktualisieren")
                                                }),
                                        )
                                        .child(
                                            btn_primary(theme)
                                                .id("models-py-setup")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.setup_python_env(cx);
                                                }))
                                                .child(icon("download", 13.0, theme.accent_fg))
                                                .child(if py_ready {
                                                    tr(lang, "Umgebung aktualisieren")
                                                } else {
                                                    tr(lang, "Einrichten")
                                                }),
                                        ),
                                ),
                        )
                        .when(!py_details.is_empty(), |card| {
                            card.child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(em(11.5))
                                    .text_color(theme.muted)
                                    .child(SharedString::from(py_details)),
                            )
                        })
                        .when_some(py_err, |card, err| {
                            card.child(
                                div()
                                    .text_size(em(11.5))
                                    .text_color(theme.warn)
                                    .child(SharedString::from(err.to_owned())),
                            )
                        })
                        .when(!app.py_logs.is_empty(), |card| {
                            card.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(em(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                btn_ghost(theme)
                                                    .id("py-logs-toggle")
                                                    .px(em(6.0))
                                                    .py(em(2.0))
                                                    .text_size(em(11.0))
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        this.models_ui.py_logs_open =
                                                            !this.models_ui.py_logs_open;
                                                        cx.notify();
                                                    }))
                                                    .child(icon("terminal", 12.0, theme.muted))
                                                    .child(SharedString::from(format!(
                                                        "Setup-Protokoll ({} Zeilen)",
                                                        app.py_logs.len()
                                                    ))),
                                            )
                                            .child(
                                                btn_ghost(theme)
                                                    .id("py-logs-clear")
                                                    .px(em(6.0))
                                                    .py(em(2.0))
                                                    .text_size(em(10.5))
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        this.py_logs.clear();
                                                        cx.notify();
                                                    }))
                                                    .child("Leeren"),
                                            ),
                                    )
                                    .when(app.models_ui.py_logs_open, |col| {
                                        col.child(
                                            crate::ui::motion::smooth_scroll_y_nested("py-logs-box")
                                                .w_full()
                                                .max_h(em(180.0))
                                                .p(em(8.0))
                                                .rounded(theme.radius_sm)
                                                .bg(theme.base)
                                                .border_1()
                                                .border_color(theme.border)
                                                .font_family("JetBrains Mono")
                                                .text_size(em(11.0))
                                                .text_color(theme.muted)
                                                .child(SharedString::from(app.py_logs.join("\n"))),
                                        )
                                    }),
                            )
                        }),
                )
                .when(!active_downloads.is_empty(), |d| {
                    d.child(
                        section_card(theme)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(7.0))
                                    .child(icon("download", 14.0, theme.accent))
                                    .child(
                                        div()
                                            .text_size(em(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(SharedString::from(format!(
                                                "Downloads ({})",
                                                active_downloads.len()
                                            ))),
                                    ),
                            )
                            .children(active_downloads.into_iter().map(|dl| {
                                let id = dl["id"].as_str().unwrap_or_default().to_owned();
                                let repo = dl["repo"]
                                    .as_str()
                                    .or_else(|| dl["repoId"].as_str())
                                    .unwrap_or(&id)
                                    .to_owned();
                                let status = dl["status"].as_str().unwrap_or("running").to_owned();
                                let rec = dl["received"].as_u64().unwrap_or(0);
                                let tot = dl["total"].as_u64().unwrap_or(0);
                                let pct = if tot > 0 {
                                    ((rec as f64 / tot as f64) * 100.0).clamp(0.0, 100.0) as f32
                                } else {
                                    0.0
                                };
                                let err = dl["error"].as_str().map(ToOwned::to_owned);
                                let pause_id = id.clone();
                                let cancel_id = id.clone();
                                div()
                                    .w_full()
                                    .p(em(10.0))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.overlay)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .flex_col()
                                    .gap(em(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(em(8.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(em(7.0))
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .text_size(em(12.5))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(theme.text)
                                                            .truncate()
                                                            .child(SharedString::from(repo)),
                                                    )
                                                    .child(badge(
                                                        theme,
                                                        status.clone(),
                                                        if status == "done" {
                                                            theme.ok
                                                        } else if status == "error" {
                                                            theme.bad
                                                        } else {
                                                            theme.accent
                                                        },
                                                        if status == "done" {
                                                            theme.ok_soft
                                                        } else if status == "error" {
                                                            theme.bad_soft
                                                        } else {
                                                            theme.accent_soft
                                                        },
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(em(5.0))
                                                    .when(status == "running", |r| {
                                                        r.child(
                                                            btn(theme)
                                                                .id(SharedString::from(format!(
                                                                    "dl-pause-{id}"
                                                                )))
                                                                .px(em(7.0))
                                                                .py(em(3.0))
                                                                .text_size(em(11.0))
                                                                .on_click(cx.listener(
                                                                    move |this, _ev, _win, cx| {
                                                                        this.pause_model_download(
                                                                            &pause_id, cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child("Pause"),
                                                        )
                                                    })
                                                    .when(
                                                        matches!(
                                                            status.as_str(),
                                                            "running" | "paused" | "error"
                                                        ),
                                                        |r| {
                                                            r.child(
                                                                btn_danger(theme)
                                                                    .id(SharedString::from(
                                                                        format!("dl-cancel-{id}"),
                                                                    ))
                                                                    .px(em(7.0))
                                                                    .py(em(3.0))
                                                                    .text_size(em(11.0))
                                                                    .on_click(cx.listener(
                                                                        move |this, _ev, _win, cx| {
                                                                            this.cancel_model_download(
                                                                                &cancel_id, cx,
                                                                            );
                                                                        },
                                                                    ))
                                                                    .child("Abbrechen"),
                                                            )
                                                        },
                                                    ),
                                            ),
                                    )
                                    .when(tot > 0, |box_d| {
                                        box_d
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(5.0))
                                                    .rounded_full()
                                                    .bg(theme.base)
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .h_full()
                                                            .w(gpui::relative(pct / 100.0))
                                                            .bg(theme.accent),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .font_family("JetBrains Mono")
                                                    .text_size(em(10.5))
                                                    .text_color(theme.subtle)
                                                    .child(SharedString::from(format!(
                                                        "{} / {} ({pct:.0}%)",
                                                        fmt_size(rec),
                                                        fmt_size(tot)
                                                    ))),
                                            )
                                    })
                                    .when_some(err, |box_d, e| {
                                        box_d.child(
                                            div()
                                                .text_size(em(11.0))
                                                .text_color(theme.bad)
                                                .child(SharedString::from(e)),
                                        )
                                    })
                            })),
                    )
                })
                .child(
                    section_card(theme)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(7.0))
                                        .child(icon("search", 14.0, theme.muted))
                                        .child(
                                            div()
                                                .text_size(em(13.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .child(tr(lang, "Hugging Face durchsuchen")),
                                        ),
                                )
                                .child(div().flex().gap(em(4.0)).children(
                                    filters.into_iter().map(|(fid, label)| {
                                        let active = app.models_ui.hf_filter == fid;
                                        btn(theme)
                                            .id(SharedString::from(format!("hf-flt-{fid}")))
                                            .px(em(8.0))
                                            .py(em(3.0))
                                            .text_size(em(11.0))
                                            .bg(if active {
                                                theme.accent_soft
                                            } else {
                                                theme.surface
                                            })
                                            .text_color(if active {
                                                theme.accent
                                            } else {
                                                theme.muted
                                            })
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.set_hf_filter(fid, cx);
                                            }))
                                            .child(label)
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(em(8.0))
                                .child(div().flex_1().child(app.hf_query_input.clone()))
                                .child(
                                    btn_primary(theme)
                                        .id("hf-search-btn")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.search_hf_models(cx);
                                        }))
                                        .child(if app.models_busy {
                                            spinning_icon(
                                                "hf-search-spin",
                                                "loader-circle",
                                                13.0,
                                                theme.accent_fg,
                                            )
                                            .into_any_element()
                                        } else {
                                            icon("search", 13.0, theme.accent_fg)
                                        })
                                        .child(if app.models_busy {
                                            tr(lang, "Sucht …")
                                        } else {
                                            tr(lang, "Suchen")
                                        }),
                                ),
                        )
                        .when_some(app.models_ui.inspected_repo.clone(), |card, info| {
                            card.child(render_repo_inspector(app, &info, cx))
                        })
                        .when(
                            app.hf_searched && app.hf_results.is_empty() && !app.models_busy,
                            |d| {
                                d.child(
                                    div()
                                        .py(em(10.0))
                                        .text_size(em(12.0))
                                        .text_color(theme.subtle)
                                        .child(tr(
                                            lang,
                                            "Keine passenden Modelle auf Hugging Face gefunden.",
                                        )),
                                )
                            },
                        )
                        .children(app.hf_results.iter().take(20).map(|item| {
                            let repo = hf_hit_repo(item);
                            let downloads = item["downloads"].as_u64().unwrap_or(0);
                            let likes = item["likes"].as_u64().unwrap_or(0);
                            let pipeline = item["pipelineTag"].as_str().map(ToOwned::to_owned);
                            let license = item["license"].as_str().map(ToOwned::to_owned);
                            let dl_repo = repo.clone();
                            let insp_repo = repo.clone();
                            let meta_line = [
                                Some(format!("{downloads} Downloads")),
                                (likes > 0).then(|| format!("{likes} Likes")),
                                pipeline,
                                license,
                            ]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(" · ");

                            div()
                                .w_full()
                                .px(em(10.0))
                                .py(em(8.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.overlay)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(em(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(repo.clone())),
                                        )
                                        .child(
                                            div()
                                                .text_size(em(11.0))
                                                .text_color(theme.subtle)
                                                .truncate()
                                                .child(SharedString::from(meta_line)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(5.0))
                                        .child(
                                            btn(theme)
                                                .id(SharedString::from(format!("hf-insp-{repo}")))
                                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                    this.inspect_hf_repo(&insp_repo, cx);
                                                }))
                                                .child(icon("files", 12.5, theme.muted))
                                                .child("Dateien"),
                                        )
                                        .child(
                                            btn_primary(theme)
                                                .id(SharedString::from(format!("hf-dl-{repo}")))
                                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                    this.download_hf_model(&dl_repo, cx);
                                                }))
                                                .child(icon("download", 12.5, theme.accent_fg))
                                                .child("Laden"),
                                        ),
                                )
                        })),
                )
                .child(
                    section_card(theme)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(em(7.0))
                                        .child(icon("package", 14.0, theme.muted))
                                        .child(
                                            div()
                                                .text_size(em(13.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text)
                                                .child(SharedString::from(format!(
                                                    "Installierte lokale Modelle ({})",
                                                    app.local_models.len()
                                                ))),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(em(6.0))
                                        .child(
                                            btn(theme)
                                                .id("models-import-file")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.import_local_model_dialog(false, cx);
                                                }))
                                                .child(icon("file-plus", 12.5, theme.muted))
                                                .child(tr(lang, "Datei importieren")),
                                        )
                                        .child(
                                            btn(theme)
                                                .id("models-import-dir")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.import_local_model_dialog(true, cx);
                                                }))
                                                .child(icon("folder-plus", 12.5, theme.muted))
                                                .child(tr(lang, "Ordner importieren")),
                                        ),
                                ),
                        )
                        .when(app.local_models.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.subtle)
                                    .child("Noch keine lokalen Modelle installiert."),
                            )
                        })
                        .children(app.local_models.iter().map(|m| render_local_model_card(app, m, cx))),
                ),
        )
        .into_any_element()
}

fn render_repo_inspector(app: &QuorumApp, info: &Value, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let repo = info["repo"].as_str().unwrap_or_default().to_owned();
    let files = info["files"].as_array().cloned().unwrap_or_default();
    let sel_count = app.models_ui.selected_files.len();
    let dl_repo = repo.clone();
    let dl_files: Vec<String> = app.models_ui.selected_files.iter().cloned().collect();

    div()
        .w_full()
        .p(em(12.0))
        .rounded(theme.radius_sm)
        .bg(theme.base)
        .border_1()
        .border_color(with_alpha(theme.accent, 0.45))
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
                        .text_size(em(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(SharedString::from(format!(
                            "Dateien in {repo} ({})",
                            files.len()
                        ))),
                )
                .child(
                    div()
                        .flex()
                        .gap(em(6.0))
                        .child(
                            btn_primary(theme)
                                .id("hf-insp-dl-selected")
                                .when(sel_count == 0, |b| b.opacity(0.45))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if !dl_files.is_empty() {
                                        this.download_hf_files(&dl_repo, dl_files.clone(), cx);
                                    }
                                }))
                                .child(icon("download", 12.0, theme.accent_fg))
                                .child(SharedString::from(format!("Auswahl laden ({sel_count})"))),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("hf-insp-close")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.models_ui.inspected_repo = None;
                                    this.models_ui.selected_files.clear();
                                    cx.notify();
                                }))
                                .child("Schließen"),
                        ),
                ),
        )
        .child(
            crate::ui::motion::smooth_scroll_y_nested("hf-insp-file-list")
                .max_h(em(220.0))
                .flex()
                .flex_col()
                .gap(em(3.0))
                .children(files.iter().take(80).enumerate().map(|(i, f)| {
                    let path = f["path"].as_str().unwrap_or_default().to_owned();
                    let size = f["size"].as_u64().unwrap_or(0);
                    let checked = app.models_ui.selected_files.contains(&path);
                    let toggle_path = path.clone();
                    div()
                        .id(SharedString::from(format!("hf-insp-f-{i}")))
                        .w_full()
                        .px(em(8.0))
                        .py(em(5.0))
                        .rounded(theme.radius_sm)
                        .bg(if checked {
                            theme.accent_soft
                        } else {
                            theme.surface
                        })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(em(8.0))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            if !this.models_ui.selected_files.remove(&toggle_path) {
                                this.models_ui.selected_files.insert(toggle_path.clone());
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .min_w_0()
                                .child(icon(
                                    if checked { "check-square" } else { "square" },
                                    12.5,
                                    if checked { theme.accent } else { theme.subtle },
                                ))
                                .child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(em(11.5))
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(SharedString::from(path)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(fmt_size(size))),
                        )
                })),
        )
        .into_any_element()
}

fn render_local_model_card(app: &QuorumApp, m: &Value, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let id = m["id"].as_str().unwrap_or_default().to_owned();
    let name = m["name"]
        .as_str()
        .or_else(|| m["id"].as_str())
        .unwrap_or("Modell")
        .to_owned();
    let format = m["format"].as_str().unwrap_or_default();
    let quant = m["quantization"].as_str();
    let arch = m["architecture"].as_str();
    let size_bytes = m["sizeBytes"].as_u64().unwrap_or(0);
    let is_image = m["capabilities"]
        .as_array()
        .is_some_and(|c| c.iter().any(|x| x.as_str() == Some("image")))
        || format == "diffusers";
    let loaded = app.models_ui.loaded_ids.contains(&id);
    let cfg_open = app.models_ui.config_open_id.as_deref() == Some(id.as_str());
    let test_open = app.models_ui.test_model_id.as_deref() == Some(id.as_str());
    let gpu_layers = m["load"]["gpuLayers"].as_i64().unwrap_or(-1);
    let ctx_size = m["load"]["contextSize"].as_u64().unwrap_or(8192);
    let trust_remote = m["load"]["trustRemoteCode"].as_bool().unwrap_or(false);

    let subtitle = [
        (!format.is_empty()).then(|| format.to_ascii_uppercase()),
        quant.map(ToOwned::to_owned),
        arch.map(ToOwned::to_owned),
        (size_bytes > 0).then(|| fmt_size(size_bytes)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    let id_load = id.clone();
    let id_cfg = id.clone();
    let id_test = id.clone();
    let id_del = id.clone();
    let id_run_test = id.clone();

    div()
        .w_full()
        .p(em(10.0))
        .rounded(theme.radius_sm)
        .bg(theme.overlay)
        .border_1()
        .border_color(if loaded {
            with_alpha(theme.ok, 0.45)
        } else {
            theme.border
        })
        .flex()
        .flex_col()
        .gap(em(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(em(8.0))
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
                                        .text_size(em(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(SharedString::from(name)),
                                )
                                .when(loaded, |r| {
                                    r.child(badge(theme, "Geladen", theme.ok, theme.ok_soft))
                                })
                                .when(is_image, |r| {
                                    r.child(badge(theme, "Bild", theme.accent, theme.accent_soft))
                                }),
                        )
                        .when(!subtitle.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(subtitle)),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(5.0))
                        .child(
                            btn(theme)
                                .id(SharedString::from(format!("loc-load-{id}")))
                                .px(em(8.0))
                                .py(em(4.0))
                                .text_size(em(11.5))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if loaded {
                                        this.unload_local_model(&id_load, cx);
                                    } else {
                                        this.load_local_model(&id_load, cx);
                                    }
                                }))
                                .child(if loaded { "Entladen" } else { "Laden" }),
                        )
                        .child(
                            btn(theme)
                                .id(SharedString::from(format!("loc-test-{id}")))
                                .px(em(8.0))
                                .py(em(4.0))
                                .text_size(em(11.5))
                                .bg(if test_open {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if this.models_ui.test_model_id.as_deref()
                                        == Some(id_test.as_str())
                                    {
                                        this.models_ui.test_model_id = None;
                                    } else {
                                        this.models_ui.test_model_id = Some(id_test.clone());
                                        this.models_ui.test_output.clear();
                                        this.models_ui.test_image_path = None;
                                    }
                                    cx.notify();
                                }))
                                .child(icon("play", 11.5, theme.accent))
                                .child("Test"),
                        )
                        .child(
                            btn(theme)
                                .id(SharedString::from(format!("loc-cfg-{id}")))
                                .px(em(8.0))
                                .py(em(4.0))
                                .text_size(em(11.5))
                                .bg(if cfg_open {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if this.models_ui.config_open_id.as_deref()
                                        == Some(id_cfg.as_str())
                                    {
                                        this.models_ui.config_open_id = None;
                                    } else {
                                        this.models_ui.config_open_id = Some(id_cfg.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(icon("sliders-horizontal", 11.5, theme.muted)),
                        )
                        .child(
                            btn_danger(theme)
                                .id(SharedString::from(format!("loc-rm-{id}")))
                                .px(em(8.0))
                                .py(em(4.0))
                                .text_size(em(11.5))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.delete_local_model(&id_del, cx);
                                }))
                                .child(icon("trash-2", 12.0, theme.bad)),
                        ),
                ),
        )
        .when(cfg_open, |card| {
            let id_g = id.clone();
            let id_c = id.clone();
            let id_t = id.clone();
            card.child(
                div()
                    .pt(em(6.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(em(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(4.0))
                            .child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .child("GPU-Layer:"),
                            )
                            .children(
                                [
                                    (-1_i64, "Auto"),
                                    (0, "CPU"),
                                    (16, "16"),
                                    (32, "32"),
                                    (99, "Alle"),
                                ]
                                .into_iter()
                                .map(|(val, lbl)| {
                                    let cur = gpu_layers == val;
                                    let target = id_g.clone();
                                    btn(theme)
                                        .id(SharedString::from(format!("mcfg-gpu-{id}-{val}")))
                                        .px(em(6.0))
                                        .py(em(2.0))
                                        .text_size(em(10.5))
                                        .bg(if cur {
                                            theme.accent_soft
                                        } else {
                                            theme.surface
                                        })
                                        .text_color(if cur { theme.accent } else { theme.muted })
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.patch_local_model_config(
                                                &target,
                                                &json!({ "gpuLayers": val }),
                                                cx,
                                            );
                                        }))
                                        .child(lbl)
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(4.0))
                            .child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .child("Kontext:"),
                            )
                            .children([4096_u64, 8192, 16384, 32768].into_iter().map(|val| {
                                let cur = ctx_size == val;
                                let target = id_c.clone();
                                btn(theme)
                                    .id(SharedString::from(format!("mcfg-ctx-{id}-{val}")))
                                    .px(em(6.0))
                                    .py(em(2.0))
                                    .text_size(em(10.5))
                                    .bg(if cur {
                                        theme.accent_soft
                                    } else {
                                        theme.surface
                                    })
                                    .text_color(if cur { theme.accent } else { theme.muted })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.patch_local_model_config(
                                            &target,
                                            &json!({ "contextSize": val }),
                                            cx,
                                        );
                                    }))
                                    .child(SharedString::from(format!("{}k", val / 1024)))
                            })),
                    )
                    .child(
                        btn_ghost(theme)
                            .id(SharedString::from(format!("mcfg-trc-{id}")))
                            .px(em(7.0))
                            .py(em(2.0))
                            .text_size(em(10.5))
                            .bg(if trust_remote {
                                theme.warn_soft
                            } else {
                                gpui::transparent_black()
                            })
                            .text_color(if trust_remote {
                                theme.warn
                            } else {
                                theme.muted
                            })
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.patch_local_model_config(
                                    &id_t,
                                    &json!({ "trustRemoteCode": !trust_remote }),
                                    cx,
                                );
                            }))
                            .child("trustRemoteCode"),
                    ),
            )
        })
        .when(test_open, |card| {
            let testing = app.models_ui.test_running_id.is_some();
            card.child(
                div()
                    .pt(em(6.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(
                        div()
                            .flex()
                            .gap(em(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .child(app.models_ui.test_prompt_input.clone()),
                            )
                            .when(testing, |r| {
                                r.child(
                                    btn_danger(theme)
                                        .id("loc-test-stop")
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.cancel_local_model_test(cx);
                                        }))
                                        .child("Stop"),
                                )
                            })
                            .when(!testing, |r| {
                                r.child(
                                    btn_primary(theme)
                                        .id("loc-test-go")
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.run_local_model_test(&id_run_test, is_image, cx);
                                        }))
                                        .child(if is_image { "Generieren" } else { "Senden" }),
                                )
                            }),
                    )
                    .when(!app.models_ui.test_output.is_empty(), |col| {
                        col.child(
                            div()
                                .p(em(8.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.base)
                                .text_size(em(12.0))
                                .text_color(theme.text)
                                .child(SharedString::from(app.models_ui.test_output.clone())),
                        )
                    })
                    .when_some(
                        app.models_ui
                            .test_image_path
                            .clone()
                            .filter(|p| cached_image_exists(p)),
                        |col, p| {
                            let (img_w, img_h) =
                                fit_image_box(cached_image_dimensions(&p), 320.0, 320.0);
                            col.child(
                                div()
                                    .w(em(img_w))
                                    .h(em(img_h))
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .rounded(theme.radius_sm)
                                    .child(
                                        img(PathBuf::from(p))
                                            .w_full()
                                            .h_full()
                                            .object_fit(gpui::ObjectFit::Contain),
                                    ),
                            )
                        },
                    ),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_hf_repo_with_id_fallback() {
        let hit = json!({ "repo": "Qwen/Qwen2.5-Coder-7B-GGUF", "downloads": 12345 });
        assert_eq!(hf_hit_repo(&hit), "Qwen/Qwen2.5-Coder-7B-GGUF");

        let legacy = json!({ "id": "bartowski/Llama-3.2-3B-GGUF" });
        assert_eq!(hf_hit_repo(&legacy), "bartowski/Llama-3.2-3B-GGUF");
    }
}
