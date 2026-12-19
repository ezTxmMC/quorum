use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashMap;

fn deserialize_js_u64<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Value::deserialize(deserializer)?;
    Ok(val
        .as_u64()
        .or_else(|| val.as_f64().map(|f| f.max(0.0).round() as u64))
        .unwrap_or(0))
}

fn deserialize_opt_js_u64<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Value::deserialize(deserializer)?;
    if val.is_null() {
        return Ok(None);
    }
    Ok(val
        .as_u64()
        .or_else(|| val.as_f64().map(|f| f.max(0.0).round() as u64)))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedData {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub recent_projects: Vec<String>,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub sessions: Vec<ChatSession>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

fn default_version() -> u32 {
    1
}

impl Default for PersistedData {
    fn default() -> Self {
        Self {
            version: 1,
            settings: Settings::default(),
            recent_projects: Vec::new(),
            projects: Vec::new(),
            sessions: Vec::new(),
            extra: HashMap::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_lang")]
    pub language: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_provider")]
    pub default_provider: String,
    #[serde(default)]
    pub default_cwd: String,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default = "default_true")]
    pub sidebar_pinned: bool,
    #[serde(default)]
    pub provider_order: Vec<String>,
    #[serde(default)]
    pub disabled_providers: Vec<String>,
    #[serde(default)]
    pub hidden_models: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub custom_models: HashMap<String, Vec<ModelInfo>>,
    #[serde(default)]
    pub provider_defaults: HashMap<String, ProviderOptions>,
    #[serde(default)]
    pub remote: RemoteSettings,
    #[serde(default)]
    pub last_active_chat_id: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

fn default_theme() -> String {
    "dark".to_owned()
}
fn default_lang() -> String {
    "de".to_owned()
}
fn default_accent() -> String {
    "#7c8cff".to_owned()
}
fn default_provider() -> String {
    "claude".to_owned()
}
fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            language: default_lang(),
            accent: default_accent(),
            default_provider: default_provider(),
            default_cwd: std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            system_prompt: None,
            sidebar_pinned: true,
            provider_order: Vec::new(),
            disabled_providers: Vec::new(),
            hidden_models: HashMap::new(),
            custom_models: HashMap::new(),
            provider_defaults: HashMap::new(),
            remote: RemoteSettings::default(),
            last_active_chat_id: None,
            extra: HashMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSettings {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub relay_url: Option<String>,
    #[serde(default)]
    pub relay_enabled: Option<bool>,
    #[serde(default)]
    pub relay_code: Option<String>,
    #[serde(default)]
    pub password_hash: Option<String>,
    #[serde(default)]
    pub trusted_devices: Vec<RemoteTrustedDevice>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTrustedDevice {
    pub id: String,
    pub name: String,
    pub token: String,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub paired_at: u64,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub last_seen_at: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderOptions {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub permission: Option<String>,
    #[serde(default)]
    pub sandbox: Option<String>,
    #[serde(default)]
    pub approval_policy: Option<String>,
    #[serde(default)]
    pub chat_mode: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSession {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_provider")]
    pub provider: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub goal: Option<quorum_core::goal::GoalState>,
    #[serde(default)]
    pub options: ProviderOptions,
    #[serde(default)]
    pub provider_sessions: HashMap<String, String>,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub created_at: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub updated_at: u64,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub role: String,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub blocks: Vec<Block>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub usage: Option<MessageUsage>,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub created_at: u64,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageUsage {
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub input_tokens: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub output_tokens: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub cache_read: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub cache_create: u64,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub duration_ms: Option<u64>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Block {
    Text {
        #[serde(default)]
        text: String,
    },
    Thinking {
        #[serde(default)]
        text: String,
    },
    Tool {
        #[serde(default)]
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        input: Value,
        #[serde(default)]
        output: Option<String>,
        #[serde(default)]
        running: Option<bool>,
        #[serde(default)]
        is_error: Option<bool>,
        #[serde(default, rename = "parentId")]
        parent_id: Option<String>,
        #[serde(default)]
        status: Option<String>,
    },
    Notice {
        #[serde(default)]
        level: String,
        #[serde(default)]
        text: String,
    },
    Image {
        #[serde(default)]
        path: String,
        #[serde(default)]
        name: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub efforts: Option<Vec<String>>,
    #[serde(default)]
    pub legacy: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub id: String,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub models: Vec<ModelInfo>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHostStatus {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub listening: bool,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub addresses: Vec<String>,
    #[serde(default)]
    pub host_name: String,
    #[serde(default)]
    pub pairing_code: String,
    #[serde(default)]
    pub has_password: bool,
    #[serde(default)]
    pub relay_enabled: bool,
    #[serde(default)]
    pub relay_url: String,
    #[serde(default)]
    pub relay_code: String,
    #[serde(default)]
    pub relay_connected: bool,
    #[serde(default)]
    pub relay_error: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub clients: Vec<RemoteConnectedClient>,
    #[serde(default)]
    pub pending_pairs: Vec<RemotePendingPair>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteConnectedClient {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub via: String,
    #[serde(default)]
    pub selected_session_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePendingPair {
    pub request_id: String,
    pub device_name: String,
    pub confirm_code: String,
    pub via: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: u32,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub updated_at: u64,
    #[serde(default)]
    pub nodes: Vec<WorkflowNode>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNode {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub config: Value,
    #[serde(default)]
    pub inputs: Vec<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTokens {
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub input: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub output: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub cached: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub sessions: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageDay {
    pub date: String,
    #[serde(default)]
    pub claude: UsageTokens,
    #[serde(default)]
    pub codex: UsageTokens,
    #[serde(default)]
    pub kimi: UsageTokens,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    #[serde(default)]
    pub days: Vec<UsageDay>,
    #[serde(default)]
    pub codex_limits: Option<Value>,
}

#[derive(Clone, Debug, Default)]
pub struct FsEntry {
    pub name: String,
    pub is_dir: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GitFileEntry {
    pub status: String,
    pub path: String,
}

#[derive(Clone, Debug, Default)]
pub struct PlanItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub workspace_root: String,
    pub summary: String,
    pub steps: Vec<String>,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
