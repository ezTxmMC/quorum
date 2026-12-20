mod probe;
mod quota;
mod stats;

pub use probe::run_cli_usage_probe_blocking;
#[cfg(test)]
pub use probe::{parse_antigravity_usage_json, parse_cli_usage_meters};
pub use quota::{
    ActiveMeter, SessionUsageQuery, SessionUsageSelection, current_meters, format_meter_label,
    merge_known_meters, quota_meters, resolve_session_usage,
};
pub use stats::{
    DailyProviderUsage, ProviderUsageSummary, UsageRange, aggregate_by_provider, api_cost_usd,
    available_months, build_daily_series, extract_usage_entries, fmt_compact_tokens, fmt_usd,
    format_date_time, format_month_label_lang, format_time_hm, format_until_reset, local_day_key,
    local_midnight_ms, local_month_key, prime_local_utc_offset, session_chat_tokens,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::models::{ChatLimit, CliUsage, CodexLimits, MessageUsage, UsageMeter};

    #[test]
    fn parses_cli_usage_meters_and_filters_claude_daily_stats() {
        let screen = "\
Current session
[████░░░░░░] 34% used
Resets 15:00
Current week (all models)
[██████░░░░] 62% used
Resets Monday
Current week (Sonnet only)
[██░░░░░░░░] 20% used
Current week (Fable only)
[████████░░] 80% used
Last 24 hours
18% used
";
        let all = parse_cli_usage_meters(screen);
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].label, "Current session");
        assert!((all[0].percent - 34.0).abs() < 0.01);
        assert_eq!(all[0].reset.as_deref(), Some("Resets 15:00"));

        let filtered = quota_meters("claude", &all);
        let labels: Vec<&str> = filtered.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Current session",
                "Current week (all models)",
                "Current week (Sonnet only)",
                "Current week (Fable only)",
            ]
        );
    }

    #[test]
    fn computes_codex_meters_and_theoretical_api_cost() {
        let codex = CodexLimits {
            plan: Some("pro".to_owned()),
            primary: Some(crate::state::models::RateWindow {
                used_percent: 25.0,
                window_minutes: 300,
                resets_at: 2_000_000_000,
            }),
            secondary: Some(crate::state::models::RateWindow {
                used_percent: 40.0,
                window_minutes: 10_080,
                resets_at: 2_000_100_000,
            }),
            credits: None,
            at: 1_700_000_000_000,
        };
        let meters = current_meters("codex", None, Some(&codex), 1_700_000_000_000);
        assert_eq!(meters.len(), 2);
        assert_eq!(meters[0].label, "5 h");
        assert_eq!(meters[1].label, "Wochenlimit");

        let cost = api_cost_usd(
            &MessageUsage {
                input_tokens: Some(1_000_000),
                output_tokens: Some(100_000),
                cached_tokens: Some(0),
                cost_usd: None,
                ..Default::default()
            },
            Some("claude-sonnet-5-5"),
            "claude",
        );
        assert!((cost - 3.0).abs() < 0.001);
    }

    #[test]
    fn parses_kimi_plan_usage_filters_context_and_attaches_breakdown() {
        let screen = "\
╭ Usage ─────────────────────────────────────────────────────────────────╮
│ Session usage                                                          │
│   No token usage recorded yet.                                         │
│                                                                        │
│ Context window                                                         │
│   ░░░░░░░░░░░░░░░░░░░░      0%  (0 / 256k)                             │
│                                                                        │
│ Plan usage                                                             │
│   5h limit       ░░░░░░░░░░░░░░░░░░░░  0% used   resets in 1h 34m      │
│   Monthly limit  ███████████░░░░░░░░░  54% used  resets in 23d 15h 49m │
│                  kimi 29% · code 26%                                   │
╰────────────────────────────────────────────────────────────────────────╯
context: 0% (0/256k)
";
        let all = parse_cli_usage_meters(screen);
        let filtered = quota_meters("kimi", &all);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].label, "5h limit");
        assert!((filtered[0].percent - 0.0).abs() < 0.01);
        assert_eq!(filtered[0].reset.as_deref(), Some("resets in 1h 34m"));
        assert_eq!(filtered[1].label, "Monthly limit");
        assert!((filtered[1].percent - 54.0).abs() < 0.01);
        assert_eq!(
            filtered[1].reset.as_deref(),
            Some("resets in 23d 15h 49m · kimi 29% · code 26%")
        );

        let cli = CliUsage {
            provider: "kimi".to_owned(),
            ok: true,
            meters: all,
            raw: String::new(),
            error: None,
            at: 1_700_000_000_000,
            partial: false,
            partial_until: None,
        };
        let active = current_meters("kimi", Some(&cli), None, 1_700_000_000_000);
        assert_eq!(active.len(), 2);
        assert!((active[1].used - 54.0).abs() < 0.01);
    }

    #[test]
    fn parses_antigravity_usage_json_and_resolves_gemini_vs_claude_pools() {
        let raw_json = r##"{"status":"SUCCESS","response":"Gemini Models\tWeekly Limit Remaining\t82%\t2026-12-26T22:04:52Z\n","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining","description":"You have used some of your weekly limit, it will fully refresh in 6 days, 5 hours.","window":"weekly","remaining_fraction":0.824,"reset_time":"2026-12-26T22:04:52Z"},{"id":"gemini-5h","name":"Five Hour Limit Remaining","description":"You have used some of your 5-hour limit, it will fully refresh in 3 hours, 58 minutes.","window":"5h","remaining_fraction":0.854,"reset_time":"2026-12-20T21:00:10Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","name":"Weekly Limit Remaining","description":"You have used some of your weekly limit, it will fully refresh in 1 day, 23 hours.","window":"weekly","remaining_fraction":0.50,"reset_time":"2026-12-22T16:02:01Z"},{"id":"3p-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":1.0}]}]}}}"##;
        let (meters, _) = parse_antigravity_usage_json(raw_json).expect("parses agy json");
        assert_eq!(meters.len(), 4);
        // Short (5h) precedes weekly within each group.
        assert_eq!(meters[0].group.as_deref(), Some("Gemini Models"));
        assert_eq!(meters[0].label, "Five Hour Limit Remaining");
        assert_eq!(
            meters[0].reset.as_deref(),
            Some("Refreshes in 3 hours, 58 minutes")
        );
        assert_eq!(meters[1].label, "Weekly Limit Remaining");

        let cli = CliUsage {
            provider: "antigravity".to_owned(),
            ok: true,
            meters,
            raw: String::new(),
            error: None,
            at: 1_700_000_000_000,
            partial: false,
            partial_until: None,
        };

        // Gemini model must see ONLY Gemini 5h + Weekly, NOT Claude & GPT (50% remaining).
        let gemini = resolve_session_usage(&SessionUsageQuery {
            provider: "antigravity",
            model_id: Some("gemini-4-neon"),
            model_label: Some("Gemini 4 Neon"),
            effort: Some("high"),
            chat_mode: "coding",
            image_engine: None,
            limit: None,
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(gemini.relevant.len(), 2);
        assert!(gemini.relevant[0].label.contains("Gemini Models"));
        assert!(!gemini.relevant[0].long_term);
        assert!(gemini.relevant[1].label.contains("Gemini Models"));
        assert!(gemini.relevant[1].long_term);
        assert!((gemini.active_used.unwrap_or(-1.0) - 17.6).abs() < 0.1);
        assert_eq!(gemini.secondary.len(), 2);
        assert!(
            gemini
                .secondary
                .iter()
                .all(|m| m.label.contains("Claude and GPT"))
        );

        // Orchestrator (Neon) belongs to Gemini Models too.
        let orch = resolve_session_usage(&SessionUsageQuery {
            provider: "antigravity",
            model_id: Some("gemini-pro-orchestrator-neon"),
            model_label: Some("Orchestrator (Neon)"),
            effort: None,
            chat_mode: "coding",
            image_engine: None,
            limit: None,
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(orch.relevant.len(), 2);
        assert!(orch.relevant.iter().all(|m| m.label.contains("Gemini")));

        // Antigravity Claude model must see ONLY Claude and GPT 5h + Weekly (50% used), NOT Gemini.
        let agy_claude = resolve_session_usage(&SessionUsageQuery {
            provider: "antigravity",
            model_id: Some("claude-opus-5-5"),
            model_label: Some("Claude Opus 5.5"),
            effort: Some("high"),
            chat_mode: "coding",
            image_engine: None,
            limit: None,
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(agy_claude.relevant.len(), 2);
        assert!(
            agy_claude
                .relevant
                .iter()
                .all(|m| m.label.contains("Claude and GPT"))
        );
        assert!(!agy_claude.relevant[0].long_term);
        assert!(agy_claude.relevant[1].long_term);
        assert!((agy_claude.active_used.unwrap_or(-1.0) - 50.0).abs() < 0.1);
        assert_eq!(agy_claude.secondary.len(), 2);
        assert!(
            agy_claude
                .secondary
                .iter()
                .all(|m| m.label.contains("Gemini"))
        );

        // Short (5h) chat limit on Antigravity Gemini selects ONLY Gemini Five Hour.
        let short_limit = ChatLimit {
            window: "short".to_owned(),
            percent: 50.0,
            action: "fallback".to_owned(),
        };
        let gemini_5h = resolve_session_usage(&SessionUsageQuery {
            provider: "antigravity",
            model_id: Some("gemini-4-neon"),
            model_label: Some("Gemini 4 Neon"),
            effort: None,
            chat_mode: "coding",
            image_engine: None,
            limit: Some(&short_limit),
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(gemini_5h.relevant.len(), 1);
        assert_eq!(
            format_meter_label("antigravity", &gemini_5h.relevant[0].label, false),
            "Gemini · 5h-Limit"
        );
        assert!((gemini_5h.active_used.unwrap_or(-1.0) - 14.6).abs() < 0.1);
    }

    #[test]
    fn resolves_antigravity_usage_strictly_for_active_model_and_effort() {
        let cli = CliUsage {
            provider: "antigravity".to_owned(),
            ok: true,
            meters: vec![
                UsageMeter {
                    label: "Gemini Neon".to_owned(),
                    percent: 80.0,
                    reset: Some("Resets in 4h".to_owned()),
                    group: Some("Models & Quota".to_owned()),
                    kind: "remaining".to_owned(),
                },
                UsageMeter {
                    label: "Gemini 4 Hydrogen".to_owned(),
                    percent: 0.0,
                    reset: Some("Resets in 2h".to_owned()),
                    group: Some("Models & Quota".to_owned()),
                    kind: "remaining".to_owned(),
                },
                UsageMeter {
                    label: "Gemini 3 Pro (High)".to_owned(),
                    percent: 40.0,
                    reset: None,
                    group: Some("Models & Quota".to_owned()),
                    kind: "remaining".to_owned(),
                },
                UsageMeter {
                    label: "Gemini 3 Pro (Low)".to_owned(),
                    percent: 95.0,
                    reset: None,
                    group: Some("Models & Quota".to_owned()),
                    kind: "remaining".to_owned(),
                },
            ],
            raw: String::new(),
            error: None,
            at: 1_700_000_000_000,
            partial: false,
            partial_until: None,
        };

        let neon = resolve_session_usage(&SessionUsageQuery {
            provider: "antigravity",
            model_id: Some("gemini-4-neon"),
            model_label: Some("Gemini 4 Neon"),
            effort: Some("high"),
            chat_mode: "coding",
            image_engine: None,
            limit: None,
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(neon.relevant.len(), 1);
        assert!(neon.relevant[0].label.contains("Gemini Neon"));
        assert!((neon.active_used.unwrap_or(-1.0) - 20.0).abs() < 0.01);
        assert_eq!(neon.secondary.len(), 3);
        assert!(!neon.show_used);

        let pro_low = resolve_session_usage(&SessionUsageQuery {
            provider: "antigravity",
            model_id: Some("gemini-3-pro"),
            model_label: Some("Gemini 3 Pro"),
            effort: Some("low"),
            chat_mode: "coding",
            image_engine: None,
            limit: None,
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(pro_low.relevant.len(), 1);
        assert!(pro_low.relevant[0].label.contains("Low"));
        assert!((pro_low.active_used.unwrap_or(-1.0) - 5.0).abs() < 0.01);
    }

    #[test]
    fn resolves_claude_per_model_and_limit_window_without_cross_model_leakage() {
        let cli = CliUsage {
            provider: "claude".to_owned(),
            ok: true,
            meters: vec![
                UsageMeter {
                    label: "Current session".to_owned(),
                    percent: 18.0,
                    reset: Some("Resets 15:00".to_owned()),
                    group: None,
                    kind: "used".to_owned(),
                },
                UsageMeter {
                    label: "Current week (all models)".to_owned(),
                    percent: 42.0,
                    reset: Some("Resets Monday".to_owned()),
                    group: None,
                    kind: "used".to_owned(),
                },
                UsageMeter {
                    label: "Current week (Sonnet only)".to_owned(),
                    percent: 55.0,
                    reset: Some("Resets Monday".to_owned()),
                    group: None,
                    kind: "used".to_owned(),
                },
                UsageMeter {
                    label: "Current week (Opus only)".to_owned(),
                    percent: 71.0,
                    reset: Some("Resets Monday".to_owned()),
                    group: None,
                    kind: "used".to_owned(),
                },
                UsageMeter {
                    label: "Fable limit".to_owned(),
                    percent: 96.0,
                    reset: Some("Resets Dec 26".to_owned()),
                    group: None,
                    kind: "used".to_owned(),
                },
                UsageMeter {
                    label: "Extra usage".to_owned(),
                    percent: 99.0,
                    reset: Some("Resets Jan 1".to_owned()),
                    group: None,
                    kind: "used".to_owned(),
                },
            ],
            raw: String::new(),
            error: None,
            at: 1_700_000_000_000,
            partial: false,
            partial_until: None,
        };

        // Sonnet chat: 5h session + weekly all models + Sonnet only; NOT Fable, Opus, or Extra usage.
        let sonnet = resolve_session_usage(&SessionUsageQuery {
            provider: "claude",
            model_id: Some("claude-sonnet-5-5"),
            model_label: Some("Claude Sonnet 5.5"),
            effort: None,
            chat_mode: "coding",
            image_engine: None,
            limit: None,
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(sonnet.relevant.len(), 3);
        assert_eq!(sonnet.relevant[0].label, "Current session");
        assert_eq!(sonnet.relevant[1].label, "Current week (all models)");
        assert_eq!(sonnet.relevant[2].label, "Current week (Sonnet only)");
        assert!((sonnet.active_used.unwrap_or(-1.0) - 55.0).abs() < 0.01);
        assert_eq!(sonnet.secondary.len(), 3);

        // Opus chat: 5h session + weekly all models + Opus only; NOT Fable or Sonnet.
        let opus = resolve_session_usage(&SessionUsageQuery {
            provider: "claude",
            model_id: Some("claude-opus-5-5"),
            model_label: Some("Claude Opus 5.5"),
            effort: None,
            chat_mode: "coding",
            image_engine: None,
            limit: None,
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(opus.relevant.len(), 3);
        assert!((opus.active_used.unwrap_or(-1.0) - 71.0).abs() < 0.01);
        assert!(opus.secondary.iter().any(|m| m.label == "Fable limit"));
        assert!(opus.secondary.iter().any(|m| m.label.contains("Sonnet")));

        // Haiku chat: only 5h session + weekly all models (no Haiku-only meter reported).
        let haiku = resolve_session_usage(&SessionUsageQuery {
            provider: "claude",
            model_id: Some("claude-haiku-5-5"),
            model_label: Some("Claude Haiku 5.5"),
            effort: None,
            chat_mode: "coding",
            image_engine: None,
            limit: None,
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(haiku.relevant.len(), 2);
        assert!((haiku.active_used.unwrap_or(-1.0) - 42.0).abs() < 0.01);

        // Short-window chat limit on Sonnet must focus strictly on Current session (18%).
        let short_limit = ChatLimit {
            window: "short".to_owned(),
            percent: 50.0,
            action: "fallback".to_owned(),
        };
        let sonnet_short = resolve_session_usage(&SessionUsageQuery {
            provider: "claude",
            model_id: Some("claude-sonnet-5-5"),
            model_label: Some("Claude Sonnet 5.5"),
            effort: None,
            chat_mode: "coding",
            image_engine: None,
            limit: Some(&short_limit),
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(sonnet_short.relevant.len(), 1);
        assert_eq!(sonnet_short.relevant[0].label, "Current session");
        assert!((sonnet_short.active_used.unwrap_or(-1.0) - 18.0).abs() < 0.01);

        // Fable chat: Fable limit comes FIRST, followed by 5h session & weekly all models.
        let fable = resolve_session_usage(&SessionUsageQuery {
            provider: "claude",
            model_id: Some("claude-fable-5-2"),
            model_label: Some("Claude Fable 5.2"),
            effort: None,
            chat_mode: "coding",
            image_engine: None,
            limit: None,
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(fable.relevant.len(), 3);
        assert_eq!(fable.relevant[0].label, "Fable limit");
        assert!(fable.relevant[0].long_term);
        assert!((fable.active_used.unwrap_or(-1.0) - 96.0).abs() < 0.01);
        assert!(fable.secondary.iter().any(|m| m.label.contains("Sonnet")));
        assert!(fable.secondary.iter().any(|m| m.label.contains("Opus")));
        assert!(fable.secondary.iter().any(|m| m.label == "Extra usage"));
        assert_eq!(
            format_meter_label("claude", "Fable limit", false),
            "Fable-Limit (Woche)"
        );
    }

    #[test]
    fn kimi_monthly_limit_is_classified_as_long_term_not_short() {
        let cli = CliUsage {
            provider: "kimi".to_owned(),
            ok: true,
            meters: vec![
                UsageMeter {
                    label: "5h limit".to_owned(),
                    percent: 12.0,
                    reset: Some("resets in 2h".to_owned()),
                    group: None,
                    kind: "used".to_owned(),
                },
                UsageMeter {
                    label: "Monthly limit".to_owned(),
                    percent: 78.0,
                    reset: Some("resets in 20d".to_owned()),
                    group: None,
                    kind: "used".to_owned(),
                },
            ],
            raw: String::new(),
            error: None,
            at: 1_700_000_000_000,
            partial: false,
            partial_until: None,
        };
        let short_limit = ChatLimit {
            window: "short".to_owned(),
            percent: 60.0,
            action: "stop".to_owned(),
        };
        let short_sel = resolve_session_usage(&SessionUsageQuery {
            provider: "kimi",
            model_id: Some("kimi-code/k3.1-pro"),
            model_label: Some("Kimi K3.1 Pro"),
            effort: None,
            chat_mode: "coding",
            image_engine: None,
            limit: Some(&short_limit),
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(short_sel.relevant.len(), 1);
        assert_eq!(short_sel.relevant[0].label, "5h limit");
        assert!((short_sel.active_used.unwrap_or(-1.0) - 12.0).abs() < 0.01);

        let long_limit = ChatLimit {
            window: "weekly".to_owned(),
            percent: 60.0,
            action: "stop".to_owned(),
        };
        let long_sel = resolve_session_usage(&SessionUsageQuery {
            provider: "kimi",
            model_id: Some("kimi-code/k3.1-pro"),
            model_label: Some("Kimi K3.1 Pro"),
            effort: None,
            chat_mode: "coding",
            image_engine: None,
            limit: Some(&long_limit),
            cli: Some(&cli),
            codex: None,
            now_millis: 1_700_000_000_000,
        });
        assert_eq!(long_sel.relevant.len(), 1);
        assert_eq!(long_sel.relevant[0].label, "Monthly limit");
        assert!((long_sel.active_used.unwrap_or(-1.0) - 78.0).abs() < 0.01);
    }
}
