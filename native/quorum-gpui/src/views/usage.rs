use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{enabled_providers, ordered_providers, provider_meta};
use crate::state::models::{RateWindow, UsageMeter};
use crate::state::store::now_ms;
use crate::state::usage::{
    DailyProviderUsage, ProviderUsageSummary, UsageRange, aggregate_by_provider, available_months,
    build_daily_series, extract_usage_entries, fmt_compact_tokens, fmt_usd, format_date_time,
    format_month_label_lang, format_time_hm, format_until_reset, local_day_key, local_month_key,
    quota_meters,
};
use crate::theme::{Theme, em, with_alpha};
use crate::ui::brand::{provider_color, provider_dot};
use crate::ui::icons::icon;
use crate::ui::motion::{bar_grow, chevron_indicator, spinning_icon, tab_enter};
use crate::ui::primitives::{
    SegmentedOption, animated_progress_bar, btn, h_divider, icon_btn, section_card,
    segmented_slider, simple_tooltip,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, PartialEq, Eq)]
struct UsageMemoKey {
    day_key: String,
    sessions_rev: u64,
    report_rev: u64,
    range: UsageRange,
    month: Option<String>,
    provider_order: Vec<String>,
}

struct UsageMemoValue {
    daily: Vec<DailyProviderUsage>,
    max_day_total: u64,
    providers: Vec<&'static str>,
    active_providers: Vec<&'static str>,
    months: Vec<String>,
    active_month: String,
    table_stats: HashMap<&'static str, ProviderUsageSummary>,
    all_msgs: u64,
    all_cost: f64,
}

thread_local! {
    static USAGE_MEMO: RefCell<Option<(UsageMemoKey, Rc<UsageMemoValue>)>> = const { RefCell::new(None) };
}

fn memoized_usage_data(app: &QuorumApp, now: u64) -> Rc<UsageMemoValue> {
    let key = UsageMemoKey {
        day_key: local_day_key(now),
        sessions_rev: app.store.sessions_rev,
        report_rev: app.store.usage_report_rev,
        range: app.usage_range,
        month: app.usage_month.clone(),
        provider_order: app.store.data.settings.provider_order.clone(),
    };
    if let Some(hit) = USAGE_MEMO.with(|cell| {
        cell.borrow()
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| Rc::clone(v))
    }) {
        return hit;
    }

    let report = app.store.usage_report.as_ref();
    let entries = extract_usage_entries(&app.store.data);
    let daily = build_daily_series(&entries, report, 14, now);
    let max_day_total = daily.iter().map(|d| d.total).max().unwrap_or(1).max(1);
    let providers = ordered_providers(&app.store.data.settings.provider_order);

    let mut active_providers: Vec<&'static str> = providers
        .iter()
        .copied()
        .filter(|&pid| {
            daily
                .iter()
                .any(|day| day.by_provider.get(pid).copied().unwrap_or(0) > 0)
                || entries.iter().any(|entry| entry.provider == pid)
        })
        .collect();
    if active_providers.is_empty() {
        active_providers = providers.iter().copied().take(3).collect();
    }

    let months = available_months(&entries, now);
    let current_month = local_month_key(now);
    let active_month = app
        .usage_month
        .as_deref()
        .filter(|m| months.iter().any(|item| item == m))
        .unwrap_or_else(|| months.first().map(String::as_str).unwrap_or(&current_month))
        .to_owned();

    let all_stats = aggregate_by_provider(&entries, None, None);
    let table_stats = match app.usage_range {
        UsageRange::Month => aggregate_by_provider(&entries, Some(&active_month), None),
        UsageRange::ThreeMonths => {
            aggregate_by_provider(&entries, None, Some(now.saturating_sub(90 * 86_400_000)))
        }
        UsageRange::SixMonths => {
            aggregate_by_provider(&entries, None, Some(now.saturating_sub(180 * 86_400_000)))
        }
        UsageRange::All => all_stats.clone(),
    };

    let (all_msgs, all_cost): (u64, f64) = all_stats
        .values()
        .fold((0, 0.0), |acc, s| (acc.0 + s.msgs, acc.1 + s.cost));

    let computed = Rc::new(UsageMemoValue {
        daily,
        max_day_total,
        providers,
        active_providers,
        months,
        active_month,
        table_stats,
        all_msgs,
        all_cost,
    });
    USAGE_MEMO.with(|cell| {
        *cell.borrow_mut() = Some((key, Rc::clone(&computed)));
    });
    computed
}

pub fn render_usage_tab(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let now = now_ms();
    let memo = memoized_usage_data(app, now);
    let enabled_limit_providers: Vec<&'static str> = enabled_providers(
        &app.store.data.settings.provider_order,
        &app.store.data.settings.disabled_providers,
    )
    .into_iter()
    .filter(|pid| matches!(*pid, "codex" | "claude" | "antigravity" | "kimi"))
    .collect();

    div()
        .flex()
        .flex_col()
        .gap(em(16.0))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(em(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(2.0))
                        .child(
                            div()
                                .text_size(em(17.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(tr(app.lang, "Nutzung")),
                        )
                        .child(div().text_size(em(12.5)).text_color(theme.muted).child(
                            "Verbrauch & Kontingent-Limits aus den lokalen CLIs und dem Hub.",
                        )),
                )
                .child(
                    btn(theme)
                        .id("usage-refresh-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.refresh_usage(cx);
                            this.refresh_cli_usage("claude", cx);
                            this.refresh_cli_usage("antigravity", cx);
                            this.refresh_cli_usage("kimi", cx);
                        }))
                        .child(
                            if app.usage_loading || !app.store.cli_usage_busy.is_empty() {
                                spinning_icon("usage-refresh-spin", "refresh-cw", 13.0, theme.muted)
                                    .into_any_element()
                            } else {
                                icon("refresh-cw", 13.0, theme.muted)
                            },
                        )
                        .child(
                            if app.usage_loading || !app.store.cli_usage_busy.is_empty() {
                                tr(app.lang, "Lädt …")
                            } else {
                                tr(app.lang, "Aktualisieren")
                            },
                        ),
                ),
        )
        .when(app.usage_hydrating_sessions, |col| {
            col.child(
                div()
                    .px(em(12.0))
                    .py(em(7.0))
                    .rounded(theme.radius)
                    .bg(theme.accent_soft)
                    .border_1()
                    .border_color(with_alpha(theme.accent, 0.35))
                    .flex()
                    .items_center()
                    .gap(em(8.0))
                    .text_size(em(12.0))
                    .text_color(theme.text)
                    .child(spinning_icon(
                        "usage-hydrating-spin",
                        "loader-circle",
                        13.0,
                        theme.accent,
                    ))
                    .child("Ältere Chats werden für vollständige Statistiken geladen …"),
            )
        })
        .when_some(app.usage_error.clone(), |col, err| {
            col.child(
                div()
                    .w_full()
                    .px(em(12.0))
                    .py(em(9.0))
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(with_alpha(theme.bad, 0.4))
                    .bg(theme.bad_soft)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(em(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(em(12.0))
                            .text_color(theme.bad)
                            .child(SharedString::from(format!(
                                "Usage-Scan fehlgeschlagen: {err}"
                            ))),
                    )
                    .child(
                        btn(theme)
                            .id("usage-retry-btn")
                            .on_click(cx.listener(|this, _ev, _win, cx| this.refresh_usage(cx)))
                            .child(tr(app.lang, "Erneut prüfen")),
                    ),
            )
        })
        .children(enabled_limit_providers.into_iter().map(|pid| match pid {
            "codex" => render_codex_limits_card(app, now),
            other => render_cli_limits_card(app, other, cx),
        }))
        .when(app.store.is_provider_enabled("kimi"), |col| {
            let kimi_14d: u64 = memo
                .daily
                .iter()
                .map(|d| d.by_provider.get("kimi").copied().unwrap_or(0))
                .sum();
            let kimi_today = memo
                .daily
                .last()
                .and_then(|d| d.by_provider.get("kimi").copied())
                .unwrap_or(0);
            col.child(
                section_card(theme).child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(8.0))
                                .child(provider_dot("kimi", 8.0))
                                .child(
                                    div()
                                        .text_size(em(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child("Kimi Code – Lokaler 14-Tage-Verbrauch"),
                                ),
                        )
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(em(12.0))
                                .text_color(theme.muted)
                                .child(SharedString::from(format!(
                                    "Heute: {} · 14 Tage: {} Token",
                                    fmt_compact_tokens(kimi_today),
                                    fmt_compact_tokens(kimi_14d)
                                ))),
                        ),
                ),
            )
        })
        .child(render_daily_stacked_chart(
            theme,
            &memo.daily,
            memo.max_day_total,
            &memo.active_providers,
        ))
        .child(render_provider_summary_grid(
            theme,
            &memo.daily,
            &memo.active_providers,
        ))
        .child(render_hub_usage_table_card(
            app,
            HubUsageTableProps {
                providers: &memo.providers,
                months: &memo.months,
                active_month: &memo.active_month,
                table_stats: &memo.table_stats,
                all_msgs: memo.all_msgs,
                all_cost: memo.all_cost,
            },
            cx,
        ))
        .into_any_element()
}

fn render_codex_limits_card(app: &QuorumApp, now: u64) -> AnyElement {
    let theme = &app.theme;
    let report = app.store.usage_report.as_ref();
    let lim = report.and_then(|r| r.codex_limits.as_ref());

    section_card(theme)
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(8.0))
                .child(provider_dot("codex", 8.0))
                .child(
                    div()
                        .text_size(em(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("GPT Codex – Limits"),
                )
                .when_some(lim.and_then(|l| l.plan.clone()), |row, plan| {
                    row.child(
                        div()
                            .px(em(7.0))
                            .py(em(1.5))
                            .rounded_full()
                            .bg(theme.active)
                            .text_size(em(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.muted)
                            .child(SharedString::from(plan.to_uppercase())),
                    )
                }),
        )
        .when(report.is_none() && app.usage_error.is_none(), |card| {
            card.child(
                div()
                    .text_size(em(12.0))
                    .text_color(theme.muted)
                    .child("Lade Codex-Limits …"),
            )
        })
        .when(report.is_none() && app.usage_error.is_some(), |card| {
            card.child(
                div()
                    .text_size(em(12.0))
                    .text_color(theme.subtle)
                    .child("Codex-Limits derzeit nicht verfügbar."),
            )
        })
        .when(report.is_some() && lim.is_none(), |card| {
            card.child(
                div()
                    .text_size(em(12.0))
                    .text_color(theme.muted)
                    .child("Noch keine Limit-Daten – sie erscheinen nach dem ersten Codex-Lauf."),
            )
        })
        .when_some(lim, |card, l| {
            card.child(
                div()
                    .w_full()
                    .flex()
                    .gap(em(18.0))
                    .when_some(l.primary.as_ref(), |row, win| {
                        row.child(render_codex_window_meter(theme, "codex-pri", win, now))
                    })
                    .when_some(l.secondary.as_ref(), |row, win| {
                        row.child(render_codex_window_meter(theme, "codex-sec", win, now))
                    }),
            )
            .when_some(l.credits.as_ref(), |c, cr| {
                let cr_text = if cr.unlimited {
                    "Guthaben: Unbegrenzt".to_owned()
                } else if !cr.balance.trim().is_empty() {
                    format!("Guthaben: {}", cr.balance)
                } else if cr.has_credits {
                    "Guthaben aktiv".to_owned()
                } else {
                    String::new()
                };
                if cr_text.is_empty() {
                    return c;
                }
                c.child(
                    div()
                        .text_size(em(11.5))
                        .text_color(theme.muted)
                        .child(SharedString::from(cr_text)),
                )
            })
            .when(l.at > 0, |c| {
                c.child(div().text_size(em(11.0)).text_color(theme.subtle).child(
                    SharedString::from(format!(
                        "Stand des letzten Codex-Laufs: {}",
                        format_date_time(l.at)
                    )),
                ))
            })
        })
        .into_any_element()
}

fn render_codex_window_meter(
    theme: &Theme,
    id: &'static str,
    win: &RateWindow,
    now: u64,
) -> AnyElement {
    let expired = win.resets_at.saturating_mul(1000) <= now;
    let left = if expired {
        100.0
    } else {
        (100.0 - win.used_percent).clamp(0.0, 100.0)
    };
    let label = if win.window_minutes >= 1440 {
        "Wochenlimit".to_owned()
    } else {
        format!("{}-Stunden-Limit", (win.window_minutes + 30) / 60)
    };
    let bar_color = if left < 15.0 {
        theme.bad
    } else if left < 40.0 {
        theme.warn
    } else {
        theme.accent
    };
    let status_text = if expired {
        "zurückgesetzt".to_owned()
    } else {
        format!("{} % übrig", left.round() as u32)
    };
    let reset_text = if expired {
        "Fenster abgelaufen".to_owned()
    } else {
        format!(
            "Zurücksetzung in {}",
            format_until_reset(win.resets_at, now)
        )
    };

    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(em(6.0))
        .child(
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .gap(em(8.0))
                .child(
                    div()
                        .text_size(em(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(SharedString::from(label)),
                )
                .child(
                    div()
                        .text_size(em(12.0))
                        .text_color(theme.muted)
                        .child(SharedString::from(status_text)),
                ),
        )
        .child(animated_progress_bar(
            id,
            theme,
            left as f32,
            7.5,
            bar_color,
        ))
        .child(
            div()
                .text_size(em(11.0))
                .text_color(theme.subtle)
                .child(SharedString::from(reset_text)),
        )
        .into_any_element()
}

fn render_cli_limits_card(
    app: &QuorumApp,
    provider: &'static str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let meta = provider_meta(provider);
    let res = app.store.cli_usage.get(provider);
    let busy = app.store.cli_usage_busy.contains(provider);
    let show_raw = app.usage_raw_open.contains(provider);
    let show_remaining = !matches!(provider, "claude" | "kimi");
    let installed = app
        .store
        .statuses
        .get(provider)
        .map(|s| s.installed)
        .unwrap_or(true);

    let filtered_meters = res
        .map(|r| quota_meters(provider, &r.meters))
        .unwrap_or_default();

    let mut group_order: Vec<String> = Vec::new();
    let mut grouped: HashMap<String, Vec<UsageMeter>> = HashMap::new();
    for m in filtered_meters {
        let key = m.group.clone().unwrap_or_default();
        if !grouped.contains_key(&key) {
            group_order.push(key.clone());
        }
        grouped.entry(key).or_default().push(m);
    }

    section_card(theme)
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(8.0))
                .child(provider_dot(provider, 8.0))
                .child(
                    div()
                        .text_size(em(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(SharedString::from(format!("{} – Limits", meta.name))),
                )
                .child(div().flex_1())
                .when_some(res.filter(|r| r.at > 0), |row, r| {
                    row.child(div().text_size(em(11.0)).text_color(theme.subtle).child(
                        SharedString::from(format!("Stand {}", format_time_hm(r.at))),
                    ))
                })
                .child(
                    icon_btn(theme, 26.0)
                        .id(SharedString::from(format!("cli-lim-refresh-{provider}")))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.refresh_cli_usage(provider, cx);
                        }))
                        .child(if busy {
                            spinning_icon(
                                SharedString::from(format!("cli-lim-spin-{provider}")),
                                "loader-circle",
                                13.5,
                                theme.accent,
                            )
                            .into_any_element()
                        } else {
                            icon("refresh-cw", 13.5, theme.muted)
                        }),
                ),
        )
        .when(res.is_none(), |card| {
            card.child(
                div()
                    .text_size(em(12.0))
                    .text_color(theme.muted)
                    .child(if !installed {
                        "CLI nicht installiert."
                    } else if busy {
                        "Frage /usage im Hintergrund ab …"
                    } else {
                        "Klicke auf Aktualisieren oder öffne den Chat für Live-Limits."
                    }),
            )
        })
        .children(group_order.iter().enumerate().map(|(g_idx, group_name)| {
            let meters = grouped.get(group_name).cloned().unwrap_or_default();
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(em(8.0))
                .when(!group_name.is_empty(), |col| {
                    col.child(
                        div()
                            .text_size(em(10.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.subtle)
                            .child(SharedString::from(group_name.to_uppercase())),
                    )
                })
                .children(meters.chunks(2).enumerate().map(|(row_idx, pair)| {
                    div()
                        .w_full()
                        .flex()
                        .gap(em(18.0))
                        .children(pair.iter().enumerate().map(|(col_idx, meter)| {
                            let is_remaining_src =
                                provider == "antigravity" || meter.kind == "remaining";
                            let pct = if is_remaining_src == show_remaining {
                                meter.percent
                            } else {
                                100.0 - meter.percent
                            }
                            .clamp(0.0, 100.0);
                            let bad_load = if show_remaining { 100.0 - pct } else { pct };
                            let bar_color = if bad_load > 85.0 {
                                theme.bad
                            } else if bad_load > 60.0 {
                                theme.warn
                            } else {
                                theme.accent
                            };
                            let pct_str = if (pct - pct.round()).abs() > 0.05 {
                                format!(
                                    "{pct:.1} % {}",
                                    if show_remaining { "übrig" } else { "genutzt" }
                                )
                            } else {
                                format!(
                                    "{} % {}",
                                    pct.round() as u32,
                                    if show_remaining { "übrig" } else { "genutzt" }
                                )
                            };

                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(em(5.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .justify_between()
                                        .gap(em(8.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(em(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .truncate()
                                                .child(SharedString::from(meter.label.clone())),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_size(em(12.0))
                                                .text_color(theme.muted)
                                                .child(SharedString::from(pct_str)),
                                        ),
                                )
                                .child(animated_progress_bar(
                                    SharedString::from(format!(
                                        "cli-bar-{provider}-{g_idx}-{row_idx}-{col_idx}"
                                    )),
                                    theme,
                                    pct as f32,
                                    7.5,
                                    bar_color,
                                ))
                                .when_some(meter.reset.clone(), |d, reset| {
                                    d.child(
                                        div()
                                            .text_size(em(11.0))
                                            .text_color(theme.subtle)
                                            .child(SharedString::from(reset)),
                                    )
                                })
                        }))
                        .when(pair.len() == 1, |row| row.child(div().flex_1()))
                }))
        }))
        .when_some(res.filter(|r| r.ok && r.partial), |card, r| {
            let suffix = r
                .partial_until
                .as_deref()
                .map(|u| format!(" (gedrosselt bis {u})"))
                .unwrap_or_default();
            card.child(
                div()
                    .px(em(10.0))
                    .py(em(6.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.warn_soft)
                    .text_size(em(11.5))
                    .text_color(theme.warn)
                    .child(SharedString::from(format!(
                        "Modell-Aufschlüsselung aktuell gedrosselt{suffix}."
                    ))),
            )
        })
        .when(res.is_some() && group_order.is_empty(), |card| {
            let err = res
                .and_then(|r| r.error.clone())
                .unwrap_or_else(|| "Keine Prozentwerte gefunden.".to_owned());
            card.child(
                div()
                    .text_size(em(12.0))
                    .text_color(theme.warn)
                    .child(SharedString::from(err)),
            )
        })
        .when_some(res.filter(|r| !r.raw.is_empty()), |card, r| {
            let raw_text = r.raw.clone();
            card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(6.0))
                    .child(
                        div()
                            .id(SharedString::from(format!("cli-raw-toggle-{provider}")))
                            .cursor_pointer()
                            .text_size(em(11.5))
                            .text_color(theme.subtle)
                            .hover(|s| s.text_color(theme.text))
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                if !this.usage_raw_open.remove(provider) {
                                    this.usage_raw_open.insert(provider.to_owned());
                                }
                                cx.notify();
                            }))
                            .child(if show_raw {
                                "Rohausgabe ausblenden"
                            } else {
                                "Rohausgabe anzeigen"
                            }),
                    )
                    .when(show_raw, |col| {
                        col.child(tab_enter(
                            SharedString::from(format!("cli-raw-box-{provider}")),
                            div()
                                .id(SharedString::from(format!("cli-raw-scroll-{provider}")))
                                .w_full()
                                .max_h(em(180.0))
                                .overflow_y_scroll()
                                .p(em(10.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.base)
                                .border_1()
                                .border_color(theme.border)
                                .font_family("JetBrains Mono")
                                .text_size(em(11.0))
                                .line_height(em(15.5))
                                .text_color(theme.muted)
                                .child(SharedString::from(raw_text)),
                        ))
                    }),
            )
        })
        .into_any_element()
}

fn metric_cell(theme: &Theme, label: &'static str, value: String) -> AnyElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(em(2.0))
        .child(
            div()
                .text_size(em(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.subtle)
                .child(label),
        )
        .child(
            div()
                .text_size(em(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(SharedString::from(value)),
        )
        .into_any_element()
}

fn render_daily_stacked_chart(
    theme: &Theme,
    daily: &[crate::state::usage::DailyProviderUsage],
    max_day_total: u64,
    active_providers: &[&'static str],
) -> AnyElement {
    section_card(theme)
        .child(
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .gap(em(8.0))
                .child(
                    div()
                        .text_size(em(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.subtle)
                        .child("TOKEN PRO TAG (14 TAGE)"),
                )
                .child(
                    div()
                        .text_size(em(11.0))
                        .text_color(theme.subtle)
                        .child("Neue Eingabe + Ausgabe (ohne Cache-Treffer)"),
                ),
        )
        .child(
            div()
                .w_full()
                .h(em(138.0))
                .p(em(10.0))
                .rounded(theme.radius)
                .bg(with_alpha(theme.base, 0.55))
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_end()
                .gap(em(6.0))
                .children(daily.iter().enumerate().map(|(idx, day)| {
                    let bar_h = if day.total == 0 {
                        3.0
                    } else {
                        ((day.total as f32 / max_day_total as f32) * 98.0).max(5.0)
                    };
                    let day_num = day.date.get(8..10).unwrap_or(&day.date).to_owned();
                    let segments: Vec<(&'static str, f32)> = if day.total == 0 {
                        Vec::new()
                    } else {
                        active_providers
                            .iter()
                            .filter_map(|&pid| {
                                let val = day.by_provider.get(pid).copied().unwrap_or(0);
                                (val > 0).then_some((pid, (val as f32 / day.total as f32) * bar_h))
                            })
                            .collect()
                    };

                    let mut tip_lines = vec![format!(
                        "{}: {} Token",
                        day.date,
                        fmt_compact_tokens(day.total)
                    )];
                    for &pid in active_providers {
                        if let Some(&v) = day.by_provider.get(pid)
                            && v > 0
                        {
                            tip_lines.push(format!(
                                "{} {}",
                                provider_meta(pid).name,
                                fmt_compact_tokens(v)
                            ));
                        }
                    }
                    let tip = tip_lines.join(" · ");

                    div()
                        .id(SharedString::from(format!("usage-day-col-{idx}")))
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_end()
                        .gap(em(4.0))
                        .tooltip(simple_tooltip(*theme, tip, None))
                        .child(bar_grow(
                            SharedString::from(format!("usage-day-bar-{idx}")),
                            bar_h,
                            div()
                                .w_full()
                                .rounded_t(em(4.0))
                                .overflow_hidden()
                                .bg(if segments.is_empty() {
                                    with_alpha(theme.active, 0.55)
                                } else {
                                    gpui::transparent_black()
                                })
                                .flex()
                                .flex_col()
                                .justify_end()
                                .children(segments.into_iter().map(|(pid, seg_h)| {
                                    div().w_full().h(em(seg_h.max(2.0))).bg(provider_color(pid))
                                })),
                        ))
                        .child(
                            div()
                                .text_size(em(9.5))
                                .text_color(theme.subtle)
                                .child(SharedString::from(day_num)),
                        )
                })),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(em(12.0))
                .children(active_providers.iter().map(|&pid| {
                    div()
                        .flex()
                        .items_center()
                        .gap(em(6.0))
                        .text_size(em(11.5))
                        .text_color(theme.muted)
                        .child(provider_dot(pid, 7.0))
                        .child(provider_meta(pid).name)
                })),
        )
        .into_any_element()
}

fn render_provider_summary_grid(
    theme: &Theme,
    daily: &[crate::state::usage::DailyProviderUsage],
    active_providers: &[&'static str],
) -> AnyElement {
    let sum_days = |pid: &'static str, count: usize| -> u64 {
        let start = daily.len().saturating_sub(count);
        daily[start..]
            .iter()
            .map(|d| d.by_provider.get(pid).copied().unwrap_or(0))
            .sum()
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(em(10.0))
        .children(active_providers.chunks(3).map(|row_provs| {
            div()
                .w_full()
                .flex()
                .gap(em(10.0))
                .children(row_provs.iter().map(|&pid| {
                    let today = sum_days(pid, 1);
                    let week = sum_days(pid, 7);
                    div()
                        .flex_1()
                        .min_w_0()
                        .p(em(14.0))
                        .rounded(theme.radius_lg)
                        .bg(with_alpha(theme.surface, 0.55))
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .gap(em(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(7.0))
                                .child(provider_dot(pid, 7.0))
                                .child(
                                    div()
                                        .text_size(em(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .truncate()
                                        .child(provider_meta(pid).name),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(em(12.0))
                                .child(metric_cell(theme, "HEUTE", fmt_compact_tokens(today)))
                                .child(metric_cell(theme, "7 TAGE", fmt_compact_tokens(week))),
                        )
                }))
        }))
        .into_any_element()
}

struct HubUsageTableProps<'a> {
    providers: &'a [&'static str],
    months: &'a [String],
    active_month: &'a str,
    table_stats: &'a HashMap<&'static str, ProviderUsageSummary>,
    all_msgs: u64,
    all_cost: f64,
}

fn render_hub_usage_table_card(
    app: &QuorumApp,
    props: HubUsageTableProps<'_>,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let HubUsageTableProps {
        providers,
        months,
        active_month,
        table_stats,
        all_msgs,
        all_cost,
    } = props;
    let theme = &app.theme;
    let open = app.usage_table_open;
    let range_idx = match app.usage_range {
        UsageRange::Month => 0,
        UsageRange::ThreeMonths => 1,
        UsageRange::SixMonths => 2,
        UsageRange::All => 3,
    };

    let (tot_msgs, tot_in, tot_cached, tot_out, tot_cost) =
        providers
            .iter()
            .fold((0_u64, 0_u64, 0_u64, 0_u64, 0.0_f64), |acc, &pid| {
                let row = table_stats.get(pid).copied().unwrap_or_default();
                (
                    acc.0 + row.msgs,
                    acc.1 + row.fresh_input,
                    acc.2 + row.cached_input,
                    acc.3 + row.output,
                    acc.4 + row.cost,
                )
            });

    let entity_range = cx.entity().downgrade();

    div()
        .w_full()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .bg(with_alpha(theme.surface, 0.55))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .id("usage-hub-table-toggle")
                .w_full()
                .px(em(16.0))
                .py(em(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(em(12.0))
                .cursor_pointer()
                .hover(|s| s.bg(with_alpha(theme.hover, 0.70)))
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    this.usage_table_open = !this.usage_table_open;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(chevron_indicator(open, theme.muted))
                        .child(
                            div()
                                .text_size(em(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child("IM HUB GEMESSEN"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(12.0))
                        .text_size(em(11.5))
                        .text_color(theme.muted)
                        .child(SharedString::from(format!("{all_msgs} Antworten")))
                        .when(all_cost > 0.0, |row| {
                            row.child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_color(theme.text)
                                    .child(SharedString::from(format!("≈ {}", fmt_usd(all_cost)))),
                            )
                        }),
                ),
        )
        .when(open, |card| {
            card.child(h_divider(theme)).child(tab_enter(
                ("usage-table-body", range_idx),
                div()
                    .w_full()
                    .p(em(16.0))
                    .flex()
                    .flex_col()
                    .gap(em(12.0))
                    .child(
                        div()
                            .w(em(380.0))
                            .child(segmented_slider(
                                "usage-range-slider",
                                theme,
                                vec![
                                    SegmentedOption {
                                        id: "ur-month",
                                        label: "Pro Monat".into(),
                                        icon: None,
                                        dot: None,
                                    },
                                    SegmentedOption {
                                        id: "ur-3m",
                                        label: "3 Monate".into(),
                                        icon: None,
                                        dot: None,
                                    },
                                    SegmentedOption {
                                        id: "ur-6m",
                                        label: "6 Monate".into(),
                                        icon: None,
                                        dot: None,
                                    },
                                    SegmentedOption {
                                        id: "ur-all",
                                        label: "Insgesamt".into(),
                                        icon: None,
                                        dot: None,
                                    },
                                ],
                                range_idx,
                                move |idx, _win, cx| {
                                    let _ = entity_range.update(cx, |app, cx| {
                                        app.usage_range = match idx {
                                            0 => UsageRange::Month,
                                            1 => UsageRange::ThreeMonths,
                                            2 => UsageRange::SixMonths,
                                            _ => UsageRange::All,
                                        };
                                        cx.notify();
                                    });
                                },
                            )),
                    )
                    .when(app.usage_range == UsageRange::Month && !months.is_empty(), |col| {
                        col.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(em(6.0))
                                .children(months.iter().map(|month| {
                                    let selected = month == active_month;
                                    let month_owned = month.clone();
                                    let en = app.lang == crate::i18n::Lang::En;
                                    div()
                                        .id(SharedString::from(format!("usage-month-{month}")))
                                        .px(em(9.0))
                                        .py(em(4.0))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(if selected {
                                            theme.accent
                                        } else {
                                            theme.border
                                        })
                                        .bg(if selected {
                                            theme.accent_soft
                                        } else {
                                            with_alpha(theme.base, 0.55)
                                        })
                                        .text_size(em(11.0))
                                        .text_color(if selected {
                                            theme.text
                                        } else {
                                            theme.muted
                                        })
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(theme.border_strong))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.usage_month = Some(month_owned.clone());
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(format_month_label_lang(
                                            month, en,
                                        )))
                                })),
                        )
                    })
                    .child(
                        div()
                            .w_full()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .bg(with_alpha(theme.base, 0.45))
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(table_row(
                                theme,
                                UsageTableRow {
                                    is_header_or_footer: true,
                                    dimmed: false,
                                    provider_id: None,
                                    col_provider: "Anbieter".into(),
                                    col_msgs: "Antworten".into(),
                                    col_in: "↑ Eingabe".into(),
                                    col_cache: None,
                                    col_out: "↓ Ausgabe".into(),
                                    col_cost: "API-Kosten (theor.)".into(),
                                },
                            ))
                            .children(providers.iter().map(|&pid| {
                                let row = table_stats.get(pid).copied().unwrap_or_default();
                                let cache_hint = (row.cached_input > 0).then(|| {
                                    format!("+{} Cache", fmt_compact_tokens(row.cached_input))
                                });
                                let cost_str = if row.cost > 0.0 {
                                    format!("≈ {}", fmt_usd(row.cost))
                                } else {
                                    "–".to_owned()
                                };
                                table_row(
                                    theme,
                                    UsageTableRow {
                                        is_header_or_footer: false,
                                        dimmed: row.msgs == 0,
                                        provider_id: Some(pid),
                                        col_provider: provider_meta(pid).name.into(),
                                        col_msgs: row.msgs.to_string().into(),
                                        col_in: fmt_compact_tokens(row.fresh_input).into(),
                                        col_cache: cache_hint,
                                        col_out: fmt_compact_tokens(row.output).into(),
                                        col_cost: cost_str.into(),
                                    },
                                )
                            }))
                            .child(table_row(
                                theme,
                                UsageTableRow {
                                    is_header_or_footer: true,
                                    dimmed: false,
                                    provider_id: None,
                                    col_provider: "Gesamt".into(),
                                    col_msgs: tot_msgs.to_string().into(),
                                    col_in: fmt_compact_tokens(tot_in).into(),
                                    col_cache: (tot_cached > 0).then(|| {
                                        format!("+{} Cache", fmt_compact_tokens(tot_cached))
                                    }),
                                    col_out: fmt_compact_tokens(tot_out).into(),
                                    col_cost: (if tot_cost > 0.0 {
                                        format!("≈ {}", fmt_usd(tot_cost))
                                    } else {
                                        "–".to_owned()
                                    })
                                    .into(),
                                },
                            )),
                    )
                    .child(
                        div()
                            .text_size(em(11.0))
                            .text_color(theme.subtle)
                            .child("Kumulative Session-Zähler (Claude-Kosten, Codex & Antigravity) werden je Schritt bereinigt."),
                    ),
            ))
        })
        .into_any_element()
}

struct UsageTableRow {
    is_header_or_footer: bool,
    dimmed: bool,
    provider_id: Option<&'static str>,
    col_provider: SharedString,
    col_msgs: SharedString,
    col_in: SharedString,
    col_cache: Option<String>,
    col_out: SharedString,
    col_cost: SharedString,
}

fn table_row(theme: &Theme, row: UsageTableRow) -> AnyElement {
    let UsageTableRow {
        is_header_or_footer,
        dimmed,
        provider_id,
        col_provider,
        col_msgs,
        col_in,
        col_cache,
        col_out,
        col_cost,
    } = row;
    div()
        .w_full()
        .px(em(12.0))
        .py(em(8.0))
        .bg(if is_header_or_footer {
            with_alpha(theme.surface, 0.85)
        } else {
            gpui::transparent_black()
        })
        .border_t_1()
        .border_color(theme.border)
        .when(dimmed, |d| d.opacity(0.45))
        .flex()
        .items_center()
        .gap(em(8.0))
        .text_size(em(if is_header_or_footer { 11.5 } else { 12.0 }))
        .font_weight(if is_header_or_footer {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(if is_header_or_footer {
            theme.muted
        } else {
            theme.text
        })
        .child(
            div()
                .w(em(170.0))
                .flex()
                .items_center()
                .gap(em(7.0))
                .min_w_0()
                .when_some(provider_id, |d, pid| d.child(provider_dot(pid, 7.0)))
                .child(div().truncate().child(col_provider)),
        )
        .child(div().w(em(82.0)).child(col_msgs))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(col_in)
                .when_some(col_cache, |d, hint| {
                    d.child(
                        div()
                            .text_size(em(10.0))
                            .text_color(theme.subtle)
                            .child(SharedString::from(hint)),
                    )
                }),
        )
        .child(div().w(em(88.0)).child(col_out))
        .child(
            div()
                .w(em(124.0))
                .font_family("JetBrains Mono")
                .child(col_cost),
        )
        .into_any_element()
}
