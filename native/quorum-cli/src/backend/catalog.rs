use crate::backend::models::{ModelInfo, ProviderOptions, ProviderStatus};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct ProviderMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub color: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct ModeChoice {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct CliDiagnostic {
    pub label: &'static str,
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
        color: 0xd97757,
    },
    ProviderMeta {
        id: "codex",
        name: "GPT Codex",
        color: 0x10a37f,
    },
    ProviderMeta {
        id: "antigravity",
        name: "Antigravity",
        color: 0x4c8bf5,
    },
    ProviderMeta {
        id: "kimi",
        name: "Kimi Code",
        color: 0x38bdf8,
    },
    ProviderMeta {
        id: "opencode",
        name: "OpenCode",
        color: 0xe6c34a,
    },
    ProviderMeta {
        id: "acp",
        name: "ACP-Agenten",
        color: 0x34d399,
    },
    ProviderMeta {
        id: "ollama",
        name: "Ollama",
        color: 0xd6d3cd,
    },
    ProviderMeta {
        id: "local",
        name: "llama.cpp",
        color: 0x8fb7a8,
    },
    ProviderMeta {
        id: "api",
        name: "API",
        color: 0xa78bfa,
    },
];

pub fn is_valid_provider(id: &str) -> bool {
    PROVIDER_ORDER.contains(&id)
}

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
    for wanted in custom_order {
        if let Some(&pid) = PROVIDER_ORDER.iter().find(|&&p| p == wanted)
            && !out.contains(&pid)
        {
            out.push(pid);
        }
    }
    for pid in PROVIDER_ORDER {
        if !out.contains(&pid) {
            out.push(pid);
        }
    }
    out
}

pub fn is_text_only(provider: &str) -> bool {
    matches!(provider, "ollama" | "local" | "api")
}

pub fn efforts_for(provider: &str) -> &'static [&'static str] {
    match provider {
        "claude" | "codex" | "antigravity" => &["low", "medium", "high", "xhigh", "max"],
        "kimi" => &["low", "high", "max"],
        _ => &[],
    }
}

pub fn modes_for(provider: &str) -> &'static [ModeChoice] {
    const KIMI_MODES: [ModeChoice; 4] = [
        ModeChoice {
            id: "ask",
            label: "Manuell / Ask",
            hint: "Nur Lesen automatisch, Änderungen fragen nach",
        },
        ModeChoice {
            id: "plan",
            label: "Plan",
            hint: "Nur lesen und planen, nichts ändern",
        },
        ModeChoice {
            id: "yolo",
            label: "YOLO",
            hint: "Routine-Edits & Befehle auto, Risiken geschützt",
        },
        ModeChoice {
            id: "auto",
            label: "Auto",
            hint: "Never Ask: alles läuft vollautomatisch",
        },
    ];
    const CODING_MODES: [ModeChoice; 5] = [
        ModeChoice {
            id: "ask",
            label: "Fragen",
            hint: "Fragt vor Änderungen nach",
        },
        ModeChoice {
            id: "edit",
            label: "Bearbeiten",
            hint: "Bearbeitet Dateien direkt",
        },
        ModeChoice {
            id: "plan",
            label: "Plan",
            hint: "Nur lesend, plant zuerst",
        },
        ModeChoice {
            id: "auto",
            label: "Auto",
            hint: "Eigenständige Bearbeitung",
        },
        ModeChoice {
            id: "full",
            label: "Vollzugriff",
            hint: "Ohne Rückfragen ausführen",
        },
    ];
    const TEXT_MODES: [ModeChoice; 1] = [ModeChoice {
        id: "ask",
        label: "Text",
        hint: "Reiner Text-Chat ohne Tools",
    }];
    if is_text_only(provider) {
        return &TEXT_MODES;
    }
    if provider == "kimi" {
        return &KIMI_MODES;
    }
    &CODING_MODES
}

pub fn apply_mode_patch(provider: &str, mode_id: &str, opts: &mut ProviderOptions) {
    if provider == "kimi" {
        opts.sandbox = None;
        opts.approval_policy = None;
        opts.extra.remove("fullAccess");
        opts.permission = Some(
            match mode_id {
                "ask" | "manual" | "default" => "manual",
                "plan" => "plan",
                "yolo" => "yolo",
                _ => "auto",
            }
            .to_owned(),
        );
        return;
    }
    if provider == "codex" {
        match mode_id {
            "plan" => {
                opts.sandbox = Some("read-only".to_owned());
                opts.approval_policy = Some("on-request".to_owned());
            }
            "full" => {
                opts.sandbox = Some("danger-full-access".to_owned());
                opts.approval_policy = Some("never".to_owned());
            }
            "auto" => {
                opts.sandbox = Some("workspace-write".to_owned());
                opts.approval_policy = Some("on-failure".to_owned());
            }
            _ => {
                opts.sandbox = Some("workspace-write".to_owned());
                opts.approval_policy = Some("on-request".to_owned());
            }
        }
        opts.permission = Some(mode_id.to_owned());
        return;
    }
    opts.permission = Some(mode_id.to_owned());
}

pub fn active_mode_id(provider: &str, opts: &ProviderOptions) -> &'static str {
    if provider == "kimi" {
        return match opts.permission.as_deref().unwrap_or("") {
            "plan" => "plan",
            "manual" | "default" | "ask" => "ask",
            "yolo" => "yolo",
            _ => "auto",
        };
    }
    if let Some(p) = opts.permission.as_deref() {
        for choice in modes_for(provider) {
            if choice.id == p {
                return choice.id;
            }
        }
    }
    if provider == "codex" && opts.sandbox.as_deref() == Some("read-only") {
        return "plan";
    }
    "ask"
}

pub fn fallback_models(provider: &str) -> Vec<ModelInfo> {
    if provider == "claude" {
        const CLAUDE_FALLBACKS: &[(&str, &str, bool)] = &[
            ("claude-opus-5-6", "Claude Opus 5.6", false),
            ("claude-fable-5-2", "Claude Fable 5.2", false),
            ("claude-sonnet-5-6", "Claude Sonnet 5.6", false),
            ("claude-haiku-5-5", "Claude Haiku 5.5", false),
            ("claude-opus-5-5", "Claude Opus 5.5", true),
            ("claude-sonnet-5-5", "Claude Sonnet 5.5", true),
            ("claude-fable-5-1", "Claude Fable 5.1", true),
            ("claude-fable-5", "Claude Fable 5", true),
            ("claude-opus-5", "Claude Opus 5", true),
            ("claude-sonnet-5", "Claude Sonnet 5", true),
            ("claude-opus-4-8", "Claude Opus 4.8", true),
            ("claude-opus-4-7", "Claude Opus 4.7", true),
            ("claude-opus-4-6", "Claude Opus 4.6", true),
            ("claude-sonnet-4-6", "Claude Sonnet 4.6", true),
            ("claude-opus-4-5", "Claude Opus 4.5", true),
            ("claude-sonnet-4-5", "Claude Sonnet 4.5", true),
            ("claude-haiku-4-5-20251001", "Claude Haiku 4.5", true),
        ];
        return CLAUDE_FALLBACKS
            .iter()
            .map(|(id, label, legacy)| ModelInfo {
                id: (*id).to_owned(),
                label: (*label).to_owned(),
                hint: None,
                efforts: None,
                legacy: Some(*legacy),
            })
            .collect();
    }
    let pairs: &[(&str, &str)] = match provider {
        "codex" => &[
            ("gpt-5.4", "GPT-5.4"),
            ("gpt-5.3-codex", "GPT-5.3 Codex"),
            ("o3", "o3"),
        ],
        "antigravity" => &[
            ("gemini-3-pro", "Gemini 3 Pro"),
            ("gemini-2.5-pro", "Gemini 2.5 Pro"),
            ("claude-sonnet-5-6", "Claude Sonnet 5.6 (AGY)"),
        ],
        "kimi" => &[
            ("kimi-k3.1-pro", "Kimi K3.1 Pro"),
            ("kimi-k2-thinking", "Kimi K2 Thinking"),
        ],
        "opencode" => &[("default", "OpenCode Standard")],
        "acp" => &[("kimi", "Kimi ACP"), ("claude", "Claude ACP")],
        _ => &[],
    };
    pairs
        .iter()
        .map(|(id, label)| ModelInfo {
            id: (*id).to_owned(),
            label: (*label).to_owned(),
            hint: None,
            efforts: None,
            legacy: Some(false),
        })
        .collect()
}

fn normalize_gemini_4_label(id: &str, label: &str) -> String {
    let tail = id.rsplit('/').next().unwrap_or(id);
    let lower_tail = tail.to_ascii_lowercase();
    let is_gemini_4 = lower_tail == "gemini-4"
        || lower_tail.starts_with("gemini-4-")
        || lower_tail.starts_with("gemini-4_");
    if !is_gemini_4 {
        return label.to_owned();
    }
    let trimmed = label.trim();
    let prefix = trimmed.get(..6).unwrap_or("");
    if !prefix.eq_ignore_ascii_case("gemini") {
        return label.to_owned();
    }
    let after = trimmed.get(6..).unwrap_or("");
    if !after.starts_with(char::is_whitespace) {
        return label.to_owned();
    }
    let rest = after.trim_start();
    if rest.is_empty() {
        return label.to_owned();
    }
    let already_has_4 = rest == "4"
        || rest
            .strip_prefix('4')
            .is_some_and(|t| t.starts_with(char::is_whitespace) || t.starts_with('.'));
    if already_has_4 {
        return trimmed.to_owned();
    }
    format!("Gemini 4 {rest}")
}

pub fn models_for_provider(
    provider: &str,
    statuses: &HashMap<String, ProviderStatus>,
    custom: Option<&[String]>,
) -> Vec<ModelInfo> {
    let mut out = Vec::new();
    if let Some(st) = statuses.get(provider)
        && !st.models.is_empty()
    {
        out.extend(st.models.iter().cloned().map(|mut m| {
            m.label = normalize_gemini_4_label(&m.id, &m.label);
            m
        }));
    }
    if provider == "claude" {
        let mut current = Vec::new();
        let mut legacy = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for model in out.into_iter().chain(fallback_models("claude")) {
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
        out = current;
    }
    if out.is_empty() {
        out.extend(fallback_models(provider));
    }
    if let Some(extra) = custom {
        for raw_id in extra {
            let trimmed = raw_id.trim();
            if trimmed.is_empty() || out.iter().any(|m| m.id == trimmed) {
                continue;
            }
            out.push(ModelInfo {
                id: trimmed.to_owned(),
                label: trimmed.to_owned(),
                ..Default::default()
            });
        }
    }
    out
}

pub fn cli_diagnostics(provider: &str) -> &'static [CliDiagnostic] {
    const COMMON: [CliDiagnostic; 2] = [
        CliDiagnostic {
            label: "Version",
            args: &["--version"],
        },
        CliDiagnostic {
            label: "Hilfe",
            args: &["--help"],
        },
    ];
    const CLAUDE: [CliDiagnostic; 4] = [
        CliDiagnostic {
            label: "Version",
            args: &["--version"],
        },
        CliDiagnostic {
            label: "Auth-Status",
            args: &["auth", "status"],
        },
        CliDiagnostic {
            label: "MCP-Server",
            args: &["mcp", "list"],
        },
        CliDiagnostic {
            label: "Agenten",
            args: &["agents"],
        },
    ];
    const CODEX: [CliDiagnostic; 3] = [
        CliDiagnostic {
            label: "Version",
            args: &["--version"],
        },
        CliDiagnostic {
            label: "Login-Status",
            args: &["login", "status"],
        },
        CliDiagnostic {
            label: "MCP-Server",
            args: &["mcp", "list"],
        },
    ];
    match provider {
        "claude" => &CLAUDE,
        "codex" => &CODEX,
        _ => &COMMON,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kimi_modes_include_ask_plan_yolo_and_auto() {
        let ids: Vec<&str> = modes_for("kimi").iter().map(|m| m.id).collect();
        assert_eq!(ids, vec!["ask", "plan", "yolo", "auto"]);

        let mut opts = ProviderOptions::default();
        for mode in ids {
            apply_mode_patch("kimi", mode, &mut opts);
            assert_eq!(active_mode_id("kimi", &opts), mode);
        }
        assert_eq!(opts.permission.as_deref(), Some("auto"));

        apply_mode_patch("kimi", "yolo", &mut opts);
        assert_eq!(opts.permission.as_deref(), Some("yolo"));
        assert_eq!(active_mode_id("kimi", &opts), "yolo");
    }

    #[test]
    fn claude_models_merge_dynamic_entries_with_fallbacks() {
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
                        id: "claude-opus-5-6".to_owned(),
                        label: "Claude Opus 5.6".to_owned(),
                        legacy: Some(true),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        );
        let merged = models_for_provider("claude", &statuses, None);
        assert_eq!(merged[0].id, "claude-opus-5-7");
        assert!(merged.iter().any(|m| m.id == "claude-sonnet-5-6"));
        assert!(merged.iter().any(|m| m.id == "claude-opus-5-5"));
        let opus_56 = merged.iter().find(|m| m.id == "claude-opus-5-6").unwrap();
        assert_eq!(opus_56.legacy, Some(true));
    }
}
