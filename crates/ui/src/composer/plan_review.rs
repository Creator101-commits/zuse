//! The plan review that replaces the composer after a plan-mode turn.
//!
//! A plan-mode turn ends with a plan and no changes. Approve turns plan mode
//! off and asks the agent to implement it in the same conversation; Keep
//! planning leaves plan mode on and hands the composer back for feedback.
//! The plan itself is read off the transcript
//! ([`zuse_model::plan_awaiting_review`]), so it works for every agent and
//! for local and cloud chats alike.
use super::*;
use crate::{icons, popover};
use gpui::AnyElement;

/// How long Approve waits for the plan-mode change to be saved before it
/// gives up on sending the implement message.
const APPROVE_SEND_WAIT: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(super) struct PlanReview {
    /// Per chat, the plan entry the user chose to keep refining (or already
    /// approved), so the review does not reappear for that turn.
    settled: HashMap<String, String>,
    /// Approve's implement message, waiting for plan mode to be saved off.
    sending: Option<Task<()>>,
}

impl Composer {
    /// The chat and plan entry waiting for review: the selected chat is in
    /// plan mode, idle, has nothing queued, and its last turn reads as a plan.
    pub(super) fn plan_review(&self, cx: &App) -> Option<(String, String)> {
        if self.wizard.is_some()
            || self.sending
            || self.editing_queued.is_some()
            || self.plan_review.sending.is_some()
            || !self.plan_mode(cx)
        {
            return None;
        }
        let state = self.state.read(cx);
        let chat = state.selected_chat.clone()?;
        if !state.queue.is_empty()
            || matches!(
                state.indicator_for(&chat, crate::state::clock_now()),
                Indicator::Working | Indicator::AwaitingInput
            )
        {
            return None;
        }
        let entry = zuse_model::plan_awaiting_review(&state.transcript)?;
        (self.plan_review.settled.get(&chat) != Some(&entry.id)).then(|| (chat, entry.id.clone()))
    }

    /// Approve: plan mode off, then the implement message once that change is
    /// saved (a send while it is still saving could carry plan mode).
    pub(super) fn approve_plan(&mut self, cx: &mut Context<Self>) {
        let Some((chat, entry)) = self.plan_review(cx) else {
            return;
        };
        self.toggle_plan_mode(cx);
        if self.plan_mode(cx) {
            // The change was refused; toggle_plan_mode says why.
            return;
        }
        self.plan_review.settled.insert(chat.clone(), entry);
        self.plan_review.sending = Some(cx.spawn(async move |this, cx| {
            let started = Instant::now();
            loop {
                let done = this
                    .update(cx, |composer, cx| {
                        let state = composer.state.read(cx);
                        if state.selected_chat.as_deref() != Some(chat.as_str())
                            || composer.plan_mode(cx)
                        {
                            // The user moved on or turned plan mode back on.
                            return true;
                        }
                        if composer.send_blocked(cx) {
                            return false;
                        }
                        composer.send_reply(zuse_model::IMPLEMENT_PLAN_PROMPT.into(), cx);
                        true
                    })
                    .unwrap_or(true);
                if done || started.elapsed() > APPROVE_SEND_WAIT {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            let _ = this.update(cx, |composer, cx| {
                composer.plan_review.sending = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Keep planning: plan mode stays on and the composer takes feedback.
    pub(super) fn keep_planning(&mut self, cx: &mut Context<Self>) {
        let Some((chat, entry)) = self.plan_review(cx) else {
            return;
        };
        self.plan_review.settled.insert(chat, entry);
        self.focus_pending = true;
        cx.notify();
    }

    fn on_plan_review_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let modified = event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
        match event.keystroke.key.as_str() {
            "escape" => self.keep_planning(cx),
            "enter" if modified => self.approve_plan(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn render_plan_review(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.plan_review(cx)?;
        let theme = Theme::of(cx).clone();
        if self.input.focus_handle(cx).is_focused(window) {
            window.focus(&self.plan_review_focus, cx);
        }
        let card = div()
            .id("plan-review-card")
            .debug_selector(|| "plan-review-card".into())
            .role(Role::Group)
            .aria_label("Plan ready")
            .track_focus(&self.plan_review_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                this.on_plan_review_key(event, cx)
            }))
            .w_full()
            .rounded(px(12.))
            .pl(px(12.))
            .pr(px(8.))
            .py(px(8.))
            .border_1()
            .border_color(theme.border.opacity(0.7))
            .bg(theme.surface_card)
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .size(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .bg(theme.accent.opacity(0.12))
                    .child(
                        icons::icon(icons::LIST)
                            .size(px(14.))
                            .text_color(theme.accent),
                    ),
            )
            .child(
                div()
                    .id("plan-review-title")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.text_strong)
                    .tip("Approve turns plan mode off and starts on the plan. Keep planning to give feedback first.".to_owned())
                    .child("Plan ready"),
            )
            .child(
                popover::btn_ghost(&theme, "Keep planning", "plan-review-keep")
                    .id("plan-review-keep")
                    .debug_selector(|| "plan-review-keep".into())
                    .role(Role::Button)
                    .tab_index(0)
                    .h(px(28.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .text_size(px(11.))
                    .tip("Escape".to_owned())
                    .on_click(cx.listener(|this, _, _, cx| this.keep_planning(cx))),
            )
            .child(
                popover::btn_primary(&theme, "Approve")
                    .id("plan-review-approve")
                    .debug_selector(|| "plan-review-approve".into())
                    .role(Role::Button)
                    .tab_index(0)
                    .text_size(px(11.))
                    .tip("⌘ / Ctrl + Enter".to_owned())
                    .on_click(cx.listener(|this, _, _, cx| this.approve_plan(cx))),
            );
        Some(card.into_any_element())
    }

    #[cfg(any(test, feature = "browser-fixture"))]
    pub fn fixture_plan_review_shown(&self, cx: &App) -> bool {
        self.plan_review(cx).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    use zuse_protocol::ChatConfig;
    use zuse_rpc::{RpcError, RpcReply, RpcService};

    /// The chat's host: saves chat choices and records dispatched runs.
    struct Host {
        config: Mutex<ChatConfig>,
        snapshots: tokio::sync::watch::Sender<Value>,
        runs: Mutex<Vec<Value>>,
    }

    fn snapshot(config: &ChatConfig) -> Value {
        json!({ "chatId": "plan", "deviceId": "local", "config": config })
    }

    #[async_trait::async_trait]
    impl RpcService for Host {
        async fn handle(&self, method: &str, params: Value) -> Result<RpcReply, RpcError> {
            if method == methods::WATCH_CHAT_CONFIG {
                let rx = self.snapshots.subscribe();
                return Ok(RpcReply::Stream(
                    futures::stream::unfold((rx, false), |(mut rx, emitted)| async move {
                        if emitted {
                            rx.changed().await.ok()?;
                        }
                        let value = rx.borrow_and_update().clone();
                        Some((value, (rx, true)))
                    })
                    .boxed(),
                ));
            }
            if method == methods::MUTATE && params["op"] == "setChatConfig" {
                let mut current = self.config.lock().unwrap();
                *current = serde_json::from_value(params["config"].clone()).unwrap();
                self.snapshots.send_replace(snapshot(&current));
            }
            if method == methods::QUEUE_COMMAND {
                self.runs
                    .lock()
                    .unwrap()
                    .push(params["command"]["request"].clone());
            }
            Ok(RpcReply::Value(json!({ "ok": true })))
        }
    }

    struct Fixture {
        runtime: tokio::runtime::Runtime,
        host: Arc<Host>,
        composer: Entity<Composer>,
        _dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new(cx: &mut gpui::TestAppContext) -> Self {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let dir = tempfile::tempdir().unwrap();
            let config: ChatConfig = serde_json::from_value(
                json!({ "harness": "codex", "sandbox": "auto", "plan": true }),
            )
            .unwrap();
            let (snapshots, _) = tokio::sync::watch::channel(snapshot(&config));
            let host = Arc::new(Host {
                config: Mutex::new(config.clone()),
                snapshots,
                runs: Mutex::default(),
            });
            let composer = {
                let _guard = runtime.enter();
                cx.update(|cx| {
                    gpui_base::init(cx);
                    cx.set_global(Theme::dark());
                    crate::settings::init(crate::settings::UiSettings::default(), dir.path(), cx);
                    let state = cx.new(|_| AppState::new());
                    state.update(cx, |state, cx| {
                        state.set_test_engine(crate::state::EngineHandle::from_test_client(
                            zuse_rpc::memory_client(host.clone()),
                        ));
                        state.chats = vec![
                            serde_json::from_value(json!({
                                "id": "plan", "deviceId": "local", "cwd": dir.path(),
                                "archived": false, "createdAt": chrono::Utc::now(),
                                "config": config,
                            }))
                            .unwrap(),
                        ];
                        state.selected_chat = Some("plan".into());
                        state.transcript = serde_json::from_value(json!([
                            { "id": "ask", "role": "user", "createdAt": 1, "deviceId": "local",
                              "parts": [{ "kind": "text", "id": "t0", "text": "Plan the fix" }] },
                            { "id": "plan-turn", "role": "assistant", "createdAt": 2,
                              "deviceId": "local", "status": "complete",
                              "parts": [{ "kind": "text", "id": "t0",
                                          "text": "This is the implementation plan." }] },
                        ]))
                        .unwrap();
                        state.reconcile_configuration_watch(cx);
                    });
                    cx.new(|cx| Composer::new(state, cx))
                })
            };
            let fixture = Self {
                runtime,
                host,
                composer,
                _dir: dir,
            };
            fixture.settle(cx, |composer, cx| !composer.send_blocked(cx));
            fixture
        }

        fn settle(&self, cx: &mut gpui::TestAppContext, done: impl Fn(&Composer, &App) -> bool) {
            let _guard = self.runtime.enter();
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                cx.run_until_parked();
                self.runtime.block_on(tokio::task::yield_now());
                cx.executor().advance_clock(Duration::from_millis(60));
                if cx.read(|cx| done(self.composer.read(cx), cx)) {
                    return;
                }
                assert!(std::time::Instant::now() < deadline, "did not settle");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[gpui::test]
    fn approve_turns_plan_mode_off_and_asks_for_the_plan(cx: &mut gpui::TestAppContext) {
        let fixture = Fixture::new(cx);
        assert!(
            cx.read(|cx| fixture.composer.read(cx).plan_review(cx))
                .is_some()
        );
        let _guard = fixture.runtime.enter();
        fixture
            .composer
            .update(cx, |composer, cx| composer.approve_plan(cx));
        fixture.settle(cx, |_, _| !fixture.host.runs.lock().unwrap().is_empty());
        let runs = fixture.host.runs.lock().unwrap().clone();
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert_eq!(runs[0]["prompt"], zuse_model::IMPLEMENT_PLAN_PROMPT);
        // `plan` is omitted from the wire when off.
        assert_ne!(runs[0]["plan"], true);
        assert!(!fixture.host.config.lock().unwrap().plan);
        cx.read(|cx| {
            let composer = fixture.composer.read(cx);
            assert!(!composer.plan_mode(cx));
            assert!(composer.plan_review(cx).is_none());
        });
    }

    #[gpui::test]
    fn keep_planning_leaves_plan_mode_on_and_returns_to_the_composer(
        cx: &mut gpui::TestAppContext,
    ) {
        let fixture = Fixture::new(cx);
        let _guard = fixture.runtime.enter();
        fixture.composer.update(cx, |composer, cx| {
            assert!(composer.plan_review(cx).is_some());
            composer.keep_planning(cx);
            assert!(composer.focus_pending, "the composer takes the feedback");
            assert!(composer.plan_review(cx).is_none());
            assert!(composer.plan_mode(cx));
        });
        fixture.settle(cx, |_, _| true);
        assert!(fixture.host.runs.lock().unwrap().is_empty());
        assert!(fixture.host.config.lock().unwrap().plan);
        // The next plan-mode turn asks again.
        fixture.composer.update(cx, |composer, cx| {
            composer.state.update(cx, |state, _| {
                let mut next = state.transcript[1].clone();
                next.id = "plan-turn-2".into();
                state.transcript.push(next);
            });
            assert!(composer.plan_review(cx).is_some());
        });
    }
}
