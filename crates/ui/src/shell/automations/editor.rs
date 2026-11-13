use super::*;
use std::collections::BTreeMap;
use zuse_protocol::{ChatConfig, HarnessId, SandboxLevel};

pub(super) struct Editor {
    pub(super) project: String,
    pub(super) device: String,
    pub(super) original: Option<a::Automation>,
    draft: a::AutomationConfig,
    inputs: BTreeMap<&'static str, Entity<ComposerInput>>,
    trigger: usize,
    template_picker: bool,
    focus_pending: bool,
    hook: Option<a::AutomationHook>,
    pub(super) saving: bool,
    pub(super) error: Option<String>,
    _subscriptions: Vec<Subscription>,
}
const FIELDS: &[(&str, &str)] = &[
    ("name", "Automation name"),
    ("description", "What is this automation for?"),
    ("prompt", "Instructions for the agent"),
    ("cron", "0 9 * * MON-FRI"),
    ("timezone", "UTC"),
    ("once", "Optional ISO time with offset"),
    ("events", "message, mention, reaction"),
    ("channels", "C123, C456"),
    ("keywords", "bug, error"),
    ("bots", "B123"),
    ("repositories", "owner/repository"),
    ("actions", "opened, reopened"),
    ("session", "Session ID"),
    ("slack", "T123/C123"),
    ("email", "you@example.com"),
    ("concurrency", "1"),
    ("rate", "60"),
    ("window", "3600"),
    ("harness", "claude-code"),
    ("model", "Agent's default model"),
    ("cloud_project", "Connected cloud project ID"),
    ("cloud_ref", "HEAD"),
];
const TRIGGERS: &[(&str, &str)] = &[
    ("manual", "Manual"),
    ("schedule", "Schedule"),
    ("slack", "Slack"),
    ("github", "GitHub"),
    ("webhook", "Webhook"),
    ("security_scan", "Security scan"),
    ("snapshot_build", "Snapshot build"),
];
impl Shell {
    #[cfg(feature = "browser-fixture")]
    pub(in crate::shell) fn fixture_automations(&mut self, variant: &str, cx: &mut Context<Self>) {
        self.automations.project = Some(("project".into(), "local".into()));
        self.automations.manager = true;
        self.automations.loading = false;
        self.automations.capabilities = serde_json::json!({"cloudWake":true,"slackConfigured":true,"slackTeams":[{"id":"T123"}],"cloudMachines":true});
        self.edit_automation(None, cx);
        self.select_automation_template(serde_json::json!({"name":"Production alert triage","description":"Investigate actionable production alerts from Slack.","prompt":"Investigate the alert, find the cause, and post a concise triage report with evidence and next steps.","action":"auto_triage","trigger":{"_tag":"slack","events":["message"],"channelIds":["C123"],"keywords":["error","incident"],"includeBotMessages":true,"botIds":["B123"],"alertsOnly":true}}), cx);
        let editor = self.automations.editor.as_ref().unwrap();
        let config = read_config(editor, cx).unwrap();
        let automation = a::Automation {
            id: "fixture-triage".into(),
            revision: 1,
            config,
            created_at: 0,
            updated_at: 0,
            next_run_at: None,
        };
        self.automations.rows = vec![automation.clone()];
        if variant == "manager" {
            self.automations.editor = None;
        }
        if variant == "history" {
            self.automations.editor = None;
            self.automations.history = Some((automation, vec![a::AutomationRun { id:"run-1".into(), automation_id:"fixture-triage".into(), revision:1, event_id:"event-1".into(), source:"slack".into(), status:a::AutomationRunStatus::Completed, chat_id:"browser-fixture".into(), created_at:1794481200000, started_at:Some(1794481200000), finished_at:Some(1794481260000), error:None, output:Some("Investigated the production alert. The last deployment introduced a database timeout; the failing query and rollback steps are attached to the session.".into()), cloud:None }]));
        }
        cx.notify();
    }
    pub(in crate::shell) fn open_automations(&mut self, project: String, cx: &mut Context<Self>) {
        let Some(space) = self.state.read(cx).space_row(&project).cloned() else {
            return;
        };
        self.close_space_menu(cx);
        self.close_session_info_overlay(cx);
        self.automations.editor_generation = self.automations.editor_generation.wrapping_add(1);
        self.automations.history_generation = self.automations.history_generation.wrapping_add(1);
        self.automations.hook_task = None;
        self.automations.manager = true;
        self.automations.editor = None;
        self.automations.history = None;
        self.refresh_automations(project, space.device_id, cx);
    }
    pub(super) fn render_automation_manager(
        &mut self,
        viewport: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::of(cx).clone();
        let name = self
            .automations
            .project
            .as_ref()
            .and_then(|(id, _)| self.state.read(cx).space_row(id))
            .map(|s| s.name.clone().unwrap_or_else(|| s.path.clone()))
            .unwrap_or_else(|| "Project".into());
        let rows = self.render_automation_list(&theme, cx);
        let readiness = self.automation_readiness(&theme, cx);
        let card = popover::dialog_card(&theme)
            .id("automations-manager-card")
            .w(px(680.0))
            .max_h(viewport.height - px(96.0))
            .overflow_y_scroll()
            .child(popover::dialog_title(
                &theme,
                &format!("{name} · Automations"),
            ))
            .child(
                div()
                    .mt(px(6.0))
                    .mb(px(12.0))
                    .text_color(theme.text_muted)
                    .child("Scheduled tasks, Slack triage, GitHub events and webhooks."),
            )
            .child(readiness)
            .children(rows)
            .child(div().mt(px(16.0)).flex().justify_end().child(
                button(&theme, "Close", "automations-manager-close").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.automations.manager = false;
                        cx.notify();
                    },
                )),
            ));
        popover::modal("automations-manager", viewport, card.into_any_element())
    }
    fn automation_readiness(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let capabilities = &self.automations.capabilities;
        let hosted = capabilities["environment"] == "cloud" || capabilities["cloudWake"] == true;
        let teams = capabilities["slackTeams"]
            .as_array()
            .map(|teams| {
                teams
                    .iter()
                    .filter_map(|team| team.as_str().or_else(|| team["id"].as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let status = if self.automations.loading {
            "Checking host capabilities…".to_owned()
        } else if !hosted {
            "Schedules on this host require Zuse to stay running. Open a cloud project for Slack, GitHub and public webhook ingress. Disable this automation to save a local draft.".to_owned()
        } else if capabilities["cloudWake"] != true {
            "Cloud automation delivery is not ready. Save a disabled draft until this project's automation service is available.".to_owned()
        } else if capabilities["slackConfigured"] == true {
            if teams.is_empty() {
                "Cloud event delivery is ready. Link a Slack workspace to receive Slack events and triage alerts.".to_owned()
            } else {
                format!("Cloud event delivery is ready. Connected Slack teams: {teams}.")
            }
        } else {
            "Cloud event delivery is ready. Slack event delivery is not configured on this host."
                .to_owned()
        };
        let mut content = div()
            .my(px(8.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(note(theme, &status));
        if let Some(url) = capabilities["slackConnectUrl"]
            .as_str()
            .filter(|url| url.starts_with("https://"))
        {
            let url = url.to_owned();
            content = content.child(
                button(theme, "Connect Slack", "automation-connect-slack")
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url))),
            );
        }
        content
    }
    pub(super) fn edit_automation(
        &mut self,
        original: Option<a::Automation>,
        cx: &mut Context<Self>,
    ) {
        if self.automations.busy {
            return;
        }
        let Some((project, device)) = self.automations.project.clone() else {
            return;
        };
        let agent = self
            .state
            .read(cx)
            .selected_chat_row()
            .filter(|c| c.space_id.as_deref() == Some(project.as_str()) && c.device_id == device)
            .and_then(|c| c.config.clone())
            .unwrap_or(ChatConfig {
                harness: HarnessId::ClaudeCode,
                model: None,
                reasoning: None,
                model_options: Default::default(),
                sandbox: SandboxLevel::WorkspaceWrite,
            });
        let draft = original
            .as_ref()
            .map(|a| a.config.clone())
            .unwrap_or(a::AutomationConfig {
                project_id: project.clone(),
                name: String::new(),
                description: String::new(),
                enabled: true,
                triggers: vec![a::AutomationTrigger::Manual {}],
                action: a::AutomationAction::NewSession,
                session_id: None,
                prompt: String::new(),
                agent,
                queue: Default::default(),
                rate_limit: Default::default(),
                notifications: vec![],
                cloud_machine: None,
            });
        let mut inputs = BTreeMap::new();
        let mut subscriptions = vec![];
        for &(key, placeholder) in FIELDS {
            let input = cx.new(|cx| ComposerInput::new(placeholder, cx));
            subscriptions.push(cx.subscribe(
                &input,
                |_: &mut Shell, _, _: &crate::composer::ComposerInputEvent, cx| cx.notify(),
            ));
            inputs.insert(key, input);
        }
        let mut editor = Editor {
            project,
            device,
            template_picker: original.is_none(),
            original,
            draft,
            inputs,
            trigger: 0,
            focus_pending: true,
            hook: None,
            saving: false,
            error: None,
            _subscriptions: subscriptions,
        };
        load_config(&mut editor, cx);
        load_trigger(&mut editor, cx);
        let original = editor.original.clone();
        self.automations.editor_generation = self.automations.editor_generation.wrapping_add(1);
        let generation = self.automations.editor_generation;
        self.automations.hook_task = None;
        self.automations.history = None;
        self.close_session_info_overlay(cx);
        self.automations.editor = Some(editor);
        cx.notify();
        if let Some(original) = original
            && let Some(engine) = self.state.read(cx).engine().cloned()
        {
            let device = self.automations.project.as_ref().unwrap().1.clone();
            self.automations.hook_task = Some(cx.spawn(async move |this, cx| {
                let result = engine
                    .client()
                    .call(
                        a::GET,
                        serde_json::json!({"id":original.id,"targetDeviceId":device}),
                    )
                    .await;
                let _ = this.update(cx, |shell, cx| {
                    if shell.automations.editor_generation == generation
                        && let Some(editor) = shell.automations.editor.as_mut()
                        && editor
                            .original
                            .as_ref()
                            .is_some_and(|a| a.id == original.id)
                    {
                        if let Ok(value) = result
                            && let Some(hook) = value.get("webhook")
                        {
                            editor.hook = Some(a::AutomationHook {
                                automation_id: original.id,
                                url: hook["url"].as_str().unwrap_or("").into(),
                                token: hook["token"].as_str().unwrap_or("").into(),
                            });
                        }
                        cx.notify();
                    }
                });
            }));
        }
    }
    pub(super) fn save_automation(&mut self, cx: &mut Context<Self>) {
        if self.automations.busy {
            return;
        }
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if editor.saving {
            return;
        }
        let config = match read_config(editor, cx) {
            Ok(c) => c,
            Err(e) => {
                editor.error = Some(e);
                cx.notify();
                return;
            }
        };
        let params = serde_json::json!({"id":editor.original.as_ref().map(|a|&a.id),"expectedRevision":editor.original.as_ref().map(|a|a.revision),"config":config});
        editor.saving = true;
        self.automation_operation(a::SAVE, params, cx);
    }
    fn select_automation_template(&mut self, template: serde_json::Value, cx: &mut Context<Self>) {
        if self.automations.busy {
            return;
        }
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        for (field, key) in [
            ("name", "name"),
            ("description", "description"),
            ("prompt", "prompt"),
        ] {
            put(editor, field, template[key].as_str().unwrap_or(""), cx);
        }
        if let Ok(action) = serde_json::from_value(template["action"].clone()) {
            editor.draft.action = action;
        }
        if let Ok(trigger) = serde_json::from_value(template["trigger"].clone()) {
            editor.draft.triggers = vec![trigger];
            editor.trigger = 0;
            load_trigger(editor, cx);
        }
        editor.template_picker = false;
        cx.notify();
    }
    fn automation_trigger_kind(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        if self.automations.busy {
            return;
        }
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if trigger_kind(&editor.draft.triggers[editor.trigger]) == kind {
            return;
        }
        editor.draft.triggers[editor.trigger] = default_trigger(kind);
        load_trigger(editor, cx);
        cx.notify();
    }
    fn automation_trigger_step(&mut self, add: bool, remove: bool, cx: &mut Context<Self>) {
        if self.automations.busy {
            return;
        }
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        editor.draft.triggers[editor.trigger] = read_trigger(editor, cx);
        if add {
            if editor.draft.triggers.len() >= 20 {
                editor.error = Some("Up to 20 triggers are supported".into());
                cx.notify();
                return;
            }
            editor.draft.triggers.push(a::AutomationTrigger::Manual {});
            editor.trigger = editor.draft.triggers.len() - 1;
        } else if remove {
            editor.draft.triggers.remove(editor.trigger);
            if editor.draft.triggers.is_empty() {
                editor.draft.triggers.push(a::AutomationTrigger::Manual {});
            }
            editor.trigger = editor.trigger.min(editor.draft.triggers.len() - 1);
        } else {
            editor.trigger = (editor.trigger + 1) % editor.draft.triggers.len();
        }
        load_trigger(editor, cx);
        cx.notify();
    }
    pub(super) fn render_automation_editor(
        &mut self,
        viewport: gpui::Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = Theme::of(cx).clone();
        let editor = self.automations.editor.as_mut()?;
        if std::mem::take(&mut editor.focus_pending) {
            window.focus(&editor.inputs["name"].focus_handle(cx), cx);
        }
        let fields = editor.inputs.clone();
        let draft = editor.draft.clone();
        let trigger = draft.triggers[editor.trigger].clone();
        let kind = trigger_kind(&trigger);
        let original = editor.original.clone();
        let saving = editor.saving;
        let error = editor.error.clone();
        let hook = editor.hook.clone();
        let template_picker = editor.template_picker;
        let trigger_index = editor.trigger;
        let mut card = popover::dialog_card(&theme)
            .id("automation-editor-card")
            .w(px(600.0))
            .max_h(viewport.height - px(80.0))
            .overflow_y_scroll()
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !this.automations.busy {
                    this.automations.editor = None;
                    cx.notify();
                }
            }))
            .child(popover::dialog_title(
                &theme,
                if original.is_some() {
                    "Edit automation"
                } else {
                    "New automation"
                },
            ))
            .child(
                button(
                    &theme,
                    if template_picker {
                        "Hide templates"
                    } else {
                        "Browse templates"
                    },
                    "automation-templates-toggle",
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(e) = this.automations.editor.as_mut() {
                        e.template_picker = !e.template_picker;
                    }
                    cx.notify();
                })),
            );
        if template_picker {
            let mut templates = div()
                .id("automation-template-list")
                .max_h(px(180.0))
                .overflow_y_scroll()
                .flex()
                .flex_col();
            for template in self.automations.templates.clone() {
                let title = template["name"].as_str().unwrap_or("Template").to_owned();
                let id = template["id"].as_str().unwrap_or("template").to_owned();
                templates = templates.child(
                    button(&theme, &title, format!("automation-template-{id}")).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.select_automation_template(template.clone(), cx)
                        }),
                    ),
                );
            }
            card = card.child(templates);
        }
        card = card
            .child(field(&theme, "Name", &fields["name"], false))
            .child(field(&theme, "Description", &fields["description"], false))
            .child(field(&theme, "Instructions", &fields["prompt"], true));
        card = card.child(label(&theme, "Action"));
        let mut actions = div().flex().flex_wrap().gap(px(4.0));
        for (action, title, id) in [
            (a::AutomationAction::NewSession, "New session", "new"),
            (
                a::AutomationAction::ExistingSession,
                "Existing session",
                "existing",
            ),
            (a::AutomationAction::AutoTriage, "Slack triage", "triage"),
            (a::AutomationAction::CodeScan, "Read-only scan", "scan"),
        ] {
            actions = actions.child(
                button(
                    &theme,
                    &format!("{} {title}", if draft.action == action { "●" } else { "○" }),
                    format!("automation-action-{id}"),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(e) = this.automations.editor.as_mut() {
                        e.draft.action = action;
                    }
                    cx.notify();
                })),
            );
        }
        card = card.child(actions);
        if draft.action == a::AutomationAction::ExistingSession {
            card = card.child(field(
                &theme,
                "Existing session ID",
                &fields["session"],
                false,
            ));
        }
        card = card.child(label(
            &theme,
            &format!("Trigger {} of {}", trigger_index + 1, draft.triggers.len()),
        ));
        let mut kinds = div().flex().flex_wrap().gap(px(4.0));
        for &(key, title) in TRIGGERS {
            kinds = kinds.child(
                button(
                    &theme,
                    &format!("{} {title}", if key == kind { "●" } else { "○" }),
                    format!("automation-trigger-{key}"),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.automation_trigger_kind(key, cx))),
            );
        }
        card = card.child(kinds);
        match &trigger {
            a::AutomationTrigger::Schedule { .. } => {
                card = card
                    .child(field(
                        &theme,
                        "Cron · minute hour day month weekday",
                        &fields["cron"],
                        false,
                    ))
                    .child(field(&theme, "Timezone", &fields["timezone"], false))
                    .child(field(
                        &theme,
                        "Run once at (optional ISO timestamp)",
                        &fields["once"],
                        false,
                    ));
            }
            a::AutomationTrigger::Slack {
                include_bot_messages,
                alerts_only,
                ..
            } => {
                card = card
                    .child(field(
                        &theme,
                        "Slack events · message, mention, reaction",
                        &fields["events"],
                        false,
                    ))
                    .child(field(
                        &theme,
                        "Channel IDs · comma separated, empty means all visible channels",
                        &fields["channels"],
                        false,
                    ))
                    .child(field(
                        &theme,
                        "Keywords · comma separated, any match",
                        &fields["keywords"],
                        false,
                    ))
                    .child(field(
                        &theme,
                        "Bot IDs · optional allowlist",
                        &fields["bots"],
                        false,
                    ));
                for (key, title, value) in [
                    ("bots", "Include bot messages", *include_bot_messages),
                    ("alerts", "Only actionable production alerts", *alerts_only),
                ] {
                    card = card.child(
                        button(
                            &theme,
                            &format!("{} {title}", if value { "✓" } else { "○" }),
                            format!("automation-slack-{key}"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(e) = this.automations.editor.as_mut()
                                && let a::AutomationTrigger::Slack {
                                    include_bot_messages,
                                    alerts_only,
                                    ..
                                } = &mut e.draft.triggers[e.trigger]
                            {
                                if key == "bots" {
                                    *include_bot_messages = !*include_bot_messages
                                } else {
                                    *alerts_only = !*alerts_only
                                }
                            }
                            cx.notify();
                        })),
                    );
                }
                card = card.child(note(
                    &theme,
                    "Slack filters match incoming events from your connected workspace.",
                ));
            }
            a::AutomationTrigger::Github { .. } => {
                for (key, title) in [
                    ("events", "GitHub events"),
                    ("repositories", "Repositories · owner/repository"),
                    ("actions", "Actions · opened, reopened"),
                ] {
                    card = card.child(field(&theme, title, &fields[key], false));
                }
            }
            a::AutomationTrigger::Webhook {} => {
                card = card.child(note(
                    &theme,
                    "Save this automation to obtain its authenticated webhook URL.",
                ));
                if let Some(hook) = hook {
                    for (key, title, value) in [
                        ("url", "Copy webhook URL", hook.url),
                        ("token", "Copy bearer token", hook.token),
                    ] {
                        if !value.is_empty() {
                            card = card.child(
                                button(&theme, title, format!("automation-hook-{key}")).on_click(
                                    cx.listener(move |_, _, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            value.clone(),
                                        ))
                                    }),
                                ),
                            );
                        }
                    }
                }
            }
            a::AutomationTrigger::Manual {} => {
                card = card.child(note(
                    &theme,
                    "Run this automation on demand from its project.",
                ));
            }
            a::AutomationTrigger::SecurityScan {} => {
                card = card.child(note(
                    &theme,
                    "Run when a connected security scan completes.",
                ));
            }
            a::AutomationTrigger::SnapshotBuild {} => {
                card = card.child(note(
                    &theme,
                    "Run when a connected snapshot build completes.",
                ));
            }
        }
        let mut trigger_controls = div().flex().gap(px(6.0));
        for (operation, title) in [
            ("next", "Next trigger"),
            ("add", "Add trigger"),
            ("remove", "Remove trigger"),
        ] {
            trigger_controls = trigger_controls.child(
                button(&theme, title, format!("automation-trigger-{operation}")).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.automation_trigger_step(operation == "add", operation == "remove", cx)
                    }),
                ),
            );
        }
        card = card.child(trigger_controls);
        if draft.action == a::AutomationAction::AutoTriage {
            card = card.child(note(&theme, "Triage incoming alerts, deduplicate related incidents, and investigate actionable failures."));
        }
        card = card
            .child(field(&theme, "Agent harness", &fields["harness"], false))
            .child(field(&theme, "Model (optional)", &fields["model"], false));
        if self.automations.capabilities["cloudMachines"] == true || draft.cloud_machine.is_some() {
            card = card.child(
                button(
                    &theme,
                    if draft.cloud_machine.is_some() {
                        "✓ Run on a cloud machine"
                    } else {
                        "○ Run on a cloud machine"
                    },
                    "automation-cloud-toggle",
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(editor) = this.automations.editor.as_mut() {
                        editor.draft.cloud_machine = if editor.draft.cloud_machine.is_some() {
                            None
                        } else {
                            Some(a::AutomationCloudMachine {
                                project_id: get(editor, "cloud_project", cx),
                                provider_id: "boxd".into(),
                                base_ref: get(editor, "cloud_ref", cx),
                            })
                        };
                    }
                    cx.notify();
                })),
            );
            if draft.cloud_machine.is_some() {
                card = card.child(field(&theme, "Cloud project ID", &fields["cloud_project"], false))
                    .child(field(&theme, "Base ref", &fields["cloud_ref"], false))
                    .child(note(&theme, "Each run starts a cloud workspace. Network isolation, spend limits and MCP selection are not configurable here."));
            }
        }
        card = card
            .child(field(
                &theme,
                "Slack completion destinations · team/channel",
                &fields["slack"],
                false,
            ))
            .child(field(
                &theme,
                "Email completion addresses",
                &fields["email"],
                false,
            ))
            .child(field(
                &theme,
                "Maximum concurrent runs (1–20)",
                &fields["concurrency"],
                false,
            ))
            .child(field(&theme, "Rate limit · runs", &fields["rate"], false))
            .child(field(
                &theme,
                "Rate window · seconds",
                &fields["window"],
                false,
            ));
        for (key, title, value) in [
            ("enabled", "Enabled", draft.enabled),
            ("queue", "Queue while busy", draft.queue.enabled),
        ] {
            card = card.child(
                button(
                    &theme,
                    &format!("{} {title}", if value { "✓" } else { "○" }),
                    format!("automation-option-{key}"),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(editor) = this.automations.editor.as_mut() {
                        if key == "enabled" {
                            editor.draft.enabled = !editor.draft.enabled;
                        } else {
                            editor.draft.queue.enabled = !editor.draft.queue.enabled;
                        }
                    }
                    cx.notify();
                })),
            );
        }
        card = card.child(self.automation_readiness(&theme, cx));
        if let Some(error) = error {
            card = card.child(
                div()
                    .mt(px(8.0))
                    .text_color(theme.danger)
                    .child(SharedString::from(error)),
            );
        }
        card = card.child(
            div()
                .mt(px(16.0))
                .flex()
                .justify_end()
                .gap(px(8.0))
                .when_some(original, |row, a| {
                    row.child(
                        button(&theme, "Delete", "automation-delete")
                            .text_color(theme.danger)
                            .when(!saving, |b| {
                                b.on_click(cx.listener(move |this, _, _, cx| {
                                    this.automation_operation(
                                        a::DELETE,
                                        serde_json::json!({"id":a.id}),
                                        cx,
                                    )
                                }))
                            }),
                    )
                })
                .child(
                    button(&theme, "Cancel", "automation-editor-close").when(!saving, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| {
                            this.automations.editor = None;
                            cx.notify();
                        }))
                    }),
                )
                .child(
                    popover::btn_primary(
                        &theme,
                        if saving {
                            "Saving…"
                        } else {
                            "Save automation"
                        },
                    )
                    .id("automation-save")
                    .when(!saving, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| this.save_automation(cx)))
                    }),
                ),
        );
        Some(popover::modal(
            "automation-editor",
            viewport,
            card.into_any_element(),
        ))
    }
}
fn note(theme: &Theme, text: &str) -> gpui::Div {
    div()
        .mt(px(6.0))
        .text_size(px(11.0))
        .text_color(theme.text_muted)
        .child(SharedString::from(text.to_owned()))
}
fn field(theme: &Theme, title: &str, input: &Entity<ComposerInput>, multiline: bool) -> gpui::Div {
    div()
        .child(label(theme, title))
        .child(popover::dialog_field(
            div()
                .h(px(if multiline { 112.0 } else { 28.0 }))
                .overflow_hidden()
                .child(input.clone())
                .into_any_element(),
        ))
}
fn put(editor: &Editor, key: &'static str, text: &str, cx: &mut Context<Shell>) {
    editor.inputs[key].update(cx, |input, cx| input.set_text(text.to_owned(), cx));
}
fn get(editor: &Editor, key: &str, cx: &App) -> String {
    editor.inputs[key].read(cx).text().trim().to_owned()
}
fn csv(s: String) -> Vec<String> {
    s.split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
fn load_config(editor: &mut Editor, cx: &mut Context<Shell>) {
    let c = editor.draft.clone();
    for (key, value) in [
        ("name", c.name),
        ("description", c.description),
        ("prompt", c.prompt),
        ("harness", String::from(c.agent.harness)),
        ("model", c.agent.model.unwrap_or_default()),
        ("session", c.session_id.unwrap_or_default()),
        ("concurrency", c.queue.max_concurrency.to_string()),
        ("rate", c.rate_limit.count.to_string()),
        ("window", c.rate_limit.window_seconds.to_string()),
        (
            "slack",
            c.notifications
                .iter()
                .filter(|n| n.channel == a::NotificationChannel::Slack)
                .map(|n| n.destination.clone())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        (
            "email",
            c.notifications
                .iter()
                .filter(|n| n.channel == a::NotificationChannel::Email)
                .map(|n| n.destination.clone())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        (
            "cloud_project",
            c.cloud_machine
                .as_ref()
                .map(|m| m.project_id.clone())
                .unwrap_or_default(),
        ),
        (
            "cloud_ref",
            c.cloud_machine
                .map(|m| m.base_ref)
                .unwrap_or_else(|| "HEAD".into()),
        ),
    ] {
        put(editor, key, &value, cx);
    }
}
fn load_trigger(editor: &mut Editor, cx: &mut Context<Shell>) {
    match editor.draft.triggers[editor.trigger].clone() {
        a::AutomationTrigger::Schedule {
            cron,
            timezone,
            once_at,
        } => {
            for (k, v) in [
                ("cron", cron),
                ("timezone", timezone),
                ("once", once_at.unwrap_or_default()),
            ] {
                put(editor, k, &v, cx)
            }
        }
        a::AutomationTrigger::Slack {
            events,
            channel_ids,
            keywords,
            bot_ids,
            ..
        } => {
            for (k, v) in [
                ("events", events),
                ("channels", channel_ids),
                ("keywords", keywords),
                ("bots", bot_ids),
            ] {
                put(editor, k, &v.join(", "), cx)
            }
        }
        a::AutomationTrigger::Github {
            events,
            repositories,
            actions,
        } => {
            for (k, v) in [
                ("events", events),
                ("repositories", repositories),
                ("actions", actions),
            ] {
                put(editor, k, &v.join(", "), cx)
            }
        }
        _ => {}
    }
}
fn trigger_kind(t: &a::AutomationTrigger) -> &'static str {
    match t {
        a::AutomationTrigger::Manual {} => "manual",
        a::AutomationTrigger::Schedule { .. } => "schedule",
        a::AutomationTrigger::Slack { .. } => "slack",
        a::AutomationTrigger::Github { .. } => "github",
        a::AutomationTrigger::Webhook {} => "webhook",
        a::AutomationTrigger::SecurityScan {} => "security_scan",
        a::AutomationTrigger::SnapshotBuild {} => "snapshot_build",
    }
}
fn default_trigger(kind: &str) -> a::AutomationTrigger {
    match kind {
        "schedule" => a::AutomationTrigger::Schedule {
            cron: "0 9 * * MON-FRI".into(),
            timezone: "UTC".into(),
            once_at: None,
        },
        "slack" => a::AutomationTrigger::Slack {
            events: vec!["message".into()],
            channel_ids: vec![],
            keywords: vec![],
            include_bot_messages: false,
            bot_ids: vec![],
            alerts_only: false,
        },
        "github" => a::AutomationTrigger::Github {
            events: vec!["issues".into()],
            repositories: vec![],
            actions: vec!["opened".into()],
        },
        "webhook" => a::AutomationTrigger::Webhook {},
        "security_scan" => a::AutomationTrigger::SecurityScan {},
        "snapshot_build" => a::AutomationTrigger::SnapshotBuild {},
        _ => a::AutomationTrigger::Manual {},
    }
}
fn read_trigger(e: &Editor, cx: &App) -> a::AutomationTrigger {
    match &e.draft.triggers[e.trigger] {
        a::AutomationTrigger::Schedule { .. } => {
            let once = get(e, "once", cx);
            a::AutomationTrigger::Schedule {
                cron: get(e, "cron", cx),
                timezone: get(e, "timezone", cx),
                once_at: (!once.is_empty()).then_some(once),
            }
        }
        a::AutomationTrigger::Slack {
            include_bot_messages,
            alerts_only,
            ..
        } => a::AutomationTrigger::Slack {
            events: csv(get(e, "events", cx)),
            channel_ids: csv(get(e, "channels", cx)),
            keywords: csv(get(e, "keywords", cx)),
            bot_ids: csv(get(e, "bots", cx)),
            include_bot_messages: *include_bot_messages,
            alerts_only: *alerts_only,
        },
        a::AutomationTrigger::Github { .. } => a::AutomationTrigger::Github {
            events: csv(get(e, "events", cx)),
            repositories: csv(get(e, "repositories", cx)),
            actions: csv(get(e, "actions", cx)),
        },
        other => other.clone(),
    }
}
fn read_config(e: &Editor, cx: &App) -> Result<a::AutomationConfig, String> {
    let mut c = e.draft.clone();
    c.name = get(e, "name", cx);
    c.description = get(e, "description", cx);
    c.prompt = e.inputs["prompt"].read(cx).text().to_owned();
    let harness =
        HarnessId::try_from(get(e, "harness", cx)).map_err(|_| "Choose a valid agent harness")?;
    let model = get(e, "model", cx);
    let model = (!model.is_empty()).then_some(model);
    if harness != c.agent.harness || model != c.agent.model {
        c.agent.model_options.clear();
        c.agent.reasoning = None;
    }
    c.agent.harness = harness;
    c.agent.model = model;
    c.session_id = if c.action == a::AutomationAction::ExistingSession {
        Some(get(e, "session", cx))
    } else {
        None
    };
    c.queue.max_concurrency = get(e, "concurrency", cx)
        .parse()
        .map_err(|_| "Concurrency must be a whole number")?;
    c.rate_limit.count = get(e, "rate", cx)
        .parse()
        .map_err(|_| "Rate limit must be a whole number")?;
    c.rate_limit.window_seconds = get(e, "window", cx)
        .parse()
        .map_err(|_| "Rate window must be whole seconds")?;
    c.notifications =
        csv(get(e, "slack", cx))
            .into_iter()
            .map(|destination| a::AutomationNotification {
                channel: a::NotificationChannel::Slack,
                destination,
            })
            .chain(csv(get(e, "email", cx)).into_iter().map(|destination| {
                a::AutomationNotification {
                    channel: a::NotificationChannel::Email,
                    destination,
                }
            }))
            .collect();
    if let Some(machine) = c.cloud_machine.as_mut() {
        machine.project_id = get(e, "cloud_project", cx);
        machine.base_ref = get(e, "cloud_ref", cx);
    }
    c.triggers[e.trigger] = read_trigger(e, cx);
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn editing_one_trigger_preserves_other_triggers_and_agent_options(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let draft: a::AutomationConfig = serde_json::from_value(serde_json::json!({
                "projectId":"project", "name":"Triage", "description":"Existing rule", "enabled":false,
                "action":"auto_triage", "prompt":"Investigate", "agent":{
                    "harness":"claude-code", "model":"custom-model", "reasoning":null,
                    "modelOptions":{"custom":"keep"}, "sandbox":"workspace-write"
                },
                "triggers":[{"_tag":"schedule","cron":"0 9 * * MON-FRI","timezone":"UTC"},
                    {"_tag":"slack","events":["message"],"channelIds":["C123"],"keywords":["alert"],
                    "includeBotMessages":true,"botIds":["B123"],"alertsOnly":true}],
                "cloudMachine":{"projectId":"cloud-project","providerId":"boxd","baseRef":"main"}
            })).unwrap();
            let inputs = FIELDS.iter().map(|&(key, placeholder)| {
                (key, cx.new(|cx| ComposerInput::new(placeholder, cx)))
            }).collect();
            let editor = Editor { project:"project".into(), device:"device".into(), original:None,
                draft:draft.clone(), inputs, trigger:1, template_picker:false, focus_pending:false,
                hook:None, saving:false, error:None, _subscriptions:vec![] };
            for (key, value) in [("name","Updated triage"),("description","Existing rule"),("prompt","Investigate"),
                ("harness","claude-code"),("model","custom-model"),("concurrency","1"),("rate","60"),
                ("window","3600"),("events","message"),("channels","C123, C456"),("keywords","alert"),
                ("bots","B123"),("cloud_project","cloud-project"),("cloud_ref","main"),
                ("slack","T123/C123"),("email","ops@example.test")] {
                editor.inputs[key].update(cx, |input, cx| input.set_text(value.to_owned(), cx));
            }
            let saved = read_config(&editor, cx).unwrap();
            assert_eq!(saved.triggers[0], draft.triggers[0]);
            assert_eq!(saved.agent, draft.agent);
            assert_eq!(saved.cloud_machine, draft.cloud_machine);
            assert_eq!(saved.notifications.len(),2);
            assert!(matches!(&saved.triggers[1], a::AutomationTrigger::Slack { channel_ids, bot_ids, include_bot_messages:true, alerts_only:true, .. }
                if channel_ids == &["C123", "C456"] && bot_ids == &["B123"]));
            editor.inputs["model"].update(cx, |input, cx| input.set_text("different-model".to_owned(), cx));
            assert!(read_config(&editor, cx).unwrap().agent.model_options.is_empty());
        });
    }
}
