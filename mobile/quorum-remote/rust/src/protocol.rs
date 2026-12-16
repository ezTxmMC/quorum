use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectionMode {
    Direct { host: String, port: u16 },
    Relay { url: String, code: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedProfile {
    pub mode: ConnectionMode,
    pub device_name: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub host_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_font_size")]
    pub font_size: String,
    #[serde(default = "default_group_by")]
    pub group_by: String,
    #[serde(default = "default_sort_by")]
    pub sort_by: String,
    #[serde(default = "default_sort_order")]
    pub sort_order: String,
    #[serde(default = "default_update_channel")]
    pub update_channel: String,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default = "default_true")]
    pub auto_scroll: bool,
}

impl AppSettings {
    pub fn default_for_version(version: &str) -> Self {
        let lower = version.to_ascii_lowercase();
        let channel = if lower.contains("-dev.") {
            "dev"
        } else if lower.contains("-beta.") {
            "beta"
        } else {
            "release"
        };
        Self {
            theme: default_theme(),
            font_size: default_font_size(),
            group_by: default_group_by(),
            sort_by: default_sort_by(),
            sort_order: default_sort_order(),
            update_channel: channel.to_owned(),
            auto_check_updates: true,
            auto_scroll: true,
        }
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self::default_for_version("1.0.0")
    }
}

fn default_theme() -> String {
    "dark".to_owned()
}
fn default_font_size() -> String {
    "md".to_owned()
}
fn default_group_by() -> String {
    "project".to_owned()
}
fn default_sort_by() -> String {
    "updated".to_owned()
}
fn default_sort_order() -> String {
    "desc".to_owned()
}
fn default_update_channel() -> String {
    "release".to_owned()
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectRequest {
    pub mode: ConnectionMode,
    #[serde(default = "default_device_name")]
    pub device_name: String,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
}

fn default_device_name() -> String {
    "Android".to_owned()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum ConnectionStatus {
    Disconnected,
    Connecting {
        label: String,
    },
    PendingConfirm {
        confirm_code: String,
        host_name: String,
    },
    Connected {
        host_name: String,
        via: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReleaseInfo {
    pub tag: String,
    pub title: String,
    pub notes: String,
    pub published_at: String,
    pub html_url: String,
    pub asset_name: String,
    pub download_url: String,
    pub asset_size: u64,
    pub sha256_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate {
        checked_at: u64,
    },
    Available {
        release: UpdateReleaseInfo,
    },
    Downloading {
        release: UpdateReleaseInfo,
        downloaded_bytes: u64,
        total_bytes: u64,
        percent: u8,
    },
    Ready {
        release: UpdateReleaseInfo,
        file_name: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSnapshot {
    pub status: ConnectionStatus,
    pub profile: Option<SavedProfile>,
    pub remote: Option<Value>,
    pub settings: AppSettings,
    pub app_version: String,
    pub version_code: i32,
    pub update: UpdateState,
}

pub fn build_direct_ws_url(host: &str, port: u16) -> Result<String, String> {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return Err("Bitte eine IP-Adresse oder einen Hostnamen angeben.".to_owned());
    }
    if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        return Ok(trimmed.to_owned());
    }
    let clean = trimmed
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    if clean.contains(':') {
        return Ok(format!("ws://{clean}/ws"));
    }
    Ok(format!("ws://{clean}:{port}/ws"))
}

pub fn normalize_relay_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Bitte eine Relay-Server-URL angeben.".to_owned());
    }
    if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        return Ok(trimmed.to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix("https://") {
        return Ok(format!("wss://{rest}"));
    }
    if let Some(rest) = trimmed.strip_prefix("http://") {
        return Ok(format!("ws://{rest}"));
    }
    Ok(format!("wss://{trimmed}"))
}

pub fn normalize_code(raw: &str) -> String {
    raw.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_uppercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_direct_and_relay_urls() {
        assert_eq!(
            build_direct_ws_url("192.168.1.42", 3847).unwrap(),
            "ws://192.168.1.42:3847/ws"
        );
        assert_eq!(
            build_direct_ws_url("192.168.1.42:4000", 3847).unwrap(),
            "ws://192.168.1.42:4000/ws"
        );
        assert_eq!(
            normalize_relay_url("https://relay.example.com/ws").unwrap(),
            "wss://relay.example.com/ws"
        );
        assert_eq!(normalize_code("ab12-cd34"), "AB12CD34");
    }
}
