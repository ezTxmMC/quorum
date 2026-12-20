use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::collections::HashMap;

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

fn deserialize_custom_models<'de, D>(
    deserializer: D,
) -> Result<HashMap<String, Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<HashMap<String, Vec<Value>>>::deserialize(deserializer)?;
    let Some(map) = raw else {
        return Ok(HashMap::new());
    };
    Ok(map
        .into_iter()
        .map(|(k, vals)| {
            let ids = vals
                .into_iter()
                .filter_map(|v| match v {
                    Value::String(s) => Some(s),
                    Value::Object(mut obj) => obj
                        .remove("id")
                        .and_then(|id| id.as_str().map(ToOwned::to_owned)),
                    _ => None,
                })
                .collect();
            (k, ids)
        })
        .collect())
}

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
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub provider_order: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub disabled_providers: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub hidden_models: HashMap<String, Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_custom_models")]
    pub custom_models: HashMap<String, Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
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
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub pinned: bool,
    #[serde(default)]
    pub goal: Option<quorum_core::goal::GoalState>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub options: ProviderOptions,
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
    #[serde(
        default,
        rename = "cachedTokens",
        alias = "cacheRead",
        deserialize_with = "deserialize_js_u64"
    )]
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
        status: Option<String>,
        extra: HashMap<String, Value>,
    },
    Notice {
        level: String,
        text: String,
    },
    Image {
        path: String,
        engine: Option<String>,
        name: Option<String>,
    },
    Model {
        project_id: String,
    },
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
                status,
                extra,
            } => {
                let mut map = serde_json::Map::with_capacity(extra.len() + 9);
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
                if let Some(st) = status {
                    map.insert("status".to_owned(), Value::String(st.clone()));
                }
                Value::Object(map).serialize(serializer)
            }
            Self::Notice { level, text } => {
                serde_json::json!({ "kind": "notice", "level": level, "text": text })
                    .serialize(serializer)
            }
            Self::Image { path, engine, name } => {
                let mut map = serde_json::Map::with_capacity(4);
                map.insert("kind".to_owned(), Value::String("image".to_owned()));
                map.insert("path".to_owned(), Value::String(path.clone()));
                if let Some(eng) = engine {
                    map.insert("engine".to_owned(), Value::String(eng.clone()));
                }
                if let Some(n) = name {
                    map.insert("name".to_owned(), Value::String(n.clone()));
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
        let take_str = |m: &mut serde_json::Map<String, Value>, key: &str| {
            m.remove(key)
                .and_then(|v| v.as_str().map(ToOwned::to_owned))
                .unwrap_or_default()
        };
        let take_opt_str = |m: &mut serde_json::Map<String, Value>, key: &str| {
            m.remove(key)
                .and_then(|v| v.as_str().map(ToOwned::to_owned))
        };
        match kind.as_str() {
            "text" => Ok(Self::Text {
                text: take_str(obj, "text"),
            }),
            "thinking" => Ok(Self::Thinking {
                text: take_str(obj, "text"),
            }),
            "inject" => Ok(Self::Inject {
                text: take_str(obj, "text"),
            }),
            "tool" => {
                obj.remove("kind");
                let id = take_str(obj, "id");
                let name = take_str(obj, "name");
                let input = obj.remove("input").unwrap_or(Value::Null);
                let output = take_opt_str(obj, "output");
                let running = obj.remove("running").and_then(|v| v.as_bool());
                let is_error = obj.remove("isError").and_then(|v| v.as_bool());
                let parent_id = take_opt_str(obj, "parentId");
                let status = take_opt_str(obj, "status");
                let extra: HashMap<String, Value> = std::mem::take(obj).into_iter().collect();
                Ok(Self::Tool {
                    id,
                    name,
                    input,
                    output,
                    running,
                    is_error,
                    parent_id,
                    status,
                    extra,
                })
            }
            "notice" => Ok(Self::Notice {
                level: take_str(obj, "level"),
                text: take_str(obj, "text"),
            }),
            "image" => Ok(Self::Image {
                path: take_str(obj, "path"),
                engine: take_opt_str(obj, "engine"),
                name: take_opt_str(obj, "name"),
            }),
            "model" => Ok(Self::Model {
                project_id: take_str(obj, "projectId"),
            }),
            _ => Ok(Self::Unknown(value)),
        }
    }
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn roundtrips_extended_blocks_and_lenient_custom_models() {
        let blocks_json = json!([
            { "kind": "inject", "text": "live steer" },
            { "kind": "model", "projectId": "p1", "name": "Sword", "summary": "8 cubes" },
            { "kind": "image", "path": "/tmp/a.png", "prompt": "cat" },
            { "kind": "tool", "id": "t1", "name": "bash", "input": {"cmd": "ls"}, "customTag": 42 },
            { "kind": "future_kind", "foo": "bar" }
        ]);
        let blocks: Vec<Block> = serde_json::from_value(blocks_json).unwrap();
        assert_eq!(blocks.len(), 5);
        assert!(matches!(blocks[0], Block::Inject { ref text } if text == "live steer"));
        assert!(matches!(blocks[1], Block::Model { .. }));
        assert!(matches!(blocks[2], Block::Image { .. }));
        assert!(
            matches!(blocks[3], Block::Tool { ref extra, .. } if extra.get("customTag") == Some(&json!(42)))
        );
        assert!(matches!(blocks[4], Block::Unknown(_)));

        let back = serde_json::to_value(&blocks).unwrap();
        assert_eq!(back[3]["customTag"], 42);
        assert_eq!(back[4]["kind"], "future_kind");

        let settings_json = json!({
            "customModels": {
                "openai": ["gpt-4.1", { "id": "o3", "label": "o3" }]
            }
        });
        let settings: Settings = serde_json::from_value(settings_json).unwrap();
        assert_eq!(
            settings.custom_models.get("openai").unwrap(),
            &vec!["gpt-4.1".to_owned(), "o3".to_owned()]
        );
    }
}
