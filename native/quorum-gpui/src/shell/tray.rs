use crate::app::QuorumApp;
use crate::i18n::Lang;
#[cfg(not(target_os = "linux"))]
use crate::i18n::tr;
use crate::shell::{
    frame::CLIENT_INSET, launch::LaunchOptions, single_instance::SingleInstanceGuard, window_state,
};
use crate::state::queue::{EventReceiver, EventSender};
use crate::theme::rem_size_for_scale;
#[cfg(not(target_os = "linux"))]
use crate::ui::brand::rasterize_quorum_icon_rgba;
#[cfg(target_os = "macos")]
use gpui::ActivationPolicy;
use gpui::{
    App, Entity, Focusable, Global, QuitMode, TitlebarOptions, WindowDecorations, WindowHandle,
    WindowOptions, px, size,
};
#[cfg(target_os = "linux")]
use std::time::Duration;
#[cfg(not(target_os = "linux"))]
use tray_icon::{
    Icon as TrayIconImage, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
#[cfg(all(not(target_os = "linux"), not(target_os = "macos")))]
use tray_icon::{MouseButton, MouseButtonState};

const TRAY_ID: &str = "de.eztxm.quorum";
#[cfg(not(target_os = "linux"))]
const TRAY_ICON_SIZE: u32 = 64;
#[cfg(not(target_os = "linux"))]
const MENU_ID_OPEN: &str = "quorum.tray.open";
#[cfg(not(target_os = "linux"))]
const MENU_ID_HIDE: &str = "quorum.tray.hide";
#[cfg(not(target_os = "linux"))]
const MENU_ID_NEW_CHAT: &str = "quorum.tray.new_chat";
#[cfg(not(target_os = "linux"))]
const MENU_ID_QUIT: &str = "quorum.tray.quit";
#[cfg(target_os = "linux")]
const LINUX_TRAY_BOOT_GRACE: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug)]
pub enum TrayCommand {
    Activate,
    OpenWindow,
    HideWindow,
    NewChat,
    Quit,
    SecondLaunch(LaunchOptions),
}

#[cfg(target_os = "linux")]
struct TrayHandle {
    inner: crate::shell::tray_linux::LinuxTrayHandle,
}

#[cfg(target_os = "linux")]
impl TrayHandle {
    fn create(
        lang: Lang,
        window_open: bool,
        active_runs: usize,
        tx: EventSender<TrayCommand>,
    ) -> Result<Self, String> {
        let tooltip = format_tray_tooltip(lang, active_runs);
        let inner =
            crate::shell::tray_linux::LinuxTrayHandle::create(lang, window_open, tooltip, tx)?;
        Ok(Self { inner })
    }

    fn sync(&mut self, lang: Lang, window_open: bool, active_runs: usize) {
        let next_tooltip = format_tray_tooltip(lang, active_runs);
        self.inner.sync(lang, window_open, next_tooltip);
    }
}

#[cfg(not(target_os = "linux"))]
struct TrayHandle {
    icon: TrayIcon,
    lang: Lang,
    window_open: bool,
    tooltip: String,
}

#[cfg(not(target_os = "linux"))]
impl TrayHandle {
    fn create(
        lang: Lang,
        window_open: bool,
        active_runs: usize,
        tx: EventSender<TrayCommand>,
    ) -> Result<Self, String> {
        install_event_handlers(tx);

        let rgba = rasterize_quorum_icon_rgba(TRAY_ICON_SIZE);
        let icon_image = TrayIconImage::from_rgba(rgba, TRAY_ICON_SIZE, TRAY_ICON_SIZE)
            .map_err(|err| format!("Tray-Icon konnte nicht erstellt werden: {err}"))?;
        let menu = build_tray_menu(lang, window_open)?;
        let tooltip = format_tray_tooltip(lang, active_runs);

        let builder = TrayIconBuilder::new()
            .with_id(TRAY_ID)
            .with_tooltip(&tooltip)
            .with_icon(icon_image)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(cfg!(target_os = "macos"))
            .with_menu_on_right_click(true);

        let icon = builder
            .build()
            .map_err(|err| format!("System-Tray konnte nicht initialisiert werden: {err}"))?;

        Ok(Self {
            icon,
            lang,
            window_open,
            tooltip,
        })
    }

    fn sync(&mut self, lang: Lang, window_open: bool, active_runs: usize) {
        if self.lang != lang || self.window_open != window_open {
            if let Ok(menu) = build_tray_menu(lang, window_open) {
                self.icon.set_menu(Some(Box::new(menu)));
            }
            self.lang = lang;
            self.window_open = window_open;
        }
        let next_tooltip = format_tray_tooltip(lang, active_runs);
        if self.tooltip != next_tooltip {
            let _ = self.icon.set_tooltip(Some(&next_tooltip));
            self.tooltip = next_tooltip;
        }
    }
}

pub struct AppShellState {
    app: Entity<QuorumApp>,
    main_window: Option<WindowHandle<QuorumApp>>,
    window_opening: bool,
    tray: Option<TrayHandle>,
    tray_init_failed: bool,
    last_quit_mode_explicit: Option<bool>,
    tray_tx: EventSender<TrayCommand>,
    tray_host_available: bool,
    tray_host_checked: bool,
    forced_tray_session: bool,
    quitting: bool,
    single_instance: Option<SingleInstanceGuard>,
}

impl Global for AppShellState {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayStatusSnapshot {
    pub tray_active: bool,
    pub tray_host_available: bool,
    pub tray_host_checked: bool,
    pub keep_alive_on_close: bool,
}

pub fn install_shell_runtime(
    cx: &mut App,
    app: Entity<QuorumApp>,
    launch: &LaunchOptions,
    single_instance: Option<SingleInstanceGuard>,
    tray_tx: EventSender<TrayCommand>,
    tray_rx: EventReceiver<TrayCommand>,
) {
    cx.set_global(AppShellState {
        app,
        main_window: None,
        window_opening: false,
        tray: None,
        tray_init_failed: false,
        last_quit_mode_explicit: None,
        tray_tx,
        tray_host_available: true,
        tray_host_checked: !cfg!(target_os = "linux"),
        forced_tray_session: launch.tray,
        quitting: false,
        single_instance,
    });

    cx.on_window_closed(|cx, closed_id| {
        handle_window_closed(cx, closed_id);
    })
    .detach();

    cx.on_app_quit(|cx| {
        cleanup_on_app_quit(cx);
        async {}
    })
    .detach();

    sync_tray_state(cx);
    start_tray_event_loop(cx, tray_rx);
    probe_tray_host_async(cx, launch.tray);

    if launch.tray {
        #[cfg(target_os = "macos")]
        cx.set_activation_policy(ActivationPolicy::Accessory);
        return;
    }

    show_main_window(cx, false);
}

pub fn tray_status(cx: &App) -> TrayStatusSnapshot {
    let Some(close_to_tray) = cx.try_global::<AppShellState>().map(|state| {
        state
            .app
            .read(cx)
            .store
            .data
            .settings
            .close_to_tray
            .unwrap_or(true)
    }) else {
        return TrayStatusSnapshot {
            tray_active: false,
            tray_host_available: false,
            tray_host_checked: true,
            keep_alive_on_close: false,
        };
    };
    tray_status_for(cx, close_to_tray)
}

/// Safe to call while `QuorumApp` is already borrowed (e.g. during `render()`).
pub fn tray_status_for(cx: &App, close_to_tray: bool) -> TrayStatusSnapshot {
    let Some(state) = cx.try_global::<AppShellState>() else {
        return TrayStatusSnapshot {
            tray_active: false,
            tray_host_available: false,
            tray_host_checked: true,
            keep_alive_on_close: false,
        };
    };
    let tray_active = state.tray.is_some();
    TrayStatusSnapshot {
        tray_active,
        tray_host_available: state.tray_host_available,
        tray_host_checked: state.tray_host_checked,
        keep_alive_on_close: should_stay_in_tray(
            tray_active,
            state.tray_host_available,
            close_to_tray,
        ),
    }
}

fn try_shell_state_mut(cx: &mut App) -> Option<&mut AppShellState> {
    if !cx.has_global::<AppShellState>() {
        return None;
    }
    Some(cx.global_mut::<AppShellState>())
}

pub fn clear_forced_tray_session(cx: &mut App) {
    if let Some(state) = try_shell_state_mut(cx) {
        state.forced_tray_session = false;
    }
}

pub fn sync_tray_state(cx: &mut App) {
    let Some((lang, tray_enabled, close_to_tray, active_runs)) =
        cx.try_global::<AppShellState>().map(|state| {
            let app = state.app.read(cx);
            (
                app.lang,
                app.store.data.settings.tray_enabled.unwrap_or(true),
                app.store.data.settings.close_to_tray.unwrap_or(true),
                app.store.runs.len(),
            )
        })
    else {
        return;
    };
    sync_tray_state_with(cx, lang, tray_enabled, close_to_tray, active_runs);
}

/// Safe to call while `QuorumApp` is already mutably borrowed.
pub fn sync_tray_state_with(
    cx: &mut App,
    lang: Lang,
    tray_enabled: bool,
    close_to_tray: bool,
    active_runs: usize,
) {
    if cx.try_global::<AppShellState>().is_none() {
        return;
    }

    let (quit_mode_update, mac_accessory) = {
        let state = cx.global_mut::<AppShellState>();
        if state.quitting {
            return;
        }
        let want_tray = state.forced_tray_session || tray_enabled;
        let window_open = state.main_window.is_some();

        if should_attempt_tray_create(want_tray, state.tray.is_some(), state.tray_init_failed) {
            match TrayHandle::create(lang, window_open, active_runs, state.tray_tx.clone()) {
                Ok(handle) => {
                    state.tray = Some(handle);
                    state.tray_init_failed = false;
                }
                Err(err) => {
                    state.tray_init_failed = true;
                    eprintln!("Quorum tray init skipped: {err}");
                }
            }
        } else if !want_tray {
            state.tray = None;
            state.tray_init_failed = false;
        }

        if let Some(tray) = state.tray.as_mut() {
            tray.sync(lang, window_open, active_runs);
        }

        let keep_alive = should_stay_in_tray(
            state.tray.is_some(),
            state.tray_host_available,
            close_to_tray,
        );
        let quit_mode_update = if state.last_quit_mode_explicit == Some(keep_alive) {
            None
        } else {
            state.last_quit_mode_explicit = Some(keep_alive);
            Some(keep_alive)
        };
        let mac_accessory =
            state.main_window.is_none() && !state.window_opening && state.tray.is_some();
        (quit_mode_update, mac_accessory)
    };

    if let Some(keep_alive) = quit_mode_update {
        cx.set_quit_mode(if keep_alive {
            QuitMode::Explicit
        } else {
            QuitMode::Default
        });
    }

    #[cfg(target_os = "macos")]
    if mac_accessory {
        cx.set_activation_policy(ActivationPolicy::Accessory);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = mac_accessory;
}

pub fn show_main_window(cx: &mut App, start_minimized: bool) {
    let Some((app_entity, existing_window, already_opening, quitting)) =
        cx.try_global::<AppShellState>().map(|state| {
            (
                state.app.clone(),
                state.main_window,
                state.window_opening,
                state.quitting,
            )
        })
    else {
        return;
    };

    if quitting {
        return;
    }

    if let Some(handle) = existing_window {
        let focused = handle
            .update(cx, |app, window, cx| {
                window.activate_window();
                app.focus_composer(window, cx);
            })
            .is_ok();
        if focused {
            #[cfg(target_os = "macos")]
            cx.set_activation_policy(ActivationPolicy::Regular);
            cx.activate(true);
            return;
        }
        if let Some(state) = try_shell_state_mut(cx) {
            state.main_window = None;
        }
    }

    if already_opening {
        return;
    }

    if let Some(state) = try_shell_state_mut(cx) {
        state.window_opening = true;
    }

    #[cfg(target_os = "macos")]
    if !start_minimized {
        cx.set_activation_policy(ActivationPolicy::Regular);
    }

    let main_spec = window_state::main_window_spec();
    let saved_geom = app_entity.read(cx).window_geometry;
    let initial_geometry = window_state::resolve_initial_geometry(
        Some(saved_geom),
        main_spec,
        window_state::max_display_size(cx),
    );
    let options = WindowOptions {
        window_bounds: Some(window_state::build_window_bounds(initial_geometry, cx)),
        window_min_size: Some(size(px(main_spec.min_width), px(main_spec.min_height))),
        window_decorations: Some(WindowDecorations::Client),
        is_resizable: true,
        app_id: Some(TRAY_ID.to_owned()),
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
        app_entity.update(cx, |app, cx| {
            app.window_geometry = initial_geometry;
            app.attach_window_bounds_observer(window, cx);
            app.pending_composer_focus = !start_minimized;
        });
        let weak_close = app_entity.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = weak_close.update(cx, |app, _cx| {
                app.prepare_window_close(window);
            });
            true
        });
        if start_minimized {
            window.minimize_window();
        } else {
            let focus = app_entity.read(cx).composer.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        app_entity.clone()
    });

    cx.spawn(async move |cx| {
        let result = open_task.await;
        cx.update(|cx| {
            let Some(state) = try_shell_state_mut(cx) else {
                return;
            };
            state.window_opening = false;
            match result {
                Ok(handle) => {
                    state.main_window = Some(handle);
                }
                Err(err) => {
                    eprintln!("Quorum GPUI open_window failed: {err:#}");
                }
            }
            sync_tray_state(cx);
            if !start_minimized {
                cx.activate(true);
            }
        });
    })
    .detach();

    refresh_tray_host_async(cx);
}

pub fn hide_main_window_to_tray(cx: &mut App) {
    let status = tray_status(cx);
    if !status.tray_active || !status.tray_host_available {
        return;
    }
    let Some(handle) = cx
        .try_global::<AppShellState>()
        .and_then(|state| state.main_window)
    else {
        return;
    };
    cx.set_quit_mode(QuitMode::Explicit);
    let _ = handle.update(cx, |app, window, _cx| {
        app.prepare_window_close(window);
        window.remove_window();
    });
}

pub fn quit_application(cx: &mut App) {
    let Some((app_entity, main_window)) = try_shell_state_mut(cx).and_then(|state| {
        if state.quitting {
            return None;
        }
        state.quitting = true;
        Some((state.app.clone(), state.main_window))
    }) else {
        cx.quit();
        return;
    };

    if let Some(handle) = main_window {
        let saved = handle
            .update(cx, |app, window, _cx| {
                app.prepare_window_close(window);
            })
            .is_ok();
        if !saved {
            app_entity.update(cx, |app, _cx| app.flush_profile_on_close());
        }
    } else {
        app_entity.update(cx, |app, _cx| app.flush_profile_on_close());
    }

    if let Some(state) = try_shell_state_mut(cx) {
        state.tray = None;
        state.single_instance = None;
    }

    cx.quit();
}

fn cleanup_on_app_quit(cx: &mut App) {
    let Some(app_entity) = try_shell_state_mut(cx).and_then(|state| {
        let already = state.quitting;
        state.quitting = true;
        state.tray = None;
        state.single_instance = None;
        (!already).then(|| state.app.clone())
    }) else {
        return;
    };
    app_entity.update(cx, |app, _cx| app.flush_profile_on_close());
}

fn handle_window_closed(cx: &mut App, closed_id: gpui::WindowId) {
    if let Some(state) = try_shell_state_mut(cx)
        && state
            .main_window
            .is_some_and(|handle| handle.window_id() == closed_id)
    {
        state.main_window = None;
    }

    sync_tray_state(cx);

    let should_quit = cx.try_global::<AppShellState>().is_some_and(|state| {
        if state.quitting || state.window_opening || !cx.windows().is_empty() {
            return false;
        }
        let close_to_tray = state
            .app
            .read(cx)
            .store
            .data
            .settings
            .close_to_tray
            .unwrap_or(true);
        !should_stay_in_tray(
            state.tray.is_some(),
            state.tray_host_available,
            close_to_tray,
        )
    });

    if should_quit {
        quit_application(cx);
    }
}

fn start_tray_event_loop(cx: &mut App, tray_rx: EventReceiver<TrayCommand>) {
    cx.spawn(async move |cx| {
        while let Some(batch) = tray_rx.recv_batch().await {
            let mut keep_running = true;
            cx.update(|cx| {
                for cmd in batch {
                    handle_tray_command(cx, cmd);
                    if cx
                        .try_global::<AppShellState>()
                        .is_some_and(|state| state.quitting)
                    {
                        keep_running = false;
                        break;
                    }
                }
            });
            if !keep_running {
                break;
            }
        }
    })
    .detach();
}

fn handle_tray_command(cx: &mut App, cmd: TrayCommand) {
    match cmd {
        TrayCommand::Activate | TrayCommand::OpenWindow => {
            show_main_window(cx, false);
        }
        TrayCommand::HideWindow => {
            hide_main_window_to_tray(cx);
        }
        TrayCommand::NewChat => {
            if let Some(app_entity) = cx
                .try_global::<AppShellState>()
                .map(|state| state.app.clone())
            {
                app_entity.update(cx, |app, cx| {
                    app.new_chat(None, None, cx);
                });
            }
            show_main_window(cx, false);
        }
        TrayCommand::Quit => {
            quit_application(cx);
        }
        TrayCommand::SecondLaunch(opts) => {
            handle_second_launch(cx, &opts);
        }
    }
}

fn handle_second_launch(cx: &mut App, opts: &LaunchOptions) {
    if is_second_launch_tray_noop(opts) {
        if let Some(state) = try_shell_state_mut(cx) {
            state.forced_tray_session = true;
        }
        sync_tray_state(cx);
        return;
    }

    if let Some(app_entity) = cx
        .try_global::<AppShellState>()
        .map(|state| state.app.clone())
    {
        app_entity.update(cx, |app, cx| {
            app.apply_second_launch_options(opts, cx);
        });
    }
    show_main_window(cx, false);
}

fn probe_tray_host_async(cx: &mut App, started_in_tray: bool) {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (cx, started_in_tray);
    }
    #[cfg(target_os = "linux")]
    {
        cx.spawn(async move |cx| {
            if started_in_tray {
                // Allow autostart desktop panels (e.g. GNOME AppIndicator / Plasma) to finish booting.
                cx.background_executor().timer(LINUX_TRAY_BOOT_GRACE).await;
            }
            let available = cx
                .background_executor()
                .spawn(async { crate::shell::tray_linux::is_linux_tray_host_available() })
                .await;
            cx.update(|cx| {
                let fallback_window = if let Some(state) = try_shell_state_mut(cx) {
                    let recovered = !state.tray_host_available && available;
                    state.tray_host_available = available;
                    state.tray_host_checked = true;
                    if recovered {
                        state.tray_init_failed = false;
                    }
                    started_in_tray
                        && (!available || state.tray.is_none())
                        && state.main_window.is_none()
                        && !state.window_opening
                        && !state.quitting
                } else {
                    false
                };
                sync_tray_state(cx);
                if fallback_window {
                    show_main_window(cx, true);
                }
            });
        })
        .detach();
    }
}

fn refresh_tray_host_async(cx: &mut App) {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = cx;
    }
    #[cfg(target_os = "linux")]
    {
        cx.spawn(async move |cx| {
            let available = cx
                .background_executor()
                .spawn(async { crate::shell::tray_linux::is_linux_tray_host_available() })
                .await;
            cx.update(|cx| {
                if let Some(state) = try_shell_state_mut(cx) {
                    let recovered = !state.tray_host_available && available;
                    state.tray_host_available = available;
                    state.tray_host_checked = true;
                    if recovered {
                        state.tray_init_failed = false;
                    }
                }
                sync_tray_state(cx);
            });
        })
        .detach();
    }
}

#[cfg(not(target_os = "linux"))]
fn install_event_handlers(tx: EventSender<TrayCommand>) {
    let icon_tx = tx.clone();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        #[cfg(not(target_os = "macos"))]
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            icon_tx.send(TrayCommand::Activate);
        }
        #[cfg(target_os = "macos")]
        let _ = (&event, &icon_tx);
    }));

    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if let Some(cmd) = command_for_menu_id(event.id.as_ref()) {
            tx.send(cmd);
        }
    }));
}

#[cfg(not(target_os = "linux"))]
fn build_tray_menu(lang: Lang, window_open: bool) -> Result<Menu, String> {
    let menu = Menu::new();
    let open_label = if window_open {
        tr(lang, "Quorum anzeigen")
    } else {
        tr(lang, "Quorum öffnen")
    };
    let open_item = MenuItem::with_id(MENU_ID_OPEN, open_label, true, None);
    let new_chat_item = MenuItem::with_id(MENU_ID_NEW_CHAT, tr(lang, "Neuer Chat"), true, None);
    let separator = PredefinedMenuItem::separator();
    let quit_item = MenuItem::with_id(MENU_ID_QUIT, tr(lang, "Beenden"), true, None);

    menu.append(&open_item)
        .map_err(|err| format!("Tray-Menü-Fehler: {err}"))?;
    if window_open {
        let hide_item =
            MenuItem::with_id(MENU_ID_HIDE, tr(lang, "In den Tray ausblenden"), true, None);
        menu.append(&hide_item)
            .map_err(|err| format!("Tray-Menü-Fehler: {err}"))?;
    }
    menu.append(&new_chat_item)
        .map_err(|err| format!("Tray-Menü-Fehler: {err}"))?;
    menu.append(&separator)
        .map_err(|err| format!("Tray-Menü-Fehler: {err}"))?;
    menu.append(&quit_item)
        .map_err(|err| format!("Tray-Menü-Fehler: {err}"))?;
    Ok(menu)
}

#[cfg(not(target_os = "linux"))]
fn command_for_menu_id(id: &str) -> Option<TrayCommand> {
    match id {
        MENU_ID_OPEN => Some(TrayCommand::OpenWindow),
        MENU_ID_HIDE => Some(TrayCommand::HideWindow),
        MENU_ID_NEW_CHAT => Some(TrayCommand::NewChat),
        MENU_ID_QUIT => Some(TrayCommand::Quit),
        _ => None,
    }
}

fn should_attempt_tray_create(want_tray: bool, has_tray: bool, init_failed: bool) -> bool {
    want_tray && !has_tray && !init_failed
}

fn should_stay_in_tray(tray_active: bool, tray_host_available: bool, close_to_tray: bool) -> bool {
    tray_active && tray_host_available && close_to_tray
}

fn is_second_launch_tray_noop(opts: &LaunchOptions) -> bool {
    opts.tray && opts.folder.is_none() && opts.view.is_none() && !opts.new_window
}

fn format_tray_tooltip(lang: Lang, active_runs: usize) -> String {
    if active_runs == 0 {
        return "Quorum".to_owned();
    }
    match (lang, active_runs) {
        (Lang::De, 1) => "Quorum · 1 aktiver Lauf".to_owned(),
        (Lang::De, count) => format!("Quorum · {count} aktive Läufe"),
        (Lang::En, 1) => "Quorum · 1 active run".to_owned(),
        (Lang::En, count) => format!("Quorum · {count} active runs"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_alive_policy_requires_active_visible_tray_and_setting() {
        assert!(should_stay_in_tray(true, true, true));
        assert!(!should_stay_in_tray(false, true, true));
        assert!(!should_stay_in_tray(true, false, true));
        assert!(!should_stay_in_tray(true, true, false));
    }

    #[test]
    fn second_launch_tray_flag_only_is_noop() {
        let tray_only = LaunchOptions {
            tray: true,
            ..Default::default()
        };
        assert!(is_second_launch_tray_noop(&tray_only));

        let with_folder = LaunchOptions {
            tray: true,
            folder: Some("/tmp".to_owned()),
            ..Default::default()
        };
        assert!(!is_second_launch_tray_noop(&with_folder));

        let normal = LaunchOptions::default();
        assert!(!is_second_launch_tray_noop(&normal));
    }

    #[test]
    fn maps_menu_ids_and_formats_tooltips() {
        #[cfg(not(target_os = "linux"))]
        {
            assert!(matches!(
                command_for_menu_id(MENU_ID_OPEN),
                Some(TrayCommand::OpenWindow)
            ));
            assert!(matches!(
                command_for_menu_id(MENU_ID_HIDE),
                Some(TrayCommand::HideWindow)
            ));
            assert!(matches!(
                command_for_menu_id(MENU_ID_NEW_CHAT),
                Some(TrayCommand::NewChat)
            ));
            assert!(matches!(
                command_for_menu_id(MENU_ID_QUIT),
                Some(TrayCommand::Quit)
            ));
            assert!(command_for_menu_id("unknown").is_none());
        }

        assert!(should_attempt_tray_create(true, false, false));
        assert!(!should_attempt_tray_create(true, false, true));
        assert!(!should_attempt_tray_create(true, true, false));
        assert!(!should_attempt_tray_create(false, false, false));

        assert_eq!(format_tray_tooltip(Lang::De, 0), "Quorum");
        assert_eq!(format_tray_tooltip(Lang::De, 1), "Quorum · 1 aktiver Lauf");
        assert_eq!(format_tray_tooltip(Lang::De, 3), "Quorum · 3 aktive Läufe");
        assert_eq!(format_tray_tooltip(Lang::En, 1), "Quorum · 1 active run");
        assert_eq!(format_tray_tooltip(Lang::En, 2), "Quorum · 2 active runs");
    }
}
