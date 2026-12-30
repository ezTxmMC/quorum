#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod i18n;
mod shell;
mod state;
mod theme;
mod ui;
mod views;

use crate::app::QuorumApp;
use crate::shell::{
    launch::{HELP_TEXT, LaunchOptions, app_version_string},
    single_instance::{self, SingleInstanceOutcome},
    tray::{self, TrayCommand},
    user_bin, window_state,
};
use crate::state::{backend::Backend, queue::event_channel};
use crate::theme::rem_size_for_scale;
use crate::ui::icons::QuorumAssets;
use gpui::{App, QuitMode, prelude::*};

fn main() {
    let launch = LaunchOptions::from_env();
    if launch.help {
        print!("{HELP_TEXT}");
        return;
    }
    if launch.version {
        println!("{}", app_version_string());
        return;
    }

    let (tray_tx, tray_rx) = event_channel::<TrayCommand>();
    let single_instance_guard = if launch.bypasses_single_instance() {
        None
    } else {
        let ipc_tx = tray_tx.clone();
        match single_instance::acquire_or_forward(&launch, move |second_launch| {
            ipc_tx.send(TrayCommand::SecondLaunch(second_launch));
        }) {
            SingleInstanceOutcome::Primary(guard) => Some(guard),
            SingleInstanceOutcome::ForwardedToExisting => return,
        }
    };

    // Begin opening SQLite (fast split snapshot) and spawning the Node service immediately so
    // boot I/O runs in parallel with Wayland/X11 + Vulkan/Blade initialization.
    let boot = Backend::start_async();
    user_bin::sync_user_bin_links_async();

    let gpui_app = gpui_platform::application()
        .with_assets(QuorumAssets)
        .with_quit_mode(QuitMode::Explicit);

    gpui_app.on_reopen(|cx: &mut App| {
        tray::show_main_window(cx, false);
    });

    gpui_app.run(move |cx: &mut App| {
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

        let main_spec = window_state::main_window_spec();
        let initial_geometry = window_state::resolve_initial_geometry(
            window_state::load_main_window_geometry(),
            main_spec,
            window_state::max_display_size(cx),
        );
        let app_entity = cx.new(|cx| QuorumApp::new(boot, initial_geometry, &launch, cx));

        tray::install_shell_runtime(
            cx,
            app_entity,
            &launch,
            single_instance_guard,
            tray_tx,
            tray_rx,
        );
    });
}
