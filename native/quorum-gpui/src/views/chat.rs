use crate::app::QuorumApp;
use crate::i18n::tr;
use crate::state::catalog::{
    apply_mode_patch, current_mode_id, models_for_provider, modes_for_provider, provider_meta,
};
use crate::state::models::Message;
use crate::state::store::{format_ago, short_path};
use crate::theme::with_alpha;
use crate::ui::brand::{provider_dot, quorum_logo};
use crate::ui::markdown::{render_block, render_compaction, render_usage_footer};
use crate::ui::primitives::{badge, btn, btn_danger, btn_ghost, btn_primary, island_float};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

pub fn render_chat_view(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;

    let Some(session) = app.store.active_session() else {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .child(quorum_logo(48.0))
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child("Willkommen bei Quorum"),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(theme.muted)
                    .child("Starte einen neuen Chat oder wähle eine bestehende Unterhaltung."),
            )
            .child(
                btn_primary(theme)
                    .id("chat-empty-new")
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.new_chat(None, None, cx);
                    }))
                    .child(format!("+ {}", tr(lang, "Neuer Chat"))),
            )
            .into_any_element();
    };

    let session_id = session.id.clone();
    let provider = session.provider.clone();
    let meta = provider_meta(&provider);
    let running = app.store.is_session_running(&session_id);
    let active_run_id = app.store.active_run_id(&session_id);
    let queued = app
        .store
        .queued
        .get(&session_id)
        .cloned()
        .unwrap_or_default();

    let models = models_for_provider(
        &provider,
        &app.store.statuses,
        &app.store.data.settings.hidden_models,
        app.store.data.settings.show_older_models.unwrap_or(false),
    );
    let current_model_id = session
        .options
        .model
        .clone()
        .or_else(|| models.first().map(|m| m.id.clone()));
    let current_model_info = current_model_id
        .as_deref()
        .and_then(|mid| models.iter().find(|m| m.id == mid));
    let model_label = current_model_info
        .map(|m| m.label.clone())
        .or(current_model_id.clone())
        .unwrap_or_else(|| meta.name.to_owned());
    let efforts = current_model_info
        .map(|m| m.efforts.clone())
        .unwrap_or_default();
    let current_effort = session
        .options
        .effort
        .clone()
        .unwrap_or_else(|| "medium".to_owned());
    let modes = modes_for_provider(&provider);
    let mode_id = current_mode_id(&provider, &session.options);
    let mode_label = modes
        .iter()
        .find(|m| m.id == mode_id)
        .map(|m| m.label)
        .unwrap_or("Auto");
    let chat_mode = session.options.chat_mode.as_deref().unwrap_or("agent");
    let ultracode = session.options.ultracode.unwrap_or(false);
    let cwd_short = short_path(&session.cwd);

    div()
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .when(app.store.options_open, |d| {
            d.child(render_options_strip(app, &session_id, cx))
        })
        .child(
            div()
                .id("chat-messages-scroll")
                .track_scroll(&app.chat_scroll)
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .px(px(20.0))
                .py(px(18.0))
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(820.0))
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .when(session.messages.is_empty(), |d| {
                            d.child(render_empty_chat_hero(
                                app,
                                &provider,
                                &model_label,
                                &cwd_short,
                                cx,
                            ))
                        })
                        .children(
                            session
                                .messages
                                .iter()
                                .map(|msg| render_message(app, msg, running, cx)),
                        ),
                ),
        )
        .when(!queued.is_empty(), |d| {
            d.child(
                div()
                    .w_full()
                    .px(px(20.0))
                    .pb(px(6.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(820.0))
                            .p(px(8.0))
                            .rounded(theme.radius_sm)
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.subtle)
                                    .child(SharedString::from(format!(
                                        "Warteschlange ({})",
                                        queued.len()
                                    ))),
                            )
                            .children(queued.into_iter().map(|item| {
                                let sid_rm = session_id.clone();
                                let qid = item.id.clone();
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(theme.overlay)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(12.0))
                                            .text_color(theme.text)
                                            .truncate()
                                            .child(SharedString::from(item.text)),
                                    )
                                    .child(
                                        btn_ghost(theme)
                                            .id(SharedString::from(format!("q-rm-{qid}")))
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                if let Some(list) =
                                                    this.store.queued.get_mut(&sid_rm)
                                                {
                                                    list.retain(|q| q.id != qid);
                                                }
                                                cx.notify();
                                            }))
                                            .child("✕"),
                                    )
                            })),
                    ),
            )
        })
        .child(
            div()
                .w_full()
                .px(px(20.0))
                .pb(px(14.0))
                .pt(px(4.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .flex_shrink_0()
                .when(app.mode_popover_open && !modes.is_empty(), |d| {
                    let prov_clone = provider.clone();
                    d.child(
                        div()
                            .w_full()
                            .max_w(px(820.0))
                            .p(px(8.0))
                            .rounded(theme.radius)
                            .bg(theme.overlay)
                            .border_1()
                            .border_color(theme.border_strong)
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children(modes.iter().map(|choice| {
                                let selected = choice.id == mode_id;
                                let p = prov_clone.clone();
                                let cid = choice.id;
                                div()
                                    .id(SharedString::from(format!("mode-choice-{cid}")))
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(theme.radius_sm)
                                    .cursor_pointer()
                                    .bg(if selected {
                                        theme.accent_soft
                                    } else {
                                        theme.surface
                                    })
                                    .border_1()
                                    .border_color(if selected {
                                        theme.accent
                                    } else {
                                        theme.border
                                    })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.store.update_active_options(|opts| {
                                            apply_mode_patch(&p, cid, opts);
                                        });
                                        this.mode_popover_open = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if selected {
                                                theme.accent
                                            } else {
                                                theme.text
                                            })
                                            .child(choice.label),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(theme.subtle)
                                            .child(choice.hint),
                                    )
                            })),
                    )
                })
                .when(app.effort_popover_open && !efforts.is_empty(), |d| {
                    d.child(
                        div()
                            .w_full()
                            .max_w(px(820.0))
                            .p(px(8.0))
                            .rounded(theme.radius)
                            .bg(theme.overlay)
                            .border_1()
                            .border_color(theme.border_strong)
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children(efforts.iter().map(|eff| {
                                let selected = eff == &current_effort;
                                let eff_owned = eff.clone();
                                div()
                                    .id(SharedString::from(format!("eff-choice-{eff}")))
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(theme.radius_sm)
                                    .cursor_pointer()
                                    .bg(if selected {
                                        theme.accent_soft
                                    } else {
                                        theme.surface
                                    })
                                    .border_1()
                                    .border_color(if selected {
                                        theme.accent
                                    } else {
                                        theme.border
                                    })
                                    .text_size(px(12.0))
                                    .text_color(if selected { theme.accent } else { theme.text })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        let next = eff_owned.clone();
                                        this.store.update_active_options(|opts| {
                                            opts.effort = Some(next);
                                        });
                                        this.effort_popover_open = false;
                                        cx.notify();
                                    }))
                                    .child(SharedString::from(eff.clone()))
                            })),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .max_w(px(820.0))
                        .p(px(10.0))
                        .rounded(theme.radius_lg)
                        .bg(theme.input)
                        .border_1()
                        .border_color(theme.border_strong)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .when(!app.attachments.is_empty(), |d| {
                            d.child(div().flex().flex_wrap().gap(px(6.0)).children(
                                app.attachments.iter().enumerate().map(|(i, path)| {
                                    div()
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded_full()
                                        .bg(theme.surface)
                                        .border_1()
                                        .border_color(theme.border)
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_size(px(11.0))
                                        .text_color(theme.muted)
                                        .child(SharedString::from(short_path(path)))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("att-rm-{i}")))
                                                .cursor_pointer()
                                                .hover(|s| s.text_color(theme.bad))
                                                .on_click(cx.listener(
                                                    move |this, _ev, _win, cx| {
                                                        if i < this.attachments.len() {
                                                            this.attachments.remove(i);
                                                            cx.notify();
                                                        }
                                                    },
                                                ))
                                                .child("✕"),
                                        )
                                }),
                            ))
                        })
                        .child(app.composer.clone())
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(5.0))
                                        .child(
                                            btn(theme)
                                                .id("composer-model-btn")
                                                .px(px(9.0))
                                                .py(px(4.0))
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.open_model_picker(cx);
                                                }))
                                                .child(provider_dot(&provider, 7.0))
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .child(SharedString::from(model_label)),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(theme.subtle)
                                                        .child("▾"),
                                                ),
                                        )
                                        .when(!modes.is_empty(), |row| {
                                            row.child(
                                                btn_ghost(theme)
                                                    .id("composer-mode-btn")
                                                    .bg(theme.surface)
                                                    .border_1()
                                                    .border_color(theme.border)
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        this.mode_popover_open =
                                                            !this.mode_popover_open;
                                                        this.effort_popover_open = false;
                                                        cx.notify();
                                                    }))
                                                    .child(format!("Modus: {mode_label}")),
                                            )
                                        })
                                        .when(!efforts.is_empty(), |row| {
                                            row.child(
                                                btn_ghost(theme)
                                                    .id("composer-effort-btn")
                                                    .bg(theme.surface)
                                                    .border_1()
                                                    .border_color(theme.border)
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        this.effort_popover_open =
                                                            !this.effort_popover_open;
                                                        this.mode_popover_open = false;
                                                        cx.notify();
                                                    }))
                                                    .child(format!("Effort: {current_effort}")),
                                            )
                                        })
                                        .when(meta.supports_direct, |row| {
                                            row.child(
                                                btn_ghost(theme)
                                                    .id("composer-chatmode-btn")
                                                    .bg(if chat_mode == "direct" {
                                                        theme.accent_soft
                                                    } else {
                                                        theme.surface
                                                    })
                                                    .text_color(if chat_mode == "direct" {
                                                        theme.accent
                                                    } else {
                                                        theme.muted
                                                    })
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        this.store.update_active_options(|opts| {
                                                            let next = if opts.chat_mode.as_deref()
                                                                == Some("direct")
                                                            {
                                                                "agent"
                                                            } else {
                                                                "direct"
                                                            };
                                                            opts.chat_mode = Some(next.to_owned());
                                                        });
                                                        cx.notify();
                                                    }))
                                                    .child(if chat_mode == "direct" {
                                                        "Direkt"
                                                    } else {
                                                        "Agent"
                                                    }),
                                            )
                                        })
                                        .when(meta.supports_ultracode, |row| {
                                            row.child(
                                                btn_ghost(theme)
                                                    .id("composer-ultracode-btn")
                                                    .bg(if ultracode {
                                                        theme.accent_soft
                                                    } else {
                                                        theme.surface
                                                    })
                                                    .text_color(if ultracode {
                                                        theme.accent
                                                    } else {
                                                        theme.muted
                                                    })
                                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                                        this.store.update_active_options(|opts| {
                                                            opts.ultracode = Some(
                                                                !opts.ultracode.unwrap_or(false),
                                                            );
                                                        });
                                                        cx.notify();
                                                    }))
                                                    .child("Ultra"),
                                            )
                                        })
                                        .child(
                                            btn_ghost(theme)
                                                .id("composer-cwd-btn")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.pick_cwd_for_active_chat(cx);
                                                }))
                                                .child(SharedString::from(format!(
                                                    "📁 {}",
                                                    if cwd_short.is_empty() {
                                                        "Ordner"
                                                    } else {
                                                        &cwd_short
                                                    }
                                                ))),
                                        )
                                        .child(
                                            btn_ghost(theme)
                                                .id("composer-attach-btn")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.pick_attachments(cx);
                                                }))
                                                .child("📎"),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .when_some(active_run_id, |d, run_id| {
                                            d.child(
                                                btn_danger(theme)
                                                    .id("composer-stop-btn")
                                                    .on_click(cx.listener(
                                                        move |this, _ev, _win, cx| {
                                                            this.stop_run(&run_id, cx);
                                                        },
                                                    ))
                                                    .child(tr(lang, "Stoppen")),
                                            )
                                        })
                                        .child(
                                            btn_primary(theme)
                                                .id("composer-send-btn")
                                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                                    this.submit_composer(cx);
                                                }))
                                                .child(if running {
                                                    tr(lang, "Einreihen")
                                                } else {
                                                    tr(lang, "Senden")
                                                }),
                                        ),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn render_empty_chat_hero(
    app: &QuorumApp,
    provider: &str,
    model_label: &str,
    cwd_short: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let prompts = [
        "Analysiere dieses Projekt und gib mir einen Architektur-Überblick.",
        "Finde Performance-Engpässe und schlage konkrete Optimierungen vor.",
        "Prüfe Git-Status, offene Änderungen und mögliche Bugs.",
    ];

    div()
        .w_full()
        .py(px(48.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.0))
        .child(quorum_logo(44.0))
        .child(
            div()
                .text_size(px(19.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child("Womit sollen wir starten?"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(badge(
                    theme,
                    format!("{} · {model_label}", provider_meta(provider).name),
                    theme.accent,
                    theme.accent_soft,
                ))
                .when(!cwd_short.is_empty(), |d| {
                    d.child(badge(
                        theme,
                        format!("📁 {cwd_short}"),
                        theme.muted,
                        theme.surface,
                    ))
                }),
        )
        .child(
            div()
                .w_full()
                .max_w(px(620.0))
                .pt(px(8.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(prompts.into_iter().enumerate().map(|(i, sample)| {
                    div()
                        .id(SharedString::from(format!("quick-prompt-{i}")))
                        .w_full()
                        .px(px(12.0))
                        .py(px(9.0))
                        .rounded(theme.radius)
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(theme.hover)
                                .border_color(theme.border_strong)
                                .text_color(theme.text)
                        })
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.composer.update(cx, |input, cx| {
                                input.set_text(sample, cx);
                            });
                            this.submit_composer(cx);
                        }))
                        .child(sample)
                })),
        )
        .into_any_element()
}

fn render_message(
    app: &QuorumApp,
    msg: &Message,
    session_running: bool,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let lang = app.lang;
    let is_user = msg.role == "user";

    if is_user {
        let user_text = msg
            .blocks
            .iter()
            .filter_map(|b| match b {
                crate::state::models::Block::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        return div()
            .w_full()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(px(640.0))
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(theme.radius_lg)
                    .bg(with_alpha(theme.accent, 0.16))
                    .border_1()
                    .border_color(with_alpha(theme.accent, 0.30))
                    .text_size(px(13.5))
                    .line_height(px(20.0))
                    .text_color(theme.text)
                    .child(SharedString::from(user_text)),
            )
            .into_any_element();
    }

    let prov = msg.provider.as_deref().unwrap_or("claude");
    let label = msg
        .model
        .clone()
        .unwrap_or_else(|| provider_meta(prov).name.to_owned());

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .child(provider_dot(prov, 7.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.muted)
                                .child(SharedString::from(label)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme.subtle)
                        .child(SharedString::from(format_ago(msg.created_at))),
                ),
        )
        .when_some(msg.compaction.as_ref(), |d, comp| {
            d.child(render_compaction(theme, comp))
        })
        .when(
            msg.blocks.is_empty() && msg.error.is_none() && session_running,
            |d| {
                d.child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.subtle)
                        .child(tr(lang, "Denkt nach …")),
                )
            },
        )
        .children(msg.blocks.iter().enumerate().map(|(bi, block)| {
            let key = format!("{}-{bi}", msg.id);
            let expanded = app.store.expanded_thinking.contains(&key);
            let toggle_key = key.clone();
            let entity = cx.entity().downgrade();
            render_block(theme, lang, block, key, expanded, move |_win, cx| {
                let _ = entity.update(cx, |this, cx| {
                    if !this.store.expanded_thinking.remove(&toggle_key) {
                        this.store.expanded_thinking.insert(toggle_key.clone());
                    }
                    cx.notify();
                });
            })
        }))
        .when_some(msg.error.clone(), |d, err| {
            d.child(
                div()
                    .w_full()
                    .px(px(11.0))
                    .py(px(8.0))
                    .rounded(theme.radius_sm)
                    .bg(theme.bad_soft)
                    .border_1()
                    .border_color(with_alpha(theme.bad, 0.35))
                    .text_size(px(12.0))
                    .text_color(theme.bad)
                    .child(SharedString::from(err)),
            )
        })
        .when_some(msg.usage.as_ref(), |d, usage| {
            d.child(render_usage_footer(theme, usage))
        })
        .into_any_element()
}

fn render_options_strip(
    app: &QuorumApp,
    session_id: &str,
    cx: &mut Context<QuorumApp>,
) -> AnyElement {
    let theme = &app.theme;
    let sid = session_id.to_owned();

    div()
        .w_full()
        .px(px(16.0))
        .py(px(10.0))
        .bg(theme.surface)
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w(px(220.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.subtle)
                        .child("System-Prompt"),
                )
                .child(app.system_prompt_input.clone()),
        )
        .child(
            div()
                .w(px(220.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.subtle)
                        .child("Zusatz-CLI-Argumente"),
                )
                .child(app.extra_args_input.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .pt(px(14.0))
                .child(
                    btn(theme)
                        .id("opt-save-btn")
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            let sp = this.system_prompt_input.read(cx).text().trim().to_owned();
                            let ea = this.extra_args_input.read(cx).text().trim().to_owned();
                            this.store.update_active_options(|opts| {
                                opts.system_prompt = if sp.is_empty() { None } else { Some(sp) };
                                opts.extra_args = if ea.is_empty() { None } else { Some(ea) };
                            });
                            this.set_toast("Chat-Optionen gespeichert.", cx);
                        }))
                        .child("Übernehmen"),
                )
                .child(
                    btn(theme)
                        .id("opt-compact-btn")
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.compact_chat(&sid, cx);
                        }))
                        .child("Kompaktieren"),
                ),
        )
        .into_any_element()
}

pub fn render_import_modal(app: &QuorumApp, cx: &mut Context<QuorumApp>) -> AnyElement {
    if !app.store.import_modal_open {
        return div().into_any_element();
    }
    let theme = &app.theme;
    div()
        .id("import-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(with_alpha(theme.base, 0.6))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|this, _ev, _win, cx| {
            this.store.import_modal_open = false;
            cx.notify();
        }))
        .child(
            island_float(theme)
                .id("import-modal-box")
                .w(px(600.0))
                .max_h(px(520.0))
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .on_click(|_ev, _win, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(
                                    "Verläufe importieren (Claude · Codex · Antigravity · Kimi)",
                                ),
                        )
                        .child(
                            btn_ghost(theme)
                                .id("import-close")
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.store.import_modal_open = false;
                                    cx.notify();
                                }))
                                .child("✕"),
                        ),
                )
                .child(
                    div()
                        .id("import-entries-scroll")
                        .flex_1()
                        .min_h(px(220.0))
                        .max_h(px(380.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .when(app.store.import_entries.is_empty(), |d| {
                            d.child(
                                div()
                                    .p(px(16.0))
                                    .text_size(px(12.5))
                                    .text_color(theme.subtle)
                                    .child("Keine externen Sitzungen gefunden."),
                            )
                        })
                        .children(app.store.import_entries.iter().take(60).map(|entry| {
                            let entry_clone = entry.clone();
                            div()
                                .w_full()
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(theme.radius_sm)
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(provider_dot(&entry.provider, 7.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_size(px(12.5))
                                                        .text_color(theme.text)
                                                        .truncate()
                                                        .child(SharedString::from(
                                                            entry.title.clone(),
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(theme.subtle)
                                                        .truncate()
                                                        .child(SharedString::from(
                                                            entry.cwd.clone(),
                                                        )),
                                                ),
                                        ),
                                )
                                .child(
                                    btn(theme)
                                        .id(SharedString::from(format!(
                                            "import-one-{}",
                                            entry.session_id
                                        )))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.import_single_entry(&entry_clone, cx);
                                        }))
                                        .child("Importieren"),
                                )
                        })),
                ),
        )
        .into_any_element()
}
