use super::{PopoutTermEvent, QuorumApp, TermOp};
use crate::shell::window_state;
use crate::state::{
    backend::BackendEvent,
    models::RemoteHostStatus,
    queue::EventReceiver,
    remote_client::RemoteClientEvent,
    store::{Route, ToastTone, now_ms},
    usage::prime_local_utc_offset,
};
use crate::views::threed::{ThreeDTab, ThreeDViewMode};
use gpui::Context;
use serde_json::Value;
use std::{
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};

impl QuorumApp {
    pub(super) fn start_backend_listener(
        &self,
        rx: EventReceiver<BackendEvent>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut last_notify = Instant::now() - Duration::from_millis(32);
            let mut pending_notify = false;
            while let Some(batch) = rx.recv_batch().await {
                let mut immediate = false;
                let mut any_dirty = false;
                let alive = this
                    .update(cx, |app, cx| {
                        for ev in batch {
                            let is_stream = matches!(
                                ev.channel.as_str(),
                                "term:data" | "hub:batch" | "chat:event"
                            ) && !event_marks_completion(&ev.payload);
                            if app.handle_backend_event(ev, cx) {
                                any_dirty = true;
                                if !is_stream {
                                    immediate = true;
                                }
                            }
                        }
                        if any_dirty
                            && (immediate || last_notify.elapsed() >= Duration::from_millis(16))
                        {
                            last_notify = Instant::now();
                            pending_notify = false;
                            cx.notify();
                        } else if any_dirty {
                            pending_notify = true;
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                if pending_notify {
                    let wait = Duration::from_millis(16).saturating_sub(last_notify.elapsed());
                    if !wait.is_zero() {
                        cx.background_executor().timer(wait).await;
                    }
                    let ok = this
                        .update(cx, |_app, cx| {
                            last_notify = Instant::now();
                            pending_notify = false;
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    pub(super) fn start_remote_listener(
        &self,
        rx: EventReceiver<RemoteClientEvent>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut last_notify = Instant::now() - Duration::from_millis(32);
            while let Some(batch) = rx.recv_batch().await {
                let wait = Duration::from_millis(16).saturating_sub(last_notify.elapsed());
                if !wait.is_zero() {
                    cx.background_executor().timer(wait).await;
                }
                let alive = this
                    .update(cx, |app, cx| {
                        for ev in batch {
                            app.handle_remote_client_event(ev);
                        }
                        last_notify = Instant::now();
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn start_housekeeping_loop(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            // Let initial startup frames settle before running background housekeeping ticks.
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            loop {
                let next_delay = this
                    .update(cx, |app, cx| app.housekeeping_tick(cx))
                    .unwrap_or(Duration::ZERO);
                if next_delay.is_zero() {
                    break;
                }
                cx.background_executor().timer(next_delay).await;
            }
        })
        .detach();
    }

    fn housekeeping_tick(&mut self, cx: &mut Context<Self>) -> Duration {
        let mut dirty = false;

        let has_windows = !cx.windows().is_empty();
        let rotating_3d = has_windows
            && self.threed.auto_rotate
            && self.store.route == Route::ThreeD
            && self.threed.tab == ThreeDTab::Viewport
            && self.threed.view_mode == ThreeDViewMode::Mesh3D
            && (self.threed.active.is_some() || self.threed.show_demo_viewport);
        if rotating_3d {
            self.threed.yaw += 0.015;
            dirty = true;
        }
        let playing_anim_3d = has_windows
            && self.threed.anim_playing
            && self.store.route == Route::ThreeD
            && self.threed.tab == ThreeDTab::Animations;
        if playing_anim_3d && self.threed.anim_last_tick.elapsed() >= Duration::from_millis(120) {
            self.threed.anim_last_tick = Instant::now();
            self.threed.anim_frame = self.threed.anim_frame.wrapping_add(1);
            dirty = true;
        }

        if let Some(until) = self.toast_until
            && Instant::now() >= until
        {
            self.toast_until = None;
            self.store.toast = None;
            self.deleted_session_backup = None;
            dirty = true;
        }

        if self
            .window_geometry_dirty_since
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(500))
        {
            self.window_geometry_dirty_since = None;
            let geom = self.window_geometry;
            thread::spawn(move || {
                window_state::save_main_window_geometry(geom);
            });
        }

        // Debounce 1.5s from the last mutation. Settings changes always save promptly even if a
        // chat run is active; during active runs, also checkpoint dirty sessions every 15s so a
        // crash never loses minutes of work.
        if self.store.dirty_profile && self.store.dirty_since.is_none() {
            self.store.dirty_since = Some(Instant::now());
        }
        let settings_dirty = self.store.settings_rev != self.last_saved_settings_rev;
        if settings_dirty {
            self.broadcast_popout_terminal_style();
        }
        let save_wait = if self.store.runs.is_empty() || settings_dirty {
            Duration::from_millis(1500)
        } else {
            Duration::from_secs(15)
        };
        let save_due = self
            .store
            .dirty_since
            .is_some_and(|t| t.elapsed() >= save_wait);
        if self.store.dirty_profile
            && save_due
            && !self.store.profile_read_only
            && !self.sidebar_resizing
            && !self.terminal_resizing
            && self
                .save_in_flight
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        {
            self.store.dirty_profile = false;
            self.store.dirty_since = None;
            let adopt_settings = settings_dirty;
            self.last_saved_settings_rev = self.store.settings_rev;
            let acks = std::mem::take(&mut self.store.pending_ack_runs);
            let snapshot = self.store.take_incremental_save_snapshot();
            let backend = Arc::clone(&self.backend);
            let in_flight = Arc::clone(&self.save_in_flight);
            thread::spawn(move || {
                if backend
                    .save_profile_incremental(&snapshot, adopt_settings)
                    .is_ok()
                {
                    backend.ack_completed_runs(&acks);
                }
                in_flight.store(false, Ordering::SeqCst);
            });
        }

        let has_remote_clients = (self.store.remote_host.listening
            || self.store.remote_host.relay_connected)
            && !self.store.remote_host.clients.is_empty();
        let remote_changed = self.store.remote_rev != self.last_remote_pushed_rev;
        let remote_push_due = (remote_changed
            && self.last_remote_push_at.elapsed() >= Duration::from_millis(350))
            || self.last_remote_push_at.elapsed() >= Duration::from_secs(15);
        if has_remote_clients
            && remote_push_due
            && self
                .remote_push_in_flight
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        {
            self.last_remote_push_at = Instant::now();
            self.last_remote_pushed_rev = self.store.remote_rev;
            let inputs = self.store.remote_snapshot_inputs();
            let backend = Arc::clone(&self.backend);
            let in_flight = Arc::clone(&self.remote_push_in_flight);
            thread::spawn(move || {
                let snap = inputs.into_json();
                let _ = backend.call("remote:push-state", &[snap]);
                in_flight.store(false, Ordering::SeqCst);
            });
        }

        if self.started_at.elapsed() >= Duration::from_secs(2)
            && self
                .store
                .data
                .settings
                .show_usage_in_composer
                .unwrap_or(true)
            && self.store.route == Route::Chat
            && let Some(prov) = self.store.active_session().map(|s| s.provider.clone())
        {
            self.refresh_limits_if_stale(&prov, cx);
        }

        // Proactive 90-second chat limit check when active chat has a limit configured.
        if self.started_at.elapsed() >= Duration::from_secs(10)
            && self.last_limit_check_at.elapsed() >= Duration::from_secs(90)
            && self
                .store
                .active_session()
                .is_some_and(|s| s.limit.is_some())
        {
            self.last_limit_check_at = Instant::now();
            self.check_active_chat_limit(cx);
        }

        // Periodic auto-import every 60s when enabled & idle.
        if self.store.data.settings.auto_import
            && self.store.runs.is_empty()
            && self.started_at.elapsed() >= Duration::from_secs(8)
            && self.last_auto_import_at.elapsed() >= Duration::from_secs(60)
        {
            self.last_auto_import_at = Instant::now();
            self.run_auto_import(cx);
        }

        // Periodic 10-minute /usage refresh for all enabled metered providers.
        if self.started_at.elapsed() >= Duration::from_secs(20)
            && self.last_periodic_usage_at.elapsed() >= Duration::from_secs(600)
        {
            self.last_periodic_usage_at = Instant::now();
            let metered: Vec<String> = crate::state::catalog::enabled_providers(
                &self.store.data.settings.provider_order,
                &self.store.data.settings.disabled_providers,
            )
            .into_iter()
            .filter(|p| matches!(*p, "claude" | "codex" | "antigravity" | "kimi"))
            .filter(|p| self.store.statuses.get(*p).is_some_and(|s| s.installed))
            .map(ToOwned::to_owned)
            .collect();
            for p in metered {
                self.refresh_limits_if_stale(&p, cx);
            }
        }

        self.sync_tray_from_self(cx);

        if self.tick_active_conversations() {
            dirty = true;
        }

        if dirty {
            cx.notify();
        }

        if rotating_3d {
            return Duration::from_millis(16);
        }
        if playing_anim_3d {
            return Duration::from_millis(60);
        }
        if (has_remote_clients && remote_changed)
            || self.store.dirty_profile
            || self.toast_until.is_some()
            || self.window_geometry_dirty_since.is_some()
        {
            return Duration::from_millis(250);
        }
        Duration::from_millis(750)
    }

    pub(super) fn schedule_progressive_startup(&mut self, cx: &mut Context<Self>) {
        if self.startup_staged {
            return;
        }
        self.startup_staged = true;

        // Stage 0 (immediate, non-blocking): await service readiness (which already attached
        // watcher 1 before signaling Ready) and recover any detached background chat jobs.
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |this, cx| {
            prime_local_utc_offset();
            match backend.wait_service_ready_async().await {
                Ok(_) => {
                    let _ = this.update(cx, |app, cx| {
                        app.recover_background_chat_jobs(cx);
                        app.drain_inbox_async(cx);
                    });
                }
                Err(err) => {
                    let _ = this.update(cx, |app, cx| {
                        app.set_toast_tone(err, ToastTone::Bad, cx);
                    });
                }
            }
        })
        .detach();

        // Stage 1 (+120ms): detect providers after initial frames paint smoothly; 3D, Workflows
        // and Terminal shells stay strictly lazy until their view or drawer opens.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let ok = this
                .update(cx, |app, cx| {
                    if app.backend.service_error().is_some() {
                        return;
                    }
                    app.detect_providers(cx);
                    if app.store.data.settings.remote.enabled == Some(true) {
                        app.refresh_remote_host(cx);
                    }
                })
                .is_ok();
            if !ok {
                return;
            }

            // Stage 2 (+1.5s): warm composer usage stats in background without delaying startup.
            cx.background_executor()
                .timer(Duration::from_millis(1380))
                .await;
            let ok = this
                .update(cx, |app, cx| {
                    if app
                        .store
                        .data
                        .settings
                        .show_usage_in_composer
                        .unwrap_or(true)
                        && app.store.usage_report.is_none()
                    {
                        app.refresh_usage(cx);
                    }
                })
                .is_ok();
            if !ok {
                return;
            }

            // Stage 3 (+3.0s): low-priority background update check.
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.store.data.settings.auto_check_update && app.cli_view_override.is_none() {
                    app.check_updates(cx);
                }
            });
        })
        .detach();
    }

    fn handle_backend_event(&mut self, ev: BackendEvent, cx: &mut Context<Self>) -> bool {
        match ev.channel.as_str() {
            "hub:batch" => {
                let mut touched_active = false;
                let active_id = self.store.active_session_id.clone();
                if let Some(arr) = ev.payload.as_array() {
                    for item in arr {
                        if let Some(run_id) = item["runId"].as_str() {
                            if self.compaction_collectors.contains_key(run_id) {
                                self.handle_compaction_event(run_id, &item["event"], cx);
                                continue;
                            }
                            if self.conversation_runs.contains_key(run_id) {
                                self.handle_conversation_event(run_id, &item["event"], cx);
                                continue;
                            }
                            if let Some(run_sid) =
                                self.store.runs.get(run_id).map(|r| r.session_id.clone())
                            {
                                self.ensure_session_hydrated_sync(&run_sid);
                                if active_id.as_deref() == Some(run_sid.as_str()) {
                                    touched_active = true;
                                }
                            }
                            let seq = item["sequence"].as_u64();
                            if let Some(done_sid) =
                                self.store
                                    .apply_run_event_with_seq(run_id, seq, &item["event"])
                            {
                                self.on_chat_run_finished(&done_sid, cx);
                            }
                        }
                    }
                } else if let Some(events) = ev.payload["events"].as_array() {
                    let top_run = ev.payload["runId"].as_str();
                    for item in events {
                        let run_id = item["runId"].as_str().or(top_run).unwrap_or_default();
                        let inner = if item.get("event").is_some() {
                            &item["event"]
                        } else {
                            item
                        };
                        if !run_id.is_empty() {
                            if self.compaction_collectors.contains_key(run_id) {
                                self.handle_compaction_event(run_id, inner, cx);
                                continue;
                            }
                            if self.conversation_runs.contains_key(run_id) {
                                self.handle_conversation_event(run_id, inner, cx);
                                continue;
                            }
                            if let Some(run_sid) =
                                self.store.runs.get(run_id).map(|r| r.session_id.clone())
                            {
                                self.ensure_session_hydrated_sync(&run_sid);
                                if active_id.as_deref() == Some(run_sid.as_str()) {
                                    touched_active = true;
                                }
                            }
                            let seq = item["sequence"].as_u64();
                            if let Some(done_sid) =
                                self.store.apply_run_event_with_seq(run_id, seq, inner)
                            {
                                self.on_chat_run_finished(&done_sid, cx);
                            }
                        }
                    }
                }
                if touched_active && self.chat_follow_bottom {
                    self.pending_chat_scroll_bottom = self.pending_chat_scroll_bottom.max(1);
                    crate::ui::motion::cancel_smooth_scroll("chat-messages-scroll");
                    self.chat_scroll.scroll_to_bottom();
                }
                true
            }
            "chat:event" => {
                let Some(run_id) = ev.payload["runId"].as_str() else {
                    return false;
                };
                if self.compaction_collectors.contains_key(run_id) {
                    return self.handle_compaction_event(run_id, &ev.payload["event"], cx);
                }
                if self.conversation_runs.contains_key(run_id) {
                    return self.handle_conversation_event(run_id, &ev.payload["event"], cx);
                }
                let mut is_active = false;
                if let Some(run_sid) = self.store.runs.get(run_id).map(|r| r.session_id.clone()) {
                    self.ensure_session_hydrated_sync(&run_sid);
                    is_active = self.store.active_session_id.as_deref() == Some(run_sid.as_str());
                }
                let seq = ev.payload["sequence"].as_u64();
                if let Some(done_sid) =
                    self.store
                        .apply_run_event_with_seq(run_id, seq, &ev.payload["event"])
                {
                    self.on_chat_run_finished(&done_sid, cx);
                }
                if is_active && self.chat_follow_bottom {
                    self.pending_chat_scroll_bottom = self.pending_chat_scroll_bottom.max(1);
                    crate::ui::motion::cancel_smooth_scroll("chat-messages-scroll");
                    self.chat_scroll.scroll_to_bottom();
                }
                true
            }
            "remote:status" => {
                if let Ok(st) = serde_json::from_value::<RemoteHostStatus>(ev.payload) {
                    let prev_sel: Vec<Option<String>> = self
                        .store
                        .remote_host
                        .clients
                        .iter()
                        .map(|c| c.selected_session_id.clone())
                        .collect();
                    let next_sel: Vec<Option<String>> = st
                        .clients
                        .iter()
                        .map(|c| c.selected_session_id.clone())
                        .collect();
                    let deferred_remote_ids: Vec<String> = st
                        .clients
                        .iter()
                        .filter_map(|c| c.selected_session_id.clone())
                        .filter(|id| self.store.is_session_deferred(id))
                        .collect();
                    if prev_sel != next_sel
                        || st.clients.len() != self.store.remote_host.clients.len()
                    {
                        self.store.remote_rev = self.store.remote_rev.wrapping_add(1);
                    }
                    self.store.remote_host = st;
                    for sid in deferred_remote_ids {
                        self.hydrate_session_async(sid, cx);
                    }
                    return true;
                }
                false
            }
            "remote:command" => {
                self.handle_incoming_remote_command(&ev.payload, cx);
                true
            }
            "term:data" => {
                let tid = ev.payload["id"].as_str().unwrap_or_default();
                let data = ev.payload["data"].as_str().unwrap_or_default();
                if let Ok(probes) = self.usage_probes.lock()
                    && let Some(buf) = probes.get(tid)
                {
                    let mut replies = Vec::new();
                    if let Ok(mut guard) = buf.lock() {
                        guard.push_str(data);
                        replies = guard.take_replies();
                    }
                    for reply in replies {
                        let _ = self.term_tx.send(TermOp::Write {
                            id: tid.to_owned(),
                            data: reply,
                        });
                    }
                    return false;
                }
                if let Ok(sinks) = self.popout_term_sinks.lock()
                    && let Some(tx) = sinks.get(tid)
                {
                    tx.send(PopoutTermEvent::Data {
                        id: tid.to_owned(),
                        data: data.to_owned(),
                    });
                    return false;
                }
                let mut touched_active = false;
                let mut touched_any = false;
                let mut replies: Vec<(String, String)> = Vec::new();
                for (sid, term) in &mut self.store.terminal_by_chat {
                    if let Some(tab) = term.tabs.iter_mut().find(|t| t.id == tid) {
                        touched_any = true;
                        tab.buffer.push_str(data);
                        for reply in tab.buffer.take_replies() {
                            replies.push((tab.id.clone(), reply));
                        }
                        if self.store.active_session_id.as_deref() == Some(sid.as_str())
                            && term.active_tab_id.as_deref() == Some(tid)
                        {
                            touched_active = true;
                        }
                    }
                }
                for (id, reply) in replies {
                    let _ = self.term_tx.send(TermOp::Write { id, data: reply });
                }
                if touched_active && self.terminal_follow_bottom {
                    self.terminal_scroll.scroll_to_bottom();
                }
                touched_any
            }
            "term:exit" => {
                let tid = ev.payload["id"].as_str().unwrap_or_default();
                if let Ok(probes) = self.usage_probes.lock()
                    && probes.contains_key(tid)
                {
                    return false;
                }
                let code = ev.payload["code"].as_i64().map(|c| c as i32);
                if let Ok(sinks) = self.popout_term_sinks.lock()
                    && let Some(tx) = sinks.get(tid)
                {
                    tx.send(PopoutTermEvent::Exit {
                        id: tid.to_owned(),
                        code,
                    });
                    return false;
                }
                let clean_exit = code.is_none() || code == Some(0);
                for term in self.store.terminal_by_chat.values_mut() {
                    let Some(pos) = term.tabs.iter().position(|t| t.id == tid) else {
                        continue;
                    };
                    if clean_exit {
                        term.tabs.remove(pos);
                        if term.tabs.is_empty() {
                            term.open = false;
                            term.active_tab_id = None;
                            self.terminal_anim_until =
                                Some(Instant::now() + Duration::from_millis(380));
                        } else if term.active_tab_id.as_deref() == Some(tid) {
                            let next = pos.saturating_sub(1).min(term.tabs.len() - 1);
                            term.active_tab_id = term.tabs.get(next).map(|t| t.id.clone());
                        }
                    } else if let Some(tab) = term.tabs.get_mut(pos) {
                        tab.exited = true;
                        tab.exit_code = code;
                        tab.buffer
                            .push_str("\r\n\x1b[2m[Prozess beendet]\x1b[0m\r\n");
                    }
                }
                if tid.starts_with("docker-login-") {
                    self.refresh_docker_auth_status(cx);
                    if clean_exit {
                        self.set_toast_tone(
                            "Docker-Login abgeschlossen.",
                            crate::state::store::ToastTone::Ok,
                            cx,
                        );
                    }
                }
                true
            }
            "3d:event" => {
                if let Some(pid) = ev.payload["projectId"].as_str()
                    && self.store.active_threed_id.as_deref() != Some(pid)
                {
                    return false;
                }
                let inner = &ev.payload["event"];
                let ev_type = inner["type"].as_str().unwrap_or_default();
                let line = inner["text"]
                    .as_str()
                    .or_else(|| inner["delta"].as_str())
                    .or_else(|| inner["plan"].as_str())
                    .or_else(|| inner["error"].as_str())
                    .or_else(|| inner["reason"].as_str())
                    .map(ToOwned::to_owned)
                    .or_else(|| {
                        inner["n"]
                            .as_u64()
                            .or_else(|| inner["iteration"].as_u64())
                            .map(|it| format!("Iteration {it} …"))
                    });
                if let Some(text) = line {
                    if self.threed.log.len() >= 400 {
                        self.threed.log.drain(..100);
                    }
                    self.threed.log.push(text);
                }
                if ev_type == "render"
                    && let Some(id) = self.store.active_threed_id.clone()
                {
                    self.load_threed_project(&id, cx);
                }
                if ev_type == "done" {
                    self.threed.running = false;
                    if let Some(reason) = inner["reason"].as_str()
                        && !inner["ok"].as_bool().unwrap_or(true)
                    {
                        self.set_toast_tone(reason.to_owned(), ToastTone::Warn, cx);
                    }
                    if let Some(id) = self.store.active_threed_id.clone() {
                        self.load_threed_project(&id, cx);
                    }
                }
                true
            }
            "wf:event" => {
                if let (Some(active_run), Some(ev_run)) =
                    (self.wf_running_id.as_deref(), ev.payload["runId"].as_str())
                    && active_run != ev_run
                {
                    return false;
                }
                let ev_type = ev.payload["type"].as_str().unwrap_or_default();
                if ev_type == "node"
                    && let Some(nid) = ev.payload["nodeId"].as_str()
                {
                    self.wf_ui
                        .node_statuses
                        .insert(nid.to_owned(), ev.payload["state"].clone());
                }
                if ev_type == "run" {
                    if let Some(nodes_obj) = ev.payload["record"]["nodes"].as_object() {
                        for (k, v) in nodes_obj {
                            self.wf_ui.node_statuses.insert(k.clone(), v.clone());
                        }
                    }
                    if let Some(arts) = ev.payload["record"]["artifacts"].as_array() {
                        self.wf_ui.last_artifacts = arts.clone();
                    }
                }
                let summary = format_wf_event_summary(&ev.payload);
                if self.wf_events.len() >= 400 {
                    self.wf_events.drain(..100);
                }
                self.wf_events.push(summary);
                let run_status = ev.payload["status"]
                    .as_str()
                    .or_else(|| ev.payload["record"]["status"].as_str());
                let run_finished = ev_type == "done"
                    || (ev_type == "run"
                        && matches!(run_status, Some("done" | "failed" | "stopped")));
                if run_finished {
                    let status = run_status.unwrap_or("done");
                    self.wf_running_id = None;
                    let (msg, tone) = match status {
                        "failed" => ("Workflow fehlgeschlagen.", ToastTone::Bad),
                        "stopped" => ("Workflow gestoppt.", ToastTone::Warn),
                        _ => ("Workflow abgeschlossen.", ToastTone::Ok),
                    };
                    self.set_toast_tone(msg, tone, cx);
                }
                true
            }
            "update:status" => {
                if let Some(s) = ev.payload["status"].as_str() {
                    self.store.updater.status = s.to_owned();
                    if s != "error" {
                        self.store.updater.error = None;
                    }
                    if matches!(s, "up-to-date" | "available" | "ready") {
                        self.store.updater.last_checked_at = Some(now_ms());
                    }
                }
                if let Some(v) = ev.payload["latestVersion"].as_str() {
                    self.store.updater.latest_version = Some(v.to_owned());
                }
                if let Some(tag) = ev.payload["tag"].as_str() {
                    self.store.updater.tag = Some(tag.to_owned());
                }
                if let Some(sz) = ev.payload["assetSize"].as_u64() {
                    self.store.updater.asset_size = Some(sz);
                }
                if let Some(pub_at) = ev.payload["publishedAt"].as_str() {
                    self.store.updater.published_at = Some(pub_at.to_owned());
                }
                if let Some(p) = ev.payload["progress"]["percent"]
                    .as_f64()
                    .or_else(|| ev.payload["percent"].as_f64())
                {
                    self.store.updater.progress = Some(p as f32);
                }
                if let Some(notes) = ev.payload["notes"].as_str() {
                    self.store.updater.notes = Some(notes.to_owned());
                }
                if let Some(err) = ev.payload["error"].as_str() {
                    self.store.updater.error = Some(err.to_owned());
                }
                true
            }
            "updater:progress" => {
                if let Some(p) = ev.payload["percent"].as_f64() {
                    self.store.updater.status = "downloading".to_owned();
                    self.store.updater.progress = Some(p as f32);
                    if let Some(t) = ev.payload["transferred"].as_u64() {
                        self.store.updater.transferred = Some(t);
                    }
                    if let Some(tot) = ev.payload["total"].as_u64() {
                        self.store.updater.total_bytes = Some(tot);
                    }
                    if let Some(bps) = ev.payload["bytesPerSecond"].as_u64() {
                        self.store.updater.bytes_per_second = Some(bps);
                    }
                    return true;
                }
                false
            }
            "inbox:changed" => {
                self.drain_inbox_async(cx);
                false
            }
            "remote:settings-patch" => {
                let mut changed = false;
                if let Some(raw_devs) = ev.payload.get("trustedDevices")
                    && let Ok(devs) = serde_json::from_value(raw_devs.clone())
                {
                    self.store.data.settings.remote.trusted_devices = devs;
                    changed = true;
                }
                if let Some(code_val) = ev.payload.get("relayCode") {
                    self.store.data.settings.remote.relay_code =
                        code_val.as_str().map(ToOwned::to_owned);
                    let code_str = self
                        .store
                        .data
                        .settings
                        .remote
                        .relay_code
                        .clone()
                        .unwrap_or_default();
                    self.host_relay_code_input
                        .update(cx, |i, cx| i.set_text(code_str, cx));
                    changed = true;
                }
                if let Some(hash_val) = ev.payload.get("passwordHash") {
                    self.store.data.settings.remote.password_hash =
                        hash_val.as_str().map(ToOwned::to_owned);
                    changed = true;
                }
                if changed {
                    self.store.mark_settings_dirty();
                }
                changed
            }
            "usage:report" => {
                if let Ok(report) =
                    serde_json::from_value::<crate::state::models::UsageReport>(ev.payload)
                {
                    self.store.usage_report = Some(report);
                    self.store.usage_report_rev = self.store.usage_report_rev.wrapping_add(1);
                    self.store.codex_limits_at = now_ms();
                    return true;
                }
                false
            }
            "ollama:progress" => {
                if let Some(model) = ev.payload["model"].as_str() {
                    if ev.payload["done"].as_bool().unwrap_or(false)
                        || ev.payload["error"].as_str().is_some()
                    {
                        self.ollama_pulls.remove(model);
                    } else {
                        self.ollama_pulls.insert(model.to_owned(), ev.payload);
                    }
                    return true;
                }
                false
            }
            "cli:install-progress" => {
                if let Some(prov) = ev.payload["provider"].as_str() {
                    self.cli_install_progress
                        .insert(prov.to_owned(), ev.payload);
                    return true;
                }
                false
            }
            "sandbox:progress" => {
                if let Some(prov) = ev.payload["provider"].as_str() {
                    self.sandbox_progress.insert(prov.to_owned(), ev.payload);
                    return true;
                }
                false
            }
            "docker:progress" => {
                if let Some(target) = ev.payload["target"].as_str() {
                    self.docker_progress.insert(target.to_owned(), ev.payload);
                    return true;
                }
                false
            }
            "models:download" | "models:progress" => {
                if let Some(id) = ev.payload["id"]
                    .as_str()
                    .or_else(|| ev.payload["repoId"].as_str())
                {
                    self.model_downloads.insert(id.to_owned(), ev.payload);
                    return true;
                }
                false
            }
            "models:registry" => {
                if let Some(arr) = ev.payload.as_array() {
                    self.local_models = arr.clone();
                    return true;
                }
                self.refresh_local_models(cx);
                false
            }
            "models:event" => {
                if let Some(mid) = ev.payload["id"]
                    .as_str()
                    .or_else(|| ev.payload["modelId"].as_str())
                {
                    match ev.payload["type"].as_str() {
                        Some("loaded") => {
                            self.models_ui.loaded_ids.insert(mid.to_owned());
                            return true;
                        }
                        Some("unloaded" | "error") => {
                            self.models_ui.loaded_ids.remove(mid);
                            return true;
                        }
                        _ => {}
                    }
                }
                false
            }
            "models:chat-event" => {
                let run_id = ev.payload["runId"].as_str().unwrap_or_default();
                if self.models_ui.test_running_id.as_deref() != Some(run_id) {
                    return false;
                }
                let inner = &ev.payload["event"];
                match inner["type"].as_str() {
                    Some("text") => {
                        if let Some(d) = inner["delta"].as_str() {
                            self.models_ui.test_output.push_str(d);
                            return true;
                        }
                    }
                    Some("done") => {
                        self.models_ui.test_running_id = None;
                        if let Some(err) = inner["error"].as_str() {
                            self.models_ui
                                .test_output
                                .push_str(&format!("\n[Fehler: {err}]"));
                        }
                        return true;
                    }
                    _ => {}
                }
                false
            }
            "py:log" => {
                let line = ev.payload["line"]
                    .as_str()
                    .or_else(|| ev.payload["text"].as_str())
                    .or_else(|| ev.payload.as_str())
                    .map(ToOwned::to_owned);
                if let Some(text) = line {
                    if self.py_logs.len() >= 300 {
                        self.py_logs.drain(..100);
                    }
                    self.py_logs.push(text);
                    return true;
                }
                false
            }
            "3d:tool-progress" => {
                if let Some(tool) = ev.payload["tool"]
                    .as_str()
                    .or_else(|| ev.payload["id"].as_str())
                {
                    let done = matches!(
                        ev.payload["stage"].as_str(),
                        Some("done" | "error" | "cancelled")
                    );
                    self.threed_tool_progress
                        .insert(tool.to_owned(), ev.payload);
                    if done {
                        self.refresh_threed_tools(cx);
                    }
                    return true;
                }
                false
            }
            "3d:frame" => {
                if let Some(pid) = ev.payload["projectId"].as_str()
                    && self.store.active_threed_id.as_deref() != Some(pid)
                {
                    return false;
                }
                if let Some(err) = ev.payload["error"].as_str() {
                    self.threed.live_error = Some(err.to_owned());
                    self.threed.viewer_open = false;
                    return true;
                }
                if let Some(b64) = ev.payload["jpeg"]
                    .as_str()
                    .or_else(|| ev.payload["data"].as_str())
                    .or_else(|| ev.payload["png"].as_str())
                {
                    self.threed_live_frame = Some(b64.to_owned());
                    if let Some(bytes) = crate::state::store::decode_base64(b64) {
                        self.threed.live_frame_seq = self.threed.live_frame_seq.wrapping_add(1);
                        let pid = self.store.active_threed_id.as_deref().unwrap_or("live");
                        let slot = self.threed.live_frame_seq % 2;
                        let path =
                            std::env::temp_dir().join(format!("quorum-3d-live-{pid}-{slot}.jpg"));
                        if std::fs::write(&path, bytes).is_ok()
                            && let Some(p_str) = path.to_str()
                        {
                            self.threed.live_frame_path = Some(p_str.to_owned());
                            self.threed.live_error = None;
                        }
                    }
                    return true;
                }
                false
            }
            "service:error" => {
                if let Some(msg) = ev.payload["message"].as_str()
                    && !msg.trim().is_empty()
                {
                    self.set_toast_tone(format!("Backend-Hinweis: {msg}"), ToastTone::Warn, cx);
                    return true;
                }
                false
            }
            _ => false,
        }
    }
}

fn event_marks_completion(payload: &Value) -> bool {
    if let Some(arr) = payload.as_array() {
        return arr
            .iter()
            .any(|item| item["event"]["type"].as_str() == Some("done"));
    }
    if let Some(events) = payload["events"].as_array() {
        return events.iter().any(|item| {
            item["event"]["type"].as_str() == Some("done") || item["type"].as_str() == Some("done")
        });
    }
    payload["event"]["type"].as_str() == Some("done")
}

fn format_wf_event_summary(payload: &Value) -> String {
    let ev_type = payload["type"].as_str().unwrap_or("event");
    if ev_type == "node" {
        let node = payload["nodeId"].as_str().unwrap_or("node");
        let st = &payload["state"];
        let status = st["status"]
            .as_str()
            .or_else(|| payload["status"].as_str())
            .unwrap_or("...");
        let err = st["error"].as_str().or_else(|| payload["error"].as_str());
        if let Some(err) = err {
            return format!("[{node}] {status}: {err}");
        }
        if let Some(ms) = st["ms"].as_u64() {
            return format!("[{node}] {status} ({ms} ms)");
        }
        return format!("[{node}] {status}");
    }
    if ev_type == "run" {
        let status = payload["status"]
            .as_str()
            .or_else(|| payload["record"]["status"].as_str())
            .unwrap_or("done");
        return format!("Laufstatus: {status}");
    }
    if let Some(text) = payload["text"]
        .as_str()
        .or_else(|| payload["delta"].as_str())
    {
        return text.to_owned();
    }
    payload.to_string()
}
