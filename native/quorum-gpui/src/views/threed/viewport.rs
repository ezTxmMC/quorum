use super::renderer::{CameraParams, paint_3d_scene};
use super::{ThreeDDrag, ThreeDDragKind, ThreeDViewMode};
use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::theme::{Theme, em, with_alpha};
use crate::ui::icons::icon;
use crate::ui::markdown::cached_image_exists;
use crate::ui::motion::spinning_icon;
use crate::ui::primitives::{btn, btn_ghost, icon_btn, simple_tooltip};
use gpui::{
    AnyElement, App, Bounds, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, ScrollDelta, ScrollEvent, SharedString, Window, canvas, div, img, prelude::*, px,
};
use quorum_core::threed::CompiledMesh;
use std::path::PathBuf;
use std::sync::Arc;

pub(super) fn render_viewport_area(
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
                                .object_fit(gpui::ObjectFit::Contain)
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
    let renders: Vec<String> = app.threed.active.as_ref().map_or_default(|p| {
        p.renders
            .iter()
            .filter(|r| cached_image_exists(r))
            .cloned()
            .collect()
    });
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
                        .object_fit(gpui::ObjectFit::Contain)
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
