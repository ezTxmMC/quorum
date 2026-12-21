use super::QuorumApp;
use crate::i18n::Lang;
use crate::state::catalog::apply_mode_patch;
use crate::state::conversation::{
    ConversationParticipant, ConversationResult, ConversationSession, ConversationStatus,
    ConversationStyle, ConversationTurn, DurationPreset, MAX_PARTICIPANTS, MIN_PARTICIPANTS,
    NextConversationStep, ParticipantStance, build_synthesis_prompt, build_turn_prompt,
    conversation_title_from_topic, default_participants, evaluate_consensus,
    next_conversation_step, next_participant_color, parse_turn_response, slugify_filename,
    strip_live_markers,
};
use crate::state::models::ProviderOptions;
use crate::state::store::{Route, ToastTone, now_ms};
use crate::ui::text_input::TextInput;
use gpui::{ClipboardItem, Context, Entity, Focusable, ScrollHandle, Window};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConversationViewMode {
    #[default]
    Result,
    Split,
    Transcript,
    Raw,
}

pub struct ConversationUiState {
    pub view_mode: ConversationViewMode,
    pub show_toc: bool,
    pub focus_reader: bool,
    pub highlighted_heading: Option<usize>,
    pub picker_participant_id: Option<String>,
    pub picker_provider: String,
    pub editing_role_participant_id: Option<String>,
    pub expanded_thinking: HashSet<String>,
    pub topic_input: Entity<TextInput>,
    pub interject_input: Entity<TextInput>,
    pub role_input: Entity<TextInput>,
    pub custom_minutes_input: Entity<TextInput>,
    pub stream_scroll: ScrollHandle,
    pub result_scroll: ScrollHandle,
    pub last_timer_tick: Instant,
}

pub struct ActiveConversationRun {
    pub conversation_id: String,
    pub turn_id: String,
    pub is_synthesis: bool,
    pub consensus_reached: bool,
    pub reason: String,
    pub started_at: Instant,
    pub raw_text: String,
    pub thinking: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub error: Option<String>,
}

impl QuorumApp {
    pub fn open_conversation_route(&mut self, cx: &mut Context<Self>) {
        self.store.route = Route::Conversation;
        self.close_conversation_popovers(cx);
        if self.store.data.conversations.is_empty() {
            let cwd = self.active_conversation_default_cwd();
            self.store.create_conversation(cwd, self.lang);
            self.sync_conversation_inputs_from_active(cx);
            self.conv_ui.view_mode = ConversationViewMode::Transcript;
        } else if self.store.active_conversation_id.is_none()
            && let Some(first_id) = self.store.data.conversations.first().map(|c| c.id.clone())
        {
            self.select_conversation(&first_id, cx);
            return;
        } else {
            self.sync_conversation_inputs_from_active(cx);
            if let Some(conv) = self.store.active_conversation()
                && conv.participants.is_empty()
            {
                let defaults = default_participants(
                    &self.store.statuses,
                    &self.store.data.settings,
                    self.lang,
                );
                let synth_id = defaults.first().map(|p| p.id.clone());
                if let Some(active) = self.store.active_conversation_mut() {
                    active.participants = defaults;
                    active.synthesizer_participant_id = synth_id;
                }
            }
        }
        cx.notify();
    }

    fn active_conversation_default_cwd(&self) -> Option<String> {
        self.store
            .active_session()
            .map(|s| s.cwd.clone())
            .filter(|c| !c.is_empty())
            .or_else(|| {
                (!self.store.data.settings.default_cwd.is_empty())
                    .then(|| self.store.data.settings.default_cwd.clone())
            })
    }

    pub fn create_new_conversation(&mut self, cx: &mut Context<Self>) {
        self.close_conversation_popovers(cx);
        let cwd = self.active_conversation_default_cwd();
        self.store.create_conversation(cwd, self.lang);
        self.store.route = Route::Conversation;
        self.conv_ui.view_mode = ConversationViewMode::Transcript;
        self.conv_ui.focus_reader = false;
        self.conv_ui.highlighted_heading = None;
        self.sync_conversation_inputs_from_active(cx);
        cx.notify();
    }

    pub fn select_conversation(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.store.conversation(id).is_none() {
            return;
        }
        self.close_conversation_popovers(cx);
        self.store.active_conversation_id = Some(id.to_owned());
        self.store.route = Route::Conversation;
        self.conv_ui.focus_reader = false;
        self.conv_ui.highlighted_heading = None;
        if let Some(conv) = self.store.conversation(id) {
            self.conv_ui.view_mode =
                if conv.result.is_some() || conv.status == ConversationStatus::Synthesizing {
                    ConversationViewMode::Result
                } else {
                    ConversationViewMode::Transcript
                };
        }
        self.sync_conversation_inputs_from_active(cx);
        cx.notify();
    }

    pub fn delete_conversation(&mut self, id: &str, cx: &mut Context<Self>) {
        self.cancel_runs_for_conversation(id, cx);
        self.close_conversation_popovers(cx);
        self.store.delete_conversation(id);
        if self.store.data.conversations.is_empty() && self.store.route == Route::Conversation {
            let cwd = self.active_conversation_default_cwd();
            self.store.create_conversation(cwd, self.lang);
        }
        self.sync_conversation_inputs_from_active(cx);
        cx.notify();
    }

    pub fn duplicate_conversation(&mut self, id: &str, cx: &mut Context<Self>) {
        self.close_conversation_popovers(cx);
        if self.store.duplicate_conversation(id).is_some() {
            self.store.route = Route::Conversation;
            self.conv_ui.view_mode = ConversationViewMode::Transcript;
            self.conv_ui.focus_reader = false;
            self.sync_conversation_inputs_from_active(cx);
            cx.notify();
        }
    }

    fn sync_conversation_inputs_from_active(&mut self, cx: &mut Context<Self>) {
        let (topic, custom_mins) = self.store.active_conversation().map_or_default(|c| {
            let mins = c
                .duration_limit_secs
                .map_or_default(|s| (s / 60).max(1).to_string());
            (c.topic.clone(), mins)
        });
        self.conv_ui.topic_input.update(cx, |input, cx| {
            input.set_text(topic, cx);
        });
        self.conv_ui.custom_minutes_input.update(cx, |input, cx| {
            input.set_text(custom_mins, cx);
        });
        self.conv_ui.interject_input.update(cx, |input, cx| {
            input.set_text(String::new(), cx);
        });
    }

    pub fn close_conversation_popovers(&mut self, cx: &mut Context<Self>) {
        let changed = self.conv_ui.picker_participant_id.take().is_some()
            || self.conv_ui.editing_role_participant_id.take().is_some();
        if changed {
            cx.notify();
        }
    }

    pub fn on_conversation_topic_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        let lang = self.lang;
        if let Some(conv) = self.store.active_conversation_mut() {
            conv.topic = text.to_owned();
            if conv.status == ConversationStatus::Draft {
                conv.title = conversation_title_from_topic(text, lang);
            }
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
            cx.notify();
        }
    }

    pub fn set_conversation_preset(&mut self, preset: DurationPreset, cx: &mut Context<Self>) {
        if let Some(conv) = self.store.active_conversation_mut() {
            conv.apply_preset(preset);
            conv.updated_at = now_ms();
            let mins = conv
                .duration_limit_secs
                .map_or_default(|s| (s / 60).max(1).to_string());
            self.conv_ui.custom_minutes_input.update(cx, |input, cx| {
                input.set_text(mins, cx);
            });
            self.store.mark_conversations_dirty();
            cx.notify();
        }
    }

    pub fn apply_conversation_custom_minutes(&mut self, raw: &str, cx: &mut Context<Self>) {
        let trimmed = raw.trim();
        let Ok(mins) = trimmed.parse::<u64>() else {
            return;
        };
        if let Some(conv) = self.store.active_conversation_mut() {
            conv.duration_preset = DurationPreset::Custom;
            conv.duration_limit_secs = if mins == 0 {
                None
            } else {
                Some(mins.clamp(1, 180) * 60)
            };
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
            cx.notify();
        }
    }

    pub fn adjust_conversation_max_rounds(&mut self, delta: i32, cx: &mut Context<Self>) {
        if let Some(conv) = self.store.active_conversation_mut() {
            let next = (conv.max_rounds as i32 + delta).clamp(1, 20) as u32;
            conv.max_rounds = next;
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
            cx.notify();
        }
    }

    pub fn set_conversation_style(&mut self, style: ConversationStyle, cx: &mut Context<Self>) {
        if let Some(conv) = self.store.active_conversation_mut() {
            conv.style = style;
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
            cx.notify();
        }
    }

    pub fn toggle_conversation_early_consensus(&mut self, cx: &mut Context<Self>) {
        if let Some(conv) = self.store.active_conversation_mut() {
            conv.early_consensus = !conv.early_consensus;
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
            cx.notify();
        }
    }

    pub fn toggle_conversation_project_context(&mut self, cx: &mut Context<Self>) {
        if let Some(conv) = self.store.active_conversation_mut() {
            conv.include_project_context = !conv.include_project_context;
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
            cx.notify();
        }
    }

    pub fn open_conversation_model_picker(
        &mut self,
        target_id: String,
        initial_provider: String,
        cx: &mut Context<Self>,
    ) {
        if self.conv_ui.picker_participant_id.as_deref() == Some(target_id.as_str()) {
            self.conv_ui.picker_participant_id = None;
        } else {
            self.conv_ui.editing_role_participant_id = None;
            self.conv_ui.picker_participant_id = Some(target_id);
            self.conv_ui.picker_provider = initial_provider;
        }
        cx.notify();
    }

    pub fn select_conversation_picker_provider(
        &mut self,
        provider: String,
        cx: &mut Context<Self>,
    ) {
        self.conv_ui.picker_provider = provider;
        cx.notify();
    }

    pub fn pick_conversation_participant_model(
        &mut self,
        target_id: &str,
        provider: String,
        model_id: String,
        label: String,
        cx: &mut Context<Self>,
    ) {
        let lang = self.lang;
        if let Some(conv) = self.store.active_conversation_mut() {
            if target_id == "__new__" {
                if conv.participants.len() >= MAX_PARTICIPANTS {
                    self.set_toast_tone(
                        if lang == Lang::En {
                            "Maximum 6 models per discussion."
                        } else {
                            "Maximal 6 Modelle pro Diskussion."
                        },
                        ToastTone::Info,
                        cx,
                    );
                    self.conv_ui.picker_participant_id = None;
                    cx.notify();
                    return;
                }
                let idx = conv.participants.len();
                let color_hex = next_participant_color(&conv.participants);
                let suggested_roles: &[(&str, &str)] = &[
                    ("Architekt", "Architect"),
                    ("Kritiker", "Critic"),
                    ("Pragmatiker", "Pragmatist"),
                    ("Visionär", "Visionary"),
                    ("Sicherheit", "Security"),
                    ("Nutzer-Fokus", "User Advocate"),
                ];
                let (de_role, en_role) = suggested_roles[idx % suggested_roles.len()];
                let role = if lang == Lang::En { en_role } else { de_role }.to_owned();
                conv.participants.push(ConversationParticipant {
                    id: Uuid::new_v4().to_string(),
                    name: label,
                    provider,
                    model: model_id,
                    effort: None,
                    role,
                    color_hex,
                });
            } else if let Some(p) = conv.participants.iter_mut().find(|p| p.id == target_id) {
                p.provider = provider;
                p.model = model_id;
                p.name = label;
                p.effort = None;
            }
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
        }
        self.conv_ui.picker_participant_id = None;
        cx.notify();
    }

    pub fn remove_conversation_participant(&mut self, pid: &str, cx: &mut Context<Self>) {
        if let Some(conv) = self.store.active_conversation_mut() {
            if conv.participants.len() <= MIN_PARTICIPANTS {
                self.set_toast_tone(
                    if self.lang == Lang::En {
                        "At least 2 models are required."
                    } else {
                        "Mindestens 2 Modelle sind erforderlich."
                    },
                    ToastTone::Info,
                    cx,
                );
                return;
            }
            conv.participants.retain(|p| p.id != pid);
            if conv.synthesizer_participant_id.as_deref() == Some(pid) {
                conv.synthesizer_participant_id = conv.participants.first().map(|p| p.id.clone());
            }
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
            cx.notify();
        }
    }

    pub fn begin_edit_participant_role(
        &mut self,
        pid: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .store
            .active_conversation()
            .and_then(|c| c.participants.iter().find(|p| p.id == pid))
            .map_or_default(|p| p.role.clone());
        self.conv_ui.picker_participant_id = None;
        self.conv_ui.editing_role_participant_id = Some(pid);
        self.conv_ui.role_input.update(cx, |input, cx| {
            input.set_text(current, cx);
        });
        let focus = self.conv_ui.role_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn commit_participant_role(&mut self, cx: &mut Context<Self>) {
        let Some(pid) = self.conv_ui.editing_role_participant_id.take() else {
            return;
        };
        let role = self.conv_ui.role_input.read(cx).text().trim().to_owned();
        self.set_participant_role(&pid, role, cx);
    }

    pub fn set_participant_role(&mut self, pid: &str, role: String, cx: &mut Context<Self>) {
        if let Some(conv) = self.store.active_conversation_mut()
            && let Some(p) = conv.participants.iter_mut().find(|p| p.id == pid)
        {
            p.role = role;
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
        }
        self.conv_ui.editing_role_participant_id = None;
        cx.notify();
    }

    pub fn set_conversation_synthesizer(&mut self, pid: String, cx: &mut Context<Self>) {
        if let Some(conv) = self.store.active_conversation_mut() {
            conv.synthesizer_participant_id = Some(pid);
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
            cx.notify();
        }
    }

    pub fn set_conversation_view_mode(
        &mut self,
        mode: ConversationViewMode,
        cx: &mut Context<Self>,
    ) {
        self.conv_ui.view_mode = mode;
        if mode != ConversationViewMode::Result {
            self.conv_ui.focus_reader = false;
        }
        cx.notify();
    }

    pub fn toggle_conversation_toc(&mut self, cx: &mut Context<Self>) {
        self.conv_ui.show_toc = !self.conv_ui.show_toc;
        cx.notify();
    }

    pub fn toggle_conversation_focus_reader(&mut self, cx: &mut Context<Self>) {
        self.conv_ui.focus_reader = !self.conv_ui.focus_reader;
        cx.notify();
    }

    pub fn highlight_conversation_heading(&mut self, node_index: usize, cx: &mut Context<Self>) {
        self.conv_ui.highlighted_heading = Some(node_index);
        cx.notify();
    }

    pub fn toggle_conversation_turn_thinking(&mut self, turn_id: String, cx: &mut Context<Self>) {
        if !self.conv_ui.expanded_thinking.remove(&turn_id) {
            self.conv_ui.expanded_thinking.insert(turn_id);
        }
        cx.notify();
    }

    pub fn start_or_resume_conversation(&mut self, cx: &mut Context<Self>) {
        self.close_conversation_popovers(cx);
        let typed_topic = self.conv_ui.topic_input.read(cx).text().trim().to_owned();
        let Some(conv_id) = self.store.active_conversation_id.clone() else {
            return;
        };
        let lang = self.lang;

        let validation_err = {
            let Some(conv) = self.store.conversation_mut(&conv_id) else {
                return;
            };
            if conv.status == ConversationStatus::Draft && !typed_topic.is_empty() {
                conv.topic = typed_topic;
            }
            if conv.topic.trim().is_empty() {
                Some(if lang == Lang::En {
                    "Please enter a discussion topic first."
                } else {
                    "Bitte zuerst ein Diskussionsthema eingeben."
                })
            } else if conv.participants.len() < MIN_PARTICIPANTS {
                Some(if lang == Lang::En {
                    "Please add at least 2 AI models."
                } else {
                    "Bitte mindestens 2 KI-Modelle auswählen."
                })
            } else {
                conv.title = conversation_title_from_topic(&conv.topic, lang);
                let reopening_settled = conv.status == ConversationStatus::Completed
                    || (conv.status == ConversationStatus::Paused
                        && evaluate_consensus(conv).reached);
                if reopening_settled {
                    // Start a fresh consensus epoch so every participant discusses again instead
                    // of immediately re-triggering single-author synthesis from prior agreement.
                    conv.consensus_epoch_turn = conv.turns.len();
                    conv.max_rounds = (conv.completed_rounds() + 2)
                        .max(conv.max_rounds + 2)
                        .min(30);
                    if let Some(limit) = conv.duration_limit_secs
                        && limit.saturating_sub(conv.elapsed_secs) < 120
                    {
                        let extra = conv
                            .duration_preset
                            .duration_secs()
                            .unwrap_or(180)
                            .clamp(120, 300);
                        conv.duration_limit_secs = Some(conv.elapsed_secs + extra);
                    }
                }
                conv.status = ConversationStatus::Running;
                conv.last_error = None;
                conv.updated_at = now_ms();
                None
            }
        };

        if let Some(msg) = validation_err {
            self.set_toast_tone(msg, ToastTone::Warn, cx);
            return;
        }

        self.conv_ui.last_timer_tick = Instant::now();
        if self.conv_ui.view_mode != ConversationViewMode::Split {
            self.conv_ui.view_mode = ConversationViewMode::Transcript;
        }
        self.conv_ui.focus_reader = false;
        self.store.mark_conversations_dirty();
        self.advance_conversation(&conv_id, cx);
        cx.notify();
    }

    pub fn pause_conversation(&mut self, cx: &mut Context<Self>) {
        let Some(conv_id) = self.store.active_conversation_id.clone() else {
            return;
        };
        self.cancel_runs_for_conversation(&conv_id, cx);
        if let Some(conv) = self.store.conversation_mut(&conv_id) {
            // Drop any empty placeholder turn that hadn't emitted text yet.
            if conv
                .turns
                .last()
                .is_some_and(|t| !t.is_moderator() && t.text.trim().is_empty() && t.error.is_none())
            {
                conv.turns.pop();
            }
            conv.status = if conv.turns.is_empty() {
                ConversationStatus::Draft
            } else {
                ConversationStatus::Paused
            };
            conv.active_participant_index = None;
            conv.updated_at = now_ms();
            self.store.mark_conversations_dirty();
        }
        cx.notify();
    }

    pub fn force_synthesize_conversation(&mut self, cx: &mut Context<Self>) {
        let Some(conv_id) = self.store.active_conversation_id.clone() else {
            return;
        };
        self.cancel_runs_for_conversation(&conv_id, cx);
        let (has_turns, consensus_reached) =
            {
                let Some(conv) = self.store.conversation_mut(&conv_id) else {
                    return;
                };
                if conv.turns.last().is_some_and(|t| {
                    !t.is_moderator() && t.text.trim().is_empty() && t.error.is_none()
                }) {
                    conv.turns.pop();
                }
                let snap = evaluate_consensus(conv);
                (!conv.turns.is_empty(), snap.reached)
            };
        if !has_turns {
            self.set_toast_tone(
                if self.lang == Lang::En {
                    "Start the discussion first before synthesizing."
                } else {
                    "Starte erst die Diskussion, bevor ein Ergebnis erstellt wird."
                },
                ToastTone::Info,
                cx,
            );
            return;
        }
        let reason = if self.lang == Lang::En {
            "Manually synthesized".to_owned()
        } else {
            "Manuell zusammengefasst".to_owned()
        };
        self.spawn_conversation_synthesis(&conv_id, consensus_reached, reason, cx);
    }

    pub fn interject_conversation(&mut self, cx: &mut Context<Self>) {
        let text = self
            .conv_ui
            .interject_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        if text.is_empty() {
            return;
        }
        let Some(conv_id) = self.store.active_conversation_id.clone() else {
            return;
        };
        self.conv_ui.interject_input.update(cx, |input, cx| {
            input.set_text(String::new(), cx);
        });

        let (cancel_in_flight, drop_empty_pending) =
            self.store
                .conversation(&conv_id)
                .map_or((false, false), |conv| {
                    let synth_active = conv.status == ConversationStatus::Synthesizing;
                    let waiting_empty_turn = conv.status == ConversationStatus::Running
                        && conv.turns.last().is_some_and(|t| {
                            !t.is_moderator() && t.text.trim().is_empty() && t.error.is_none()
                        });
                    (synth_active || waiting_empty_turn, waiting_empty_turn)
                });

        if cancel_in_flight {
            self.cancel_runs_for_conversation(&conv_id, cx);
        }

        let should_resume = {
            let Some(conv) = self.store.conversation_mut(&conv_id) else {
                return;
            };
            if drop_empty_pending
                && conv.turns.last().is_some_and(|t| {
                    !t.is_moderator() && t.text.trim().is_empty() && t.error.is_none()
                })
            {
                conv.turns.pop();
            }
            if cancel_in_flight {
                conv.active_participant_index = None;
                conv.status = ConversationStatus::Paused;
            }
            let turn = ConversationTurn {
                id: Uuid::new_v4().to_string(),
                round: conv.current_round.max(1),
                participant_id: None,
                speaker_name: if self.lang == Lang::En {
                    "Moderator".to_owned()
                } else {
                    "Moderator (Du)".to_owned()
                },
                speaker_role: if self.lang == Lang::En {
                    "Interjection".to_owned()
                } else {
                    "Einwurf".to_owned()
                },
                provider: String::new(),
                model: String::new(),
                color_hex: 0x38BDF8,
                text,
                thinking: String::new(),
                stance: ParticipantStance::Pending,
                consensus_ready: false,
                created_at: now_ms(),
                duration_ms: 0,
                input_tokens: 0,
                output_tokens: 0,
                error: None,
            };
            conv.turns.push(turn);
            // Reset consensus epoch and ensure enough rounds/time so the whole group discusses
            // the new moderator input together before synthesizing again.
            conv.consensus_epoch_turn = conv.turns.len();
            let min_rounds_needed = (conv.completed_rounds() + 2).min(30);
            if conv.max_rounds < min_rounds_needed {
                conv.max_rounds = min_rounds_needed;
            }
            if let Some(limit) = conv.duration_limit_secs
                && limit.saturating_sub(conv.elapsed_secs) < 120
            {
                let extra = conv
                    .duration_preset
                    .duration_secs()
                    .unwrap_or(180)
                    .clamp(120, 300);
                conv.duration_limit_secs = Some(conv.elapsed_secs + extra);
            }
            conv.updated_at = now_ms();
            matches!(
                conv.status,
                ConversationStatus::Paused
                    | ConversationStatus::Completed
                    | ConversationStatus::Error
                    | ConversationStatus::Synthesizing
            )
        };

        self.store.mark_conversations_dirty();
        self.conv_ui.stream_scroll.scroll_to_bottom();
        if should_resume {
            self.start_or_resume_conversation(cx);
        } else {
            cx.notify();
        }
    }

    fn cancel_runs_for_conversation(&mut self, conv_id: &str, cx: &mut Context<Self>) {
        let run_ids: Vec<String> = self
            .conversation_runs
            .iter()
            .filter(|(_, run)| run.conversation_id == conv_id)
            .map(|(rid, _)| rid.clone())
            .collect();
        for rid in run_ids {
            self.conversation_runs.remove(&rid);
            let backend = Arc::clone(&self.backend);
            cx.spawn(async move |_this, _cx| {
                let _ = backend
                    .call_async("hub:cancel", &[Value::String(rid)])
                    .await;
            })
            .detach();
        }
    }

    fn advance_conversation(&mut self, conv_id: &str, cx: &mut Context<Self>) {
        let step = {
            let Some(conv) = self.store.conversation(conv_id) else {
                return;
            };
            if conv.status != ConversationStatus::Running {
                return;
            }
            next_conversation_step(conv, conv.elapsed_secs, self.lang)
        };
        match step {
            NextConversationStep::Speak {
                round,
                participant_index,
            } => {
                self.spawn_conversation_turn(conv_id, round, participant_index, cx);
            }
            NextConversationStep::Synthesize {
                consensus_reached,
                reason,
            } => {
                self.spawn_conversation_synthesis(conv_id, consensus_reached, reason, cx);
            }
        }
    }

    fn build_conversation_provider_options(
        &self,
        conv: &ConversationSession,
        participant: &ConversationParticipant,
    ) -> ProviderOptions {
        let mut opts = self
            .store
            .data
            .settings
            .provider_defaults
            .get(&participant.provider)
            .cloned()
            .unwrap_or_default();
        opts.model = Some(participant.model.clone());
        opts.effort = participant.effort.clone();
        opts.ephemeral = Some(true);
        if conv.include_project_context {
            opts.chat_mode = Some("coding".to_owned());
            let readonly_mode = match participant.provider.as_str() {
                "antigravity" => "review",
                "acp" => "readonly",
                _ => "plan",
            };
            apply_mode_patch(&participant.provider, readonly_mode, &mut opts);
        } else {
            opts.chat_mode = Some("text".to_owned());
            opts.extra.insert("maxTurns".to_owned(), json!(1));
        }
        opts
    }

    fn spawn_conversation_turn(
        &mut self,
        conv_id: &str,
        round: u32,
        participant_index: usize,
        cx: &mut Context<Self>,
    ) {
        let (participant, prompt, cwd, opts) = {
            let Some(conv) = self.store.conversation(conv_id) else {
                return;
            };
            let Some(p) = conv.participants.get(participant_index).cloned() else {
                return;
            };
            let prompt = build_turn_prompt(conv, &p, round, conv.elapsed_secs, self.lang);
            let cwd = conv
                .cwd
                .clone()
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| self.store.data.settings.default_cwd.clone());
            let opts = self.build_conversation_provider_options(conv, &p);
            (p, prompt, cwd, opts)
        };

        let turn_id = Uuid::new_v4().to_string();
        let run_id = format!("conv-turn-{}", Uuid::new_v4());

        if let Some(conv) = self.store.conversation_mut(conv_id) {
            conv.current_round = round;
            conv.active_participant_index = Some(participant_index);
            conv.turns.push(ConversationTurn {
                id: turn_id.clone(),
                round,
                participant_id: Some(participant.id.clone()),
                speaker_name: participant.name.clone(),
                speaker_role: participant.role.clone(),
                provider: participant.provider.clone(),
                model: participant.model.clone(),
                color_hex: participant.color_hex,
                created_at: now_ms(),
                ..Default::default()
            });
            conv.updated_at = now_ms();
        }
        self.store.mark_conversations_dirty();

        self.conversation_runs.insert(
            run_id.clone(),
            ActiveConversationRun {
                conversation_id: conv_id.to_owned(),
                turn_id,
                is_synthesis: false,
                consensus_reached: false,
                reason: String::new(),
                started_at: Instant::now(),
                raw_text: String::new(),
                thinking: String::new(),
                input_tokens: 0,
                output_tokens: 0,
                error: None,
            },
        );

        let req = json!({
            "runId": run_id,
            "provider": participant.provider,
            "cwd": cwd,
            "prompt": prompt,
            "options": opts,
        });
        let run_id_err = run_id.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("hub:run", &[req]).await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.finish_conversation_run(&run_id_err, false, Some(err), cx);
                });
            }
        })
        .detach();

        if self.store.active_conversation_id.as_deref() == Some(conv_id) {
            self.conv_ui.stream_scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    fn spawn_conversation_synthesis(
        &mut self,
        conv_id: &str,
        consensus_reached: bool,
        reason: String,
        cx: &mut Context<Self>,
    ) {
        let (synthesizer, prompt, cwd, opts) = {
            let Some(conv) = self.store.conversation(conv_id) else {
                return;
            };
            let Some(synth) = conv.synthesizer().cloned() else {
                return;
            };
            let prompt = build_synthesis_prompt(conv, consensus_reached, &reason, self.lang);
            let cwd = conv
                .cwd
                .clone()
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| self.store.data.settings.default_cwd.clone());
            let mut opts = self.build_conversation_provider_options(conv, &synth);
            opts.chat_mode = Some("text".to_owned());
            opts.extra.insert("maxTurns".to_owned(), json!(1));
            (synth, prompt, cwd, opts)
        };

        let run_id = format!("conv-synth-{}", Uuid::new_v4());
        if let Some(conv) = self.store.conversation_mut(conv_id) {
            conv.status = ConversationStatus::Synthesizing;
            conv.active_participant_index = None;
            conv.last_error = None;
            conv.result = Some(ConversationResult {
                markdown: String::new(),
                synthesizer_name: synthesizer.name.clone(),
                synthesizer_provider: synthesizer.provider.clone(),
                synthesizer_model: synthesizer.model.clone(),
                consensus_reached,
                reason: reason.clone(),
                generated_at: now_ms(),
                duration_ms: 0,
                input_tokens: 0,
                output_tokens: 0,
            });
            conv.updated_at = now_ms();
        }
        if self.store.active_conversation_id.as_deref() == Some(conv_id) {
            self.conv_ui.view_mode = ConversationViewMode::Result;
            self.conv_ui.highlighted_heading = None;
        }
        self.store.mark_conversations_dirty();

        self.conversation_runs.insert(
            run_id.clone(),
            ActiveConversationRun {
                conversation_id: conv_id.to_owned(),
                turn_id: "synthesis".to_owned(),
                is_synthesis: true,
                consensus_reached,
                reason,
                started_at: Instant::now(),
                raw_text: String::new(),
                thinking: String::new(),
                input_tokens: 0,
                output_tokens: 0,
                error: None,
            },
        );

        let req = json!({
            "runId": run_id,
            "provider": synthesizer.provider,
            "cwd": cwd,
            "prompt": prompt,
            "options": opts,
        });
        let run_id_err = run_id.clone();
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            let res = backend.call_async("hub:run", &[req]).await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.finish_conversation_run(&run_id_err, false, Some(err), cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn handle_conversation_event(
        &mut self,
        run_id: &str,
        event: &Value,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(run) = self.conversation_runs.get_mut(run_id) else {
            return false;
        };

        let kind = event["type"].as_str().unwrap_or_default();
        match kind {
            "text" => {
                if let Some(delta) = event["delta"].as_str() {
                    run.raw_text.push_str(delta);
                }
            }
            "text_delta" => {
                if let Some(delta) = event["text"].as_str() {
                    run.raw_text.push_str(delta);
                }
            }
            "text_full" => {
                if let Some(full) = event["text"].as_str() {
                    run.raw_text = full.to_owned();
                }
            }
            "thinking" => {
                if let Some(delta) = event["delta"].as_str().or_else(|| event["text"].as_str()) {
                    run.thinking.push_str(delta);
                }
            }
            "usage" => {
                if let Some(inp) = event["inputTokens"].as_u64() {
                    run.input_tokens = run.input_tokens.max(inp);
                }
                if let Some(out) = event["outputTokens"].as_u64() {
                    run.output_tokens = run.output_tokens.max(out);
                }
            }
            "notice" => {
                if event["level"].as_str() == Some("error")
                    && let Some(msg) = event["text"].as_str()
                {
                    run.error = Some(msg.to_owned());
                }
            }
            "done" => {
                let ok = event["ok"].as_bool().unwrap_or(true);
                let err = event["error"].as_str().map(ToOwned::to_owned);
                self.finish_conversation_run(run_id, ok, err, cx);
                return true;
            }
            _ => return false,
        }

        let conv_id = run.conversation_id.clone();
        let turn_id = run.turn_id.clone();
        let is_synthesis = run.is_synthesis;
        let live_text = if is_synthesis {
            run.raw_text.clone()
        } else {
            strip_live_markers(&run.raw_text)
        };
        let live_thinking = run.thinking.clone();

        if let Some(conv) = self.store.conversation_mut(&conv_id) {
            if is_synthesis {
                if let Some(ref mut result) = conv.result {
                    result.markdown = live_text;
                }
            } else if let Some(turn) = conv.turns.iter_mut().find(|t| t.id == turn_id) {
                turn.text = live_text;
                turn.thinking = live_thinking;
            }
        }
        if self.store.active_conversation_id.as_deref() == Some(conv_id.as_str()) && !is_synthesis {
            self.conv_ui.stream_scroll.scroll_to_bottom();
        }
        true
    }

    fn finish_conversation_run(
        &mut self,
        run_id: &str,
        ok: bool,
        err: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self.conversation_runs.remove(run_id) else {
            return;
        };
        let duration_ms = run.started_at.elapsed().as_millis() as u64;
        let final_err = err.or(run.error);

        if run.is_synthesis {
            let clean_md = parse_turn_response(&run.raw_text).clean_text;
            let failed = !ok && clean_md.trim().is_empty();
            if let Some(conv) = self.store.conversation_mut(&run.conversation_id) {
                if failed {
                    conv.status = ConversationStatus::Error;
                    conv.last_error = final_err.clone().or_else(|| {
                        Some(if self.lang == Lang::En {
                            "Synthesis produced no output.".to_owned()
                        } else {
                            "Ergebnis-Synthese lieferte keine Ausgabe.".to_owned()
                        })
                    });
                } else {
                    if let Some(ref mut res) = conv.result {
                        res.markdown = clean_md;
                        res.consensus_reached = run.consensus_reached;
                        res.reason = run.reason;
                        res.generated_at = now_ms();
                        res.duration_ms = duration_ms;
                        res.input_tokens = run.input_tokens;
                        res.output_tokens = run.output_tokens;
                    }
                    conv.status = ConversationStatus::Completed;
                    conv.last_error = None;
                }
                conv.active_participant_index = None;
                conv.updated_at = now_ms();
            }
            self.store.mark_conversations_dirty();
            if failed {
                if let Some(msg) = final_err {
                    self.set_toast_tone(msg, ToastTone::Bad, cx);
                }
            } else {
                self.set_toast_tone(
                    if self.lang == Lang::En {
                        "Markdown result ready."
                    } else {
                        "Markdown-Ergebnis fertiggestellt."
                    },
                    ToastTone::Ok,
                    cx,
                );
            }
            cx.notify();
            return;
        }

        let parsed = parse_turn_response(&run.raw_text);
        let turn_failed = !ok && parsed.clean_text.trim().is_empty();
        let mut consecutive_failures = 0usize;
        let mut should_continue = false;

        if let Some(conv) = self.store.conversation_mut(&run.conversation_id) {
            if let Some(turn) = conv.turns.iter_mut().find(|t| t.id == run.turn_id) {
                turn.text = parsed.clean_text;
                turn.thinking = run.thinking;
                turn.stance = if turn_failed {
                    ParticipantStance::Pending
                } else if parsed.stance == ParticipantStance::Pending {
                    ParticipantStance::Partial
                } else {
                    parsed.stance
                };
                turn.consensus_ready = parsed.consensus_ready;
                turn.duration_ms = duration_ms;
                turn.input_tokens = run.input_tokens;
                turn.output_tokens = run.output_tokens;
                if turn_failed {
                    turn.error = final_err.clone().or_else(|| {
                        Some(if self.lang == Lang::En {
                            "Model returned no response.".to_owned()
                        } else {
                            "Modell lieferte keine Antwort.".to_owned()
                        })
                    });
                }
            }
            conv.active_participant_index = None;
            conv.updated_at = now_ms();

            consecutive_failures = conv
                .turns
                .iter()
                .rev()
                .take_while(|t| t.error.is_some())
                .count();
            if consecutive_failures >= 2 {
                conv.status = ConversationStatus::Paused;
                conv.last_error = final_err.clone();
            } else {
                should_continue = conv.status == ConversationStatus::Running;
            }
        }

        self.store.mark_conversations_dirty();
        if consecutive_failures >= 2 {
            self.set_toast_tone(
                if self.lang == Lang::En {
                    "Discussion paused after repeated model errors."
                } else {
                    "Diskussion nach wiederholten Modellfehlern pausiert."
                },
                ToastTone::Warn,
                cx,
            );
        } else if should_continue {
            self.advance_conversation(&run.conversation_id, cx);
        }
        cx.notify();
    }

    pub(super) fn tick_active_conversations(&mut self) -> bool {
        let has_running = self
            .store
            .data
            .conversations
            .iter()
            .any(|c| c.status == ConversationStatus::Running);
        if !has_running {
            return false;
        }
        if self.conv_ui.last_timer_tick.elapsed() < Duration::from_secs(1) {
            return false;
        }
        let delta = self.conv_ui.last_timer_tick.elapsed().as_secs().min(5);
        self.conv_ui.last_timer_tick = Instant::now();
        for conv in &mut self.store.data.conversations {
            if conv.status == ConversationStatus::Running {
                conv.elapsed_secs = conv.elapsed_secs.saturating_add(delta);
            }
        }
        true
    }

    pub fn copy_conversation_markdown(&mut self, cx: &mut Context<Self>) {
        let Some(md) = self
            .store
            .active_conversation()
            .and_then(|c| c.result.as_ref())
            .map(|r| r.markdown.clone())
            .filter(|m| !m.trim().is_empty())
        else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(md));
        self.set_toast_tone(
            if self.lang == Lang::En {
                "Markdown copied to clipboard."
            } else {
                "Markdown in Zwischenablage kopiert."
            },
            ToastTone::Ok,
            cx,
        );
    }

    pub fn export_conversation_markdown(&mut self, cx: &mut Context<Self>) {
        let Some((title, md, cwd)) = self.store.active_conversation().and_then(|c| {
            let res = c.result.as_ref()?;
            if res.markdown.trim().is_empty() {
                return None;
            }
            Some((c.title.clone(), res.markdown.clone(), c.cwd.clone()))
        }) else {
            return;
        };

        let base_dir = cwd
            .filter(|d| !d.is_empty() && PathBuf::from(d).is_dir())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| {
                    let dl = PathBuf::from(&h).join("Downloads");
                    if dl.is_dir() { dl } else { PathBuf::from(h) }
                })
            })
            .unwrap_or_else(|| PathBuf::from("."));

        let slug = slugify_filename(&title);
        let mut target = base_dir.join(format!("{slug}.md"));
        for suffix in 2..=99 {
            if !target.exists() {
                break;
            }
            target = base_dir.join(format!("{slug}-{suffix}.md"));
        }

        match std::fs::write(&target, md) {
            Ok(()) => {
                let shown = target.to_string_lossy().into_owned();
                self.set_toast_tone(
                    if self.lang == Lang::En {
                        format!("Exported to {shown}")
                    } else {
                        format!("Gespeichert unter {shown}")
                    },
                    ToastTone::Ok,
                    cx,
                );
            }
            Err(err) => {
                self.set_toast_tone(
                    if self.lang == Lang::En {
                        format!("Export failed: {err}")
                    } else {
                        format!("Export fehlgeschlagen: {err}")
                    },
                    ToastTone::Bad,
                    cx,
                );
            }
        }
    }

    pub fn open_conversation_result_in_chat(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((title, md, cwd)) = self.store.active_conversation().and_then(|c| {
            let res = c.result.as_ref()?;
            if res.markdown.trim().is_empty() {
                return None;
            }
            Some((c.title.clone(), res.markdown.clone(), c.cwd.clone()))
        }) else {
            return;
        };

        let seed = if self.lang == Lang::En {
            format!("Follow up on our multi-model discussion \"{title}\":\n\n{md}\n\nNext step: ")
        } else {
            format!(
                "Basierend auf unserer Multi-Modell-Diskussion „{title}“:\n\n{md}\n\nNächster Schritt: "
            )
        };
        self.new_chat(cwd, None, cx);
        self.composer.update(cx, |input, cx| {
            input.set_text(seed, cx);
        });
        self.focus_composer(window, cx);
        cx.notify();
    }
}
