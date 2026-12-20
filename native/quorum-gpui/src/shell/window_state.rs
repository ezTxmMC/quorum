use crate::shell::frame;
use gpui::{App, Bounds, WindowBounds, px, size};
use quorum_core::archive::data_directory;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

const STATE_FILE_NAME: &str = "window-state.json";
const SIZE_CHANGE_EPSILON: f32 = 0.5;
const MIN_OBSERVED_TOLERANCE: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSizeSpec {
    pub default_content_width: f32,
    pub default_content_height: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub client_inset: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWindowGeometry {
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub fullscreen: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowStateFile {
    #[serde(default)]
    pub main: Option<SavedWindowGeometry>,
    #[serde(default)]
    pub terminal_popout: Option<SavedWindowGeometry>,
}

static WINDOW_STATE_CACHE: Mutex<Option<WindowStateFile>> = Mutex::new(None);

pub fn main_window_spec() -> WindowSizeSpec {
    WindowSizeSpec {
        default_content_width: 1360.0,
        default_content_height: 860.0,
        min_width: 720.0,
        min_height: 480.0,
        client_inset: f32::from(frame::CLIENT_INSET),
    }
}

pub fn terminal_popout_spec() -> WindowSizeSpec {
    WindowSizeSpec {
        default_content_width: 860.0,
        default_content_height: 520.0,
        min_width: 420.0,
        min_height: 240.0,
        client_inset: f32::from(frame::CLIENT_INSET),
    }
}

pub fn max_display_size(cx: &App) -> Option<(f32, f32)> {
    let mut best: Option<(f32, f32)> = None;
    for display in cx.displays() {
        let s = display.bounds().size;
        let w = f32::from(s.width);
        let h = f32::from(s.height);
        if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
            best = Some(match best {
                Some((bw, bh)) => (bw.max(w), bh.max(h)),
                None => (w, h),
            });
        }
    }
    if best.is_some() {
        return best;
    }
    cx.primary_display().and_then(|display| {
        let s = display.bounds().size;
        let w = f32::from(s.width);
        let h = f32::from(s.height);
        (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h))
    })
}

pub fn resolve_initial_geometry(
    saved: Option<SavedWindowGeometry>,
    spec: WindowSizeSpec,
    max_display: Option<(f32, f32)>,
) -> SavedWindowGeometry {
    let pad = spec.client_inset * 2.0;
    let default_w = spec.default_content_width + pad;
    let default_h = spec.default_content_height + pad;

    let (mut width, mut height, maximized, fullscreen) = match saved {
        Some(geom)
            if geom.width.is_finite()
                && geom.height.is_finite()
                && geom.width >= 100.0
                && geom.height >= 100.0 =>
        {
            (
                geom.width,
                geom.height,
                geom.maximized && !geom.fullscreen,
                geom.fullscreen,
            )
        }
        _ => (default_w, default_h, false, false),
    };

    width = width.max(spec.min_width);
    height = height.max(spec.min_height);

    if let Some((dw, dh)) = max_display {
        if dw.is_finite() && dw > 0.0 {
            let max_w = (dw + pad).max(spec.min_width);
            width = width.min(max_w);
        }
        if dh.is_finite() && dh > 0.0 {
            let max_h = (dh + pad).max(spec.min_height);
            height = height.min(max_h);
        }
    }

    SavedWindowGeometry {
        width,
        height,
        maximized,
        fullscreen,
    }
}

pub fn build_window_bounds(geom: SavedWindowGeometry, cx: &App) -> WindowBounds {
    let bounds = Bounds::centered(None, size(px(geom.width), px(geom.height)), cx);
    if geom.fullscreen {
        WindowBounds::Fullscreen(bounds)
    } else if geom.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

pub fn merge_observed_window_bounds(
    prev: SavedWindowGeometry,
    observed: WindowBounds,
    is_maximized: bool,
    is_fullscreen: bool,
    spec: WindowSizeSpec,
) -> SavedWindowGeometry {
    if is_fullscreen || matches!(observed, WindowBounds::Fullscreen(_)) {
        return SavedWindowGeometry {
            width: prev.width,
            height: prev.height,
            maximized: false,
            fullscreen: true,
        };
    }
    if is_maximized || matches!(observed, WindowBounds::Maximized(_)) {
        return SavedWindowGeometry {
            width: prev.width,
            height: prev.height,
            maximized: true,
            fullscreen: false,
        };
    }

    let WindowBounds::Windowed(bounds) = observed else {
        return prev;
    };
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let min_accept_w = (spec.min_width - MIN_OBSERVED_TOLERANCE).max(100.0);
    let min_accept_h = (spec.min_height - MIN_OBSERVED_TOLERANCE).max(100.0);
    if !w.is_finite() || !h.is_finite() || w < min_accept_w || h < min_accept_h {
        return prev;
    }

    SavedWindowGeometry {
        width: w.max(spec.min_width),
        height: h.max(spec.min_height),
        maximized: false,
        fullscreen: false,
    }
}

pub fn geometry_changed(a: SavedWindowGeometry, b: SavedWindowGeometry) -> bool {
    a.maximized != b.maximized
        || a.fullscreen != b.fullscreen
        || (a.width - b.width).abs() >= SIZE_CHANGE_EPSILON
        || (a.height - b.height).abs() >= SIZE_CHANGE_EPSILON
}

pub fn load_main_window_geometry() -> Option<SavedWindowGeometry> {
    with_cached_state(|state| state.main)
}

pub fn load_terminal_popout_geometry() -> Option<SavedWindowGeometry> {
    with_cached_state(|state| state.terminal_popout)
}

pub fn save_main_window_geometry(geom: SavedWindowGeometry) {
    update_cached_state(|state| {
        if state.main.is_some_and(|prev| !geometry_changed(prev, geom)) {
            return false;
        }
        state.main = Some(geom);
        true
    });
}

pub fn save_terminal_popout_geometry(geom: SavedWindowGeometry) {
    update_cached_state(|state| {
        if state
            .terminal_popout
            .is_some_and(|prev| !geometry_changed(prev, geom))
        {
            return false;
        }
        state.terminal_popout = Some(geom);
        true
    });
}

fn state_file_path() -> Option<PathBuf> {
    data_directory().ok().map(|dir| dir.join(STATE_FILE_NAME))
}

fn with_cached_state<T>(f: impl FnOnce(&WindowStateFile) -> T) -> T {
    let mut guard = WINDOW_STATE_CACHE
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let state = guard.get_or_insert_with(|| {
        state_file_path()
            .map(|path| load_window_state_from_path(&path))
            .unwrap_or_default()
    });
    f(state)
}

fn update_cached_state(mutate: impl FnOnce(&mut WindowStateFile) -> bool) {
    let Some(path) = state_file_path() else {
        return;
    };
    let mut guard = WINDOW_STATE_CACHE
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let state = guard.get_or_insert_with(|| load_window_state_from_path(&path));
    if !mutate(state) {
        return;
    }
    let _ = save_window_state_to_path(&path, state);
}

fn load_window_state_from_path(path: &Path) -> WindowStateFile {
    let Ok(raw) = fs::read_to_string(path) else {
        return WindowStateFile::default();
    };
    serde_json::from_str::<WindowStateFile>(&raw).unwrap_or_default()
}

fn save_window_state_to_path(path: &Path, state: &WindowStateFile) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let payload = serde_json::to_vec_pretty(state)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    let tmp_path = path.with_extension(format!("json.tmp.{}", std::process::id()));
    fs::write(&tmp_path, &payload)?;
    if fs::rename(&tmp_path, path).is_err() {
        let _ = fs::remove_file(&tmp_path);
        fs::write(path, &payload)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Bounds, point};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_spec() -> WindowSizeSpec {
        WindowSizeSpec {
            default_content_width: 1360.0,
            default_content_height: 860.0,
            min_width: 720.0,
            min_height: 480.0,
            client_inset: 12.0,
        }
    }

    #[test]
    fn resolves_default_size_with_client_inset_when_absent() {
        let geom = resolve_initial_geometry(None, test_spec(), Some((1920.0, 1080.0)));
        assert_eq!(geom.width, 1384.0);
        assert_eq!(geom.height, 884.0);
        assert!(!geom.maximized);
        assert!(!geom.fullscreen);
    }

    #[test]
    fn restores_saved_outer_size_without_inset_drift() {
        let saved = SavedWindowGeometry {
            width: 1520.0,
            height: 910.0,
            maximized: false,
            fullscreen: false,
        };
        let geom = resolve_initial_geometry(Some(saved), test_spec(), Some((2560.0, 1440.0)));
        assert_eq!(geom, saved);
    }

    #[test]
    fn clamps_undersized_oversized_and_invalid_saved_bounds() {
        let tiny = SavedWindowGeometry {
            width: 300.0,
            height: 200.0,
            maximized: false,
            fullscreen: false,
        };
        let resolved_tiny = resolve_initial_geometry(Some(tiny), test_spec(), None);
        assert_eq!(resolved_tiny.width, 720.0);
        assert_eq!(resolved_tiny.height, 480.0);

        let huge = SavedWindowGeometry {
            width: 3840.0,
            height: 2160.0,
            maximized: false,
            fullscreen: false,
        };
        let resolved_huge =
            resolve_initial_geometry(Some(huge), test_spec(), Some((1920.0, 1080.0)));
        assert_eq!(resolved_huge.width, 1944.0);
        assert_eq!(resolved_huge.height, 1104.0);

        let broken = SavedWindowGeometry {
            width: f32::NAN,
            height: 900.0,
            maximized: true,
            fullscreen: false,
        };
        let resolved_broken =
            resolve_initial_geometry(Some(broken), test_spec(), Some((1920.0, 1080.0)));
        assert_eq!(resolved_broken.width, 1384.0);
        assert_eq!(resolved_broken.height, 884.0);
        assert!(!resolved_broken.maximized);
    }

    #[test]
    fn preserves_windowed_size_when_maximized_fullscreen_or_minimized() {
        let spec = test_spec();
        let initial = SavedWindowGeometry {
            width: 1440.0,
            height: 900.0,
            maximized: false,
            fullscreen: false,
        };

        let maximized = merge_observed_window_bounds(
            initial,
            WindowBounds::Maximized(Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(2560.0), px(1440.0)),
            )),
            true,
            false,
            spec,
        );
        assert_eq!(maximized.width, 1440.0);
        assert_eq!(maximized.height, 900.0);
        assert!(maximized.maximized);
        assert!(!maximized.fullscreen);

        let fullscreen = merge_observed_window_bounds(
            maximized,
            WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(2560.0), px(1440.0)),
            )),
            false,
            true,
            spec,
        );
        assert_eq!(fullscreen.width, 1440.0);
        assert_eq!(fullscreen.height, 900.0);
        assert!(!fullscreen.maximized);
        assert!(fullscreen.fullscreen);

        let minimized_bogus = merge_observed_window_bounds(
            initial,
            WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(160.0), px(28.0)),
            )),
            false,
            false,
            spec,
        );
        assert_eq!(minimized_bogus, initial);

        let resized = merge_observed_window_bounds(
            maximized,
            WindowBounds::Windowed(Bounds::new(
                point(px(10.0), px(20.0)),
                size(px(1280.0), px(760.0)),
            )),
            false,
            false,
            spec,
        );
        assert_eq!(resized.width, 1280.0);
        assert_eq!(resized.height, 760.0);
        assert!(!resized.maximized);
        assert!(!resized.fullscreen);
    }

    #[test]
    fn round_trips_window_state_file_atomically() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "quorum-window-state-test-{}-{stamp}",
            std::process::id()
        ));
        let path = dir.join(STATE_FILE_NAME);
        let state = WindowStateFile {
            main: Some(SavedWindowGeometry {
                width: 1500.0,
                height: 920.0,
                maximized: true,
                fullscreen: false,
            }),
            terminal_popout: Some(SavedWindowGeometry {
                width: 960.0,
                height: 600.0,
                maximized: false,
                fullscreen: false,
            }),
        };

        assert!(save_window_state_to_path(&path, &state).is_ok());
        let loaded = load_window_state_from_path(&path);
        assert_eq!(loaded, state);

        let _ = fs::remove_dir_all(&dir);
    }
}
