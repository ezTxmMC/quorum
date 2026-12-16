use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::theme::{Theme, with_alpha};
use crate::ui::primitives::{badge, btn, btn_danger, btn_ghost, btn_primary};
use gpui::{
    AnyElement, App, Bounds, Context, FontWeight, Hsla, MouseButton, MouseDownEvent,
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
    let lang = app.lang;
    let state = &app.threed;
    let project_name = state
        .active
        .as_ref()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Quorum 3D Studio · Vorschau".to_owned());
    let mesh = state
        .active
        .as_ref()
        .and_then(|p| p.mesh.clone())
        .unwrap_or_else(|| Arc::clone(&state.demo_mesh));
    let has_render = state
        .active
        .as_ref()
        .and_then(|p| p.render_path.as_ref())
        .is_some_and(|p| PathBuf::from(p).is_file());

    let tabs = [
        (ThreeDTab::Viewport, "Viewport"),
        (ThreeDTab::Files, "Dateien"),
        (ThreeDTab::Textures, "Texturen"),
        (ThreeDTab::Animations, "Animationen"),
        (ThreeDTab::History, "Verlauf"),
    ];

    div()
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .child(
            div()
                .w_full()
                .px(px(14.0))
                .py(px(9.0))
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(project_name)),
                        )
                        .child(badge(
                            theme,
                            format!(
                                "Rust · {} Würfel · {} Dreiecke",
                                mesh.cube_count, mesh.triangle_count
                            ),
                            theme.accent,
                            theme.accent_soft,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .children(tabs.into_iter().map(|(tab, label)| {
                            let active = state.tab == tab;
                            btn_ghost(theme)
                                .id(SharedString::from(format!("3d-tab-{label}")))
                                .bg(if active {
                                    theme.active
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if active { theme.text } else { theme.muted })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.threed.tab = tab;
                                    cx.notify();
                                }))
                                .child(label)
                        })),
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
                .px(px(14.0))
                .py(px(10.0))
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .flex()
                .items_center()
                .gap(px(8.0))
                .flex_shrink_0()
                .child(div().flex_1().child(app.threed_prompt.clone()))
                .when(state.running, |d| {
                    d.child(
                        btn_danger(theme)
                            .id("3d-cancel-btn")
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.cancel_threed_run(cx);
                            }))
                            .child(tr(lang, "Stoppen")),
                    )
                })
                .child(
                    btn_primary(theme)
                        .id("3d-run-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.run_threed_prompt(cx);
                        }))
                        .child("Generieren / Bearbeiten"),
                )
                .child(
                    btn(theme)
                        .id("3d-open-dir-btn")
                        .on_click(cx.listener(|this, _ev, _win, _cx| {
                            if let Some(dir) = this.threed.active.as_ref().map(|p| p.dir.as_str())
                                && !dir.is_empty()
                            {
                                let _ = crate::state::backend::Backend::reveal_path(dir);
                            }
                        }))
                        .child("Ordner"),
                )
                .child(
                    btn(theme)
                        .id("3d-export-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.export_threed_project(cx);
                        }))
                        .child("Export"),
                ),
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
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(px(12.0))
                .py(px(6.0))
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            btn_ghost(theme)
                                .id("3d-mode-mesh")
                                .bg(if state.view_mode == ThreeDViewMode::Mesh3D {
                                    theme.accent_soft
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if state.view_mode == ThreeDViewMode::Mesh3D {
                                    theme.accent
                                } else {
                                    theme.muted
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed.view_mode = ThreeDViewMode::Mesh3D;
                                    cx.notify();
                                }))
                                .child("3D-Mesh"),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("3d-mode-render")
                                .bg(if state.view_mode == ThreeDViewMode::Render {
                                    theme.accent_soft
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if state.view_mode == ThreeDViewMode::Render {
                                    theme.accent
                                } else {
                                    theme.muted
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed.view_mode = ThreeDViewMode::Render;
                                    cx.notify();
                                }))
                                .child(if has_render {
                                    "Render ●"
                                } else {
                                    "Render"
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(preset_btn("iso", "Iso", theme, cx))
                        .child(preset_btn("front", tr(lang, "Vorne"), theme, cx))
                        .child(preset_btn("side", tr(lang, "Seite"), theme, cx))
                        .child(preset_btn("top", tr(lang, "Oben"), theme, cx))
                        .child(
                            btn_ghost(theme)
                                .id("3d-toggle-grid")
                                .bg(if state.show_grid {
                                    theme.active
                                } else {
                                    gpui::transparent_black()
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed.show_grid = !this.threed.show_grid;
                                    cx.notify();
                                }))
                                .child(tr(lang, "Gitter")),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("3d-toggle-wire")
                                .bg(if state.wireframe {
                                    theme.active
                                } else {
                                    gpui::transparent_black()
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed.wireframe = !this.threed.wireframe;
                                    cx.notify();
                                }))
                                .child(tr(lang, "Drahtgitter")),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("3d-toggle-rot")
                                .bg(if state.auto_rotate {
                                    theme.accent_soft
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if state.auto_rotate {
                                    theme.accent
                                } else {
                                    theme.muted
                                })
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.threed.auto_rotate = !this.threed.auto_rotate;
                                    cx.notify();
                                }))
                                .child("Auto"),
                        ),
                ),
        )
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
                        .bottom(px(10.0))
                        .left(px(12.0))
                        .px(px(9.0))
                        .py(px(4.0))
                        .rounded(px(7.0))
                        .bg(with_alpha(theme.island, 0.85))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(11.0))
                        .text_color(theme.subtle)
                        .child("Ziehen: Drehen · Rechtsklick / Shift: Verschieben · Mausrad: Zoom · Boden Y=0"),
                )
                .into_any_element()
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
        .filter(|p| PathBuf::from(p).is_file());

    let Some(path) = render_path else {
        return div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .text_color(theme.subtle)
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
                .bottom(px(10.0))
                .right(px(12.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    btn(theme)
                        .id("render-reset")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.threed.render_zoom = 1.0;
                            this.threed.render_pan_x = 0.0;
                            this.threed.render_pan_y = 0.0;
                            cx.notify();
                        }))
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
        .p(px(16.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(SharedString::from(title.to_owned())),
        )
        .when(items.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.subtle)
                    .child("Keine Einträge vorhanden."),
            )
        })
        .children(items.into_iter().map(|entry| {
            div()
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(theme.radius_sm)
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .font_family("JetBrains Mono")
                .text_size(px(12.0))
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
        // Subtle RGB origin gizmo on Y=0 ground plane.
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
        // compile_bbmodel emits each cube face as [a, b, c] + [c, b, d] (perimeter [a, b, d, c]).
        // Merging into a single 4-vertex quad removes diagonal AA hairlines and halves draw calls.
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
