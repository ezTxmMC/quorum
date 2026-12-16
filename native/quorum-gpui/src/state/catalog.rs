use crate::state::models::{ModelInfo, ProviderOptions, ProviderStatus};
use std::collections::HashMap;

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
    pub label: &'static str,
    pub hint: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct CliCommandMeta {
    pub id: &'static str,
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
        vendor: "OpenAI-kompatible API",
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

pub fn modes_for_provider(provider: &str) -> &'static [ModeChoice] {
    match provider {
        "claude" => &[
            ModeChoice {
                id: "ask",
                label: "Fragen",
                hint: "Manuelle Freigabe",
            },
            ModeChoice {
                id: "edit",
                label: "Edits",
                hint: "Dateiänderungen ohne Rückfrage",
            },
            ModeChoice {
                id: "plan",
                label: "Plan",
                hint: "Nur lesen & planen",
            },
            ModeChoice {
                id: "auto",
                label: "Auto",
                hint: "Automatische Entscheidung",
            },
            ModeChoice {
                id: "full",
                label: "Vollzugriff",
                hint: "Alle Aktionen ohne Prüfung",
            },
        ],
        "codex" => &[
            ModeChoice {
                id: "auto",
                label: "Auto",
                hint: "Workspace schreiben",
            },
            ModeChoice {
                id: "full",
                label: "Vollzugriff",
                hint: "Keine Sandbox",
            },
        ],
        "antigravity" => &[
            ModeChoice {
                id: "review",
                label: "Plan",
                hint: "Plant zuerst",
            },
            ModeChoice {
                id: "ask",
                label: "Fragen",
                hint: "Standard",
            },
            ModeChoice {
                id: "auto",
                label: "Auto",
                hint: "Automatisch",
            },
            ModeChoice {
                id: "full",
                label: "Vollzugriff",
                hint: "Alle Befehle erlauben",
            },
        ],
        "kimi" => &[
            ModeChoice {
                id: "plan",
                label: "Plan",
                hint: "Schreibgeschützter Plan-Agent (--agent plan)",
            },
            ModeChoice {
                id: "auto",
                label: "Auto",
                hint: "Prompt-Modus (Standard)",
            },
            ModeChoice {
                id: "full",
                label: "Coder",
                hint: "Coder-Agent (--agent coder)",
            },
        ],
        _ => &[],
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
        ("claude", "full") => opts.full_access = Some(true),
        ("codex", "auto") => {
            opts.sandbox = Some("workspace-write".to_owned());
            opts.approval_policy = Some("on-request".to_owned());
        }
        ("codex", "full") => opts.full_access = Some(true),
        ("antigravity", "review") => opts.permission = Some("plan".to_owned()),
        ("antigravity", "ask") => opts.permission = Some("default".to_owned()),
        ("antigravity", "auto") => opts.permission = Some("auto".to_owned()),
        ("antigravity", "full") => opts.full_access = Some(true),
        ("kimi", "plan") => opts.permission = Some("plan".to_owned()),
        ("kimi", "auto") => opts.permission = Some("auto".to_owned()),
        ("kimi", "full") => {
            opts.permission = Some("coder".to_owned());
            opts.full_access = Some(true);
        }
        _ => {}
    }
}

pub fn current_mode_id(provider: &str, opts: &ProviderOptions) -> &'static str {
    if opts.full_access.unwrap_or(false) {
        return "full";
    }
    let perm = opts.permission.as_deref().unwrap_or("");
    match provider {
        "claude" => match perm {
            "manual" => "ask",
            "plan" => "plan",
            "auto" => "auto",
            _ => "edit",
        },
        "codex" => "auto",
        "antigravity" => match perm {
            "plan" => "review",
            "auto" => "auto",
            "default" => "ask",
            _ => "full",
        },
        "kimi" => match perm {
            "plan" => "plan",
            "coder" => "full",
            _ => "auto",
        },
        _ => "auto",
    }
}

pub fn fallback_models(provider: &str) -> Vec<ModelInfo> {
    let entries: &[(&str, &str, &[&str])] = match provider {
        "claude" => &[
            (
                "claude-sonnet-5-5",
                "Claude Sonnet 5.5",
                &["low", "medium", "high", "xhigh", "max"],
            ),
            (
                "claude-opus-5-5",
                "Claude Opus 5.5",
                &["low", "medium", "high", "xhigh", "max"],
            ),
            (
                "claude-haiku-4-5",
                "Claude Haiku 4.5",
                &["low", "medium", "high"],
            ),
        ],
        "codex" => &[
            ("gpt-5.4", "GPT-5.4", &["low", "medium", "high", "xhigh"]),
            ("gpt-5.3-codex", "GPT-5.3 Codex", &["low", "medium", "high"]),
        ],
        "antigravity" => &[
            (
                "gemini-3-pro",
                "Gemini 3 Pro",
                &["low", "medium", "high", "xhigh"],
            ),
            (
                "gemini-3-flash",
                "Gemini 3 Flash",
                &["low", "medium", "high"],
            ),
        ],
        "kimi" => &[
            ("kimi-code/k3.1-pro", "Kimi K3.1 Pro", &[]),
            (
                "kimi-code/k3.1-pro-highspeed",
                "Kimi K3.1 Pro Highspeed",
                &[],
            ),
            ("kimi-code/kimi-for-coding", "Kimi for Coding", &[]),
        ],
        _ => &[],
    };
    entries
        .iter()
        .map(|(id, label, efforts)| ModelInfo {
            id: (*id).to_owned(),
            label: (*label).to_owned(),
            group: None,
            efforts: efforts.iter().map(|e| (*e).to_owned()).collect(),
            legacy: Some(false),
            image: Some(false),
            image_engine: None,
        })
        .collect()
}

pub fn models_for_provider(
    provider: &str,
    statuses: &HashMap<String, ProviderStatus>,
    hidden: &HashMap<String, Vec<String>>,
    show_older: bool,
) -> Vec<ModelInfo> {
    let fallbacks = fallback_models(provider);
    let mut base = statuses
        .get(provider)
        .filter(|st| !st.models.is_empty())
        .map(|st| st.models.clone())
        .unwrap_or_else(|| fallbacks.clone());
    for model in &mut base {
        if model.efforts.is_empty() {
            model.efforts = default_efforts_for(provider, &model.id, &fallbacks);
        }
    }
    let hidden_set = hidden.get(provider);
    base.into_iter()
        .filter(|m| {
            if !show_older && m.legacy.unwrap_or(false) {
                return false;
            }
            if let Some(list) = hidden_set
                && list.iter().any(|entry| entry == &m.id)
            {
                return false;
            }
            true
        })
        .collect()
}

fn default_efforts_for(provider: &str, model_id: &str, fallbacks: &[ModelInfo]) -> Vec<String> {
    if let Some(known) = fallbacks.iter().find(|m| m.id == model_id)
        && !known.efforts.is_empty()
    {
        return known.efforts.clone();
    }
    match provider {
        "claude" => vec!["low", "medium", "high", "xhigh", "max"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect(),
        "codex" => vec!["low", "medium", "high", "xhigh"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect(),
        "antigravity" => vec!["low", "medium", "high", "xhigh"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn cli_commands(provider: &str) -> &'static [CliCommandMeta] {
    match provider {
        "claude" => &[
            CliCommandMeta {
                id: "mcp",
                label: "MCP-Server",
                args: &["mcp", "list"],
            },
            CliCommandMeta {
                id: "plugins",
                label: "Plugins",
                args: &["plugin", "list"],
            },
            CliCommandMeta {
                id: "agents",
                label: "Agenten",
                args: &["agents"],
            },
            CliCommandMeta {
                id: "auth",
                label: "Anmeldung",
                args: &["auth", "status"],
            },
            CliCommandMeta {
                id: "doctor",
                label: "Diagnose",
                args: &["doctor"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
                args: &["--version"],
            },
        ],
        "codex" => &[
            CliCommandMeta {
                id: "mcp",
                label: "MCP-Server",
                args: &["mcp", "list"],
            },
            CliCommandMeta {
                id: "login",
                label: "Anmeldung",
                args: &["login", "status"],
            },
            CliCommandMeta {
                id: "doctor",
                label: "Diagnose",
                args: &["doctor"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
                args: &["--version"],
            },
        ],
        "antigravity" => &[
            CliCommandMeta {
                id: "models",
                label: "Modelle",
                args: &["models"],
            },
            CliCommandMeta {
                id: "agents",
                label: "Agenten",
                args: &["agents"],
            },
            CliCommandMeta {
                id: "mcp",
                label: "MCP-Server",
                args: &["mcp", "list"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
                args: &["--version"],
            },
        ],
        "kimi" => &[
            CliCommandMeta {
                id: "models",
                label: "Modelle",
                args: &["provider", "list"],
            },
            CliCommandMeta {
                id: "sessions",
                label: "Sitzungen",
                args: &["session", "list"],
            },
            CliCommandMeta {
                id: "doctor",
                label: "Diagnose",
                args: &["doctor"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
                args: &["--version"],
            },
        ],
        "opencode" => &[
            CliCommandMeta {
                id: "models",
                label: "Modelle",
                args: &["models"],
            },
            CliCommandMeta {
                id: "auth",
                label: "Anmeldung",
                args: &["auth", "list"],
            },
            CliCommandMeta {
                id: "version",
                label: "Version",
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
        apply_mode_patch("kimi", "plan", &mut opts);
        assert_eq!(current_mode_id("kimi", &opts), "plan");
        apply_mode_patch("kimi", "full", &mut opts);
        assert_eq!(current_mode_id("kimi", &opts), "full");
    }
}
