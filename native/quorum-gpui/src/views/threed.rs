use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{
    all_models_for_provider, canonical_model, default_visible_model, model_display_label,
    provider_meta,
};
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::provider_dot;
use crate::ui::icons::icon;
use crate::ui::markdown::cached_image_exists;
use crate::ui::motion::{
    SPRING_SNAPPY, backdrop_in, chevron_indicator, pop_in, run_beam, spinning_icon, spring_phase,
};
use crate::ui::primitives::{
    anchored_above_popover, badge, btn, btn_danger, btn_ghost, btn_primary, composer_shell,
    icon_btn, island_float, section_card, simple_tooltip,
};
use gpui::{
    AnimationExt, AnyElement, App, Bounds, Context, FontWeight, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, ScrollDelta, ScrollEvent,
    SharedString, Window, canvas, div, img, point, prelude::*, px, rgba,
};
use quorum_core::threed::{BbModelInput, CompiledMesh, compile_bbmodel};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreeDTab {
    Viewport,
    Files,
    Textures,
    Animations,
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreeDViewMode {
    Mesh3D,
    Render,
    Live,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreeDDragKind {
    Orbit,
    Pan,
    RenderPan,
}

#[derive(Clone, Copy, Debug)]
pub struct ThreeDDrag {
    pub kind: ThreeDDragKind,
    pub last_x: f32,
    pub last_y: f32,
}

#[derive(Clone, Debug)]
pub struct ThreeDWorkfile {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub format: Option<String>,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct ThreeDTexture {
    pub name: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub preview_path: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ThreeDAnimation {
    pub name: String,
    pub length: f64,
    pub loop_mode: String,
    pub frames: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ThreeDHistoryEntry {
    pub file: String,
    pub at: u64,
}

#[derive(Clone, Debug)]
pub struct ThreeDToolStatus {
    pub id: String,
    pub installed: bool,
    pub version: Option<String>,
    pub mcp: bool,
    pub sandbox: String,
    pub size: u64,
    pub path: Option<String>,
}

pub fn parse_threed_tool_statuses(val: &Value) -> Vec<ThreeDToolStatus> {
    if let Some(arr) = val.as_array() {
        return arr
            .iter()
            .filter_map(|item| {
                let id = item["id"].as_str()?.to_owned();
                Some(ThreeDToolStatus {
                    id,
                    installed: item["installed"].as_bool().unwrap_or(false),
                    version: item["version"].as_str().map(ToOwned::to_owned),
                    mcp: item["mcp"]
                        .as_bool()
                        .or_else(|| item["mcpInstalled"].as_bool())
                        .unwrap_or(false),
                    sandbox: item["sandbox"].as_str().unwrap_or("none").to_owned(),
                    size: item["size"].as_u64().unwrap_or(0),
                    path: item["path"].as_str().map(ToOwned::to_owned),
                })
            })
            .collect();
    }
    let mut out = Vec::new();
    for id in ["blockbench", "blender"] {
        if let Some(obj) = val.get(id) {
            out.push(ThreeDToolStatus {
                id: id.to_owned(),
                installed: obj["installed"]
                    .as_bool()
                    .or_else(|| obj.as_bool())
                    .unwrap_or(false),
                version: obj["version"].as_str().map(ToOwned::to_owned),
                mcp: obj["mcp"].as_bool().unwrap_or(false),
                sandbox: obj["sandbox"].as_str().unwrap_or("none").to_owned(),
                size: obj["size"].as_u64().unwrap_or(0),
                path: obj["path"].as_str().map(ToOwned::to_owned),
            });
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct ThreeDDetail {
    pub id: String,
    pub name: String,
    pub dir: String,
    pub files: Vec<ThreeDWorkfile>,
    pub textures: Vec<ThreeDTexture>,
    pub animations: Vec<ThreeDAnimation>,
    pub renders: Vec<String>,
    pub render_path: Option<String>,
    pub mesh: Option<Arc<CompiledMesh>>,
    pub history: Vec<ThreeDHistoryEntry>,
}

pub struct ThreeDState {
    pub active: Option<ThreeDDetail>,
    pub demo_mesh: Arc<CompiledMesh>,
    pub show_demo_viewport: bool,
    pub tab: ThreeDTab,
    pub view_mode: ThreeDViewMode,
    pub running: bool,
    pub log: Vec<String>,
    pub log_expanded: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub drag_mode: ThreeDDragKind,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub show_grid: bool,
    pub wireframe: bool,
    pub auto_rotate: bool,
    pub drag: Option<ThreeDDrag>,
    pub render_zoom: f32,
    pub render_pan_x: f32,
    pub render_pan_y: f32,
    pub anim_selected: usize,
    pub anim_playing: bool,
    pub anim_frame: usize,
    pub anim_last_tick: Instant,
    pub viewer_open: bool,
    pub live_frame_path: Option<String>,
    pub live_frame_seq: u64,
    pub live_error: Option<String>,
}

impl ThreeDState {
    pub fn new() -> Self {
        Self {
            active: None,
            demo_mesh: Arc::new(build_demo_mesh()),
            show_demo_viewport: false,
            tab: ThreeDTab::Viewport,
            view_mode: ThreeDViewMode::Mesh3D,
            running: false,
            log: Vec::new(),
            log_expanded: true,
            provider: None,
            model: None,
            drag_mode: ThreeDDragKind::Orbit,
            yaw: 0.68,
            pitch: 0.42,
            dist: 3.1,
            pan_x: 0.0,
            pan_y: 0.0,
            show_grid: true,
            wireframe: false,
            auto_rotate: false,
            drag: None,
            render_zoom: 1.0,
            render_pan_x: 0.0,
            render_pan_y: 0.0,
            anim_selected: 0,
            anim_playing: false,
            anim_frame: 0,
            anim_last_tick: Instant::now(),
            viewer_open: false,
            live_frame_path: None,
            live_frame_seq: 0,
            live_error: None,
        }
    }

    pub fn set_preset(&mut self, preset: &str) {
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.dist = 3.1;
        match preset {
            "front" => {
                self.yaw = 0.0;
                self.pitch = 0.06;
            }
            "side" => {
                self.yaw = std::f32::consts::FRAC_PI_2;
                self.pitch = 0.06;
            }
            "top" => {
                self.yaw = 0.0;
                self.pitch = 1.42;
            }
            _ => {
                self.yaw = 0.68;
                self.pitch = 0.42;
            }
        }
    }
}

pub fn render_threed_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let state = &app.threed;

    if state.active.is_none() && !state.show_demo_viewport {
        return div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(render_threed_empty_hero(app, cx)),
            )
            .child(render_threed_composer(app, cx))
            .when(app.threed_tools_open, |d| {
                d.child(render_threed_tools_modal(app, cx))
            })
            .into_any_element();
    }

    let project_name = state
        .active
        .as_ref()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Quorum 3D Studio · Vorschau".to_owned());
    let anim_count = state
        .active
        .as_ref()
        .map(|p| p.animations.len())
        .unwrap_or(0);
    let mesh = state
        .active
        .as_ref()
        .and_then(|p| p.mesh.clone())
        .unwrap_or_else(|| Arc::clone(&state.demo_mesh));
    let has_render = state
        .active
        .as_ref()
        .and_then(|p| p.render_path.as_deref())
        .is_some_and(cached_image_exists);

    let tabs = [
        (ThreeDTab::Viewport, "box", "Viewport"),
        (ThreeDTab::Files, "files", "Dateien"),
        (ThreeDTab::Textures, "palette", "Texturen"),
        (ThreeDTab::Animations, "clapperboard", "Animationen"),
        (ThreeDTab::History, "history", "Verlauf"),
    ];

    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .child(
            div()
                .w_full()
                .px(em(16.0))
                .py(em(8.0))
                .border_b_1()
                .border_color(theme.border)
                .bg(with_alpha(theme.surface, 0.40))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .min_w_0()
                        .child(
                            div()
                                .text_size(em(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(project_name)),
                        )
                        .child(badge(
                            theme,
                            format!("{} Würfel · {} Anim.", mesh.cube_count, anim_count),
                            theme.muted,
                            theme.surface,
                        )),
                )
                .child(
                    div()
                        .p(em(2.0))
                        .rounded_full()
                        .bg(with_alpha(theme.base, 0.60))
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .gap(em(2.0))
                        .children(tabs.into_iter().map(|(tab, ico, label)| {
                            let active = state.tab == tab;
                            div()
                                .id(SharedString::from(format!("3d-tab-{label}")))
                                .px(em(10.0))
                                .py(em(4.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .gap(em(5.0))
                                .cursor_pointer()
                                .text_size(em(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .bg(if active {
                                    theme.overlay
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if active { theme.text } else { theme.subtle })
                                .hover(|s| s.text_color(theme.text))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.threed.tab = tab;
                                    cx.notify();
                                }))
                                .child(icon(
                                    ico,
                                    12.5,
                                    if active { theme.accent } else { theme.subtle },
                                ))
                                .child(label)
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .child(
                            btn(theme)
                                .id("3d-tools-header-btn")
                                .px(em(8.0))
                                .py(em(4.0))
                                .text_size(em(11.5))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.open_threed_tools_modal(cx);
                                }))
                                .child(icon("wrench", 12.5, theme.muted))
                                .child(tr(app.lang, "Werkzeuge")),
                        )
                        .child(
                            btn(theme)
                                .id("3d-open-menu-btn")
                                .px(em(9.0))
                                .py(em(4.0))
                                .text_size(em(11.5))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed_open_menu_open = !this.threed_open_menu_open;
                                    cx.notify();
                                }))
                                .child(icon("external-link", 12.5, theme.muted))
                                .child(tr(app.lang, "Öffnen / Export"))
                                .child(icon("chevron-down", 11.5, theme.subtle)),
                        ),
                ),
        )
        .child(match state.tab {
            ThreeDTab::Viewport => render_viewport_area(app, mesh, has_render, cx),
            ThreeDTab::Files => render_files_tab(app, cx),
            ThreeDTab::Textures => render_textures_tab(app),
            ThreeDTab::Animations => render_animations_tab(app, cx),
            ThreeDTab::History => render_history_tab(app, cx),
        })
        .when(state.running || !state.log.is_empty(), |d| {
            d.child(render_inline_run_log(app, cx))
        })
        .child(render_threed_composer(app, cx))
        .when(app.threed_open_menu_open, |d| {
            d.child(render_open_in_popover(app, cx))
        })
        .when(app.threed_tools_open, |d| {
            d.child(render_threed_tools_modal(app, cx))
        })
        .into_any_element()
}

fn render_inline_run_log(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let state = &app.threed;
    let tail: Vec<String> = state.log.iter().rev().take(6).rev().cloned().collect();
    div()
        .w_full()
        .px(em(16.0))
        .pt(em(6.0))
        .flex()
        .justify_center()
        .child(
            div()
                .w_full()
                .max_w(em(880.0))
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .border_1()
                .border_color(if state.running {
                    with_alpha(theme.accent, 0.45)
                } else {
                    theme.border
                })
                .px(em(10.0))
                .py(em(6.0))
                .flex()
                .flex_col()
                .gap(em(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("3d-log-toggle")
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed.log_expanded = !this.threed.log_expanded;
                                    cx.notify();
                                }))
                                .child(if state.running {
                                    spinning_icon(
                                        "3d-log-spin",
                                        "loader-circle",
                                        12.0,
                                        theme.accent,
                                    )
                                    .into_any_element()
                                } else {
                                    icon("terminal", 12.0, theme.muted)
                                })
                                .child(
                                    div()
                                        .text_size(em(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .child(SharedString::from(if state.running {
                                            format!(
                                                "Modellierung läuft … ({} Einträge)",
                                                state.log.len()
                                            )
                                        } else {
                                            format!("Laufprotokoll ({} Einträge)", state.log.len())
                                        })),
                                ),
                        )
                        .when(!state.running, |r| {
                            r.child(
                                btn_ghost(theme)
                                    .id("3d-log-clear")
                                    .px(em(6.0))
                                    .py(em(2.0))
                                    .text_size(em(10.5))
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.threed.log.clear();
                                        cx.notify();
                                    }))
                                    .child("Leeren"),
                            )
                        }),
                )
                .when(state.log_expanded && !tail.is_empty(), |box_d| {
                    box_d.child(
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(em(11.0))
                            .line_height(em(15.5))
                            .text_color(theme.muted)
                            .child(SharedString::from(tail.join("\n"))),
                    )
                }),
        )
        .into_any_element()
}

fn render_threed_composer(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let state = &app.threed;
    let active_provider = state
        .provider
        .clone()
        .unwrap_or_else(|| app.store.data.settings.default_provider.clone());
    let custom_models = app
        .store
        .data
        .settings
        .custom_models
        .get(&active_provider)
        .map(Vec::as_slice);
    let models = all_models_for_provider(&active_provider, &app.store.statuses, custom_models);
    let active_model_id = state
        .model
        .as_deref()
        .map(|mid| canonical_model(&active_provider, mid))
        .or_else(|| {
            app.store
                .data
                .settings
                .provider_defaults
                .get(&active_provider)
                .and_then(|d| d.model.as_deref())
                .map(|mid| canonical_model(&active_provider, mid))
        })
        .or_else(|| {
            default_visible_model(
                &active_provider,
                &app.store.statuses,
                custom_models,
                &app.store.data.settings.hidden_models,
                app.store.data.settings.show_older_models.unwrap_or(false),
            )
        });
    let model_label = active_model_id
        .as_deref()
        .and_then(|mid| models.iter().find(|m| m.id == mid))
        .map(model_display_label)
        .or(active_model_id)
        .unwrap_or_else(|| provider_meta(&active_provider).name.to_owned());
    let can_send = app.threed_prompt_has_text;

    div()
        .w_full()
        .px(em(16.0))
        .py(em(12.0))
        .flex()
        .justify_center()
        .flex_shrink_0()
        .child(
            composer_shell(theme)
                .relative()
                .w_full()
                .max_w(em(880.0))
                .flex()
                .flex_col()
                .when(state.running, |d| {
                    d.child(run_beam("threed-composer-run-beam", theme.accent))
                })
                .child(
                    div()
                        .px(em(14.0))
                        .pt(em(10.0))
                        .pb(em(4.0))
                        .child(app.threed_prompt.clone()),
                )
                .child(
                    div()
                        .border_t_1()
                        .border_color(with_alpha(theme.border, 0.6))
                        .px(em(10.0))
                        .py(em(6.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .relative()
                                .child(
                                    btn_ghost(theme)
                                        .id("3d-model-picker-btn")
                                        .gap(em(6.0))
                                        .bg(if app.model_picker_open {
                                            theme.hover
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .on_click(cx.listener(|this, _ev, win, cx| {
                                            this.open_model_picker(win, cx);
                                        }))
                                        .child(provider_dot(&active_provider, 7.0))
                                        .child(
                                            div()
                                                .max_w(em(192.0))
                                                .text_size(em(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(model_label)),
                                        )
                                        .child(chevron_indicator(
                                            app.model_picker_open,
                                            theme.subtle,
                                        )),
                                )
                                .when(app.model_picker_open, |anchor| {
                                    anchor.child(anchored_above_popover(
                                        "model-picker-pop",
                                        app.render_model_picker_card(cx),
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(6.0))
                                .when(state.running, |row| {
                                    row.child(
                                        div()
                                            .id("3d-cancel-btn")
                                            .h(em(32.0))
                                            .w(em(44.0))
                                            .rounded_full()
                                            .bg(theme.bad_soft)
                                            .border_1()
                                            .border_color(with_alpha(theme.bad, 0.35))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.cancel_threed_run(cx);
                                            }))
                                            .child(icon("square", 13.0, theme.bad)),
                                    )
                                })
                                .child(
                                    div()
                                        .id("3d-run-btn")
                                        .h(em(32.0))
                                        .w(em(44.0))
                                        .rounded_full()
                                        .bg(theme.accent)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.run_threed_prompt(cx);
                                        }))
                                        .child(icon("arrow-up", 16.0, theme.accent_fg))
                                        .with_spring(
                                            "3d-run-wake",
                                            spring_phase(SPRING_SNAPPY, can_send),
                                            |el, phase| {
                                                el.opacity(
                                                    phase.interpolate_clamped(0.38_f32, 1.0_f32),
                                                )
                                            },
                                        ),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn render_threed_empty_hero(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;

    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(em(14.0))
        .child(
            div()
                .w(em(56.0))
                .h(em(56.0))
                .rounded(theme.radius_island)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_center()
                .child(icon("cuboid", 26.0, theme.accent)),
        )
        .child(
            div()
                .text_size(em(22.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child("3D Studio"),
        )
        .child(
            div()
                .max_w(em(440.0))
                .text_center()
                .text_size(em(13.0))
                .text_color(theme.muted)
                .child("Erzeuge und bearbeite Blockbench- & Blender-Modelle mit nativer Rust-3D-Vorschau. Beschreibe unten direkt dein Modell oder lege ein Projekt an."),
        )
        .child(
            div()
                .pt(em(6.0))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_center()
                .gap(em(10.0))
                .child(
                    btn_primary(theme)
                        .id("3d-hero-new")
                        .rounded_full()
                        .px(em(18.0))
                        .py(em(8.0))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.create_threed_project(cx);
                        }))
                        .child(icon("plus", 15.0, theme.accent_fg))
                        .child(tr(lang, "Neues 3D-Projekt erstellen")),
                )
                .child(
                    btn(theme)
                        .id("3d-hero-demo")
                        .rounded_full()
                        .px(em(14.0))
                        .py(em(8.0))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.threed.show_demo_viewport = true;
                            cx.notify();
                        }))
                        .child(icon("box", 14.0, theme.muted))
                        .child("Viewport-Vorschau"),
                )
                .child(
                    btn(theme)
                        .id("3d-hero-tools")
                        .rounded_full()
                        .px(em(14.0))
                        .py(em(8.0))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.open_threed_tools_modal(cx);
                        }))
                        .child(icon("wrench", 14.0, theme.muted))
                        .child("Blender & Blockbench"),
                ),
        )
        .into_any_element()
}

fn render_open_in_popover(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let has_project = app.threed.active.is_some();
    let active_fmt = app
        .store
        .data
        .settings
        .threed
        .as_ref()
        .and_then(|t| t.default_export_format.as_deref())
        .unwrap_or("glb");
    backdrop_in(
        "3d-open-bg",
        div()
            .id("3d-open-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.threed_open_menu_open = false;
                cx.notify();
            }))
            .child(
                div().absolute().top(em(46.0)).right(em(16.0)).child(pop_in(
                    "3d-open-pop",
                    island_float(theme)
                        .id("3d-open-card")
                        .w(em(236.0))
                        .p(em(6.0))
                        .rounded(theme.radius)
                        .flex()
                        .flex_col()
                        .gap(em(3.0))
                        .on_click(|_ev, _win, cx| cx.stop_propagation())
                        .child(
                            btn_ghost(theme)
                                .id("3d-open-blockbench-btn")
                                .w_full()
                                .justify_start()
                                .when(!has_project, |b| b.opacity(0.45))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed_open_menu_open = false;
                                    this.open_threed_external("3d:open-window", cx);
                                }))
                                .child(icon("box", 13.5, theme.accent))
                                .child("In Blockbench öffnen"),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("3d-open-blender-btn")
                                .w_full()
                                .justify_start()
                                .when(!has_project, |b| b.opacity(0.45))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed_open_menu_open = false;
                                    this.open_threed_external("3d:open-blender", cx);
                                }))
                                .child(icon("cuboid", 13.5, theme.muted))
                                .child("In Blender öffnen"),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("3d-open-dir-btn")
                                .w_full()
                                .justify_start()
                                .when(!has_project, |b| b.opacity(0.45))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed_open_menu_open = false;
                                    if let Some(dir) =
                                        this.threed.active.as_ref().map(|p| p.dir.as_str())
                                        && !dir.is_empty()
                                    {
                                        let _ = crate::state::backend::Backend::reveal_path(dir);
                                    }
                                    cx.notify();
                                }))
                                .child(icon("folder-open", 13.5, theme.muted))
                                .child("Im Ordner zeigen"),
                        )
                        .child(div().my(em(2.0)).h(px(1.0)).bg(theme.border))
                        .child(
                            div()
                                .px(em(6.0))
                                .text_size(em(10.5))
                                .text_color(theme.subtle)
                                .child("Export-Format"),
                        )
                        .child(div().px(em(4.0)).pb(em(2.0)).flex().gap(em(4.0)).children(
                            ["glb", "gltf", "obj", "fbx"].into_iter().map(|fmt| {
                                let is_cur = active_fmt.eq_ignore_ascii_case(fmt);
                                btn(theme)
                                    .id(SharedString::from(format!("3d-fmt-{fmt}")))
                                    .flex_1()
                                    .px(em(4.0))
                                    .py(em(3.0))
                                    .text_size(em(10.5))
                                    .bg(if is_cur {
                                        theme.accent_soft
                                    } else {
                                        theme.surface
                                    })
                                    .text_color(if is_cur { theme.accent } else { theme.muted })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.store
                                            .data
                                            .settings
                                            .threed
                                            .get_or_insert_with(Default::default)
                                            .default_export_format = Some(fmt.to_owned());
                                        this.store.mark_settings_dirty();
                                        cx.notify();
                                    }))
                                    .child(SharedString::from(fmt.to_ascii_uppercase()))
                            }),
                        ))
                        .child(
                            btn_primary(theme)
                                .id("3d-export-btn")
                                .w_full()
                                .when(!has_project, |b| b.opacity(0.45))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed_open_menu_open = false;
                                    this.export_threed_project(cx);
                                }))
                                .child(icon("download", 13.5, theme.accent_fg))
                                .child(SharedString::from(format!(
                                    "Exportieren ({})",
                                    active_fmt.to_ascii_uppercase()
                                ))),
                        ),
                )),
            ),
    )
    .into_any_element()
}

fn render_threed_tools_modal(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let parsed = app
        .threed_tools_status
        .as_ref()
        .map(parse_threed_tool_statuses)
        .unwrap_or_default();
    let find_tool = |id: &str| {
        parsed
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .unwrap_or(ThreeDToolStatus {
                id: id.to_owned(),
                installed: false,
                version: None,
                mcp: false,
                sandbox: "none".to_owned(),
                size: 0,
                path: None,
            })
    };
    let blender = find_tool("blender");
    let blockbench = find_tool("blockbench");
    let preferred_tool = app
        .store
        .data
        .settings
        .threed
        .as_ref()
        .and_then(|t| t.preferred_tool.as_deref())
        .unwrap_or("blender");

    backdrop_in(
        "3d-tools-bg",
        div()
            .id("3d-tools-backdrop")
            .absolute()
            .inset_0()
            .bg(with_alpha(theme.base, 0.56))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _ev, _win, cx| {
                this.threed_tools_open = false;
                cx.notify();
            }))
            .child(pop_in(
                "3d-tools-pop",
                island_float(theme)
                    .id("3d-tools-card")
                    .w(em(520.0))
                    .max_w(gpui::relative(0.92))
                    .p(em(18.0))
                    .flex()
                    .flex_col()
                    .gap(em(12.0))
                    .on_click(|_ev, _win, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(8.0))
                                    .child(icon("wrench", 15.0, theme.accent))
                                    .child(
                                        div()
                                            .text_size(em(14.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child("3D-Werkzeuge (Blender & Blockbench)"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(em(4.0))
                                    .child(
                                        icon_btn(theme, 26.0)
                                            .id("3d-tools-refresh")
                                            .tooltip(simple_tooltip(*theme, "Neu prüfen", None))
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.refresh_threed_tools(cx);
                                            }))
                                            .child(icon("refresh-cw", 13.0, theme.muted)),
                                    )
                                    .child(
                                        icon_btn(theme, 26.0)
                                            .id("3d-tools-close")
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.threed_tools_open = false;
                                                cx.notify();
                                            }))
                                            .child(icon("x", 14.0, theme.muted)),
                                    ),
                            ),
                    )
                    .child(render_tool_card(
                        app,
                        &blender,
                        "Blender",
                        "Geometrie, Rendern & Export (GLB/OBJ/FBX)",
                        cx,
                    ))
                    .child(render_tool_card(
                        app,
                        &blockbench,
                        "Blockbench",
                        "Interaktiver Editor & Live-Ansicht",
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pt(em(4.0))
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .text_size(em(12.0))
                                    .text_color(theme.muted)
                                    .child("Bevorzugtes Werkzeug"),
                            )
                            .child(
                                div().flex().gap(em(6.0)).children(
                                    [("blender", "Blender"), ("blockbench", "Blockbench")]
                                        .into_iter()
                                        .map(|(tid, label)| {
                                            let active = preferred_tool == tid;
                                            btn(theme)
                                                .id(SharedString::from(format!("3d-pref-{tid}")))
                                                .px(em(10.0))
                                                .py(em(4.0))
                                                .text_size(em(11.5))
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
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        this.store
                                                            .data
                                                            .settings
                                                            .threed
                                                            .get_or_insert_with(Default::default)
                                                            .preferred_tool = Some(tid.to_owned());
                                                        this.store.mark_settings_dirty();
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(label)
                                        }),
                                ),
                            ),
                    ),
            )),
    )
    .into_any_element()
}

fn render_tool_card(
    app: &QuorumApp,
    tool: &ThreeDToolStatus,
    title: &'static str,
    subtitle: &'static str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let progress = app.threed_tool_progress.get(&tool.id);
    let busy = progress.is_some_and(|p| {
        let st = p["stage"].as_str().unwrap_or_default();
        !matches!(st, "" | "done" | "error" | "cancelled")
    });
    let prog_msg = progress
        .and_then(|p| {
            p["message"]
                .as_str()
                .or_else(|| p["stage"].as_str())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_default();
    let pct = progress.and_then(|p| {
        let r = p["received"].as_f64()?;
        let t = p["total"].as_f64()?;
        (t > 0.0).then_some((r / t * 100.0).clamp(0.0, 100.0) as f32)
    });
    let size_mb = if tool.size > 0 {
        format!("{:.0} MB", (tool.size as f64) / (1024.0 * 1024.0))
    } else {
        String::new()
    };
    let meta_line = [
        tool.version.clone().map(|v| format!("v{v}")),
        (!size_mb.is_empty()).then_some(size_mb),
        Some(format!("Sandbox: {}", tool.sandbox)),
        tool.path.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let tid_install = tool.id.clone();
    let tid_cancel = tool.id.clone();
    let tid_remove = tool.id.clone();
    let is_bb = tool.id == "blockbench";
    let mcp_on = tool.mcp;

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
                        .flex_col()
                        .gap(em(2.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .child(
                                    div()
                                        .text_size(em(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(title),
                                )
                                .child(badge(
                                    theme,
                                    if tool.installed { "Bereit" } else { "Fehlt" },
                                    if tool.installed {
                                        theme.ok
                                    } else {
                                        theme.subtle
                                    },
                                    if tool.installed {
                                        theme.ok_soft
                                    } else {
                                        theme.overlay
                                    },
                                )),
                        )
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(subtitle),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .when(busy, |r| {
                            r.child(
                                btn_danger(theme)
                                    .id(SharedString::from(format!("3d-tool-cancel-{}", tool.id)))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.cancel_threed_tool_install(&tid_cancel, cx);
                                    }))
                                    .child(icon("x", 12.0, theme.bad))
                                    .child("Abbrechen"),
                            )
                        })
                        .when(!busy && !tool.installed, |r| {
                            r.child(
                                btn_primary(theme)
                                    .id(SharedString::from(format!("3d-tool-install-{}", tool.id)))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.install_threed_tool(&tid_install, is_bb, cx);
                                    }))
                                    .child(icon("download", 12.5, theme.accent_fg))
                                    .child("Installieren"),
                            )
                        })
                        .when(!busy && tool.installed, |r| {
                            r.child(
                                btn_danger(theme)
                                    .id(SharedString::from(format!("3d-tool-remove-{}", tool.id)))
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.remove_threed_tool(&tid_remove, cx);
                                    }))
                                    .child(icon("trash-2", 12.0, theme.bad))
                                    .child("Entfernen"),
                            )
                        }),
                ),
        )
        .child(
            div()
                .font_family("JetBrains Mono")
                .text_size(em(11.0))
                .text_color(theme.subtle)
                .truncate()
                .child(SharedString::from(meta_line)),
        )
        .when(is_bb && tool.installed, |card| {
            card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(em(4.0))
                    .child(
                        div()
                            .text_size(em(11.5))
                            .text_color(theme.muted)
                            .child("Blockbench MCP-Plugin (Community)"),
                    )
                    .child(
                        btn(theme)
                            .id("3d-tool-mcp-toggle")
                            .px(em(8.0))
                            .py(em(3.0))
                            .text_size(em(11.0))
                            .bg(if mcp_on { theme.ok_soft } else { theme.surface })
                            .text_color(if mcp_on { theme.ok } else { theme.muted })
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.toggle_threed_mcp(!mcp_on, cx);
                            }))
                            .child(if mcp_on { "Aktiviert" } else { "Aktivieren" }),
                    ),
            )
        })
        .when(busy || !prog_msg.is_empty(), |card| {
            card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(4.0))
                    .child(div().text_size(em(11.0)).text_color(theme.accent).child(
                        SharedString::from(if let Some(p) = pct {
                            format!("{prog_msg} ({p:.0}%)")
                        } else {
                            prog_msg
                        }),
                    ))
                    .when_some(pct, |box_d, p| {
                        box_d.child(
                            div()
                                .w_full()
                                .h(px(4.0))
                                .rounded_full()
                                .bg(theme.overlay)
                                .overflow_hidden()
                                .child(
                                    div().h_full().w(gpui::relative(p / 100.0)).bg(theme.accent),
                                ),
                        )
                    }),
            )
        })
        .into_any_element()
}

fn render_viewport_area(
    app: &QuorumApp,
    mesh: Arc<CompiledMesh>,
    has_render: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let state = &app.threed;
    let camera = CameraParams {
        yaw: state.yaw,
        pitch: state.pitch,
        dist: state.dist,
        pan_x: state.pan_x,
        pan_y: state.pan_y,
        show_grid: state.show_grid,
        wireframe: state.wireframe,
        bg_top: theme.base,
        grid_color: theme.border_strong,
        wire_color: with_alpha(theme.accent, 0.72),
    };

    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(match state.view_mode {
            ThreeDViewMode::Render => render_movable_render_view(app, cx),
            ThreeDViewMode::Live => render_live_viewer_view(app, cx),
            ThreeDViewMode::Mesh3D => div()
                .id("3d-interactive-stage")
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .bg(theme.base)
                .overflow_hidden()
                .cursor_grab()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _win, _cx| {
                        let x: f32 = ev.position.x.into();
                        let y: f32 = ev.position.y.into();
                        let kind = if ev.modifiers.shift {
                            ThreeDDragKind::Pan
                        } else {
                            this.threed.drag_mode
                        };
                        this.threed.drag = Some(ThreeDDrag {
                            kind,
                            last_x: x,
                            last_y: y,
                        });
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, ev: &MouseDownEvent, _win, _cx| {
                        let x: f32 = ev.position.x.into();
                        let y: f32 = ev.position.y.into();
                        this.threed.drag = Some(ThreeDDrag {
                            kind: ThreeDDragKind::Pan,
                            last_x: x,
                            last_y: y,
                        });
                    }),
                )
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _win, cx| {
                    let Some(mut drag) = this.threed.drag else {
                        return;
                    };
                    if ev.pressed_button.is_none() {
                        this.threed.drag = None;
                        return;
                    }
                    let x: f32 = ev.position.x.into();
                    let y: f32 = ev.position.y.into();
                    let dx = x - drag.last_x;
                    let dy = y - drag.last_y;
                    drag.last_x = x;
                    drag.last_y = y;
                    this.threed.drag = Some(drag);
                    match drag.kind {
                        ThreeDDragKind::Orbit => {
                            this.threed.yaw -= dx * 0.009;
                            this.threed.pitch = (this.threed.pitch + dy * 0.008).clamp(-1.48, 1.48);
                        }
                        ThreeDDragKind::Pan => {
                            let scale = this.threed.dist * 0.0022;
                            this.threed.pan_x += dx * scale;
                            this.threed.pan_y -= dy * scale;
                        }
                        ThreeDDragKind::RenderPan => {}
                    }
                    cx.notify();
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseUpEvent, _win, _cx| {
                        this.threed.drag = None;
                    }),
                )
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(|this, _ev: &MouseUpEvent, _win, _cx| {
                        this.threed.drag = None;
                    }),
                )
                .on_scroll(cx.listener(|this, ev: &ScrollEvent, _win, cx| {
                    let dy = match ev.delta {
                        ScrollDelta::Pixels(p) => {
                            let y: f32 = p.y.into();
                            y * 0.02
                        }
                        ScrollDelta::Lines(l) => l.y * 0.25,
                    };
                    this.threed.dist = (this.threed.dist - dy).clamp(1.1, 14.0);
                    cx.notify();
                }))
                .child(
                    canvas(
                        move |_bounds, _win, _cx| (),
                        move |bounds: Bounds<Pixels>, (), window: &mut Window, _cx: &mut App| {
                            paint_3d_scene(bounds, &mesh, camera, window);
                        },
                    )
                    .size_full(),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(em(10.0))
                        .left(em(12.0))
                        .px(em(9.0))
                        .py(em(4.0))
                        .rounded(theme.radius_sm)
                        .bg(with_alpha(theme.island, 0.82))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(em(11.0))
                        .text_color(theme.subtle)
                        .child("Ziehen: Drehen · Rechtsklick / Shift: Verschieben · Mausrad: Zoom"),
                )
                .into_any_element(),
        })
        .child(
            div()
                .absolute()
                .top(em(10.0))
                .left(em(12.0))
                .p(em(3.0))
                .rounded_full()
                .bg(with_alpha(theme.island, 0.85))
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .gap(em(2.0))
                .child(
                    btn_ghost(theme)
                        .id("3d-mode-mesh")
                        .rounded_full()
                        .px(em(9.0))
                        .py(em(3.0))
                        .bg(if state.view_mode == ThreeDViewMode::Mesh3D {
                            theme.active
                        } else {
                            gpui::transparent_black()
                        })
                        .text_color(if state.view_mode == ThreeDViewMode::Mesh3D {
                            theme.text
                        } else {
                            theme.muted
                        })
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            if this.threed.viewer_open {
                                this.close_threed_live_viewer(cx);
                            }
                            this.threed.view_mode = ThreeDViewMode::Mesh3D;
                            cx.notify();
                        }))
                        .child(icon("box", 12.5, theme.accent))
                        .child("3D"),
                )
                .child(
                    btn_ghost(theme)
                        .id("3d-mode-render")
                        .rounded_full()
                        .px(em(9.0))
                        .py(em(3.0))
                        .bg(if state.view_mode == ThreeDViewMode::Render {
                            theme.active
                        } else {
                            gpui::transparent_black()
                        })
                        .text_color(if state.view_mode == ThreeDViewMode::Render {
                            theme.text
                        } else {
                            theme.muted
                        })
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            if this.threed.viewer_open {
                                this.close_threed_live_viewer(cx);
                            }
                            this.threed.view_mode = ThreeDViewMode::Render;
                            cx.notify();
                        }))
                        .child(icon(
                            "image",
                            12.5,
                            if has_render { theme.ok } else { theme.subtle },
                        ))
                        .child("Render"),
                )
                .when(state.active.is_some(), |bar| {
                    bar.child(
                        btn_ghost(theme)
                            .id("3d-mode-live")
                            .rounded_full()
                            .px(em(9.0))
                            .py(em(3.0))
                            .bg(if state.view_mode == ThreeDViewMode::Live {
                                theme.active
                            } else {
                                gpui::transparent_black()
                            })
                            .text_color(if state.view_mode == ThreeDViewMode::Live {
                                theme.text
                            } else {
                                theme.muted
                            })
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.open_threed_live_viewer(cx);
                            }))
                            .child(icon(
                                "radio",
                                12.5,
                                if state.viewer_open {
                                    theme.ok
                                } else {
                                    theme.subtle
                                },
                            ))
                            .child("Live"),
                    )
                }),
        )
        .when(state.view_mode == ThreeDViewMode::Mesh3D, |stage| {
            let is_pan = state.drag_mode == ThreeDDragKind::Pan;
            stage.child(
                div()
                    .absolute()
                    .top(em(10.0))
                    .right(em(12.0))
                    .p(em(3.0))
                    .rounded_full()
                    .bg(with_alpha(theme.island, 0.85))
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .gap(em(2.0))
                    .child(
                        icon_btn(theme, 26.0)
                            .id("3d-toggle-drag-mode")
                            .rounded_full()
                            .tooltip(simple_tooltip(
                                *theme,
                                if is_pan {
                                    "Modus: Verschieben (klicken für Drehen)"
                                } else {
                                    "Modus: Drehen (klicken für Verschieben)"
                                },
                                None,
                            ))
                            .bg(if is_pan {
                                theme.accent_soft
                            } else {
                                gpui::transparent_black()
                            })
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.threed.drag_mode =
                                    if this.threed.drag_mode == ThreeDDragKind::Pan {
                                        ThreeDDragKind::Orbit
                                    } else {
                                        ThreeDDragKind::Pan
                                    };
                                cx.notify();
                            }))
                            .child(icon(
                                if is_pan { "move" } else { "orbit" },
                                13.0,
                                if is_pan { theme.accent } else { theme.muted },
                            )),
                    )
                    .child(preset_btn("iso", "Iso", theme, cx))
                    .child(preset_btn("front", tr(lang, "Vorne"), theme, cx))
                    .child(preset_btn("side", tr(lang, "Seite"), theme, cx))
                    .child(preset_btn("top", tr(lang, "Oben"), theme, cx))
                    .child(
                        icon_btn(theme, 26.0)
                            .id("3d-focus-reset")
                            .rounded_full()
                            .tooltip(simple_tooltip(*theme, "Kamera zurücksetzen", None))
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.threed.set_preset("iso");
                                cx.notify();
                            }))
                            .child(icon("focus", 13.0, theme.muted)),
                    )
                    .child(
                        icon_btn(theme, 26.0)
                            .id("3d-toggle-grid")
                            .rounded_full()
                            .tooltip(simple_tooltip(*theme, tr(lang, "Gitter"), None))
                            .bg(if state.show_grid {
                                theme.active
                            } else {
                                gpui::transparent_black()
                            })
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.threed.show_grid = !this.threed.show_grid;
                                cx.notify();
                            }))
                            .child(icon(
                                "grid-3x3",
                                13.0,
                                if state.show_grid {
                                    theme.text
                                } else {
                                    theme.subtle
                                },
                            )),
                    )
                    .child(
                        icon_btn(theme, 26.0)
                            .id("3d-toggle-wire")
                            .rounded_full()
                            .tooltip(simple_tooltip(*theme, tr(lang, "Drahtgitter"), None))
                            .bg(if state.wireframe {
                                theme.active
                            } else {
                                gpui::transparent_black()
                            })
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.threed.wireframe = !this.threed.wireframe;
                                cx.notify();
                            }))
                            .child(icon(
                                "layers",
                                13.0,
                                if state.wireframe {
                                    theme.accent
                                } else {
                                    theme.subtle
                                },
                            )),
                    )
                    .child(
                        icon_btn(theme, 26.0)
                            .id("3d-toggle-rot")
                            .rounded_full()
                            .tooltip(simple_tooltip(*theme, "Auto-Rotation", None))
                            .bg(if state.auto_rotate {
                                theme.accent_soft
                            } else {
                                gpui::transparent_black()
                            })
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.threed.auto_rotate = !this.threed.auto_rotate;
                                cx.notify();
                            }))
                            .child(icon(
                                "rotate-3d",
                                13.0,
                                if state.auto_rotate {
                                    theme.accent
                                } else {
                                    theme.subtle
                                },
                            )),
                    ),
            )
        })
        .into_any_element()
}

fn render_live_viewer_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let state = &app.threed;
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(theme.base)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(em(10.0))
        .when_some(
            state
                .live_frame_path
                .clone()
                .filter(|p| cached_image_exists(p)),
            |d, path| {
                d.child(
                    div()
                        .id(("3d-live-frame", state.live_frame_seq))
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p(em(12.0))
                        .child(
                            img(PathBuf::from(path))
                                .max_w(gpui::relative(0.95))
                                .max_h(gpui::relative(0.95))
                                .rounded(theme.radius),
                        ),
                )
            },
        )
        .when(state.live_frame_path.is_none(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(em(8.0))
                    .text_color(theme.subtle)
                    .child(if state.live_error.is_some() {
                        icon("triangle-alert", 24.0, theme.warn)
                    } else {
                        spinning_icon("3d-live-wait", "loader-circle", 22.0, theme.accent)
                            .into_any_element()
                    })
                    .child(SharedString::from(state.live_error.clone().unwrap_or_else(
                        || "Verbinde mit Blockbench Live-Ansicht …".to_owned(),
                    ))),
            )
        })
        .child(
            div().absolute().bottom(em(12.0)).right(em(12.0)).child(
                btn(theme)
                    .id("3d-live-close-btn")
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.close_threed_live_viewer(cx);
                        this.threed.view_mode = ThreeDViewMode::Mesh3D;
                        cx.notify();
                    }))
                    .child(icon("x", 12.5, theme.muted))
                    .child(tr(app.lang, "Live beenden")),
            ),
        )
        .into_any_element()
}

fn render_movable_render_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let renders: Vec<String> = app
        .threed
        .active
        .as_ref()
        .map(|p| {
            p.renders
                .iter()
                .filter(|r| cached_image_exists(r))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let render_path = app
        .threed
        .active
        .as_ref()
        .and_then(|p| p.render_path.clone())
        .filter(|p| cached_image_exists(p))
        .or_else(|| renders.first().cloned());

    let Some(path) = render_path else {
        return div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(em(8.0))
            .text_color(theme.subtle)
            .child(icon("image-off", 26.0, theme.subtle))
            .child("Noch kein Blender-Render für dieses Projekt vorhanden.")
            .child("Sende unten einen Prompt, um ein Modell & Render zu erzeugen.")
            .into_any_element();
    };

    let zoom = app.threed.render_zoom;
    let w = 520.0 * zoom;
    let h = 420.0 * zoom;
    let current_path = path.clone();

    div()
        .id("3d-render-stage")
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(theme.base)
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .cursor_grab()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, _win, cx| {
                if ev.click_count >= 2 {
                    this.threed.render_zoom = 1.0;
                    this.threed.render_pan_x = 0.0;
                    this.threed.render_pan_y = 0.0;
                    this.threed.drag = None;
                    cx.notify();
                    return;
                }
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                this.threed.drag = Some(ThreeDDrag {
                    kind: ThreeDDragKind::RenderPan,
                    last_x: x,
                    last_y: y,
                });
            }),
        )
        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _win, cx| {
            let Some(mut drag) = this.threed.drag else {
                return;
            };
            if ev.pressed_button.is_none() {
                this.threed.drag = None;
                return;
            }
            let x: f32 = ev.position.x.into();
            let y: f32 = ev.position.y.into();
            this.threed.render_pan_x += x - drag.last_x;
            this.threed.render_pan_y += y - drag.last_y;
            drag.last_x = x;
            drag.last_y = y;
            this.threed.drag = Some(drag);
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _ev: &MouseUpEvent, _win, _cx| {
                this.threed.drag = None;
            }),
        )
        .on_scroll(cx.listener(|this, ev: &ScrollEvent, _win, cx| {
            let dy = match ev.delta {
                ScrollDelta::Pixels(p) => {
                    let y: f32 = p.y.into();
                    y * 0.004
                }
                ScrollDelta::Lines(l) => l.y * 0.12,
            };
            this.threed.render_zoom = (this.threed.render_zoom + dy).clamp(0.4, 5.0);
            cx.notify();
        }))
        .child(
            div()
                .ml(px(app.threed.render_pan_x))
                .mt(px(app.threed.render_pan_y))
                .child(
                    img(PathBuf::from(path))
                        .w(px(w))
                        .h(px(h))
                        .rounded(theme.radius),
                ),
        )
        .when(renders.len() > 1, |stage| {
            stage.child(
                div()
                    .absolute()
                    .top(em(10.0))
                    .right(em(12.0))
                    .p(em(3.0))
                    .rounded_full()
                    .bg(with_alpha(theme.island, 0.85))
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .gap(em(2.0))
                    .children(renders.iter().enumerate().map(|(i, rp)| {
                        let label = std::path::Path::new(rp)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .and_then(|s| s.rsplit('-').next())
                            .unwrap_or("Ansicht")
                            .to_owned();
                        let active = rp == &current_path;
                        let target = rp.clone();
                        btn_ghost(theme)
                            .id(SharedString::from(format!("3d-render-ang-{i}")))
                            .rounded_full()
                            .px(em(8.0))
                            .py(em(3.0))
                            .text_size(em(11.0))
                            .bg(if active {
                                theme.active
                            } else {
                                gpui::transparent_black()
                            })
                            .text_color(if active { theme.text } else { theme.muted })
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                if let Some(det) = this.threed.active.as_mut() {
                                    det.render_path = Some(target.clone());
                                }
                                cx.notify();
                            }))
                            .child(SharedString::from(label))
                    })),
            )
        })
        .child(
            div()
                .absolute()
                .bottom(em(10.0))
                .right(em(12.0))
                .flex()
                .items_center()
                .gap(em(4.0))
                .child(
                    btn(theme)
                        .id("render-zoom-out")
                        .px(em(8.0))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.threed.render_zoom =
                                (this.threed.render_zoom - 0.25).clamp(0.4, 5.0);
                            cx.notify();
                        }))
                        .child("−"),
                )
                .child(
                    btn(theme)
                        .id("render-reset")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.threed.render_zoom = 1.0;
                            this.threed.render_pan_x = 0.0;
                            this.threed.render_pan_y = 0.0;
                            cx.notify();
                        }))
                        .child(icon("focus", 12.5, theme.muted))
                        .child(SharedString::from(format!(
                            "{}% · Reset",
                            (zoom * 100.0) as u32
                        ))),
                )
                .child(
                    btn(theme)
                        .id("render-zoom-in")
                        .px(em(8.0))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.threed.render_zoom =
                                (this.threed.render_zoom + 0.25).clamp(0.4, 5.0);
                            cx.notify();
                        }))
                        .child("+"),
                ),
        )
        .into_any_element()
}

fn preset_btn(
    id: &'static str,
    label: &'static str,
    theme: &Theme,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    btn_ghost(theme)
        .id(SharedString::from(format!("3d-preset-{id}")))
        .rounded_full()
        .px(em(8.0))
        .py(em(3.0))
        .text_size(em(11.0))
        .on_click(cx.listener(move |this, _ev, _win, cx| {
            this.threed.set_preset(id);
            cx.notify();
        }))
        .child(label)
        .into_any_element()
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn render_files_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let files = app
        .threed
        .active
        .as_ref()
        .map(|p| p.files.clone())
        .unwrap_or_default();
    let dir = app
        .threed
        .active
        .as_ref()
        .map(|p| p.dir.clone())
        .unwrap_or_default();
    div()
        .id("3d-tab-files-scroll")
        .flex_1()
        .min_h_0()
        .p(em(16.0))
        .overflow_y_scroll()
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
                        .text_size(em(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("Projektdateien"),
                )
                .when(!dir.is_empty(), |r| {
                    let reveal_dir = dir.clone();
                    r.child(
                        btn(theme)
                            .id("3d-files-reveal-dir")
                            .on_click(cx.listener(move |_this, _ev, _win, _cx| {
                                let _ = crate::state::backend::Backend::reveal_path(&reveal_dir);
                            }))
                            .child(icon("folder-open", 12.5, theme.muted))
                            .child(tr(app.lang, "Projektordner öffnen")),
                    )
                }),
        )
        .when(files.is_empty(), |d| {
            d.child(
                div()
                    .text_size(em(12.5))
                    .text_color(theme.subtle)
                    .child("Keine Projektdateien gefunden."),
            )
        })
        .children(files.into_iter().map(|entry| {
            let reveal_path = entry.path.clone();
            let fmt_label = entry.format.clone().unwrap_or_else(|| entry.kind.clone());
            div()
                .w_full()
                .px(em(12.0))
                .py(em(8.0))
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(em(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .min_w_0()
                        .child(badge(
                            theme,
                            fmt_label.to_ascii_uppercase(),
                            theme.accent,
                            theme.accent_soft,
                        ))
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(em(12.0))
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(entry.name)),
                        )
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(format_bytes(entry.size))),
                        ),
                )
                .child(
                    btn_ghost(theme)
                        .id(SharedString::from(format!("3d-wf-rev-{}", entry.id)))
                        .px(em(8.0))
                        .py(em(3.0))
                        .text_size(em(11.0))
                        .on_click(cx.listener(move |_this, _ev, _win, _cx| {
                            let _ = crate::state::backend::Backend::reveal_path(&reveal_path);
                        }))
                        .child(icon("folder-open", 12.0, theme.muted))
                        .child("Zeigen"),
                )
        }))
        .into_any_element()
}

fn render_textures_tab(app: &QuorumApp) -> AnyElement {
    let theme = &app.theme;
    let textures = app
        .threed
        .active
        .as_ref()
        .map(|p| p.textures.clone())
        .unwrap_or_default();
    div()
        .id("3d-tab-tex-scroll")
        .flex_1()
        .min_h_0()
        .p(em(16.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(em(10.0))
        .child(
            div()
                .text_size(em(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(SharedString::from(format!("Texturen ({})", textures.len()))),
        )
        .when(textures.is_empty(), |d| {
            d.child(
                div()
                    .text_size(em(12.5))
                    .text_color(theme.subtle)
                    .child("Keine Texturen im Modell vorhanden."),
            )
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(em(12.0))
                .children(textures.into_iter().map(|tex| {
                    let dim = match (tex.width, tex.height) {
                        (Some(w), Some(h)) => format!("{w} × {h} px"),
                        _ => "Textur".to_owned(),
                    };
                    let preview = tex.preview_path.filter(|p| cached_image_exists(p));
                    div()
                        .w(em(172.0))
                        .p(em(10.0))
                        .rounded(theme.radius_sm)
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .gap(em(6.0))
                        .child(
                            div()
                                .w(em(150.0))
                                .h(em(150.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.base)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .when_some(preview, |box_d, p| {
                                    box_d.child(img(PathBuf::from(p)).w(em(144.0)).h(em(144.0)))
                                })
                                .when(tex.width.is_none() && tex.height.is_none(), |b| b),
                        )
                        .child(
                            div()
                                .text_size(em(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(tex.name)),
                        )
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(dim)),
                        )
                })),
        )
        .into_any_element()
}

fn render_animations_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let animations = app
        .threed
        .active
        .as_ref()
        .map(|p| p.animations.clone())
        .unwrap_or_default();
    if animations.is_empty() {
        return div()
            .flex_1()
            .min_h_0()
            .p(em(24.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(em(8.0))
            .text_color(theme.subtle)
            .child(icon("clapperboard", 24.0, theme.subtle))
            .child("Noch keine gerenderten Animations-Vorschauen vorhanden.")
            .into_any_element();
    }
    let idx = app.threed.anim_selected.min(animations.len() - 1);
    let anim = &animations[idx];
    let frame_count = anim.frames.len();
    let frame_idx = if frame_count > 0 {
        app.threed.anim_frame % frame_count
    } else {
        0
    };
    let current_frame = anim
        .frames
        .get(frame_idx)
        .filter(|p| cached_image_exists(p))
        .cloned();

    div()
        .id("3d-tab-anim-scroll")
        .flex_1()
        .min_h_0()
        .p(em(16.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(em(12.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(em(6.0))
                .children(animations.iter().enumerate().map(|(i, a)| {
                    let active = i == idx;
                    btn(theme)
                        .id(SharedString::from(format!("3d-anim-sel-{i}")))
                        .bg(if active {
                            theme.accent_soft
                        } else {
                            theme.surface
                        })
                        .text_color(if active { theme.accent } else { theme.text })
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.threed.anim_selected = i;
                            this.threed.anim_frame = 0;
                            cx.notify();
                        }))
                        .child(SharedString::from(format!(
                            "{} ({:.1}s · {})",
                            a.name, a.length, a.loop_mode
                        )))
                })),
        )
        .child(
            div()
                .flex_1()
                .min_h(em(280.0))
                .rounded(theme.radius)
                .bg(theme.base)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_center()
                .p(em(12.0))
                .when_some(current_frame, |d, p| {
                    d.child(
                        img(PathBuf::from(p))
                            .w(em(380.0))
                            .h(em(300.0))
                            .rounded(theme.radius_sm),
                    )
                })
                .when(frame_count == 0, |d| {
                    d.child(
                        div()
                            .text_size(em(12.0))
                            .text_color(theme.subtle)
                            .child("Keine Frames für diese Animation."),
                    )
                }),
        )
        .when(frame_count > 0, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(8.0))
                    .child(
                        btn_primary(theme)
                            .id("3d-anim-play-toggle")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.threed.anim_playing = !this.threed.anim_playing;
                                this.threed.anim_last_tick = Instant::now();
                                cx.notify();
                            }))
                            .child(icon(
                                if app.threed.anim_playing {
                                    "pause"
                                } else {
                                    "play"
                                },
                                13.0,
                                theme.accent_fg,
                            ))
                            .child(if app.threed.anim_playing {
                                "Pause"
                            } else {
                                "Abspielen"
                            }),
                    )
                    .child(
                        btn(theme)
                            .id("3d-anim-prev")
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.threed.anim_playing = false;
                                this.threed.anim_frame =
                                    (this.threed.anim_frame + frame_count - 1) % frame_count;
                                cx.notify();
                            }))
                            .child("←"),
                    )
                    .child(
                        div()
                            .text_size(em(12.0))
                            .font_family("JetBrains Mono")
                            .text_color(theme.muted)
                            .child(SharedString::from(format!(
                                "Frame {} / {}",
                                frame_idx + 1,
                                frame_count
                            ))),
                    )
                    .child(
                        btn(theme)
                            .id("3d-anim-next")
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.threed.anim_playing = false;
                                this.threed.anim_frame = (this.threed.anim_frame + 1) % frame_count;
                                cx.notify();
                            }))
                            .child("→"),
                    )
                    .child(div().flex_1().flex().gap(em(3.0)).children(
                        (0..frame_count.min(24)).map(|fi| {
                            let cur = fi == frame_idx;
                            div()
                                .id(SharedString::from(format!("3d-anim-dot-{fi}")))
                                .flex_1()
                                .h(px(8.0))
                                .rounded_full()
                                .cursor_pointer()
                                .bg(if cur { theme.accent } else { theme.overlay })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.threed.anim_playing = false;
                                    this.threed.anim_frame = fi;
                                    cx.notify();
                                }))
                        }),
                    )),
            )
        })
        .into_any_element()
}

fn render_history_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let project_id = app
        .threed
        .active
        .as_ref()
        .map(|p| p.id.clone())
        .unwrap_or_default();
    let history = app
        .threed
        .active
        .as_ref()
        .map(|p| p.history.clone())
        .unwrap_or_default();
    let logs = app.threed.log.clone();

    div()
        .id("3d-tab-hist-scroll")
        .flex_1()
        .min_h_0()
        .p(em(16.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(em(14.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(em(8.0))
                .child(
                    div()
                        .text_size(em(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(SharedString::from(format!(
                            "Gespeicherte Stände ({})",
                            history.len()
                        ))),
                )
                .when(history.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(em(12.0))
                            .text_color(theme.subtle)
                            .child("Noch keine früheren Modellstände gespeichert."),
                    )
                })
                .children(history.into_iter().enumerate().map(|(idx, entry)| {
                    let pid = project_id.clone();
                    let file = entry.file.clone();
                    let time_label = if entry.at > 0 {
                        crate::state::usage::format_date_time(entry.at)
                    } else {
                        entry.file.clone()
                    };
                    div()
                        .w_full()
                        .px(em(12.0))
                        .py(em(8.0))
                        .rounded(theme.radius_sm)
                        .bg(theme.surface)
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
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .child(SharedString::from(time_label)),
                                )
                                .child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(em(10.5))
                                        .text_color(theme.subtle)
                                        .truncate()
                                        .child(SharedString::from(entry.file)),
                                ),
                        )
                        .child(
                            btn(theme)
                                .id(SharedString::from(format!("3d-hist-restore-{idx}")))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.restore_threed_version(&pid, &file, cx);
                                }))
                                .child(icon("history", 12.5, theme.accent))
                                .child("Wiederherstellen"),
                        )
                })),
        )
        .when(!logs.is_empty(), |d| {
            d.child(
                section_card(theme)
                    .child(
                        div()
                            .text_size(em(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child("Laufprotokoll"),
                    )
                    .child(
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(em(11.5))
                            .line_height(em(16.5))
                            .text_color(theme.muted)
                            .child(SharedString::from(logs.join("\n"))),
                    ),
            )
        })
        .into_any_element()
}

#[derive(Clone, Copy)]
struct CameraParams {
    yaw: f32,
    pitch: f32,
    dist: f32,
    pan_x: f32,
    pan_y: f32,
    show_grid: bool,
    wireframe: bool,
    bg_top: Hsla,
    grid_color: Hsla,
    wire_color: Hsla,
}

struct ProjectedFace {
    depth: f32,
    pts: [Point<Pixels>; 4],
    len: usize,
    fill: Hsla,
}

fn paint_3d_scene(
    bounds: Bounds<Pixels>,
    mesh: &CompiledMesh,
    cam: CameraParams,
    window: &mut Window,
) {
    let ox: f32 = bounds.origin.x.into();
    let oy: f32 = bounds.origin.y.into();
    let width: f32 = bounds.size.width.into();
    let height: f32 = bounds.size.height.into();
    if width <= 4.0 || height <= 4.0 {
        return;
    }

    let _ = cam.bg_top;
    let max_dim = mesh.bounds.size[0]
        .max(mesh.bounds.size[1])
        .max(mesh.bounds.size[2])
        .max(0.5);
    let norm_scale = 1.6 / max_dim;
    let target = [
        mesh.bounds.center[0] * norm_scale + cam.pan_x,
        (mesh.bounds.size[1] * 0.45) * norm_scale + cam.pan_y,
        mesh.bounds.center[2] * norm_scale,
    ];

    let cy = cam.yaw.cos();
    let sy = cam.yaw.sin();
    let cp = cam.pitch.cos();
    let sp = cam.pitch.sin();
    let eye = [
        target[0] + cam.dist * cp * sy,
        target[1] + cam.dist * sp,
        target[2] + cam.dist * cp * cy,
    ];

    let fwd = normalize3([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
    let right = normalize3(cross3(fwd, [0.0, 1.0, 0.0]));
    let up = cross3(right, fwd);
    let focal = width.min(height) * 1.12;
    let cx_px = ox + width * 0.5;
    let cy_px = oy + height * 0.5;

    let project = |p: [f32; 3]| -> Option<(Point<Pixels>, f32)> {
        let rel = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
        let z = dot3(rel, fwd);
        if z <= 0.08 {
            return None;
        }
        let x = dot3(rel, right);
        let y = dot3(rel, up);
        let sx = cx_px + (x / z) * focal;
        let sy = cy_px - (y / z) * focal;
        Some((point(px(sx), px(sy)), z))
    };

    if cam.show_grid {
        let half = 2.0_f32;
        let steps = 8_i32;
        let step = (half * 2.0) / steps as f32;
        for i in 0..=steps {
            let v = -half + i as f32 * step;
            paint_segment(
                &project,
                [-half, 0.0, v],
                [half, 0.0, v],
                with_alpha(cam.grid_color, 0.5),
                1.0,
                window,
            );
            paint_segment(
                &project,
                [v, 0.0, -half],
                [v, 0.0, half],
                with_alpha(cam.grid_color, 0.5),
                1.0,
                window,
            );
        }
        paint_segment(
            &project,
            [0.0, 0.002, 0.0],
            [0.7, 0.002, 0.0],
            rgba(0xf87171cc).into(),
            1.6,
            window,
        );
        paint_segment(
            &project,
            [0.0, 0.002, 0.0],
            [0.0, 0.7, 0.0],
            rgba(0x4ade80cc).into(),
            1.6,
            window,
        );
        paint_segment(
            &project,
            [0.0, 0.002, 0.0],
            [0.0, 0.002, 0.7],
            rgba(0x60a5facc).into(),
            1.6,
            window,
        );
    }

    let light_dir = normalize3([0.55, 0.85, 0.45]);
    let mut faces = Vec::with_capacity(mesh.triangle_count / 2 + 1);

    let vertex_at = |positions: &[f32], idx: usize| -> [f32; 3] {
        [
            positions[idx * 3] * norm_scale,
            (positions[idx * 3 + 1] - mesh.bounds.min[1]) * norm_scale,
            positions[idx * 3 + 2] * norm_scale,
        ]
    };

    for batch in &mesh.batches {
        // Merge paired cube triangles into quads to eliminate diagonal AA seams.
        let tris = batch.indices.as_chunks::<3>().0;
        let mut t = 0;
        while t < tris.len() {
            let tri = tris[t];
            let i0 = tri[0] as usize;
            let i1 = tri[1] as usize;
            let i2 = tri[2] as usize;
            let quad_d = if t + 1 < tris.len() {
                let next = tris[t + 1];
                if next[0] == tri[2] && next[1] == tri[1] {
                    Some(next[2] as usize)
                } else {
                    None
                }
            } else {
                None
            };
            t += if quad_d.is_some() { 2 } else { 1 };

            let max_i = i0.max(i1).max(i2).max(quad_d.unwrap_or(0));
            if max_i * 3 + 2 >= batch.positions.len() {
                continue;
            }
            let v0 = vertex_at(&batch.positions, i0);
            let v1 = vertex_at(&batch.positions, i1);
            let v2 = vertex_at(&batch.positions, i2);

            let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
            let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
            let normal = normalize3(cross3(e1, e2));
            let view_vec = [eye[0] - v0[0], eye[1] - v0[1], eye[2] - v0[2]];
            if !cam.wireframe && dot3(normal, view_vec) < -0.05 {
                continue;
            }

            let Some((p0, z0)) = project(v0) else {
                continue;
            };
            let Some((p1, z1)) = project(v1) else {
                continue;
            };
            let Some((p2, z2)) = project(v2) else {
                continue;
            };

            let (pts, len, depth) = if let Some(i3) = quad_d {
                let v3 = vertex_at(&batch.positions, i3);
                let Some((p3, z3)) = project(v3) else {
                    continue;
                };
                ([p0, p1, p3, p2], 4, (z0 + z1 + z2 + z3) * 0.25)
            } else {
                ([p0, p1, p2, p2], 3, (z0 + z1 + z2) / 3.0)
            };

            let ndotl = dot3(normal, light_dir).max(0.0);
            let hemi = (normal[1] * 0.5 + 0.5) * 0.24 + 0.28;
            let shade = (hemi + ndotl * 0.65).clamp(0.22, 1.0);

            let (r, g, b) = if i0 * 3 + 2 < batch.colors.len() {
                (
                    linear_to_srgb(batch.colors[i0 * 3] * shade),
                    linear_to_srgb(batch.colors[i0 * 3 + 1] * shade),
                    linear_to_srgb(batch.colors[i0 * 3 + 2] * shade),
                )
            } else {
                (0.58 * shade, 0.65 * shade, 0.92 * shade)
            };
            let fill: Hsla = gpui::Rgba { r, g, b, a: 1.0 }.into();
            faces.push(ProjectedFace {
                depth,
                pts,
                len,
                fill,
            });
        }
    }

    faces.sort_by(|a, b| b.depth.total_cmp(&a.depth));

    for face in faces {
        let poly = &face.pts[..face.len];
        if !cam.wireframe {
            let mut builder = PathBuilder::fill();
            builder.add_polygon(poly, true);
            if let Ok(path) = builder.build() {
                window.paint_path(path, face.fill);
            }
        }
        if cam.wireframe {
            let mut stroke = PathBuilder::stroke(px(1.1));
            stroke.add_polygon(poly, true);
            if let Ok(path) = stroke.build() {
                window.paint_path(path, cam.wire_color);
            }
        }
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    let c = v.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        return c * 12.92;
    }
    1.055 * c.powf(1.0 / 2.4) - 0.055
}

fn paint_segment(
    project: &impl Fn([f32; 3]) -> Option<(Point<Pixels>, f32)>,
    a: [f32; 3],
    b: [f32; 3],
    color: Hsla,
    width: f32,
    window: &mut Window,
) {
    let Some((pa, _)) = project(a) else { return };
    let Some((pb, _)) = project(b) else { return };
    let mut builder = PathBuilder::stroke(px(width));
    builder.move_to(pa);
    builder.line_to(pb);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len <= 1e-6 {
        return [0.0, 1.0, 0.0];
    }
    [v[0] / len, v[1] / len, v[2] / len]
}

fn build_demo_mesh() -> CompiledMesh {
    let sample = json!({
        "resolution": { "width": 16, "height": 16 },
        "elements": [
            { "uuid": "base", "from": [-6, 0, -6], "to": [6, 2, 6], "paint": "#2a3142" },
            { "uuid": "left", "from": [-5, 2, -2], "to": [-1, 12, 2], "paint": "#4f7bff" },
            { "uuid": "right", "from": [1, 2, -2], "to": [5, 12, 2], "paint": "#8a6bff" },
            { "uuid": "core", "from": [-2, 5, -2.5], "to": [2, 9, 2.5], "paint": "#e6edff" },
            { "uuid": "crown", "from": [-3.5, 12, -2], "to": [3.5, 14.5, 2], "paint": "#c9d3ff" }
        ]
    });
    serde_json::from_value::<BbModelInput>(sample)
        .map(|parsed| compile_bbmodel(&parsed))
        .unwrap_or(CompiledMesh {
            engine: "rust".to_owned(),
            cube_count: 0,
            triangle_count: 0,
            bounds: quorum_core::threed::CompiledBounds {
                min: [0.0; 3],
                max: [1.0; 3],
                size: [1.0; 3],
                center: [0.5; 3],
            },
            batches: Vec::new(),
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn parses_threed_tools_array_and_legacy_object() {
        let arr = json!([
            { "id": "blender", "installed": true, "version": "4.3.2", "sandbox": "bubblewrap", "size": 314572800 },
            { "id": "blockbench", "installed": true, "version": "4.11.0", "mcp": true, "sandbox": "none", "size": 104857600 }
        ]);
        let parsed = parse_threed_tool_statuses(&arr);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "blender");
        assert!(parsed[0].installed);
        assert_eq!(parsed[0].version.as_deref(), Some("4.3.2"));
        assert_eq!(parsed[0].sandbox, "bubblewrap");
        assert_eq!(parsed[1].id, "blockbench");
        assert!(parsed[1].mcp);

        let obj = json!({
            "blockbench": { "installed": false },
            "blender": { "installed": true, "path": "/usr/bin/blender" }
        });
        let legacy = parse_threed_tool_statuses(&obj);
        assert_eq!(legacy.len(), 2);
        assert!(!legacy[0].installed);
        assert!(legacy[1].installed);
        assert_eq!(legacy[1].path.as_deref(), Some("/usr/bin/blender"));
    }
}
