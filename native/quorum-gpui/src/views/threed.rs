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
    SPRING_SNAPPY, backdrop_in, chevron_indicator, pop_in, run_beam, spring_phase,
};
use crate::ui::primitives::{
    anchored_above_popover, badge, btn, btn_ghost, btn_primary, composer_shell, icon_btn,
    island_float, section_card, simple_tooltip,
};
use gpui::{
    AnimationExt, AnyElement, App, Bounds, Context, FontWeight, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, ScrollDelta, ScrollEvent,
    SharedString, Window, canvas, div, img, point, prelude::*, px, rgba,
};
use quorum_core::threed::{BbModelInput, CompiledMesh, compile_bbmodel};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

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
}

#[derive(Clone, Copy, Debug)]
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
pub struct ThreeDDetail {
    pub name: String,
    pub dir: String,
    pub files: Vec<String>,
    pub textures: Vec<String>,
    pub animations: Vec<String>,
    pub render_path: Option<String>,
    pub mesh: Option<Arc<CompiledMesh>>,
    pub history: Vec<String>,
}

pub struct ThreeDState {
    pub active: Option<ThreeDDetail>,
    pub demo_mesh: Arc<CompiledMesh>,
    pub show_demo_viewport: bool,
    pub tab: ThreeDTab,
    pub view_mode: ThreeDViewMode,
    pub running: bool,
    pub log: Vec<String>,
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
            .child(render_threed_empty_hero(app, cx))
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

    let active_provider = app
        .store
        .active_session()
        .map(|s| s.provider.clone())
        .unwrap_or_else(|| app.store.data.settings.default_provider.clone());
    let custom_models = app
        .store
        .data
        .settings
        .custom_models
        .get(&active_provider)
        .map(Vec::as_slice);
    let models = all_models_for_provider(&active_provider, &app.store.statuses, custom_models);
    let active_model_id = app
        .store
        .active_session()
        .and_then(|s| s.options.model.as_deref())
        .map(|mid| canonical_model(&active_provider, mid))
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
                    div().flex().items_center().gap(em(6.0)).child(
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
                            .child("Öffnen in")
                            .child(icon("chevron-down", 11.5, theme.subtle)),
                    ),
                ),
        )
        .child(match state.tab {
            ThreeDTab::Viewport => render_viewport_area(app, mesh, has_render, cx),
            ThreeDTab::Files => render_list_tab(
                theme,
                "Projektdateien",
                state
                    .active
                    .as_ref()
                    .map(|p| p.files.clone())
                    .unwrap_or_default(),
            ),
            ThreeDTab::Textures => render_list_tab(
                theme,
                "Texturen",
                state
                    .active
                    .as_ref()
                    .map(|p| p.textures.clone())
                    .unwrap_or_default(),
            ),
            ThreeDTab::Animations => render_list_tab(
                theme,
                "Animationen",
                state
                    .active
                    .as_ref()
                    .map(|p| p.animations.clone())
                    .unwrap_or_default(),
            ),
            ThreeDTab::History => render_list_tab(
                theme,
                "3D-Verlauf & Log",
                if state.log.is_empty() {
                    state
                        .active
                        .as_ref()
                        .map(|p| p.history.clone())
                        .unwrap_or_default()
                } else {
                    state.log.clone()
                },
            ),
        })
        .child(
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
                                                            phase.interpolate_clamped(
                                                                0.38_f32, 1.0_f32,
                                                            ),
                                                        )
                                                    },
                                                ),
                                        ),
                                ),
                        ),
                ),
        )
        .when(app.threed_open_menu_open, |d| {
            d.child(render_open_in_popover(app, cx))
        })
        .when(app.threed_tools_open, |d| {
            d.child(render_threed_tools_modal(app, cx))
        })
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
        .pb(em(40.0))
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
                .max_w(em(420.0))
                .text_center()
                .text_size(em(13.0))
                .text_color(theme.muted)
                .child("Erzeuge und bearbeite Blockbench- & Blender-Modelle mit nativer Rust-3D-Vorschau."),
        )
        .child(
            div()
                .pt(em(6.0))
                .flex()
                .items_center()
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
                ),
        )
        .into_any_element()
}

fn render_open_in_popover(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let has_project = app.threed.active.is_some();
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
                        .w(em(215.0))
                        .p(em(5.0))
                        .rounded(theme.radius)
                        .flex()
                        .flex_col()
                        .gap(em(2.0))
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
                        .child(
                            btn_ghost(theme)
                                .id("3d-export-btn")
                                .w_full()
                                .justify_start()
                                .when(!has_project, |b| b.opacity(0.45))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed_open_menu_open = false;
                                    this.export_threed_project(cx);
                                }))
                                .child(icon("download", 13.5, theme.muted))
                                .child("Exportieren (GLB)"),
                        ),
                )),
            ),
    )
    .into_any_element()
}

fn render_threed_tools_modal(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let status = app.threed_tools_status.as_ref();
    let bb_ok = status
        .and_then(|v| {
            v["blockbench"]["installed"]
                .as_bool()
                .or_else(|| v["blockbench"].as_bool())
        })
        .unwrap_or(false);
    let bb_path = status
        .and_then(|v| v["blockbench"]["path"].as_str())
        .unwrap_or("Nicht erkannt");
    let bl_ok = status
        .and_then(|v| {
            v["blender"]["installed"]
                .as_bool()
                .or_else(|| v["blender"].as_bool())
        })
        .unwrap_or(false);
    let bl_path = status
        .and_then(|v| v["blender"]["path"].as_str())
        .unwrap_or("Nicht erkannt");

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
                    .w(em(460.0))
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
                                            .child("Blockbench & Blender"),
                                    ),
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
                    )
                    .child(
                        section_card(theme)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(em(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text)
                                            .child("Blockbench"),
                                    )
                                    .child(badge(
                                        theme,
                                        if bb_ok { "Bereit" } else { "Fehlt" },
                                        if bb_ok { theme.ok } else { theme.subtle },
                                        if bb_ok { theme.ok_soft } else { theme.overlay },
                                    )),
                            )
                            .child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(bb_path.to_owned())),
                            ),
                    )
                    .child(
                        section_card(theme)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(em(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text)
                                            .child("Blender"),
                                    )
                                    .child(badge(
                                        theme,
                                        if bl_ok { "Bereit" } else { "Fehlt" },
                                        if bl_ok { theme.ok } else { theme.subtle },
                                        if bl_ok { theme.ok_soft } else { theme.overlay },
                                    )),
                            )
                            .child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(bl_path.to_owned())),
                            ),
                    ),
            )),
    )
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
        .child(if state.view_mode == ThreeDViewMode::Render {
            render_movable_render_view(app, cx)
        } else {
            div()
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
                            ThreeDDragKind::Orbit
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
                .into_any_element()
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
                            this.threed.view_mode = ThreeDViewMode::Render;
                            cx.notify();
                        }))
                        .child(icon(
                            "image",
                            12.5,
                            if has_render { theme.ok } else { theme.subtle },
                        ))
                        .child("Render"),
                ),
        )
        .when(state.view_mode == ThreeDViewMode::Mesh3D, |stage| {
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
                    .child(preset_btn("iso", "Iso", theme, cx))
                    .child(preset_btn("front", tr(lang, "Vorne"), theme, cx))
                    .child(preset_btn("side", tr(lang, "Seite"), theme, cx))
                    .child(preset_btn("top", tr(lang, "Oben"), theme, cx))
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

fn render_movable_render_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let render_path = app
        .threed
        .active
        .as_ref()
        .and_then(|p| p.render_path.clone())
        .filter(|p| cached_image_exists(p));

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
            cx.listener(|this, ev: &MouseDownEvent, _win, _cx| {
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

fn render_list_tab(theme: &Theme, title: &str, items: Vec<String>) -> AnyElement {
    div()
        .id("3d-tab-list-scroll")
        .flex_1()
        .min_h_0()
        .p(em(16.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(em(8.0))
        .child(
            div()
                .text_size(em(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(SharedString::from(title.to_owned())),
        )
        .when(items.is_empty(), |d| {
            d.child(
                div()
                    .text_size(em(12.5))
                    .text_color(theme.subtle)
                    .child("Keine Einträge vorhanden."),
            )
        })
        .children(items.into_iter().map(|entry| {
            div()
                .w_full()
                .px(em(10.0))
                .py(em(7.0))
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .font_family("JetBrains Mono")
                .text_size(em(12.0))
                .text_color(theme.text)
                .child(SharedString::from(entry))
        }))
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
