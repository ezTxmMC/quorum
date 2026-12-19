#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod i18n;
mod shell;
mod state;
mod theme;
mod ui;
mod views;

use crate::app::QuorumApp;
use crate::shell::frame::CLIENT_INSET;
use crate::state::backend::Backend;
use crate::theme::rem_size_for_scale;
use crate::ui::icons::QuorumAssets;
use gpui::{
    App, Bounds, Focusable, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions,
    prelude::*, px, size,
};

fn main() {
    // Begin opening SQLite (fast split snapshot) and spawning the Node service immediately so
    // boot I/O runs in parallel with Wayland/X11 + Vulkan/Blade initialization.
    let boot = Backend::start_async();

    gpui_platform::application()
        .with_assets(QuorumAssets)
        .run(move |cx: &mut App| {
            cx.on_text_scale_factor_change(|cx| {
                let rem = rem_size_for_scale(cx.text_scale_factor());
                for handle in cx.windows() {
                    let _ = handle.update(cx, |_view, window, _cx| {
                        window.set_rem_size(rem);
                        window.refresh();
                    });
                }
            })
            .detach();

            let pad = CLIENT_INSET * 2.0;
            let bounds = Bounds::centered(None, size(px(1360.0) + pad, px(860.0) + pad), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(720.0), px(480.0))),
                window_decorations: Some(WindowDecorations::Client),
                is_resizable: true,
                app_id: Some("de.eztxm.quorum".to_owned()),
                titlebar: Some(TitlebarOptions {
                    title: Some("Quorum".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            };

            let open_task = cx.open_window(options, move |window, cx| {
                window.set_client_inset(CLIENT_INSET);
                window.set_rem_size(rem_size_for_scale(cx.text_scale_factor()));
                let entity = cx.new(|cx| QuorumApp::new(boot, cx));
                let weak_close = entity.downgrade();
                window.on_window_should_close(cx, move |_window, cx| {
                    let _ = weak_close.update(cx, |app, _cx| {
                        app.flush_profile_on_close();
                    });
                    true
                });
                let focus = entity.read(cx).composer.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
                entity
            });
            cx.spawn(async move |_cx| {
                if let Err(err) = open_task.await {
                    eprintln!("Quorum GPUI open_window failed: {err:#}");
                }
            })
            .detach();
            cx.activate(true);
        });
}
