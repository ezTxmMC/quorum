pub mod dock;
pub mod frame;
pub mod launch;
pub mod sidebar;
pub mod single_instance;
pub mod tabs;
pub mod terminal;
pub mod terminal_popout;
pub mod topbar;
pub mod tray;
#[cfg(target_os = "linux")]
mod tray_linux;
pub mod user_bin;
pub mod window_state;
