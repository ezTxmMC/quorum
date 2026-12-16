mod app;
mod i18n;
mod shell;
mod state;
mod theme;
mod ui;
mod views;

use crate::app::QuorumApp;
use crate::theme::rem_size_for_scale;
use crate::ui::icons::QuorumAssets;
use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, prelude::*, px,
    size,
};

fn main() {
    gpui_platform::application()
        .with_assets(QuorumAssets)
        .run(|cx: &mut App| {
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

            let bounds = Bounds::centered(None, size(px(1360.0), px(860.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_decorations: Some(WindowDecorations::Client),
                titlebar: Some(TitlebarOptions {
                    title: Some("Quorum".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            };

            let open_task = cx.open_window(options, |window, cx| {
                window.set_rem_size(rem_size_for_scale(cx.text_scale_factor()));
                let entity = cx.new(QuorumApp::new);
                let focus = entity.read(cx).focus_handle.clone();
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
