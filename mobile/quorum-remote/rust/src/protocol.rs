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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectRequest {
    pub mode: ConnectionMode,
    #[serde(default = "default_device_name")]
    pub device_name: String,
    #[serde(default)]
    pub code: Option<String>,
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSnapshot {
    pub status: ConnectionStatus,
    pub profile: Option<SavedProfile>,
    pub remote: Option<Value>,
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
