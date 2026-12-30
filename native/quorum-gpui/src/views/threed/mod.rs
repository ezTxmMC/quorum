mod renderer;
mod tabs;
mod viewport;

use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{
    all_models_for_provider, canonical_model, default_visible_model, model_display_label,
    provider_meta,
};
use crate::theme::{em, with_alpha};
use crate::ui::brand::{provider_color, provider_icon_name};
use crate::ui::icons::icon;
use crate::ui::markdown::cached_image_exists;
use crate::ui::motion::{
    SPRING_SNAPPY, backdrop_in, chevron_spring, pop_in, run_beam, spinning_icon, spring_phase,
};
use crate::ui::primitives::{
    anchored_above_popover, badge, btn, btn_danger, btn_ghost, btn_primary, composer_shell,
    icon_btn, island_float, section_card, simple_tooltip,
};
use gpui::{AnimationExt, AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};
use quorum_core::threed::CompiledMesh;
use renderer::build_demo_mesh;
use serde_json::Value;
use std::sync::Arc;
use std::time::Instant;
use tabs::{render_animations_tab, render_files_tab, render_history_tab, render_textures_tab};
use viewport::render_viewport_area;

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

    let project_name = state.active.as_ref().map_or_else(
        || "Quorum 3D Studio · Vorschau".to_owned(),
        |p| p.name.clone(),
    );
    let anim_count = state.active.as_ref().map_or(0, |p| p.animations.len());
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
                .child(
                    div()
                        .px(em(16.0))
                        .pt(em(12.0))
                        .pb(em(5.0))
                        .child(app.threed_prompt.clone()),
                )
                .child(
                    div()
                        .px(em(10.0))
                        .pt(em(2.0))
                        .pb(em(9.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child({
                            let prov_col = provider_color(&active_provider);
                            div()
                                .relative()
                                .child(
                                    div()
                                        .id("3d-model-picker-btn")
                                        .px(em(9.0))
                                        .py(em(4.5))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(if app.model_picker_open {
                                            with_alpha(prov_col, 0.55)
                                        } else {
                                            theme.border
                                        })
                                        .bg(if app.model_picker_open {
                                            with_alpha(prov_col, 0.14)
                                        } else {
                                            with_alpha(theme.surface, 0.72)
                                        })
                                        .flex()
                                        .items_center()
                                        .gap(em(6.0))
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(theme.hover).border_color(theme.border_strong)
                                        })
                                        .on_click(cx.listener(|this, _ev, win, cx| {
                                            this.open_model_picker(win, cx);
                                        }))
                                        .child(icon(
                                            provider_icon_name(&active_provider),
                                            12.5,
                                            prov_col,
                                        ))
                                        .child(
                                            div()
                                                .max_w(em(172.0))
                                                .text_size(em(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(model_label)),
                                        )
                                        .child(chevron_spring(
                                            "3d-model-chev",
                                            app.model_picker_open,
                                            12.0,
                                            theme.subtle,
                                        )),
                                )
                                .when(app.model_picker_open, |anchor| {
                                    anchor.child(anchored_above_popover(
                                        "model-picker-pop",
                                        app.render_model_picker_card(cx),
                                    ))
                                })
                        })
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
                                            .w(em(32.0))
                                            .rounded_full()
                                            .bg(theme.bad_soft)
                                            .border_1()
                                            .border_color(with_alpha(theme.bad, 0.40))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                                this.cancel_threed_run(cx);
                                            }))
                                            .child(icon("square", 12.5, theme.bad)),
                                    )
                                })
                                .child(
                                    div()
                                        .id("3d-run-btn")
                                        .h(em(32.0))
                                        .w(em(32.0))
                                        .rounded_full()
                                        .bg(theme.accent)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.run_threed_prompt(cx);
                                        }))
                                        .child(icon("arrow-up", 15.5, theme.accent_fg))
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
                )
                .when(state.running, |d| {
                    d.child(run_beam(
                        "threed-composer-run-beam",
                        theme.accent,
                        theme.radius_composer_px,
                    ))
                }),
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
        .map_or_default(parse_threed_tool_statuses);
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
