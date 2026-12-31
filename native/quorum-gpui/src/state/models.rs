use crate::state::conversation::ConversationSession;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

struct JsU64Visitor;

impl de::Visitor<'_> for JsU64Visitor {
    type Value = u64;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an integer or floating-point JS timestamp")
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
        Ok(v)
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
        Ok(v.max(0) as u64)
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
        if v.is_finite() && v >= 0.0 {
            return Ok(v.round() as u64);
        }
        Ok(0)
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(0)
    }
}

struct OptJsU64Visitor;

impl<'de> de::Visitor<'de> for OptJsU64Visitor {
    type Value = Option<u64>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an optional integer or floating-point JS timestamp")
    }

    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(JsU64Visitor).map(Some)
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
        Ok(Some(v))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
        Ok(Some(v.max(0) as u64))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
        if v.is_finite() && v >= 0.0 {
            return Ok(Some(v.round() as u64));
        }
        Ok(None)
    }
}

fn deserialize_js_u64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    deserializer.deserialize_any(JsU64Visitor)
}

fn deserialize_opt_js_u64<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u64>, D::Error> {
    deserializer.deserialize_option(OptJsU64Visitor)
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_string_map_skip_nulls<'de, D>(
    deserializer: D,
) -> Result<HashMap<String, String>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<HashMap<String, Option<String>>>::deserialize(deserializer)?;
    let Some(map) = raw else {
        return Ok(HashMap::new());
    };
    Ok(map
        .into_iter()
        .filter_map(|(k, v)| v.map(|val| (k, val)))
        .collect())
}

fn deserialize_opt_goal_lenient<'de, D>(
    deserializer: D,
) -> Result<Option<quorum_core::goal::GoalState>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<Value>::deserialize(deserializer)?;
    let Some(val) = raw else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    Ok(serde_json::from_value::<quorum_core::goal::GoalState>(val).ok())
}

fn deserialize_opt_f64_lenient<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<Value>::deserialize(deserializer)?;
    let Some(val) = raw else {
        return Ok(None);
    };
    match val {
        Value::Number(num) => Ok(num.as_f64().filter(|v| v.is_finite())),
        Value::String(text) => Ok(text.trim().parse::<f64>().ok().filter(|v| v.is_finite())),
        _ => Ok(None),
    }
}

fn deserialize_opt_string_lenient<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<Value>::deserialize(deserializer)?;
    let Some(val) = raw else {
        return Ok(None);
    };
    match val {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(text)),
        other => Ok(Some(other.to_string())),
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedData {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub recent_projects: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub projects: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub hidden: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub dismissed: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub sessions: Vec<SharedSession>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub conversations: Vec<ConversationSession>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub multi_runs: Vec<Value>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub presets: Vec<Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl PersistedData {
    /// Clones only lightweight profile metadata without session payloads.
    pub fn meta_without_sessions(&self) -> Self {
        Self {
            version: self.version,
            settings: self.settings.clone(),
            recent_projects: self.recent_projects.clone(),
            projects: self.projects.clone(),
            hidden: self.hidden.clone(),
            dismissed: self.dismissed.clone(),
            sessions: Vec::new(),
            conversations: self.conversations.clone(),
            multi_runs: self.multi_runs.clone(),
            presets: self.presets.clone(),
            extra: self.extra.clone(),
        }
    }
}

fn default_version() -> u32 {
    1
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FallbackModel {
    pub provider: String,
    pub model: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatLimit {
    #[serde(default = "default_limit_window")]
    pub window: String,
    #[serde(default = "default_limit_percent")]
    pub percent: f64,
    #[serde(default = "default_limit_action")]
    pub action: String,
}

fn default_limit_window() -> String {
    "any".to_owned()
}
fn default_limit_percent() -> f64 {
    80.0
}
fn default_limit_action() -> String {
    "fallback".to_owned()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeSetting {
    pub provider: String,
    #[serde(default)]
    pub options: ProviderOptions,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionSettings {
    #[serde(default)]
    pub auto: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub threshold_tokens: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiConnection {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub models: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpAgent {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub command: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRuntimeSettings {
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub idle_minutes: Option<u64>,
    #[serde(default)]
    pub cpu_fallback: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub vram_reserve_mb: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreeDSettings {
    #[serde(default)]
    pub preferred_tool: Option<String>,
    #[serde(default)]
    pub default_export_format: Option<String>,
    #[serde(default)]
    pub auto_export: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineAttachment {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub data: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageFile {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffInfo {
    #[serde(default)]
    pub from: String,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub messages: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub tokens: u64,
}

fn deserialize_inline_attachments_lenient<'de, D>(
    deserializer: D,
) -> Result<Vec<InlineAttachment>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<Vec<Value>>::deserialize(deserializer)?;
    let Some(items) = raw else {
        return Ok(Vec::new());
    };
    Ok(items
        .into_iter()
        .filter_map(|v| {
            let att = serde_json::from_value::<InlineAttachment>(v).ok()?;
            if att.data.is_empty() && att.mime.is_empty() {
                return None;
            }
            Some(att)
        })
        .collect())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceSettings {
    #[serde(default)]
    pub palette: Option<String>,
    #[serde(default)]
    pub corner_radius: Option<String>,
    #[serde(default)]
    pub density: Option<String>,
    #[serde(default)]
    pub chat_width: Option<String>,
    #[serde(default)]
    pub font_family: Option<String>,
    #[serde(default)]
    pub code_font_family: Option<String>,
    #[serde(default)]
    pub chat_font_size: Option<f32>,
    #[serde(default)]
    pub accent_user_bubbles: Option<bool>,
    #[serde(default)]
    pub show_timestamps: Option<bool>,
    #[serde(default)]
    pub reduce_motion: Option<bool>,
    #[serde(default)]
    pub smooth_scroll: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "default_true")]
    pub sidebar_pinned: bool,
    #[serde(default)]
    pub sidebar_width: Option<f32>,
    #[serde(default = "default_dark")]
    pub theme: String,
    #[serde(default = "default_de")]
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
    pub auto_import: bool,
    #[serde(default)]
    pub tray_enabled: Option<bool>,
    #[serde(default)]
    pub close_to_tray: Option<bool>,
    #[serde(default)]
    pub hardware_acceleration: Option<bool>,
    #[serde(default)]
    pub show_older_models: Option<bool>,
    #[serde(default)]
    pub show_usage_in_composer: Option<bool>,
    #[serde(default)]
    pub remember_last_chat: Option<bool>,
    #[serde(default)]
    pub last_chat: Option<ModeSetting>,
    #[serde(default)]
    pub compaction: Option<CompactionSettings>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub fallbacks: Vec<FallbackModel>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub api_connections: Vec<ApiConnection>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub acp_agents: Vec<AcpAgent>,
    #[serde(default)]
    pub llama_binary: Option<String>,
    #[serde(default)]
    pub local_runtime: Option<LocalRuntimeSettings>,
    #[serde(default, deserialize_with = "deserialize_string_map_skip_nulls")]
    pub sandboxed: HashMap<String, String>,
    #[serde(default)]
    pub agent_security: AgentSecuritySettings,
    #[serde(default)]
    pub experimental: ExperimentalSettings,
    #[serde(default)]
    pub threed: Option<ThreeDSettings>,
    #[serde(default)]
    pub quick_hotkey: Option<String>,
    #[serde(default)]
    pub ui_zoom: Option<f32>,
    #[serde(default)]
    pub last_active_chat_id: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub open_tabs: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub pinned_order: Vec<String>,
    #[serde(default)]
    pub terminal_height: Option<f32>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub provider_order: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub disabled_providers: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub hidden_models: HashMap<String, Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub custom_models: HashMap<String, Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_string_map_skip_nulls")]
    pub binaries: HashMap<String, String>,
    #[serde(default)]
    pub ollama: OllamaSettings,
    #[serde(default)]
    pub provider_defaults: HashMap<String, ProviderOptions>,
    #[serde(default = "default_channel")]
    pub update_channel: String,
    #[serde(default = "default_true")]
    pub auto_check_update: bool,
    #[serde(default)]
    pub chat_list: ChatListSettings,
    #[serde(default)]
    pub remote: RemoteSettings,
    #[serde(default)]
    pub terminal: TerminalSettings,
    #[serde(default)]
    pub appearance: AppearanceSettings,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sidebar_pinned: true,
            sidebar_width: Some(272.0),
            theme: default_dark(),
            language: default_de(),
            accent: default_accent(),
            default_provider: default_provider(),
            default_cwd: String::new(),
            system_prompt: None,
            auto_import: true,
            tray_enabled: Some(true),
            close_to_tray: Some(true),
            hardware_acceleration: Some(true),
            show_older_models: Some(false),
            show_usage_in_composer: Some(true),
            remember_last_chat: Some(true),
            last_chat: None,
            compaction: Some(CompactionSettings {
                auto: Some(true),
                threshold_tokens: Some(60_000),
            }),
            fallbacks: Vec::new(),
            api_connections: Vec::new(),
            acp_agents: Vec::new(),
            llama_binary: None,
            local_runtime: None,
            sandboxed: HashMap::new(),
            agent_security: AgentSecuritySettings::default(),
            experimental: ExperimentalSettings::default(),
            threed: None,
            quick_hotkey: Some("CommandOrControl+Shift+Space".to_owned()),
            ui_zoom: None,
            last_active_chat_id: None,
            open_tabs: Vec::new(),
            pinned_order: Vec::new(),
            terminal_height: Some(260.0),
            provider_order: Vec::new(),
            disabled_providers: Vec::new(),
            hidden_models: HashMap::new(),
            custom_models: HashMap::new(),
            binaries: HashMap::new(),
            ollama: OllamaSettings::default(),
            provider_defaults: HashMap::new(),
            update_channel: default_channel(),
            auto_check_update: true,
            chat_list: ChatListSettings::default(),
            remote: RemoteSettings::default(),
            terminal: TerminalSettings::default(),
            appearance: AppearanceSettings::default(),
            extra: HashMap::new(),
        }
    }
}

fn default_true() -> bool {
    true
}
fn default_dark() -> String {
    "dark".to_owned()
}
fn default_de() -> String {
    "de".to_owned()
}
fn default_accent() -> String {
    "#7c8cff".to_owned()
}
fn default_provider() -> String {
    "claude".to_owned()
}
fn default_channel() -> String {
    "release".to_owned()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerAgentSettings {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub memory_limit: Option<String>,
    #[serde(default)]
    pub cpu_limit: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub pids_limit: Option<u64>,
    #[serde(default)]
    pub network: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub providers: HashMap<String, bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSecuritySettings {
    #[serde(default)]
    pub default_access_mode: Option<String>,
    #[serde(default)]
    pub docker: DockerAgentSettings,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentalSettings {
    #[serde(default)]
    pub code_art: Option<bool>,
    #[serde(default)]
    pub code_art_runtime: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub code_art_max_steps: Option<u64>,
    #[serde(default)]
    pub code_art_persist_tools: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub code_art_timeout_ms: Option<u64>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaSettings {
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub binary: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatListSettings {
    #[serde(default)]
    pub group_by: Option<String>,
    #[serde(default)]
    pub sort_by: Option<String>,
    #[serde(default)]
    pub sort_order: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSettings {
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub font_family: Option<String>,
    #[serde(default)]
    pub font_size: Option<f32>,
    #[serde(default)]
    pub line_height: Option<f32>,
    #[serde(default)]
    pub cursor_style: Option<String>,
    #[serde(default)]
    pub cursor_blink: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub scrollback: Option<u64>,
    #[serde(default)]
    pub shell: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ShellInfo {
    pub id: String,
    pub name: String,
    pub path: String,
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
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderOptions {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub speed: Option<String>,
    #[serde(default)]
    pub permission: Option<String>,
    #[serde(default)]
    pub sandbox: Option<String>,
    #[serde(default)]
    pub approval_policy: Option<String>,
    #[serde(default)]
    pub full_access: Option<bool>,
    #[serde(default)]
    pub ultracode: Option<bool>,
    #[serde(default)]
    pub chat_mode: Option<String>,
    #[serde(default)]
    pub image_gen: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub extra_args: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub add_dirs: Vec<String>,
    #[serde(default)]
    pub allowed_tools: Option<String>,
    #[serde(default)]
    pub disallowed_tools: Option<String>,
    #[serde(default)]
    pub mcp_config: Option<String>,
    #[serde(default)]
    pub agents_json: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_f64_lenient")]
    pub max_budget_usd: Option<f64>,
    #[serde(default)]
    pub worktree: Option<bool>,
    #[serde(default)]
    pub chrome: Option<bool>,
    #[serde(default)]
    pub ephemeral: Option<bool>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub config_overrides: Vec<String>,
    #[serde(default)]
    pub oss: Option<bool>,
    #[serde(default)]
    pub local_provider: Option<String>,
    #[serde(default)]
    pub json_schema: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub sandbox_terminal: Option<bool>,
    #[serde(default)]
    pub live_input: Option<bool>,
    #[serde(default)]
    pub access_mode: Option<String>,
    #[serde(default)]
    pub dockerized: Option<bool>,
    #[serde(default)]
    pub code_art: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSession {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub title: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub cwd: String,
    #[serde(
        default = "default_provider",
        deserialize_with = "deserialize_provider_or_default"
    )]
    pub provider: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub options: ProviderOptions,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_opt_goal_lenient")]
    pub goal: Option<quorum_core::goal::GoalState>,
    #[serde(default)]
    pub fallbacks: Option<Vec<FallbackModel>>,
    #[serde(default)]
    pub limit: Option<ChatLimit>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub mode_settings: HashMap<String, ModeSetting>,
    #[serde(default)]
    pub model_project_id: Option<String>,
    #[serde(default, deserialize_with = "deserialize_string_map_skip_nulls")]
    pub provider_sessions: HashMap<String, String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub messages: Vec<Message>,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub created_at: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub updated_at: u64,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
    /// True when only session header metadata was loaded at boot and `messages` stay in SQLite until opened.
    #[serde(skip)]
    pub messages_deferred: bool,
    #[serde(skip)]
    pub deferred_message_count: usize,
}

fn deserialize_provider_or_default<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    let cleaned = raw.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    Ok(cleaned.unwrap_or_else(default_provider))
}

impl ChatSession {
    pub fn message_count(&self) -> usize {
        if self.messages_deferred {
            self.deferred_message_count
        } else {
            self.messages.len()
        }
    }

    pub fn has_messages(&self) -> bool {
        self.message_count() > 0
    }

    pub fn serialize_header_json(&self) -> Result<String, String> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct SessionHeaderView<'a> {
            id: &'a str,
            title: &'a str,
            cwd: &'a str,
            provider: &'a str,
            options: &'a ProviderOptions,
            pinned: Option<bool>,
            goal: &'a Option<quorum_core::goal::GoalState>,
            fallbacks: &'a Option<Vec<FallbackModel>>,
            limit: &'a Option<ChatLimit>,
            mode_settings: &'a HashMap<String, ModeSetting>,
            model_project_id: &'a Option<String>,
            provider_sessions: &'a HashMap<String, String>,
            messages: &'static [()],
            created_at: u64,
            updated_at: u64,
            #[serde(flatten)]
            extra: &'a HashMap<String, Value>,
        }

        let view = SessionHeaderView {
            id: &self.id,
            title: &self.title,
            cwd: &self.cwd,
            provider: &self.provider,
            options: &self.options,
            pinned: self.pinned,
            goal: &self.goal,
            fallbacks: &self.fallbacks,
            limit: &self.limit,
            mode_settings: &self.mode_settings,
            model_project_id: &self.model_project_id,
            provider_sessions: &self.provider_sessions,
            messages: &[],
            created_at: self.created_at,
            updated_at: self.updated_at,
            extra: &self.extra,
        };
        serde_json::to_string(&view).map_err(|e| e.to_string())
    }
}

// Copy-on-write wrapper so background profile/remote snapshots clone 100+ sessions in O(1)
// without copying megabytes of chat history on the main UI thread.
#[derive(Clone, Debug, Default)]
pub struct SharedSession(Arc<ChatSession>);

impl SharedSession {
    pub fn new(session: ChatSession) -> Self {
        Self(Arc::new(session))
    }
}

impl From<ChatSession> for SharedSession {
    fn from(session: ChatSession) -> Self {
        Self::new(session)
    }
}

impl Deref for SharedSession {
    type Target = ChatSession;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for SharedSession {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.0)
    }
}

impl Serialize for SharedSession {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SharedSession {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        ChatSession::deserialize(deserializer).map(Self::new)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub role: String,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub blocks: Vec<Block>,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub created_at: u64,
    #[serde(default, deserialize_with = "deserialize_opt_string_lenient")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<MessageNotice>,
    #[serde(default)]
    pub usage: Option<MessageUsage>,
    #[serde(default)]
    pub handoff: Option<HandoffInfo>,
    #[serde(default)]
    pub compaction: Option<CompactionInfo>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub images: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_inline_attachments_lenient")]
    pub attachments: Vec<InlineAttachment>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub files: Vec<MessageFile>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageNotice {
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageUsage {
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub input_tokens: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub output_tokens: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub cached_tokens: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_opt_f64_lenient")]
    pub cost_usd: Option<f64>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub duration_ms: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_opt_js_u64")]
    pub turns: Option<u64>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionInfo {
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub messages: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub tokens_before: u64,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub tokens_after: u64,
    #[serde(default)]
    pub auto: Option<bool>,
}

#[derive(Clone, Debug)]
pub enum Block {
    Text {
        text: String,
    },
    Thinking {
        text: String,
    },
    Inject {
        text: String,
    },
    Tool {
        id: String,
        name: String,
        input: Value,
        output: Option<String>,
        running: Option<bool>,
        is_error: Option<bool>,
        parent_id: Option<String>,
        extra: HashMap<String, Value>,
    },
    Image {
        path: String,
        engine: Option<String>,
    },
    Model {
        project_id: String,
    },
    /// Preserves unknown or future block kinds without breaking session hydration.
    Unknown(Value),
}

impl Serialize for Block {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Text { text } => {
                serde_json::json!({ "kind": "text", "text": text }).serialize(serializer)
            }
            Self::Thinking { text } => {
                serde_json::json!({ "kind": "thinking", "text": text }).serialize(serializer)
            }
            Self::Inject { text } => {
                serde_json::json!({ "kind": "inject", "text": text }).serialize(serializer)
            }
            Self::Tool {
                id,
                name,
                input,
                output,
                running,
                is_error,
                parent_id,
                extra,
            } => {
                let mut map = serde_json::Map::with_capacity(extra.len() + 8);
                for (k, v) in extra {
                    map.insert(k.clone(), v.clone());
                }
                map.insert("kind".to_owned(), Value::String("tool".to_owned()));
                map.insert("id".to_owned(), Value::String(id.clone()));
                map.insert("name".to_owned(), Value::String(name.clone()));
                map.insert("input".to_owned(), input.clone());
                if let Some(out) = output {
                    map.insert("output".to_owned(), Value::String(out.clone()));
                }
                if let Some(r) = running {
                    map.insert("running".to_owned(), Value::Bool(*r));
                }
                if let Some(err) = is_error {
                    map.insert("isError".to_owned(), Value::Bool(*err));
                }
                if let Some(pid) = parent_id {
                    map.insert("parentId".to_owned(), Value::String(pid.clone()));
                }
                Value::Object(map).serialize(serializer)
            }
            Self::Image { path, engine } => {
                let mut map = serde_json::Map::with_capacity(3);
                map.insert("kind".to_owned(), Value::String("image".to_owned()));
                map.insert("path".to_owned(), Value::String(path.clone()));
                if let Some(eng) = engine {
                    map.insert("engine".to_owned(), Value::String(eng.clone()));
                }
                Value::Object(map).serialize(serializer)
            }
            Self::Model { project_id } => {
                serde_json::json!({ "kind": "model", "projectId": project_id })
                    .serialize(serializer)
            }
            Self::Unknown(raw) => raw.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Block {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut value = Value::deserialize(deserializer)?;
        let Some(obj) = value.as_object_mut() else {
            return Ok(Self::Unknown(value));
        };
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        match kind.as_str() {
            "text" => Ok(Self::Text {
                text: value_to_string(obj.remove("text")),
            }),
            "thinking" => Ok(Self::Thinking {
                text: value_to_string(obj.remove("text")),
            }),
            "inject" => Ok(Self::Inject {
                text: value_to_string(obj.remove("text")),
            }),
            "tool" => {
                obj.remove("kind");
                let id = value_to_string(obj.remove("id"));
                let name = value_to_string(obj.remove("name"));
                let input = obj.remove("input").unwrap_or(Value::Null);
                let output = value_to_opt_string(obj.remove("output"));
                let running = obj.remove("running").and_then(|v| v.as_bool());
                let is_error = obj.remove("isError").and_then(|v| v.as_bool());
                let parent_id = value_to_opt_string(obj.remove("parentId"));
                let extra: HashMap<String, Value> = std::mem::take(obj).into_iter().collect();
                Ok(Self::Tool {
                    id,
                    name,
                    input,
                    output,
                    running,
                    is_error,
                    parent_id,
                    extra,
                })
            }
            "image" => Ok(Self::Image {
                path: value_to_string(obj.remove("path")),
                engine: value_to_opt_string(obj.remove("engine")),
            }),
            "model" => Ok(Self::Model {
                project_id: value_to_string(obj.remove("projectId")),
            }),
            _ => Ok(Self::Unknown(value)),
        }
    }
}

fn value_to_string(val: Option<Value>) -> String {
    match val {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s,
        Some(other) => other.to_string(),
    }
}

fn value_to_opt_string(val: Option<Value>) -> Option<String> {
    match val {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(other) => Some(other.to_string()),
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedTier {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub group: Option<String>,
    // `None` inherits provider defaults; `Some(vec![])` explicitly means no effort choices.
    #[serde(default)]
    pub efforts: Option<Vec<String>>,
    #[serde(default)]
    pub effort_models: HashMap<String, String>,
    #[serde(default)]
    pub speed_tiers: Vec<SpeedTier>,
    #[serde(default)]
    pub legacy: Option<bool>,
    #[serde(default)]
    pub image: Option<bool>,
    #[serde(default)]
    pub image_engine: Option<String>,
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
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub connected_at: u64,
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
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub created_at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTokens {
    #[serde(default)]
    pub input: u64,
    #[serde(default)]
    pub output: u64,
    #[serde(default)]
    pub cached: u64,
    #[serde(default)]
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
pub struct RateWindow {
    #[serde(default)]
    pub used_percent: f64,
    #[serde(default)]
    pub window_minutes: u64,
    #[serde(default)]
    pub resets_at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CodexCredits {
    #[serde(default)]
    pub has_credits: bool,
    #[serde(default)]
    pub unlimited: bool,
    #[serde(default)]
    pub balance: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CodexLimits {
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub primary: Option<RateWindow>,
    #[serde(default)]
    pub secondary: Option<RateWindow>,
    #[serde(default)]
    pub credits: Option<CodexCredits>,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageMeter {
    pub label: String,
    pub percent: f64,
    #[serde(default)]
    pub reset: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub kind: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliUsage {
    pub provider: String,
    pub ok: bool,
    #[serde(default)]
    pub meters: Vec<UsageMeter>,
    #[serde(default)]
    pub raw: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub at: u64,
    #[serde(default)]
    pub partial: bool,
    #[serde(default)]
    pub partial_until: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    #[serde(default)]
    pub days: Vec<UsageDay>,
    #[serde(default)]
    pub codex_limits: Option<CodexLimits>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreeDProjectInfo {
    pub id: String,
    pub name: String,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub updated_at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowVersion {
    #[serde(default)]
    pub version: u32,
    #[serde(default, alias = "at", deserialize_with = "deserialize_js_u64")]
    pub saved_at: u64,
    #[serde(default)]
    pub nodes: Vec<WorkflowNode>,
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
    #[serde(default)]
    pub history: Vec<WorkflowVersion>,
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
pub struct FsEntry {
    pub name: String,
    #[serde(default)]
    pub is_dir: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportEntry {
    pub provider: String,
    pub session_id: String,
    pub cwd: String,
    pub title: String,
    #[serde(default, deserialize_with = "deserialize_js_u64")]
    pub updated_at: u64,
    pub file: String,
}

#[derive(Clone, Debug, Default)]
pub struct QueuedMessage {
    pub id: String,
    pub text: String,
    pub images: Vec<String>,
    pub attachments: Vec<InlineAttachment>,
    pub files: Vec<MessageFile>,
}

#[cfg(test)]
mod tests {
    use super::ExperimentalSettings;

    #[test]
    fn preserves_infinite_codeart_max_steps_zero() {
        let parsed: ExperimentalSettings =
            serde_json::from_str(r#"{"codeArt":true,"codeArtMaxSteps":0}"#).unwrap();
        assert_eq!(parsed.code_art_max_steps, Some(0));

        let serialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(serialized["codeArtMaxSteps"], serde_json::json!(0));

        let omitted: ExperimentalSettings = serde_json::from_str(r#"{"codeArt":true}"#).unwrap();
        assert_eq!(omitted.code_art_max_steps, None);
    }
}
