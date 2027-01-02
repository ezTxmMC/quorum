use crate::state::models::{ModelInfo, ProviderOptions, ProviderStatus};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub struct ProviderMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub vendor: &'static str,
    pub color: u32,
    pub supports_direct: bool,
    pub supports_ultracode: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ModeChoice {
    pub id: &'static str,
    pub icon: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

#[derive(Clone, Debug)]
pub struct ImageEngine {
    pub id: String,
    pub label: String,
    pub via: String,
    pub provider: String,
    pub hint: String,
}

#[derive(Clone, Copy, Debug)]
pub struct ApiPreset {
    pub name: &'static str,
    pub base_url: &'static str,
    pub models: &'static [&'static str],
    pub local: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct AcpPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub command: &'static str,
    pub args: &'static [&'static str],
}

pub const SANDBOX_PROVIDERS: &[&str] = &["claude", "codex", "antigravity", "kimi", "opencode"];
pub const HOST_INSTALL_PROVIDERS: &[&str] = &["claude", "codex", "opencode", "kimi"];

pub const API_PRESETS: &[ApiPreset] = &[
    ApiPreset {
        name: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        models: &[],
        local: false,
    },
    ApiPreset {
        name: "Groq",
        base_url: "https://api.groq.com/openai/v1",
        models: &[],
        local: false,
    },
    ApiPreset {
        name: "DeepSeek",
        base_url: "https://api.deepseek.com/v1",
        models: &[],
        local: false,
    },
    ApiPreset {
        name: "Mistral",
        base_url: "https://api.mistral.ai/v1",
        models: &[],
        local: false,
    },
    ApiPreset {
        name: "xAI",
        base_url: "https://api.x.ai/v1",
        models: &[],
        local: false,
    },
    ApiPreset {
        name: "Cerebras",
        base_url: "https://api.cerebras.ai/v1",
        models: &[],
        local: false,
    },
    ApiPreset {
        name: "Together",
        base_url: "https://api.together.xyz/v1",
        models: &[],
        local: false,
    },
    ApiPreset {
        name: "Fireworks",
        base_url: "https://api.fireworks.ai/inference/v1",
        models: &[],
        local: false,
    },
    ApiPreset {
        name: "Google Gemini (OpenAI-kompatibel)",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        models: &[],
        local: false,
    },
    ApiPreset {
        name: "Kimi AI",
        base_url: "https://api.moonshot.ai/v1",
        models: &[
            "kimi-k3.1-pro",
            "kimi-k3.1-pro-highspeed",
            "kimi-k3",
            "kimi-k3-256k",
        ],
        local: false,
    },
    ApiPreset {
        name: "LM Studio",
        base_url: "http://127.0.0.1:1234/v1",
        models: &[],
        local: true,
    },
    ApiPreset {
        name: "llama.cpp server",
        base_url: "http://127.0.0.1:8080/v1",
        models: &[],
        local: true,
    },
    ApiPreset {
        name: "vLLM",
        base_url: "http://127.0.0.1:8000/v1",
        models: &[],
        local: true,
    },
    ApiPreset {
        name: "Jan",
        base_url: "http://127.0.0.1:1337/v1",
        models: &[],
        local: true,
    },
    ApiPreset {
        name: "KoboldCpp",
        base_url: "http://127.0.0.1:5001/v1",
        models: &[],
        local: true,
    },
];

pub const ACP_PRESETS: &[AcpPreset] = &[
    AcpPreset {
        id: "gemini",
        name: "Gemini CLI",
        command: "gemini",
        args: &["--acp"],
    },
    AcpPreset {
        id: "kimi",
        name: "Kimi Code",
        command: "kimi",
        args: &["acp"],
    },
    AcpPreset {
        id: "copilot",
        name: "GitHub Copilot CLI",
        command: "copilot",
        args: &["--acp"],
    },
    AcpPreset {
        id: "cursor",
        name: "Cursor Agent",
        command: "agent",
        args: &["acp"],
    },
    AcpPreset {
        id: "qwen",
        name: "Qwen Code",
        command: "qwen",
        args: &["--acp"],
    },
    AcpPreset {
        id: "goose",
        name: "Goose",
        command: "goose",
        args: &["acp"],
    },
    AcpPreset {
        id: "kiro",
        name: "Kiro",
        command: "kiro-cli",
        args: &["acp"],
    },
    AcpPreset {
        id: "vibe",
        name: "Mistral Vibe",
        command: "vibe-acp",
        args: &[],
    },
    AcpPreset {
        id: "cline",
        name: "Cline",
        command: "cline",
        args: &["--acp"],
    },
    AcpPreset {
        id: "auggie",
        name: "Augment (auggie)",
        command: "auggie",
        args: &["--acp"],
    },
    AcpPreset {
        id: "kilo",
        name: "Kilo Code",
        command: "kilo",
        args: &["acp"],
    },
    AcpPreset {
        id: "junie",
        name: "Junie",
        command: "junie",
        args: &["--acp=true"],
    },
];

const FIXED_IMAGE_ENGINES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "gpt-image",
        "GPT Image",
        "Codex · ChatGPT-Plan",
        "codex",
        "Fotos, Illustrationen, Text im Bild, Bearbeiten mit Referenzbildern",
    ),
    (
        "gpt-image-2.5-sunburst",
        "GPT Image 2.5 · Sunburst",
        "Codex",
        "codex",
        "Version wird angefordert; Modellzugriff über die CLI erforderlich",
    ),
    (
        "gpt-image-2.5-flare",
        "GPT Image 2.5 · Flare",
        "Codex",
        "codex",
        "Version wird angefordert; Modellzugriff über die CLI erforderlich",
    ),
    (
        "nano-banana-2",
        "Nano Banana 2",
        "Antigravity",
        "antigravity",
        "Version wird angefordert; Modellzugriff über die CLI erforderlich",
    ),
    (
        "nano-banana",
        "Nano Banana",
        "Antigravity · Gemini",
        "antigravity",
        "Schnelle Bilder und Bearbeitungen mit Gemini",
    ),
];

pub fn image_engines(statuses: &HashMap<String, ProviderStatus>) -> Vec<ImageEngine> {
    let mut out: Vec<ImageEngine> = FIXED_IMAGE_ENGINES
        .iter()
        .filter(|(_, _, _, prov, _)| statuses.get(*prov).is_some_and(|s| s.installed))
        .map(|(id, label, via, prov, hint)| ImageEngine {
            id: (*id).to_owned(),
            label: (*label).to_owned(),
            via: (*via).to_owned(),
            provider: (*prov).to_owned(),
            hint: (*hint).to_owned(),
        })
        .collect();
    if let Some(ollama) = statuses.get("ollama")
        && ollama.installed
    {
        for m in ollama.models.iter().filter(|m| m.image.unwrap_or(false)) {
            out.push(ImageEngine {
                id: format!("ollama:{}", m.id),
                label: m.id.clone(),
                via: "Ollama · lokal".to_owned(),
                provider: "ollama".to_owned(),
                hint: "Lokales Bildmodell".to_owned(),
            });
        }
    }
    out
}

pub fn image_engine_label(id: &str) -> String {
    if id.is_empty() {
        return String::new();
    }
    if let Some((_, label, _, _, _)) = FIXED_IMAGE_ENGINES.iter().find(|(eid, ..)| *eid == id) {
        return (*label).to_owned();
    }
    id.strip_prefix("ollama:").unwrap_or(id).to_owned()
}

pub fn is_provider_enabled(provider: &str, disabled: &[String]) -> bool {
    !disabled.iter().any(|d| d == provider)
}

#[derive(Clone, Copy, Debug)]
pub struct CliCommandMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub icon: &'static str,
    pub args: &'static [&'static str],
}

pub const PROVIDER_ORDER: [&str; 9] = [
    "claude",
    "codex",
    "antigravity",
    "kimi",
    "opencode",
    "acp",
    "ollama",
    "local",
    "api",
];

pub const PROVIDERS: [ProviderMeta; 9] = [
    ProviderMeta {
        id: "claude",
        name: "Claude Code",
        vendor: "Anthropic",
        color: 0xd97757,
        supports_direct: true,
        supports_ultracode: true,
    },
    ProviderMeta {
        id: "codex",
        name: "GPT Codex",
        vendor: "OpenAI",
        color: 0x10a37f,
        supports_direct: false,
        supports_ultracode: false,
    },
    ProviderMeta {
        id: "antigravity",
        name: "Antigravity",
        vendor: "Google · Gemini",
        color: 0x4c8bf5,
        supports_direct: false,
        supports_ultracode: false,
    },
    ProviderMeta {
        id: "kimi",
        name: "Kimi Code",
        vendor: "Moonshot AI · Kimi K3 / K3.1",
        color: 0x38bdf8,
        supports_direct: false,
        supports_ultracode: false,
    },
    ProviderMeta {
        id: "opencode",
        name: "OpenCode",
        vendor: "OpenCode · alle Anbieter",
        color: 0xe6c34a,
        supports_direct: false,
        supports_ultracode: false,
    },
    ProviderMeta {
        id: "acp",
        name: "ACP-Agenten",
        vendor: "Agent Client Protocol",
        color: 0x34d399,
        supports_direct: false,
        supports_ultracode: false,
    },
    ProviderMeta {
        id: "ollama",
        name: "Ollama",
        vendor: "Lokal · Ollama",
        color: 0xd6d3cd,
        supports_direct: false,
        supports_ultracode: false,
    },
    ProviderMeta {
        id: "local",
        name: "llama.cpp / Lokal",
        vendor: "Lokal · GGUF / Transformers",
        color: 0x8fb7a8,
        supports_direct: false,
        supports_ultracode: false,
    },
    ProviderMeta {
        id: "api",
        name: "API",
        vendor: "Externe API",
        color: 0xa78bfa,
        supports_direct: false,
        supports_ultracode: false,
    },
];

pub fn provider_meta(id: &str) -> ProviderMeta {
    for item in PROVIDERS {
        if item.id == id {
            return item;
        }
    }
    PROVIDERS[0]
}

pub fn ordered_providers(custom_order: &[String]) -> Vec<&'static str> {
    let mut out = Vec::with_capacity(PROVIDER_ORDER.len());
    for entry in custom_order {
        if let Some(&known) = PROVIDER_ORDER.iter().find(|&&id| id == entry.as_str())
            && !out.contains(&known)
        {
            out.push(known);
        }
    }
    for known in PROVIDER_ORDER {
        if !out.contains(&known) {
            out.push(known);
        }
    }
    out
}

pub fn enabled_providers(custom_order: &[String], disabled: &[String]) -> Vec<&'static str> {
    ordered_providers(custom_order)
        .into_iter()
        .filter(|id| !disabled.iter().any(|entry| entry == id))
        .collect()
}

pub fn default_options_for_provider(provider: &str) -> ProviderOptions {
    match provider {
        "acp" => ProviderOptions {
            permission: Some("readonly".to_owned()),
            ..Default::default()
        },
        "claude" => ProviderOptions {
            permission: Some("acceptEdits".to_owned()),
            model: Some("claude-sonnet-5-6".to_owned()),
            ..Default::default()
        },
        "codex" => ProviderOptions {
            sandbox: Some("workspace-write".to_owned()),
            ..Default::default()
        },
        "antigravity" => ProviderOptions {
            permission: Some("allow-commands".to_owned()),
            ..Default::default()
        },
        "kimi" => ProviderOptions {
            permission: Some("auto".to_owned()),
            model: Some("kimi-code/k3.1-pro".to_owned()),
            ..Default::default()
        },
        _ => ProviderOptions::default(),
    }
}

pub fn modes_for_provider(provider: &str) -> &'static [ModeChoice] {
    match provider {
        "claude" => &[
            ModeChoice {
                id: "ask",
                icon: "message-circle-question",
                label: "Manuell / Ask",
                hint: "Fragt vor Änderungen – nicht erlaubte Tools werden headless abgelehnt",
            },
            ModeChoice {
                id: "edit",
                icon: "file-pen-line",
                label: "Accept edits",
                hint: "Dateiänderungen ohne Rückfrage",
            },
            ModeChoice {
                id: "plan",
                icon: "map",
                label: "Plan",
                hint: "Nur lesen und planen, nichts ändern",
            },
            ModeChoice {
                id: "auto",
                icon: "sparkles",
                label: "Auto",
                hint: "Automatische Freigabe nach Einschätzung der CLI",
            },
            ModeChoice {
                id: "full",
                icon: "shield-alert",
                label: "Full access",
                hint: "Keine Prüfungen und keine Sandbox – gefährlich",
            },
        ],
        "codex" => &[
            ModeChoice {
                id: "auto",
                icon: "sparkles",
                label: "Auto",
                hint: "Automatische Freigabe nach Einschätzung der CLI",
            },
            ModeChoice {
                id: "full",
                icon: "shield-alert",
                label: "Full access",
                hint: "Keine Prüfungen und keine Sandbox – gefährlich",
            },
        ],
        "antigravity" => &[
            ModeChoice {
                id: "review",
                icon: "clipboard-check",
                label: "Request review",
                hint: "Plant zuerst; keine Änderungen bis zur Freigabe durch Moduswechsel",
            },
            ModeChoice {
                id: "ask",
                icon: "message-circle-question",
                label: "Default / Ask",
                hint: "Fragt vor Änderungen – nicht erlaubte Tools werden headless abgelehnt",
            },
            ModeChoice {
                id: "auto",
                icon: "sparkles",
                label: "Auto",
                hint: "Automatische Freigabe nach Einschätzung der CLI",
            },
            ModeChoice {
                id: "full",
                icon: "shield-alert",
                label: "Turbo / Full access",
                hint: "Keine Prüfungen und keine Sandbox – gefährlich",
            },
        ],
        "kimi" => &[
            ModeChoice {
                id: "ask",
                icon: "message-circle-question",
                label: "Manuell / Ask",
                hint: "Nur Lesen automatisch – Änderungen und Befehle erfordern Freigabe",
            },
            ModeChoice {
                id: "plan",
                icon: "map",
                label: "Plan",
                hint: "Nur lesen und planen, nichts ändern",
            },
            ModeChoice {
                id: "yolo",
                icon: "zap",
                label: "YOLO",
                hint: "Ask When Needed: Routine-Edits & Befehle automatisch, riskante Aktionen fragen nach",
            },
            ModeChoice {
                id: "auto",
                icon: "sparkles",
                label: "Auto",
                hint: "Never Ask: alles läuft und entscheidet sich vollautomatisch ohne Rückfragen",
            },
        ],
        "acp" => &[
            ModeChoice {
                id: "readonly",
                icon: "map",
                label: "Nur lesen",
                hint: "Werkzeugaufrufe werden nicht automatisch freigegeben",
            },
            ModeChoice {
                id: "allow",
                icon: "sparkles",
                label: "Freigegeben",
                hint: "ACP-Agent darf Werkzeuge im Projekt ausführen",
            },
        ],
        _ => &[],
    }
}

pub fn mode_icon(mode_id: &str) -> &'static str {
    match mode_id {
        "review" => "clipboard-check",
        "ask" => "message-circle-question",
        "edit" => "file-pen-line",
        "plan" | "readonly" => "map",
        "yolo" => "zap",
        "auto" | "allow" => "sparkles",
        "noask" => "bell-off",
        "full" => "shield-alert",
        _ => "sparkles",
    }
}

pub fn mode_label(provider: &str, mode_id: &str) -> &'static str {
    match mode_id {
        "ask" if provider == "antigravity" => "Default / Ask",
        "ask" => "Manuell / Ask",
        "full" if provider == "antigravity" => "Turbo / Full access",
        "full" => "Full access",
        "edit" => "Accept edits",
        "review" => "Request review",
        "plan" => "Plan",
        "yolo" => "YOLO",
        "readonly" => "Nur lesen",
        "allow" => "Freigegeben",
        "noask" => "Nicht fragen",
        _ => "Auto",
    }
}

pub fn apply_mode_patch(provider: &str, mode_id: &str, opts: &mut ProviderOptions) {
    opts.permission = None;
    opts.sandbox = None;
    opts.approval_policy = None;
    opts.full_access = Some(false);

    match (provider, mode_id) {
        ("claude", "ask") => opts.permission = Some("manual".to_owned()),
        ("claude", "edit") => opts.permission = Some("acceptEdits".to_owned()),
        ("claude", "plan") => opts.permission = Some("plan".to_owned()),
        ("claude", "auto") => opts.permission = Some("auto".to_owned()),
        ("claude", "noask") => opts.permission = Some("dontAsk".to_owned()),
        ("claude", "full") => opts.full_access = Some(true),
        ("codex", "plan") => {
            opts.sandbox = Some("read-only".to_owned());
            opts.approval_policy = Some("on-request".to_owned());
        }
        ("codex", "auto") => {
            opts.sandbox = Some("workspace-write".to_owned());
            opts.approval_policy = Some("on-request".to_owned());
        }
        ("codex", "full") => opts.full_access = Some(true),
        ("antigravity", "review") => opts.permission = Some("plan".to_owned()),
        ("antigravity", "ask") => opts.permission = Some("default".to_owned()),
        ("antigravity", "auto") => opts.permission = Some("auto".to_owned()),
        ("antigravity", "full") => opts.full_access = Some(true),
        ("kimi", "ask" | "manual" | "default") => opts.permission = Some("manual".to_owned()),
        ("kimi", "plan") => opts.permission = Some("plan".to_owned()),
        ("kimi", "yolo") => opts.permission = Some("yolo".to_owned()),
        ("kimi", "auto" | "full" | "coder") => opts.permission = Some("auto".to_owned()),
        ("acp", "readonly") => opts.permission = Some("readonly".to_owned()),
        ("acp", "allow") => opts.permission = Some("allow".to_owned()),
        _ => {}
    }
}

pub fn current_mode_id(provider: &str, opts: &ProviderOptions) -> &'static str {
    let perm = opts.permission.as_deref().unwrap_or("");
    let sandbox = opts.sandbox.as_deref().unwrap_or("");
    if provider == "kimi" {
        return match perm {
            "plan" => "plan",
            "manual" | "default" | "ask" => "ask",
            "yolo" => "yolo",
            _ => "auto",
        };
    }
    if opts.full_access.unwrap_or(false)
        || perm == "bypassPermissions"
        || sandbox == "danger-full-access"
        || (provider == "antigravity" && perm == "allow-commands")
    {
        return "full";
    }
    match provider {
        "claude" => match perm {
            "dontAsk" => "noask",
            "manual" => "ask",
            "acceptEdits" => "edit",
            "plan" => "plan",
            "auto" => "auto",
            _ => "ask",
        },
        "codex" => match sandbox {
            "read-only" => "plan",
            _ => "auto",
        },
        "antigravity" => match perm {
            "accept-edits" => "edit",
            "plan" => "review",
            "auto" => "auto",
            "default" => "ask",
            _ => "ask",
        },
        "acp" => match perm {
            "allow" => "allow",
            _ => "readonly",
        },
        _ => "auto",
    }
}

pub fn canonical_model(provider: &str, id: &str) -> String {
    if provider == "kimi"
        && let Some(rest) = id.strip_prefix("kimi-")
        && rest.starts_with("k3")
    {
        return format!("kimi-code/{rest}");
    }
    if provider == "claude" {
        return match id {
            "fable" => "claude-fable-5-2",
            "opus" => "claude-opus-5-6",
            "sonnet" => "claude-sonnet-5-6",
            "haiku" => "claude-haiku-5-5",
            "claude-haiku-4-5" => "claude-haiku-4-5-20251001",
            other => other,
        }
        .to_owned();
    }
    id.to_owned()
}

pub fn is_chat_model(id: &str) -> bool {
    let tail = id.rsplit('/').next().unwrap_or(id);
    !tail.eq_ignore_ascii_case("gpt-reserve") && !tail.eq_ignore_ascii_case("codex-auto-review")
}

pub fn normalize_gemini_4_label(id: &str, label: &str) -> String {
    let tail = id.rsplit('/').next().unwrap_or(id);
    let lower_tail = tail.to_ascii_lowercase();
    let is_gemini_4 = lower_tail == "gemini-4"
        || lower_tail.starts_with("gemini-4-")
        || lower_tail.starts_with("gemini-4_");
    if !is_gemini_4 {
        return label.to_owned();
    }
    let trimmed = label.trim();
    if trimmed.len() <= "gemini ".len() {
        return label.to_owned();
    }
    let prefix = trimmed.get(..6).unwrap_or("");
    if !prefix.eq_ignore_ascii_case("gemini") {
        return label.to_owned();
    }
    let after_gemini = trimmed.get(6..).unwrap_or("");
    if !after_gemini.starts_with(char::is_whitespace) {
        return label.to_owned();
    }
    let rest = after_gemini.trim_start();
    if rest.is_empty() {
        return label.to_owned();
    }
    let already_has_4 = rest == "4"
        || rest
            .strip_prefix('4')
            .is_some_and(|tail| tail.starts_with(char::is_whitespace) || tail.starts_with('.'));
    if already_has_4 {
        return trimmed.to_owned();
    }
    format!("Gemini 4 {rest}")
}

pub fn model_display_label(model: &ModelInfo) -> String {
    if model.id.contains(':') && !model.id.starts_with("opencode/") {
        return model.label.clone();
    }
    if model.label != model.id && !model.label.contains('/') {
        return normalize_gemini_4_label(&model.id, &model.label);
    }
    let stripped = model
        .label
        .strip_prefix("opencode/")
        .or_else(|| model.label.strip_prefix("OPENCODE/"))
        .unwrap_or(&model.label);
    let (base, is_free) = match stripped.strip_suffix("-free") {
        Some(rest) => (rest, true),
        None => (stripped, false),
    };
    let mut words: Vec<String> = Vec::new();
    for raw in base.split(['-', '_']) {
        if raw.is_empty() {
            continue;
        }
        let lower = raw.to_ascii_lowercase();
        let formatted = match lower.as_str() {
            "gpt" | "glm" | "vl" => lower.to_ascii_uppercase(),
            "kimi" => "Kimi".to_owned(),
            "k3" => "K3".to_owned(),
            "k3.1" => "K3.1".to_owned(),
            "256k" => "256K".to_owned(),
            "deepseek" => "DeepSeek".to_owned(),
            "nemotron" => "Nemotron".to_owned(),
            "longcat" => "LongCat".to_owned(),
            "mimo" => "MiMo".to_owned(),
            "gemini" | "neon" | "carbon" | "helium" | "hydrogen" | "beam" | "big" | "pickle"
            | "flash" | "preview" | "ultra" | "lightning" | "super" | "space" | "bunny" | "pro"
            | "highspeed" => {
                let mut chars = raw.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
            _ => raw.to_owned(),
        };
        words.push(formatted);
    }
    let joined = normalize_gemini_4_label(&model.id, &words.join(" "));
    if is_free {
        return format!("{joined} · Free");
    }
    joined
}

pub fn effort_label(provider: &str, value: &str) -> &'static str {
    if value == "xhigh" && provider == "claude" {
        return "Extra";
    }
    match value {
        "low" => "Niedrig",
        "medium" => "Mittel",
        "high" => "Hoch",
        "xhigh" => "Sehr hoch",
        "max" => "Maximal",
        "ultra" => "Ultra",
        _ => "Auto",
    }
}

pub fn provider_default_efforts(provider: &str) -> Vec<String> {
    let items: &[&str] = match provider {
        "claude" | "codex" => &["low", "medium", "high", "xhigh", "max"],
        "antigravity" => &["low", "medium", "high"],
        "kimi" => &["low", "high", "max"],
        _ => &[],
    };
    items.iter().map(|s| (*s).to_owned()).collect()
}

pub fn model_efforts(provider: &str, info: Option<&ModelInfo>) -> Vec<String> {
    if let Some(explicit) = info.and_then(|m| m.efforts.as_ref()) {
        return explicit.clone();
    }
    provider_default_efforts(provider)
}

pub fn select_model_options(
    current_provider: &str,
    current_options: &ProviderOptions,
    next_provider: &str,
    model_id: &str,
    info: Option<&ModelInfo>,
    provider_defaults: &HashMap<String, ProviderOptions>,
) -> ProviderOptions {
    let mut base = if next_provider == current_provider {
        current_options.clone()
    } else {
        let mut defaults = provider_defaults
            .get(next_provider)
            .cloned()
            .unwrap_or_else(|| default_options_for_provider(next_provider));
        defaults.chat_mode = current_options.chat_mode.clone();
        defaults.system_prompt = current_options.system_prompt.clone();
        defaults
    };

    if let Some(engine) = info.and_then(|m| m.image_engine.as_ref()) {
        base.chat_mode = Some("image".to_owned());
        base.model = None;
        base.image_gen = Some(engine.clone());
        base.effort = None;
        base.speed = None;
        return base;
    }

    if base.chat_mode.as_deref() == Some("image") {
        base.chat_mode = Some("coding".to_owned());
    }
    base.model = Some(canonical_model(next_provider, model_id));
    base.image_gen = None;

    let supported_efforts = model_efforts(next_provider, info);
    if let Some(ref eff) = base.effort
        && !supported_efforts.iter().any(|e| e == eff)
    {
        base.effort = None;
    }
    if let Some(ref spd) = base.speed {
        let valid_speed = info.is_some_and(|m| m.speed_tiers.iter().any(|t| &t.id == spd));
        if !valid_speed {
            base.speed = None;
        }
    }
    base
}

fn known_claude_models() -> Vec<ModelInfo> {
    const EFFORTS_4_6: &[&str] = &["low", "medium", "high", "max"];
    let entries: &[(&str, &str, bool, Option<&[&str]>)] = &[
        ("claude-opus-5-6", "Claude Opus 5.6", false, None),
        ("claude-fable-5-2", "Claude Fable 5.2", false, None),
        ("claude-sonnet-5-6", "Claude Sonnet 5.6", false, None),
        ("claude-haiku-5-5", "Claude Haiku 5.5", false, None),
        ("claude-opus-5-5", "Claude Opus 5.5", true, None),
        ("claude-sonnet-5-5", "Claude Sonnet 5.5", true, None),
        ("claude-fable-5-1", "Claude Fable 5.1", true, None),
        ("claude-fable-5", "Claude Fable 5", true, None),
        ("claude-opus-5", "Claude Opus 5", true, None),
        ("claude-sonnet-5", "Claude Sonnet 5", true, None),
        ("claude-opus-4-8", "Claude Opus 4.8", true, None),
        ("claude-opus-4-7", "Claude Opus 4.7", true, None),
        (
            "claude-opus-4-6",
            "Claude Opus 4.6",
            true,
            Some(EFFORTS_4_6),
        ),
        (
            "claude-sonnet-4-6",
            "Claude Sonnet 4.6",
            true,
            Some(EFFORTS_4_6),
        ),
        ("claude-opus-4-5", "Claude Opus 4.5", true, None),
        ("claude-sonnet-4-5", "Claude Sonnet 4.5", true, None),
        (
            "claude-haiku-4-5-20251001",
            "Claude Haiku 4.5",
            true,
            Some(&[]),
        ),
    ];
    entries
        .iter()
        .map(|(id, label, legacy, efforts)| ModelInfo {
            id: (*id).to_owned(),
            label: (*label).to_owned(),
            group: None,
            efforts: efforts.map(|list| list.iter().map(|e| (*e).to_owned()).collect()),
            effort_models: HashMap::new(),
            speed_tiers: Vec::new(),
            legacy: Some(*legacy),
            image: Some(false),
            image_engine: None,
        })
        .collect()
}

fn merge_claude_models(detected: &[ModelInfo], fallback: Vec<ModelInfo>) -> Vec<ModelInfo> {
    let mut fallback_order: Vec<String> = Vec::new();
    let mut fallback_by_id: HashMap<String, ModelInfo> = HashMap::new();
    for mut item in fallback {
        let id = canonical_model("claude", &item.id);
        if !is_chat_model(&id) || fallback_by_id.contains_key(&id) {
            continue;
        }
        item.id = id.clone();
        fallback_order.push(id.clone());
        fallback_by_id.insert(id, item);
    }

    let mut detected_order: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, ModelInfo> = HashMap::new();
    for raw in detected {
        if raw.image.unwrap_or(false) {
            continue;
        }
        let id = canonical_model("claude", &raw.id);
        if !is_chat_model(&id) || by_id.contains_key(&id) {
            continue;
        }
        if raw.id != id
            && let Some(known) = fallback_by_id.get(&id)
        {
            detected_order.push(id.clone());
            by_id.insert(id, known.clone());
            continue;
        }
        let known = fallback_by_id.get(&id);
        let mut entry = raw.clone();
        entry.id = id.clone();
        if entry.label.trim().is_empty()
            && let Some(fallback_item) = known
        {
            entry.label = fallback_item.label.clone();
        }
        if entry.efforts.is_none()
            && let Some(fallback_item) = known
        {
            entry.efforts = fallback_item.efforts.clone();
        }
        entry.legacy = Some(raw.legacy.unwrap_or(false));
        detected_order.push(id.clone());
        by_id.insert(id, entry);
    }

    let mut current: Vec<ModelInfo> = Vec::new();
    let mut legacy: Vec<ModelInfo> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for id in detected_order {
        let Some(model) = by_id.remove(&id) else {
            continue;
        };
        if !seen.insert(model.id.clone()) {
            continue;
        }
        if model.legacy.unwrap_or(false) {
            legacy.push(model);
            continue;
        }
        current.push(model);
    }
    for id in fallback_order {
        let Some(model) = fallback_by_id.remove(&id) else {
            continue;
        };
        if !seen.insert(model.id.clone()) {
            continue;
        }
        if model.legacy.unwrap_or(false) {
            legacy.push(model);
            continue;
        }
        current.push(model);
    }
    current.extend(legacy);
    current
}

fn is_claude_sonnet_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower == "sonnet"
        || lower.starts_with("sonnet-")
        || lower.contains("-sonnet-")
        || lower.ends_with("-sonnet")
}

fn preferred_claude_model(statuses: &HashMap<String, ProviderStatus>) -> String {
    let detected = statuses
        .get("claude")
        .map_or(&[][..], |st| st.models.as_slice());
    let mut first_active: Option<String> = None;
    for model in detected {
        if model.image.unwrap_or(false) || model.legacy.unwrap_or(false) {
            continue;
        }
        let id = canonical_model("claude", &model.id);
        if is_claude_sonnet_id(&id) {
            return id;
        }
        if first_active.is_none() {
            first_active = Some(id);
        }
    }
    first_active.unwrap_or_else(|| "claude-sonnet-5-6".to_owned())
}

fn known_kimi_models() -> Vec<ModelInfo> {
    let entries: &[(&str, &str, bool, &[&str])] = &[
        (
            "kimi-code/k3.1-pro",
            "Kimi K3.1 Pro",
            false,
            &["low", "high", "max"],
        ),
        (
            "kimi-code/k3.1-pro-highspeed",
            "Kimi K3.1 Pro Highspeed",
            false,
            &["low", "high", "max"],
        ),
        (
            "kimi-code/kimi-for-coding",
            "Kimi K2.8 Preview",
            false,
            &["low", "high", "max"],
        ),
        (
            "kimi-code/kimi-for-coding-highspeed",
            "Kimi K2.7 Code Highspeed",
            false,
            &[],
        ),
        ("kimi-code/k3", "Kimi K3", true, &["low", "high", "max"]),
        (
            "kimi-code/k3-256k",
            "Kimi K3 256K",
            true,
            &["low", "high", "max"],
        ),
    ];
    entries
        .iter()
        .map(|(id, label, legacy, efforts)| ModelInfo {
            id: (*id).to_owned(),
            label: (*label).to_owned(),
            group: None,
            efforts: Some(efforts.iter().map(|e| (*e).to_owned()).collect()),
            effort_models: HashMap::new(),
            speed_tiers: Vec::new(),
            legacy: Some(*legacy),
            image: Some(false),
            image_engine: None,
        })
        .collect()
}

pub fn fallback_models(provider: &str) -> Vec<ModelInfo> {
    match provider {
        "claude" => known_claude_models(),
        "kimi" => known_kimi_models(),
        "codex" => vec![
            ModelInfo {
                id: "gpt-5.4".to_owned(),
                label: "GPT-5.4".to_owned(),
                legacy: Some(false),
                image: Some(false),
                ..Default::default()
            },
            ModelInfo {
                id: "gpt-5.3-codex".to_owned(),
                label: "GPT-5.3 Codex".to_owned(),
                legacy: Some(false),
                image: Some(false),
                ..Default::default()
            },
        ],
        "antigravity" => vec![
            ModelInfo {
                id: "gemini-3-pro".to_owned(),
                label: "Gemini 3 Pro".to_owned(),
                legacy: Some(false),
                image: Some(false),
                ..Default::default()
            },
            ModelInfo {
                id: "gemini-3-flash".to_owned(),
                label: "Gemini 3 Flash".to_owned(),
                legacy: Some(false),
                image: Some(false),
                ..Default::default()
            },
        ],
        _ => Vec::new(),
    }
}

pub fn all_models_for_provider(
    provider: &str,
    statuses: &HashMap<String, ProviderStatus>,
    custom_models: Option<&[String]>,
) -> Vec<ModelInfo> {
    all_models_for_provider_with_images(provider, statuses, custom_models, false)
}

fn collect_regular_models(provider: &str, detected: &[ModelInfo]) -> Vec<ModelInfo> {
    if provider == "claude" {
        return merge_claude_models(detected, known_claude_models());
    }
    // Matches shared/catalog.ts `modelChoices`:
    // Kimi uses known list only if CLI returned none.
    let known = match provider {
        "kimi" if detected.is_empty() => known_kimi_models(),
        _ if detected.is_empty() => fallback_models(provider),
        _ => Vec::new(),
    };
    let mut ordered_ids: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, ModelInfo> = HashMap::new();
    for mut item in known {
        let id = canonical_model(provider, &item.id);
        if !is_chat_model(&id) {
            continue;
        }
        item.id = id.clone();
        if !by_id.contains_key(&id) {
            ordered_ids.push(id.clone());
        }
        by_id.insert(id, item);
    }
    for raw in detected {
        if raw.image.unwrap_or(false) {
            continue;
        }
        let id = canonical_model(provider, &raw.id);
        if !is_chat_model(&id) {
            continue;
        }
        if let Some(existing) = by_id.get_mut(&id) {
            if existing.speed_tiers.is_empty() && !raw.speed_tiers.is_empty() {
                existing.speed_tiers = raw.speed_tiers.clone();
            }
            if existing.efforts.is_none() && raw.efforts.is_some() {
                existing.efforts = raw.efforts.clone();
            }
            if existing.effort_models.is_empty() && !raw.effort_models.is_empty() {
                existing.effort_models = raw.effort_models.clone();
            }
            continue;
        }
        let mut entry = raw.clone();
        entry.id = id.clone();
        ordered_ids.push(id.clone());
        by_id.insert(id, entry);
    }
    ordered_ids
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect()
}

pub fn all_models_for_provider_with_images(
    provider: &str,
    statuses: &HashMap<String, ProviderStatus>,
    custom_models: Option<&[String]>,
    include_images: bool,
) -> Vec<ModelInfo> {
    let detected = statuses
        .get(provider)
        .map_or(&[][..], |st| st.models.as_slice());

    let mut ordered_ids: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, ModelInfo> = HashMap::new();

    for model in collect_regular_models(provider, detected) {
        if !by_id.contains_key(&model.id) {
            ordered_ids.push(model.id.clone());
        }
        by_id.insert(model.id.clone(), model);
    }

    if let Some(custom_list) = custom_models {
        for raw_id in custom_list {
            let trimmed = raw_id.trim();
            if trimmed.is_empty() {
                continue;
            }
            let id = canonical_model(provider, trimmed);
            if !is_chat_model(&id) || by_id.contains_key(&id) {
                continue;
            }
            ordered_ids.push(id.clone());
            by_id.insert(
                id.clone(),
                ModelInfo {
                    id: id.clone(),
                    label: id,
                    group: Some("Custom".to_owned()),
                    legacy: Some(false),
                    image: Some(false),
                    ..Default::default()
                },
            );
        }
    }

    if include_images {
        for eng in image_engines(statuses)
            .into_iter()
            .filter(|e| e.provider == provider)
        {
            let id = format!("image:{}", eng.id);
            if !by_id.contains_key(&id) {
                ordered_ids.push(id.clone());
                let label = if eng.hint.is_empty() {
                    format!("{} · {}", eng.label, eng.via)
                } else {
                    format!("{} · {} ({})", eng.label, eng.via, eng.hint)
                };
                by_id.insert(
                    id.clone(),
                    ModelInfo {
                        id,
                        label,
                        group: Some("__images__".to_owned()),
                        efforts: Some(Vec::new()),
                        effort_models: HashMap::new(),
                        speed_tiers: Vec::new(),
                        legacy: Some(false),
                        image: Some(true),
                        image_engine: Some(eng.id),
                    },
                );
            }
        }
    }

    ordered_ids
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect()
}

pub fn is_model_hidden(
    provider: &str,
    model_id: &str,
    hidden: &HashMap<String, Vec<String>>,
) -> bool {
    let Some(list) = hidden.get(provider) else {
        return false;
    };
    let canonical = canonical_model(provider, model_id);
    list.iter()
        .any(|entry| entry == &canonical || entry == model_id)
}

pub fn default_visible_model(
    provider: &str,
    statuses: &HashMap<String, ProviderStatus>,
    custom_models: Option<&[String]>,
    hidden: &HashMap<String, Vec<String>>,
    show_older: bool,
) -> Option<String> {
    let preferred = match provider {
        "claude" => Some(preferred_claude_model(statuses)),
        "kimi" => statuses
            .get("kimi")
            .and_then(|st| st.models.first().map(|m| canonical_model("kimi", &m.id)))
            .or_else(|| Some("kimi-code/k3.1-pro".to_owned())),
        _ => statuses
            .get(provider)
            .and_then(|st| st.models.first().map(|m| canonical_model(provider, &m.id))),
    };
    if let Some(ref pref) = preferred
        && !is_model_hidden(provider, pref, hidden)
    {
        return Some(pref.clone());
    }
    let choices = all_models_for_provider(provider, statuses, custom_models);
    let visible: Vec<&ModelInfo> = choices
        .iter()
        .filter(|m| !is_model_hidden(provider, &m.id, hidden))
        .collect();
    visible
        .iter()
        .find(|m| show_older || !m.legacy.unwrap_or(false))
        .or_else(|| visible.first())
        .map(|m| m.id.clone())
        .or(preferred)
}

pub fn provider_features(provider: &str) -> &'static [&'static str] {
    match provider {
        "claude" => &[
            "Live-Nachrichten während des Laufs",
            "Sitzungen fortsetzen & forken",
            "Ultracode & Multi-Agenten",
            "MCP-Server & Plugins",
            "Plan-, Edit- & Auto-Berechtigungen",
            "Budget-Limit & Git-Worktrees",
        ],
        "codex" => &[
            "Nativer Git-Review (/review)",
            "Sandbox & Genehmigungs-Richtlinien",
            "GPT Image Bildgenerierung",
            "Priority-Speed & Effort-Stufen",
            "JSON-Schema & Profile",
            "Sitzungen fortsetzen",
        ],
        "antigravity" => &[
            "Swarm & Subagenten-Orchestrierung",
            "Nano Banana Bildgenerierung",
            "Plan-, Ask-, Auto- & Turbo-Modi",
            "Sandbox-Terminal & Projekte",
            "MCP-Server & Agenten",
            "Sitzungen fortsetzen",
        ],
        "kimi" => &[
            "Manuell-, Plan-, YOLO- & Auto-Modi",
            "Denktiefe (Low / High / Max)",
            "Sitzungen fortsetzen",
            "Diagnose & Anbieter-Liste",
        ],
        "opencode" => &[
            "Viele freie & gehostete Modelle",
            "Sitzungen fortsetzen",
            "Flexible CLI-Optionen",
        ],
        "acp" => &[
            "Agent Client Protocol (JSON-RPC)",
            "12 Vorlagen & eigene Agenten",
            "Readonly- & Freigegeben-Modus",
        ],
        _ => &[],
    }
}

pub fn cli_commands(provider: &str) -> &'static [CliCommandMeta] {
    match provider {
        "claude" => &[
            CliCommandMeta {
                id: "mcp",
                label: "MCP-Server",
                hint: "Konfigurierte MCP-Server anzeigen",
                icon: "plug",
                args: &["mcp", "list"],
            },
            CliCommandMeta {
                id: "plugins",
                label: "Plugins",
                hint: "Installierte Claude-Plugins auflisten",
                icon: "package",
                args: &["plugin", "list"],
            },
            CliCommandMeta {
                id: "agents",
                label: "Agenten",
                hint: "Verfügbare Subagenten anzeigen",
                icon: "bot",
                args: &["agents"],
            },
            CliCommandMeta {
                id: "auth",
                label: "Anmeldung",
                hint: "Anmeldestatus prüfen",
                icon: "key-round",
                args: &["auth", "status"],
            },
            CliCommandMeta {
                id: "doctor",
                label: "Diagnose",
                hint: "Umgebung und Installation prüfen",
                icon: "wrench",
                args: &["doctor"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
                hint: "CLI-Version ausgeben",
                icon: "info",
                args: &["--version"],
            },
        ],
        "codex" => &[
            CliCommandMeta {
                id: "mcp",
                label: "MCP-Server",
                hint: "Konfigurierte MCP-Server anzeigen",
                icon: "plug",
                args: &["mcp", "list"],
            },
            CliCommandMeta {
                id: "login",
                label: "Anmeldung",
                hint: "ChatGPT-/API-Anmeldestatus prüfen",
                icon: "key-round",
                args: &["login", "status"],
            },
            CliCommandMeta {
                id: "doctor",
                label: "Diagnose",
                hint: "Codex-Umgebung prüfen",
                icon: "wrench",
                args: &["doctor"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
                hint: "CLI-Version ausgeben",
                icon: "info",
                args: &["--version"],
            },
        ],
        "antigravity" => &[
            CliCommandMeta {
                id: "models",
                label: "Modelle",
                hint: "Verfügbare Modelle abfragen",
                icon: "cpu",
                args: &["models"],
            },
            CliCommandMeta {
                id: "agents",
                label: "Agenten",
                hint: "Konfigurierte Agenten anzeigen",
                icon: "bot",
                args: &["agents"],
            },
            CliCommandMeta {
                id: "mcp",
                label: "MCP-Server",
                hint: "Konfigurierte MCP-Server anzeigen",
                icon: "plug",
                args: &["mcp", "list"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
                hint: "CLI-Version ausgeben",
                icon: "info",
                args: &["--version"],
            },
        ],
        "kimi" => &[
            CliCommandMeta {
                id: "models",
                label: "Modelle",
                hint: "Konfigurierte Anbieter und Modelle",
                icon: "cpu",
                args: &["provider", "list"],
            },
            CliCommandMeta {
                id: "sessions",
                label: "Sitzungen",
                hint: "Gespeicherte Kimi-Sitzungen",
                icon: "history",
                args: &["session", "list"],
            },
            CliCommandMeta {
                id: "doctor",
                label: "Diagnose",
                hint: "Kimi-CLI-Umgebung prüfen",
                icon: "wrench",
                args: &["doctor"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
                hint: "CLI-Version ausgeben",
                icon: "info",
                args: &["--version"],
            },
        ],
        "opencode" => &[
            CliCommandMeta {
                id: "models",
                label: "Modelle",
                hint: "Verfügbare Modelle abfragen",
                icon: "cpu",
                args: &["models"],
            },
            CliCommandMeta {
                id: "auth",
                label: "Anmeldung",
                hint: "Angemeldete Anbieter auflisten",
                icon: "key-round",
                args: &["auth", "list"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
                hint: "CLI-Version ausgeben",
                icon: "info",
                args: &["--version"],
            },
        ],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_and_filters_disabled_providers() {
        let order = vec!["kimi".to_owned(), "claude".to_owned()];
        let disabled = vec!["codex".to_owned()];
        let enabled = enabled_providers(&order, &disabled);
        assert_eq!(enabled[0], "kimi");
        assert_eq!(enabled[1], "claude");
        assert!(!enabled.contains(&"codex"));
    }

    #[test]
    fn kimi_modes_apply_and_roundtrip() {
        let mut opts = ProviderOptions::default();
        for mode in ["ask", "plan", "yolo", "auto"] {
            apply_mode_patch("kimi", mode, &mut opts);
            assert_eq!(current_mode_id("kimi", &opts), mode);
        }
        // Legacy sessions saved with coder + full_access map to Auto (Never Ask).
        let legacy = ProviderOptions {
            permission: Some("coder".to_owned()),
            full_access: Some(true),
            ..Default::default()
        };
        assert_eq!(current_mode_id("kimi", &legacy), "auto");
        assert_eq!(mode_label("kimi", "yolo"), "YOLO");
        assert_eq!(mode_icon("yolo"), "zap");
    }

    #[test]
    fn switching_provider_resets_foreign_options_and_unsupported_effort() {
        let claude_opts = ProviderOptions {
            model: Some("claude-opus-5-5".to_owned()),
            permission: Some("acceptEdits".to_owned()),
            effort: Some("max".to_owned()),
            ultracode: Some(true),
            chat_mode: Some("coding".to_owned()),
            ..Default::default()
        };
        let agy_model = ModelInfo {
            id: "gemini-3-pro".to_owned(),
            label: "Gemini 3 Pro".to_owned(),
            efforts: Some(vec![
                "low".to_owned(),
                "medium".to_owned(),
                "high".to_owned(),
            ]),
            ..Default::default()
        };
        let next = select_model_options(
            "claude",
            &claude_opts,
            "antigravity",
            "gemini-3-pro",
            Some(&agy_model),
            &HashMap::new(),
        );
        assert_eq!(next.model.as_deref(), Some("gemini-3-pro"));
        assert_eq!(next.ultracode, None);
        assert_eq!(next.effort, None);
        assert_eq!(next.permission.as_deref(), Some("allow-commands"));
        assert_eq!(next.chat_mode.as_deref(), Some("coding"));
    }

    #[test]
    fn explicit_empty_efforts_stay_empty() {
        let haiku_legacy = ModelInfo {
            id: "claude-haiku-4-5-20251001".to_owned(),
            label: "Claude Haiku 4.5".to_owned(),
            efforts: Some(Vec::new()),
            ..Default::default()
        };
        assert!(model_efforts("claude", Some(&haiku_legacy)).is_empty());
        assert!(!model_efforts("claude", None).is_empty());
    }

    #[test]
    fn displays_gemini_4_models_with_version_prefix() {
        let neon = ModelInfo {
            id: "gemini-4-neon".to_owned(),
            label: "Gemini Neon".to_owned(),
            ..Default::default()
        };
        assert_eq!(model_display_label(&neon), "Gemini 4 Neon");

        let carbon = ModelInfo {
            id: "gemini-4-carbon".to_owned(),
            label: "Gemini Carbon".to_owned(),
            ..Default::default()
        };
        assert_eq!(model_display_label(&carbon), "Gemini 4 Carbon");

        let already = ModelInfo {
            id: "gemini-4-hydrogen".to_owned(),
            label: "Gemini 4 Hydrogen".to_owned(),
            ..Default::default()
        };
        assert_eq!(model_display_label(&already), "Gemini 4 Hydrogen");

        let raw = ModelInfo {
            id: "gemini-4-neon".to_owned(),
            label: "gemini-4-neon".to_owned(),
            ..Default::default()
        };
        assert_eq!(model_display_label(&raw), "Gemini 4 Neon");

        let helium = ModelInfo {
            id: "gemini-helium".to_owned(),
            label: "Gemini Helium".to_owned(),
            ..Default::default()
        };
        assert_eq!(model_display_label(&helium), "Gemini Helium");
    }

    #[test]
    fn merges_dynamic_claude_models_before_fallbacks_and_preserves_older() {
        let empty = HashMap::new();
        let fallback_only = all_models_for_provider("claude", &empty, None);
        let fallback_active: Vec<&str> = fallback_only
            .iter()
            .filter(|m| !m.legacy.unwrap_or(false))
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(
            fallback_active,
            vec![
                "claude-opus-5-6",
                "claude-fable-5-2",
                "claude-sonnet-5-6",
                "claude-haiku-5-5",
            ]
        );
        assert_eq!(
            default_visible_model("claude", &empty, None, &HashMap::new(), false).as_deref(),
            Some("claude-sonnet-5-6")
        );

        let mut statuses = HashMap::new();
        statuses.insert(
            "claude".to_owned(),
            ProviderStatus {
                installed: true,
                models: vec![
                    ModelInfo {
                        id: "claude-opus-5-7".to_owned(),
                        label: "Claude Opus 5.7".to_owned(),
                        legacy: Some(false),
                        ..Default::default()
                    },
                    ModelInfo {
                        id: "claude-sonnet-5-7".to_owned(),
                        label: "Claude Sonnet 5.7".to_owned(),
                        legacy: Some(false),
                        ..Default::default()
                    },
                    ModelInfo {
                        id: "claude-opus-5-6".to_owned(),
                        label: "Claude Opus 5.6".to_owned(),
                        legacy: Some(true),
                        ..Default::default()
                    },
                    ModelInfo {
                        id: "sonnet".to_owned(),
                        label: "Old alias".to_owned(),
                        legacy: Some(false),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        );
        let merged = all_models_for_provider("claude", &statuses, None);
        assert_eq!(merged[0].id, "claude-opus-5-7");
        assert_eq!(merged[1].id, "claude-sonnet-5-7");
        assert_eq!(
            merged
                .iter()
                .find(|m| m.id == "claude-opus-5-6")
                .and_then(|m| m.legacy),
            Some(true)
        );
        assert_eq!(
            merged
                .iter()
                .find(|m| m.id == "claude-sonnet-5-6")
                .map(|m| m.label.as_str()),
            Some("Claude Sonnet 5.6")
        );
        assert!(merged.iter().any(|m| m.id == "claude-opus-4-5"));
        assert!(merged.iter().any(|m| m.id == "claude-haiku-4-5-20251001"));
        assert_eq!(
            default_visible_model("claude", &statuses, None, &HashMap::new(), false).as_deref(),
            Some("claude-sonnet-5-7")
        );
    }
}
