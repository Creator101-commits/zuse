//! The automation editor: a template gallery for new automations, then one
//! sectioned form (basics, triggers, action, agent, notifications, advanced)
//! with live schedule previews and inline validation.
use super::format;
use super::*;
use std::collections::BTreeMap;
use zuse_protocol::{ChatConfig, HarnessId, SandboxLevel};

const EDITOR_WIDTH: f32 = 640.0;

pub(super) struct Editor {
    pub(super) project: String,
    pub(super) device: String,
    pub(super) original: Option<a::Automation>,
    draft: a::AutomationConfig,
    inputs: BTreeMap<&'static str, Entity<ComposerInput>>,
    trigger: usize,
    /// New automations open on the template gallery.
    gallery: bool,
    category: Option<String>,
    advanced: bool,
    /// The selected schedule runs once rather than repeating.
    once: bool,
    focus_pending: bool,
    hook: Option<a::AutomationHook>,
    copied: Option<&'static str>,
    pub(super) saving: bool,
    pub(super) confirm_delete: bool,
    pub(super) error: Option<String>,
    field_errors: BTreeMap<&'static str, String>,
    _subscriptions: Vec<Subscription>,
}

const FIELDS: &[(&str, &str)] = &[
    ("name", "Daily code review"),
    ("description", "Optional — a note for your team"),
    (
        "prompt",
        "Review commits from the last day. Report bugs and missing tests with file references.",
    ),
    ("cron", "0 9 * * MON-FRI"),
    ("timezone", "UTC"),
    ("once", "2026-11-14T09:00:00+00:00"),
    ("channels", "C0123456, C0789012"),
    ("keywords", "bug, error, incident"),
    ("bots", "B0123456"),
    ("repositories", "owner/repository"),
    ("actions", "opened, reopened"),
    ("session", "Session ID"),
    ("slack", "C0123456 or T0123456/C0123456"),
    ("email", "you@example.com"),
    ("concurrency", "1"),
    ("rate", "60"),
    ("window", "3600"),
    ("model", "Default for this agent"),
    ("cloud_project", "Connected cloud project ID"),
    ("cloud_ref", "main"),
];

const TRIGGERS: &[&str] = &[
    "manual",
    "schedule",
    "slack",
    "github",
    "webhook",
    "security_scan",
    "snapshot_build",
];

const HARNESSES: &[HarnessId] = &[
    HarnessId::ClaudeCode,
    HarnessId::Codex,
    HarnessId::Cursor,
    HarnessId::Gemini,
    HarnessId::Opencode,
];

const ACCESS: &[(SandboxLevel, &str, &str)] = &[
    (
        SandboxLevel::ReadOnly,
        "Read-only",
        "The agent can read the project but not change files.",
    ),
    (
        SandboxLevel::WorkspaceWrite,
        "Edits",
        "The agent can edit files in the project workspace.",
    ),
    (
        SandboxLevel::Auto,
        "Auto",
        "Edits are allowed; risky commands are reviewed automatically.",
    ),
    (
        SandboxLevel::DangerFullAccess,
        "Full access",
        "No sandbox. Only use this for trusted, well-scoped instructions.",
    ),
];

fn needs_cloud(trigger: &a::AutomationTrigger) -> bool {
    !matches!(
        trigger,
        a::AutomationTrigger::Manual {} | a::AutomationTrigger::Schedule { .. }
    )
}

impl Shell {
    #[cfg(feature = "browser-fixture")]
    pub(in crate::shell) fn fixture_automations(&mut self, variant: &str, cx: &mut Context<Self>) {
        self.automations.project = Some(("project".into(), "local".into()));
        self.automations.manager = true;
        self.automations.loading = false;
        self.automations.loaded = true;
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
                move |this: &mut Shell, _, _: &crate::composer::ComposerInputEvent, cx| {
                    if let Some(editor) = this.automations.editor.as_mut()
                        && editor.field_errors.remove(key).is_some()
                    {
                        editor.error = None;
                    }
                    cx.notify()
                },
            ));
            inputs.insert(key, input);
        }
        let advanced = original.as_ref().is_some_and(|a| {
            a.config.cloud_machine.is_some()
                || a.config.queue != a::AutomationQueue::default()
                || a.config.rate_limit != a::AutomationRateLimit::default()
        });
        let mut editor = Editor {
            project,
            device,
            gallery: original.is_none() && !self.automations.templates.is_empty(),
            category: None,
            advanced,
            once: false,
            original,
            draft,
            inputs,
            trigger: 0,
            focus_pending: true,
            hook: None,
            copied: None,
            saving: false,
            confirm_delete: false,
            error: None,
            field_errors: BTreeMap::new(),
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
        if editor.saving || editor.gallery {
            return;
        }
        let config = match validate(editor, cx) {
            Ok(c) => c,
            Err(()) => {
                if editor.error.is_none() && !editor.field_errors.is_empty() {
                    editor.error = Some("Fix the highlighted fields to save.".into());
                }
                cx.notify();
                return;
            }
        };
        let params = serde_json::json!({"id":editor.original.as_ref().map(|a|&a.id),"expectedRevision":editor.original.as_ref().map(|a|a.revision),"config":config});
        editor.saving = true;
        editor.error = None;
        self.automation_operation(a::SAVE, params, cx);
    }

    pub(super) fn start_blank_automation(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.automations.editor.as_mut() {
            editor.gallery = false;
            editor.focus_pending = true;
        }
        cx.notify();
    }

    pub(super) fn select_automation_template(
        &mut self,
        template: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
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
        if let Ok(mut trigger) =
            serde_json::from_value::<a::AutomationTrigger>(template["trigger"].clone())
        {
            // Templates are written in UTC; schedule them in the user's zone.
            if let a::AutomationTrigger::Schedule { timezone, .. } = &mut trigger
                && timezone == "UTC"
            {
                *timezone = format::local_timezone();
            }
            editor.draft.triggers = vec![trigger];
            editor.trigger = 0;
            load_trigger(editor, cx);
        }
        editor.gallery = false;
        editor.focus_pending = true;
        editor.field_errors.clear();
        editor.error = None;
        cx.notify();
    }

    fn select_automation_trigger(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if index == editor.trigger || index >= editor.draft.triggers.len() {
            return;
        }
        editor.draft.triggers[editor.trigger] = read_trigger(editor, cx);
        editor.trigger = index;
        load_trigger(editor, cx);
        cx.notify();
    }

    fn add_automation_trigger(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if editor.draft.triggers.len() >= 20 {
            editor.error = Some("An automation can have up to 20 triggers.".into());
            cx.notify();
            return;
        }
        editor.draft.triggers[editor.trigger] = read_trigger(editor, cx);
        let kind = if editor
            .draft
            .triggers
            .iter()
            .any(|t| matches!(t, a::AutomationTrigger::Schedule { .. }))
        {
            "manual"
        } else {
            "schedule"
        };
        editor.draft.triggers.push(default_trigger(kind));
        editor.trigger = editor.draft.triggers.len() - 1;
        load_trigger(editor, cx);
        cx.notify();
    }

    fn remove_automation_trigger(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if editor.draft.triggers.len() <= 1 {
            return;
        }
        editor.draft.triggers[editor.trigger] = read_trigger(editor, cx);
        editor.draft.triggers.remove(index);
        editor.trigger = if editor.trigger > index {
            editor.trigger - 1
        } else {
            editor.trigger.min(editor.draft.triggers.len() - 1)
        };
        load_trigger(editor, cx);
        cx.notify();
    }

    fn automation_trigger_kind(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        if self.automations.busy {
            return;
        }
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if format::trigger_kind(&editor.draft.triggers[editor.trigger]) == kind {
            return;
        }
        editor.draft.triggers[editor.trigger] = default_trigger(kind);
        editor.field_errors.clear();
        load_trigger(editor, cx);
        cx.notify();
    }

    fn update_automation_editor(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Editor, &mut Context<Self>),
    ) {
        if let Some(editor) = self.automations.editor.as_mut() {
            f(editor, cx);
        }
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
        if !editor.gallery && std::mem::take(&mut editor.focus_pending) {
            window.focus(&editor.inputs["name"].focus_handle(cx), cx);
        }
        let gallery = editor.gallery;
        let original = editor.original.clone();
        let saving = editor.saving;
        let enabled = editor.draft.enabled;
        let from_gallery = original.is_none() && !self.automations.templates.is_empty();
        let title = if gallery {
            "New automation"
        } else if original.is_some() {
            "Edit automation"
        } else {
            "New automation"
        };
        let subtitle = if gallery {
            "Start from a template or build your own."
        } else {
            ""
        };
        let leading = (!gallery && from_gallery).then(|| {
            icon_button(
                &theme,
                "automation-editor-back",
                icons::ARROW_LEFT,
                "Templates",
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.update_automation_editor(cx, |e, _| e.gallery = true)
            }))
            .into_any_element()
        });
        let enabled_toggle = (!gallery).then(|| {
            div()
                .id("automation-enabled")
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(6.0))
                .cursor_pointer()
                .role(gpui::Role::Switch)
                .aria_label("Enabled")
                .aria_toggled(if enabled {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
                .text_size(crate::typography::text_xs())
                .text_color(theme.text_muted)
                .child(if enabled { "Enabled" } else { "Disabled" })
                .child(crate::settings::widgets::toggle_switch(
                    &theme,
                    enabled,
                    "automation-enabled",
                ))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.update_automation_editor(cx, |e, _| e.draft.enabled = !e.draft.enabled)
                }))
                .into_any_element()
        });
        let header = modal_header(
            &theme,
            title,
            subtitle,
            leading,
            vec![
                enabled_toggle,
                Some(
                    icon_button(&theme, "automation-editor-x", icons::CLOSE, "Close")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.automations.busy {
                                this.automations.editor = None;
                                cx.notify();
                            }
                        }))
                        .into_any_element(),
                ),
            ],
        );
        let mut card = modal_card(&theme, EDITOR_WIDTH, viewport)
            .id("automation-editor-card")
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key == "escape" && !this.automations.busy {
                    this.automations.editor = None;
                    cx.notify();
                } else if keystroke.key == "enter"
                    && (keystroke.modifiers.platform || keystroke.modifiers.control)
                {
                    cx.stop_propagation();
                    this.save_automation(cx);
                }
            }))
            .child(header);
        if gallery {
            card = card.child(self.render_template_gallery(&theme, viewport, cx));
            return Some(popover::modal(
                "automation-editor",
                viewport,
                card.into_any_element(),
            ));
        }
        let body = self.render_editor_form(&theme, cx);
        let editor = self.automations.editor.as_ref()?;
        let error = editor.error.clone();
        let confirm_delete = editor.confirm_delete;
        let hosted = self.automations.capabilities["environment"] == "cloud"
            || self.automations.capabilities["cloudWake"] == true;
        let cloud_warning = enabled
            && !hosted
            && self.automations.loaded
            && editor.draft.triggers.iter().any(needs_cloud);
        card = card
            .child(
                div()
                    .id("automation-editor-scroll")
                    .max_h(viewport.height - px(210.0))
                    .overflow_y_scroll()
                    .mx(px(-20.0))
                    .px(px(20.0))
                    .child(body),
            )
            .when(cloud_warning, |card| {
                card.child(
                    crate::settings::widgets::warning_strip(
                        &theme,
                        "Slack, GitHub and webhook triggers only fire in a cloud project. Turn off \
                     Enabled to save this as a draft.",
                    )
                    .mt(px(0.0)),
                )
            })
            .when_some(error, |card, error| {
                card.child(crate::settings::widgets::error_strip(&theme, error).mt(px(0.0)))
            })
            .child(
                div()
                    .pt(px(12.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when_some(original, |row, automation| {
                        row.child(if confirm_delete {
                            popover::btn_danger(&theme, "Delete permanently")
                                .id("automation-delete")
                                .when(!saving, |b| {
                                    b.on_click(cx.listener(move |this, _, _, cx| {
                                        this.automation_operation(
                                            a::DELETE,
                                            serde_json::json!({"id":automation.id}),
                                            cx,
                                        )
                                    }))
                                })
                                .into_any_element()
                        } else {
                            button(&theme, "Delete", "automation-delete")
                                .text_color(theme.danger)
                                .when(!saving, |b| {
                                    b.on_click(cx.listener(|this, _, _, cx| {
                                        this.update_automation_editor(cx, |e, _| {
                                            e.confirm_delete = true
                                        })
                                    }))
                                })
                                .into_any_element()
                        })
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(crate::typography::text_xs())
                            .text_color(theme.text_muted.opacity(0.7))
                            .child(if cfg!(target_os = "macos") {
                                "⌘↵ to save"
                            } else {
                                "Ctrl+Enter to save"
                            }),
                    )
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
                            } else if self
                                .automations
                                .editor
                                .as_ref()
                                .is_some_and(|e| e.original.is_some())
                            {
                                "Save changes"
                            } else {
                                "Create automation"
                            },
                        )
                        .id("automation-save")
                        .when(saving, |b| b.opacity(0.6))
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

    fn render_template_gallery(
        &mut self,
        theme: &Theme,
        viewport: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self
            .automations
            .editor
            .as_ref()
            .and_then(|e| e.category.clone());
        let mut categories: Vec<String> = Vec::new();
        for template in &self.automations.templates {
            if let Some(category) = template["category"].as_str()
                && !categories.iter().any(|c| c == category)
            {
                categories.push(category.to_owned());
            }
        }
        let mut chips = div().flex().flex_wrap().gap(px(6.0)).child(
            chip(
                theme,
                "automation-category-all",
                "All",
                selected.is_none(),
                None,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.update_automation_editor(cx, |e, _| e.category = None)
            })),
        );
        for (index, category) in categories.into_iter().enumerate() {
            let active = selected.as_deref() == Some(category.as_str());
            let pick = category.clone();
            chips = chips.child(
                chip(
                    theme,
                    ("automation-category", index),
                    &category,
                    active,
                    None,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let pick = pick.clone();
                    this.update_automation_editor(cx, move |e, _| e.category = Some(pick))
                })),
            );
        }
        let templates: Vec<serde_json::Value> = self
            .automations
            .templates
            .iter()
            .filter(|t| {
                selected
                    .as_deref()
                    .is_none_or(|c| t["category"].as_str() == Some(c))
            })
            .cloned()
            .collect();
        let grid = self.template_grid(theme, &templates, selected.is_none(), cx);
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(chips)
            .child(
                div()
                    .id("automation-template-scroll")
                    .max_h(viewport.height - px(200.0))
                    .overflow_y_scroll()
                    .child(grid),
            )
            .into_any_element()
    }

    fn render_editor_form(&mut self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let editor = self.automations.editor.as_ref().unwrap();
        let fields = editor.inputs.clone();
        let errors = editor.field_errors.clone();
        let err = |key: &str| errors.get(key).cloned();
        let basics = section(theme, "Basics", None)
            .child(field(
                theme,
                "Name",
                &fields["name"],
                20.0,
                err("name"),
                None,
            ))
            .child(field(
                theme,
                "Instructions",
                &fields["prompt"],
                132.0,
                err("prompt"),
                Some(
                    "Sent to the agent on every run. Trigger content (Slack messages, issue \
                     text) is attached as untrusted evidence.",
                ),
            ))
            .child(field(
                theme,
                "Description",
                &fields["description"],
                20.0,
                None,
                None,
            ));
        let triggers = self.render_trigger_section(theme, cx);
        let action = self.render_action_section(theme, cx);
        let agent = self.render_agent_section(theme, cx);
        let editor = self.automations.editor.as_ref().unwrap();
        let notify = section(
            theme,
            "Notify when finished",
            Some("Optional. Each run's result is posted here as well as in its session."),
        )
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(
                    field(
                        theme,
                        "Slack channels",
                        &fields["slack"],
                        20.0,
                        err("slack"),
                        None,
                    )
                    .flex_1(),
                )
                .child(
                    field(
                        theme,
                        "Email addresses",
                        &fields["email"],
                        20.0,
                        err("email"),
                        None,
                    )
                    .flex_1(),
                ),
        );
        let advanced_open = editor.advanced;
        let advanced = self.render_advanced_section(theme, advanced_open, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(22.0))
            .pb(px(4.0))
            .child(basics)
            .child(triggers)
            .child(action)
            .child(agent)
            .child(notify)
            .child(advanced)
    }

    fn render_trigger_section(&mut self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let editor = self.automations.editor.as_ref().unwrap();
        let selected = editor.trigger;
        let live = read_trigger(editor, cx);
        let count = editor.draft.triggers.len();
        let kind = format::trigger_kind(&live);
        let mut tabs = div().flex().flex_wrap().items_center().gap(px(6.0));
        for (index, trigger) in editor.draft.triggers.iter().enumerate() {
            let shown = if index == selected { &live } else { trigger };
            let k = format::trigger_kind(shown);
            tabs = tabs.child(
                chip(
                    theme,
                    ("automation-trigger-tab", index),
                    format::trigger_title(k),
                    index == selected,
                    Some(format::trigger_icon(k)),
                )
                .tooltip(crate::settings::widgets::text_tooltip(
                    format::describe_trigger(shown),
                ))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.select_automation_trigger(index, cx)),
                )
                .when(count > 1, |chip| {
                    chip.child(
                        div()
                            .id(("automation-trigger-remove", index))
                            .ml(px(2.0))
                            .size(px(16.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(crate::theme::ink(0.1)))
                            .tooltip(crate::settings::widgets::text_tooltip("Remove trigger"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_automation_trigger(index, cx)
                            }))
                            .child(
                                icon(icons::CLOSE)
                                    .size(px(10.0))
                                    .text_color(theme.text_muted),
                            ),
                    )
                }),
            );
        }
        if count < 20 {
            tabs = tabs.child(
                chip(
                    theme,
                    "automation-trigger-add",
                    "Add trigger",
                    false,
                    Some(icons::PLUS),
                )
                .on_click(cx.listener(|this, _, _, cx| this.add_automation_trigger(cx))),
            );
        }
        let mut kinds = div().flex().flex_wrap().gap(px(6.0));
        for &key in TRIGGERS {
            kinds = kinds.child(
                chip(
                    theme,
                    SharedString::from(format!("automation-trigger-{key}")),
                    format::trigger_title(key),
                    key == kind,
                    Some(format::trigger_icon(key)),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.automation_trigger_kind(key, cx))),
            );
        }
        let detail = self.render_trigger_detail(theme, &live, cx);
        let mut section = section(
            theme,
            "When it runs",
            Some("Runs whenever any of these triggers fires."),
        );
        if count > 1 {
            section = section.child(tabs);
        }
        section
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .p(px(14.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.ink(0.02))
                    .child(div().child(label(theme, "Trigger")).child(kinds))
                    .child(detail),
            )
            .when(count <= 1, |el| {
                el.child(
                    div().child(
                        button(theme, "+ Add another trigger", "automation-trigger-add").on_click(
                            cx.listener(|this, _, _, cx| this.add_automation_trigger(cx)),
                        ),
                    ),
                )
            })
    }

    fn render_trigger_detail(
        &mut self,
        theme: &Theme,
        live: &a::AutomationTrigger,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let editor = self.automations.editor.as_ref().unwrap();
        let fields = editor.inputs.clone();
        let errors = editor.field_errors.clone();
        let err = |key: &str| errors.get(key).cloned();
        match live {
            a::AutomationTrigger::Schedule { cron, timezone, .. } => {
                let once = editor.once;
                let mode = segmented(
                    theme,
                    "automation-schedule-mode",
                    &[("Repeats", None), ("One time", None)],
                    usize::from(once),
                    cx.listener(|this, index: &usize, _, cx| {
                        let once = *index == 1;
                        this.update_automation_editor(cx, move |e, cx| {
                            if e.once == once {
                                return;
                            }
                            e.once = once;
                            if once && get(e, "once", cx).is_empty() {
                                let tomorrow = chrono::Local::now() + chrono::Duration::days(1);
                                let at = tomorrow
                                    .date_naive()
                                    .and_hms_opt(9, 0, 0)
                                    .and_then(|t| t.and_local_timezone(chrono::Local).single())
                                    .unwrap_or(tomorrow);
                                put(
                                    e,
                                    "once",
                                    &at.to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
                                    cx,
                                );
                            }
                            e.field_errors.remove("cron");
                            e.field_errors.remove("once");
                        })
                    }),
                );
                let preview = schedule_preview(theme, live);
                let mut out = div().flex().flex_col().gap(px(12.0)).child(mode);
                if once {
                    out = out.child(
                        div()
                            .flex()
                            .gap(px(12.0))
                            .child(
                                field(
                                    theme,
                                    "Run at",
                                    &fields["once"],
                                    20.0,
                                    err("once"),
                                    Some("Date and time with a UTC offset."),
                                )
                                .flex_1(),
                            )
                            .child(
                                field(
                                    theme,
                                    "Timezone",
                                    &fields["timezone"],
                                    20.0,
                                    err("timezone"),
                                    None,
                                )
                                .w(px(200.0)),
                            ),
                    );
                } else {
                    let mut presets = div().flex().flex_wrap().gap(px(6.0));
                    let mut matched = false;
                    for (index, &(title, expr)) in format::SCHEDULE_PRESETS.iter().enumerate() {
                        let active = cron.trim() == expr;
                        matched |= active;
                        presets = presets.child(
                            chip(theme, ("automation-preset", index), title, active, None)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.update_automation_editor(cx, move |e, cx| {
                                        put(e, "cron", expr, cx);
                                        e.field_errors.remove("cron");
                                    })
                                })),
                        );
                    }
                    presets = presets.child(chip(
                        theme,
                        "automation-preset-custom",
                        "Custom",
                        !matched,
                        None,
                    ));
                    out = out.child(presets).child(
                        div()
                            .flex()
                            .gap(px(12.0))
                            .child(
                                field(
                                    theme,
                                    "Cron expression",
                                    &fields["cron"],
                                    20.0,
                                    err("cron"),
                                    Some("minute · hour · day · month · weekday"),
                                )
                                .flex_1(),
                            )
                            .child(
                                field(
                                    theme,
                                    "Timezone",
                                    &fields["timezone"],
                                    20.0,
                                    err("timezone"),
                                    None,
                                )
                                .w(px(200.0)),
                            ),
                    );
                }
                let _ = timezone;
                out.child(preview).child(note(
                    theme,
                    "Missed runs while the host is offline are combined into one.",
                ))
            }
            a::AutomationTrigger::Slack {
                events,
                include_bot_messages,
                alerts_only,
                ..
            } => {
                let mut chips = div().flex().flex_wrap().gap(px(6.0));
                for &(id, title) in format::SLACK_EVENTS {
                    let on = events.iter().any(|e| e == id);
                    chips = chips.child(
                        chip(
                            theme,
                            SharedString::from(format!("automation-slack-event-{id}")),
                            title,
                            on,
                            None,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_automation_editor(cx, move |e, _| {
                                if let a::AutomationTrigger::Slack { events, .. } =
                                    &mut e.draft.triggers[e.trigger]
                                {
                                    toggle_value(events, id);
                                }
                                e.field_errors.remove("events");
                            })
                        })),
                    );
                }
                let include_bots = *include_bot_messages;
                let alerts = *alerts_only;
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .child(label(theme, "Listen for"))
                            .child(chips)
                            .when_some(err("events"), |el, e| el.child(field_error(theme, e))),
                    )
                    .child(field(
                        theme,
                        "Channels",
                        &fields["channels"],
                        20.0,
                        err("channels"),
                        Some("Slack channel IDs. Leave empty for every channel the app can see."),
                    ))
                    .child(field(
                        theme,
                        "Keywords",
                        &fields["keywords"],
                        20.0,
                        err("keywords"),
                        Some("Only run when a message contains one of these words."),
                    ))
                    .child(switch_row(
                        theme,
                        "automation-slack-bots",
                        "Include bot messages",
                        "Let alerts and integrations posted by bots trigger this automation.",
                        include_bots,
                        cx.listener(|this, _, _, cx| {
                            this.update_automation_editor(cx, |e, _| {
                                if let a::AutomationTrigger::Slack {
                                    include_bot_messages,
                                    ..
                                } = &mut e.draft.triggers[e.trigger]
                                {
                                    *include_bot_messages = !*include_bot_messages;
                                }
                            })
                        }),
                    ))
                    .when(include_bots, |el| {
                        el.child(field(
                            theme,
                            "Allowed bot IDs",
                            &fields["bots"],
                            20.0,
                            err("bots"),
                            Some("Optional. Only these bots can trigger it."),
                        ))
                    })
                    .child(switch_row(
                        theme,
                        "automation-slack-alerts",
                        "Only actionable production alerts",
                        "Ignore resolved, recovered, status and deployment notices. Needs a \
                         channel, bot ID and bot messages.",
                        alerts,
                        cx.listener(|this, _, _, cx| {
                            this.update_automation_editor(cx, |e, _| {
                                if let a::AutomationTrigger::Slack { alerts_only, .. } =
                                    &mut e.draft.triggers[e.trigger]
                                {
                                    *alerts_only = !*alerts_only;
                                }
                            })
                        }),
                    ))
            }
            a::AutomationTrigger::Github { events, .. } => {
                let mut chips = div().flex().flex_wrap().gap(px(6.0));
                for &(id, title) in format::GITHUB_EVENTS {
                    let on = events.iter().any(|e| e == id);
                    chips = chips.child(
                        chip(
                            theme,
                            SharedString::from(format!("automation-github-event-{id}")),
                            title,
                            on,
                            None,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_automation_editor(cx, move |e, _| {
                                if let a::AutomationTrigger::Github { events, .. } =
                                    &mut e.draft.triggers[e.trigger]
                                {
                                    toggle_value(events, id);
                                }
                                e.field_errors.remove("events");
                            })
                        })),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .child(label(theme, "Events"))
                            .child(chips)
                            .when_some(err("events"), |el, e| el.child(field_error(theme, e))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(12.0))
                            .child(
                                field(
                                    theme,
                                    "Repositories",
                                    &fields["repositories"],
                                    20.0,
                                    err("repositories"),
                                    Some("Leave empty for every repository the app can access."),
                                )
                                .flex_1(),
                            )
                            .child(
                                field(
                                    theme,
                                    "Actions",
                                    &fields["actions"],
                                    20.0,
                                    err("actions"),
                                    Some("Leave empty for all actions."),
                                )
                                .flex_1(),
                            ),
                    )
            }
            a::AutomationTrigger::Manual {} => div().child(note(
                theme,
                "Start it with Run now from the automations list or the session card, or from a \
                 terminal with `zuse automations run`.",
            )),
            other => {
                let what = match other {
                    a::AutomationTrigger::SecurityScan {} => {
                        "Your scanner calls this URL when a scan completes."
                    }
                    a::AutomationTrigger::SnapshotBuild {} => {
                        "Your build system calls this URL when a snapshot build completes."
                    }
                    _ => "POST JSON to this URL with the bearer token to start a run.",
                };
                self.render_hook_box(theme, what, cx)
            }
        }
    }

    fn render_hook_box(&mut self, theme: &Theme, what: &str, cx: &mut Context<Self>) -> gpui::Div {
        let editor = self.automations.editor.as_ref().unwrap();
        let Some(hook) = editor.hook.clone().filter(|h| !h.url.is_empty()) else {
            return div().child(note(
                theme,
                &format!(
                    "{what} The URL and token appear here after you save this automation in a \
                     cloud project."
                ),
            ));
        };
        let copied = editor.copied;
        let row = |key: &'static str, title: &str, shown: String, value: String| {
            let done = copied == Some(key);
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(52.0))
                        .flex_none()
                        .text_size(crate::typography::text_xs())
                        .text_color(theme.text_muted)
                        .child(SharedString::from(title.to_owned())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .bg(theme.ink(0.05))
                        .font_family(crate::typography::code_effective_family_name(cx))
                        .text_size(crate::typography::text_xs())
                        .child(SharedString::from(shown)),
                )
                .child(
                    icon_button(
                        theme,
                        format!("automation-hook-{key}"),
                        if done { icons::CHECK } else { icons::COPY },
                        if done { "Copied" } else { "Copy" },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
                        this.update_automation_editor(cx, |e, _| e.copied = Some(key));
                    })),
                )
        };
        let masked = format!("{}••••••••", hook.token.chars().take(6).collect::<String>());
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(note(theme, what).mt(px(0.0)))
            .child(row("url", "URL", hook.url.clone(), hook.url.clone()))
            .child(row("token", "Token", masked, hook.token.clone()))
    }

    fn render_action_section(&mut self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let editor = self.automations.editor.as_ref().unwrap();
        let action = editor.draft.action;
        let slack_only = editor.draft.triggers.iter().enumerate().all(|(i, t)| {
            let t = if i == editor.trigger {
                read_trigger(editor, cx)
            } else {
                t.clone()
            };
            matches!(t, a::AutomationTrigger::Slack { .. })
        });
        let mut list = div().flex().flex_col().gap(px(4.0));
        for option in [
            a::AutomationAction::NewSession,
            a::AutomationAction::ExistingSession,
            a::AutomationAction::AutoTriage,
            a::AutomationAction::CodeScan,
        ] {
            let disabled = option == a::AutomationAction::AutoTriage && !slack_only;
            let selected = option == action;
            let description = if disabled {
                "Available when Slack is the only trigger."
            } else {
                format::action_description(option)
            };
            let wash = theme.ink(0.04);
            list = list.child(
                div()
                    .id(SharedString::from(format!("automation-action-{option:?}")))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(12.0))
                    .py(px(9.0))
                    .rounded(px(9.0))
                    .border_1()
                    .role(gpui::Role::ListBoxOption)
                    .aria_selected(selected)
                    .tab_index(0)
                    .when(selected, |el| {
                        el.border_color(theme.accent.opacity(0.5))
                            .bg(theme.accent.opacity(0.07))
                    })
                    .when(!selected, |el| el.border_color(theme.border))
                    .when(disabled, |el| el.opacity(0.45))
                    .when(!disabled && !selected, |el| {
                        el.cursor_pointer().hover(move |s| s.bg(wash))
                    })
                    .when(!disabled, |el| {
                        el.on_click(cx.listener(move |this, _, _, cx| {
                            this.update_automation_editor(cx, move |e, _| {
                                e.draft.action = option;
                                e.field_errors.remove("session");
                            })
                        }))
                    })
                    .child(icon(format::action_icon(option)).size(px(16.0)).text_color(
                        if selected {
                            theme.text
                        } else {
                            theme.text_muted
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(crate::typography::text_sm())
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text_strong)
                                    .child(format::action_title(option)),
                            )
                            .child(
                                div()
                                    .text_size(crate::typography::text_xs())
                                    .text_color(theme.text_muted)
                                    .child(description),
                            ),
                    )
                    .child(popover::radio_dot(theme, selected)),
            );
        }
        let mut section = section(theme, "What it does", None).child(list);
        if action == a::AutomationAction::ExistingSession {
            section = section.child(self.render_session_picker(theme, cx));
        }
        section
    }

    fn render_session_picker(&mut self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let editor = self.automations.editor.as_ref().unwrap();
        let current = get(editor, "session", cx);
        let error = editor.field_errors.get("session").cloned();
        let device = editor.device.clone();
        let chats: Vec<(String, String, Option<chrono::DateTime<chrono::Utc>>)> = self
            .state
            .read(cx)
            .chats_in_space(&editor.project)
            .into_iter()
            .filter(|c| !c.archived && c.device_id == device)
            .take(6)
            .map(|c| {
                (
                    c.id.clone(),
                    c.title.clone().unwrap_or_else(|| "Untitled session".into()),
                    c.last_message_at,
                )
            })
            .collect();
        let now = chrono::Utc::now().timestamp_millis();
        let mut list = div().flex().flex_col().gap(px(2.0));
        if chats.is_empty() {
            list = list.child(note(
                theme,
                "This project has no open sessions on its host yet.",
            ));
        }
        for (id, title, last) in chats {
            let selected = current == id;
            let pick = id.clone();
            list = list.child(
                popover::picker_row(theme, selected, false, format!("automation-session-{id}"))
                    .id(SharedString::from(format!("automation-session-{id}")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let pick = pick.clone();
                        this.update_automation_editor(cx, move |e, cx| {
                            put(e, "session", &pick, cx);
                            e.field_errors.remove("session");
                        })
                    }))
                    .child(
                        icon(icons::CHAT_ROUND_LINE)
                            .size(px(14.0))
                            .text_color(theme.text_muted),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(title)),
                    )
                    .when_some(last, |row, at| {
                        row.child(
                            div()
                                .text_size(crate::typography::text_xs())
                                .text_color(theme.text_muted)
                                .child(SharedString::from(format::relative(
                                    at.timestamp_millis(),
                                    now,
                                ))),
                        )
                    })
                    .child(popover::radio_dot(theme, selected)),
            );
        }
        div()
            .child(label(theme, "Session"))
            .child(list)
            .when_some(error, |el, e| el.child(field_error(theme, e)))
    }

    fn render_agent_section(&mut self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let editor = self.automations.editor.as_ref().unwrap();
        let agent = editor.draft.agent.clone();
        let scan = editor.draft.action == a::AutomationAction::CodeScan;
        let fields = editor.inputs.clone();
        let mut harnesses: Vec<HarnessId> = HARNESSES.to_vec();
        if !harnesses.contains(&agent.harness) {
            harnesses.insert(0, agent.harness.clone());
        }
        let mut chips = div().flex().flex_wrap().gap(px(6.0));
        for (index, harness) in harnesses.into_iter().enumerate() {
            let selected = harness == agent.harness;
            let (mark, _) = crate::pickers::harness_brand_icon(harness.clone());
            let pick = harness.clone();
            chips = chips.child(
                chip(
                    theme,
                    ("automation-harness", index),
                    crate::pickers::harness_display_name(harness),
                    selected,
                    Some(mark),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let pick = pick.clone();
                    this.update_automation_editor(cx, move |e, cx| {
                        if e.draft.agent.harness != pick {
                            e.draft.agent.harness = pick;
                            e.draft.agent.model_options.clear();
                            e.draft.agent.reasoning = None;
                            e.draft.agent.model = None;
                            put(e, "model", "", cx);
                        }
                    })
                })),
            );
        }
        let access = if scan {
            SandboxLevel::ReadOnly
        } else {
            agent.sandbox
        };
        let index = ACCESS
            .iter()
            .position(|(level, ..)| *level == access)
            .unwrap_or(1);
        let access_control = segmented(
            theme,
            "automation-access",
            &ACCESS
                .iter()
                .map(|(_, title, _)| (*title, None))
                .collect::<Vec<_>>(),
            index,
            cx.listener(move |this, index: &usize, _, cx| {
                if scan {
                    return;
                }
                let level = ACCESS[*index].0;
                this.update_automation_editor(cx, move |e, _| e.draft.agent.sandbox = level)
            }),
        );
        let access_note = if scan {
            "Read-only scans always run without write access."
        } else {
            ACCESS[index].2
        };
        section(
            theme,
            "Agent",
            Some("New automations start with this session's agent."),
        )
        .child(div().child(label(theme, "Agent")).child(chips))
        .child(field(theme, "Model", &fields["model"], 20.0, None, None))
        .child(
            div()
                .child(label(theme, "Access"))
                .child(access_control.when(scan, |el| el.opacity(0.5)))
                .child(note(theme, access_note)),
        )
    }

    fn render_advanced_section(
        &mut self,
        theme: &Theme,
        open: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let editor = self.automations.editor.as_ref().unwrap();
        let fields = editor.inputs.clone();
        let errors = editor.field_errors.clone();
        let err = |key: &str| errors.get(key).cloned();
        let queue = editor.draft.queue.enabled;
        let cloud = editor.draft.cloud_machine.is_some();
        let cloud_available = self.automations.capabilities["cloudMachines"] == true || cloud;
        let text = theme.text;
        let toggle = div()
            .id("automation-advanced")
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor_pointer()
            .text_size(crate::typography::text_sm())
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(theme.text_muted)
            .hover(move |s| s.text_color(text))
            .role(gpui::Role::Button)
            .aria_expanded(open)
            .child(
                icon(if open {
                    icons::ALT_ARROW_DOWN
                } else {
                    icons::ALT_ARROW_RIGHT
                })
                .size(px(14.0))
                .text_color(theme.text_muted),
            )
            .child("Advanced")
            .child(
                div()
                    .font_weight(gpui::FontWeight::NORMAL)
                    .text_size(crate::typography::text_xs())
                    .text_color(theme.text_muted.opacity(0.7))
                    .child("Concurrency, rate limits, cloud machine"),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.update_automation_editor(cx, |e, _| e.advanced = !e.advanced)
            }));
        let mut out = div().flex().flex_col().gap(px(14.0)).child(toggle);
        if !open {
            return out;
        }
        out = out
            .child(switch_row(
                theme,
                "automation-queue",
                "Queue runs while busy",
                "When off, triggers that arrive at the concurrency limit are skipped.",
                queue,
                cx.listener(|this, _, _, cx| {
                    this.update_automation_editor(cx, |e, _| {
                        e.draft.queue.enabled = !e.draft.queue.enabled
                    })
                }),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .child(
                        field(
                            theme,
                            "Max concurrent runs",
                            &fields["concurrency"],
                            20.0,
                            err("concurrency"),
                            Some("1–20"),
                        )
                        .flex_1(),
                    )
                    .child(
                        field(
                            theme,
                            "Rate limit (runs)",
                            &fields["rate"],
                            20.0,
                            err("rate"),
                            None,
                        )
                        .flex_1(),
                    )
                    .child(
                        field(
                            theme,
                            "Per (seconds)",
                            &fields["window"],
                            20.0,
                            err("window"),
                            None,
                        )
                        .flex_1(),
                    ),
            );
        if cloud_available {
            out = out.child(switch_row(
                theme,
                "automation-cloud-toggle",
                "Run on a cloud machine",
                "Each run starts a fresh cloud workspace instead of using this host.",
                cloud,
                cx.listener(|this, _, _, cx| {
                    this.update_automation_editor(cx, |editor, cx| {
                        editor.draft.cloud_machine = if editor.draft.cloud_machine.is_some() {
                            None
                        } else {
                            Some(a::AutomationCloudMachine {
                                project_id: get(editor, "cloud_project", cx),
                                provider_id: "boxd".into(),
                                base_ref: get(editor, "cloud_ref", cx),
                            })
                        };
                    })
                }),
            ));
            if cloud {
                out = out.child(
                    div()
                        .flex()
                        .gap(px(12.0))
                        .child(
                            field(
                                theme,
                                "Cloud project ID",
                                &fields["cloud_project"],
                                20.0,
                                err("cloud_project"),
                                None,
                            )
                            .flex_1(),
                        )
                        .child(
                            field(
                                theme,
                                "Base branch",
                                &fields["cloud_ref"],
                                20.0,
                                err("cloud_ref"),
                                None,
                            )
                            .w(px(180.0)),
                        ),
                );
            }
        }
        out
    }
}

fn section(theme: &Theme, title: &str, description: Option<&str>) -> gpui::Div {
    div().flex().flex_col().gap(px(12.0)).child(
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(crate::typography::text_sm())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.text_strong)
                    .child(SharedString::from(title.to_owned())),
            )
            .when_some(description, |el, d| {
                el.child(
                    div()
                        .text_size(crate::typography::text_xs())
                        .text_color(theme.text_muted)
                        .child(SharedString::from(d.to_owned())),
                )
            }),
    )
}

fn note(theme: &Theme, text: &str) -> gpui::Div {
    div()
        .mt(px(6.0))
        .text_size(crate::typography::text_xs())
        .line_height(px(16.0))
        .text_color(theme.text_muted)
        .child(SharedString::from(text.to_owned()))
}

fn field_error(theme: &Theme, text: String) -> gpui::Div {
    div()
        .mt(px(6.0))
        .flex()
        .items_center()
        .gap(px(5.0))
        .text_size(crate::typography::text_xs())
        .text_color(theme.danger)
        .child(
            icon(icons::ALERT_CIRCLE)
                .size(px(12.0))
                .text_color(theme.danger),
        )
        .child(SharedString::from(text))
}

fn field(
    theme: &Theme,
    title: &str,
    input: &Entity<ComposerInput>,
    height: f32,
    error: Option<String>,
    hint: Option<&str>,
) -> gpui::Div {
    let invalid = error.is_some();
    div()
        .min_w_0()
        .child(label(theme, title))
        .child(
            popover::dialog_field(
                div()
                    .h(px(height))
                    .overflow_hidden()
                    .child(input.clone())
                    .into_any_element(),
            )
            .when(invalid, |el| el.border_color(theme.danger.opacity(0.6))),
        )
        .when_some(error, |el, e| el.child(field_error(theme, e)))
        .when(!invalid, |el| {
            el.when_some(hint, |el, h| el.child(note(theme, h)))
        })
}

fn switch_row(
    theme: &Theme,
    id: &'static str,
    title: &str,
    description: &str,
    on: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.0))
        .cursor_pointer()
        .role(gpui::Role::Switch)
        .aria_label(SharedString::from(title.to_owned()))
        .aria_toggled(if on {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .tab_index(0)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(crate::typography::text_sm())
                        .text_color(theme.text)
                        .child(SharedString::from(title.to_owned())),
                )
                .child(
                    div()
                        .text_size(crate::typography::text_xs())
                        .text_color(theme.text_muted)
                        .child(SharedString::from(description.to_owned())),
                ),
        )
        .child(crate::settings::widgets::toggle_switch(theme, on, id))
        .on_click(on_click)
}

/// "Weekdays at 09:00 (UTC)" with the next three runs, or why it's invalid.
fn schedule_preview(theme: &Theme, trigger: &a::AutomationTrigger) -> gpui::Div {
    let a::AutomationTrigger::Schedule { timezone, .. } = trigger else {
        return div();
    };
    let now = chrono::Utc::now().timestamp_millis();
    let frame = div()
        .flex()
        .items_start()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(9.0))
        .bg(theme.ink(0.04));
    match format::upcoming(trigger, now, 3) {
        Ok(next) if !next.is_empty() => frame
            .child(
                icon(icons::CALENDAR)
                    .mt(px(1.0))
                    .size(px(14.0))
                    .text_color(theme.text_muted),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(crate::typography::text_sm())
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(SharedString::from(format::describe_trigger(trigger))),
                    )
                    .child(
                        div()
                            .text_size(crate::typography::text_xs())
                            .text_color(theme.text_muted)
                            .child(SharedString::from(format!(
                                "Next: {}",
                                next.iter()
                                    .map(|at| format::in_zone(*at, timezone))
                                    .collect::<Vec<_>>()
                                    .join("  ·  ")
                            ))),
                    ),
            ),
        Ok(_) => frame
            .child(
                icon(icons::INFO_CIRCLE)
                    .size(px(14.0))
                    .text_color(theme.text_muted),
            )
            .child(
                div()
                    .text_size(crate::typography::text_xs())
                    .text_color(theme.text_muted)
                    .child("This time has passed — it won't run again."),
            ),
        Err(error) => frame
            .bg(theme.danger.opacity(0.06))
            .child(
                icon(icons::ALERT_CIRCLE)
                    .size(px(14.0))
                    .text_color(theme.danger),
            )
            .child(
                div()
                    .text_size(crate::typography::text_xs())
                    .text_color(theme.danger)
                    .child(SharedString::from(error)),
            ),
    }
}

fn toggle_value(values: &mut Vec<String>, id: &str) {
    if let Some(at) = values.iter().position(|v| v == id) {
        values.remove(at);
    } else {
        values.push(id.to_owned());
    }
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
                .unwrap_or_else(|| "main".into()),
        ),
    ] {
        put(editor, key, &value, cx);
    }
}
fn load_trigger(editor: &mut Editor, cx: &mut Context<Shell>) {
    editor.copied = None;
    match editor.draft.triggers[editor.trigger].clone() {
        a::AutomationTrigger::Schedule {
            cron,
            timezone,
            once_at,
        } => {
            editor.once = once_at.is_some();
            for (k, v) in [
                ("cron", cron),
                ("timezone", timezone),
                ("once", once_at.unwrap_or_default()),
            ] {
                put(editor, k, &v, cx)
            }
        }
        a::AutomationTrigger::Slack {
            channel_ids,
            keywords,
            bot_ids,
            ..
        } => {
            for (k, v) in [
                ("channels", channel_ids),
                ("keywords", keywords),
                ("bots", bot_ids),
            ] {
                put(editor, k, &v.join(", "), cx)
            }
        }
        a::AutomationTrigger::Github {
            repositories,
            actions,
            ..
        } => {
            for (k, v) in [("repositories", repositories), ("actions", actions)] {
                put(editor, k, &v.join(", "), cx)
            }
        }
        _ => {}
    }
}
fn default_trigger(kind: &str) -> a::AutomationTrigger {
    match kind {
        "schedule" => a::AutomationTrigger::Schedule {
            cron: "0 9 * * MON-FRI".into(),
            timezone: format::local_timezone(),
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
                once_at: (e.once && !once.is_empty()).then_some(once),
            }
        }
        a::AutomationTrigger::Slack {
            events,
            include_bot_messages,
            alerts_only,
            ..
        } => a::AutomationTrigger::Slack {
            events: events.clone(),
            channel_ids: csv(get(e, "channels", cx)),
            keywords: csv(get(e, "keywords", cx)),
            bot_ids: if *include_bot_messages {
                csv(get(e, "bots", cx))
            } else {
                vec![]
            },
            include_bot_messages: *include_bot_messages,
            alerts_only: *alerts_only,
        },
        a::AutomationTrigger::Github { events, .. } => a::AutomationTrigger::Github {
            events: events.clone(),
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
    let model = get(e, "model", cx);
    let model = (!model.is_empty()).then_some(model);
    if model != c.agent.model {
        c.agent.model_options.clear();
        c.agent.reasoning = None;
    }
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

/// Field-level checks first, so errors sit beside what caused them; then
/// the shared validator the host enforces, for anything left.
fn validate(e: &mut Editor, cx: &App) -> Result<a::AutomationConfig, ()> {
    let mut errors: BTreeMap<&'static str, String> = BTreeMap::new();
    if get(e, "name", cx).is_empty() {
        errors.insert("name", "Give this automation a name.".into());
    }
    if e.inputs["prompt"].read(cx).text().trim().is_empty() {
        errors.insert("prompt", "Tell the agent what to do on each run.".into());
    }
    for (key, label, range) in [
        ("concurrency", "Use a whole number from 1 to 20.", 1..=20u64),
        ("rate", "Use a whole number from 1 to 10,000.", 1..=10_000),
        ("window", "Use 1 to 2,592,000 seconds.", 1..=2_592_000),
    ] {
        if !get(e, key, cx)
            .parse::<u64>()
            .is_ok_and(|v| range.contains(&v))
        {
            errors.insert(key, label.into());
        }
    }
    let live = read_trigger(e, cx);
    match &live {
        a::AutomationTrigger::Schedule { timezone, .. } => {
            if timezone.parse::<chrono_tz::Tz>().is_err() {
                errors.insert("timezone", "Use an IANA zone such as Europe/London.".into());
            } else if let Err(error) = zuse_automations::schedule::validate(&live) {
                errors.insert(if e.once { "once" } else { "cron" }, error);
            }
        }
        a::AutomationTrigger::Slack {
            events,
            channel_ids,
            bot_ids,
            ..
        } => {
            if events.is_empty() {
                errors.insert("events", "Choose at least one Slack event.".into());
            }
            if channel_ids
                .iter()
                .any(|id| !zuse_automations::identifier(id, b"CG"))
            {
                errors.insert(
                    "channels",
                    "Use channel IDs like C0123456, not #names.".into(),
                );
            }
            if bot_ids
                .iter()
                .any(|id| !zuse_automations::identifier(id, b"B"))
            {
                errors.insert("bots", "Use bot IDs like B0123456.".into());
            }
        }
        a::AutomationTrigger::Github { events, .. } => {
            if events.is_empty() {
                errors.insert("events", "Choose at least one GitHub event.".into());
            }
        }
        _ => {}
    }
    if e.draft.action == a::AutomationAction::ExistingSession && get(e, "session", cx).is_empty() {
        errors.insert("session", "Choose the session runs are sent to.".into());
    }
    for (key, channel) in [
        ("slack", a::NotificationChannel::Slack),
        ("email", a::NotificationChannel::Email),
    ] {
        let bad = csv(get(e, key, cx)).into_iter().find(|destination| {
            zuse_automations::validate_notification(&a::AutomationNotification {
                channel,
                destination: destination.clone(),
            })
            .is_err()
        });
        if let Some(bad) = bad {
            errors.insert(key, format!("“{bad}” isn't a valid destination."));
        }
    }
    if let Some(machine) = &e.draft.cloud_machine {
        let _ = machine;
        if get(e, "cloud_project", cx).is_empty() {
            errors.insert("cloud_project", "Enter the connected cloud project.".into());
        }
    }
    e.field_errors = errors;
    if !e.field_errors.is_empty() {
        return Err(());
    }
    let config = match read_config(e, cx) {
        Ok(config) => config,
        Err(error) => {
            e.error = Some(error);
            return Err(());
        }
    };
    if let Err(error) = zuse_automations::validate_config(&config) {
        // Point at the trigger when another (unselected) one is the cause.
        let culprit = config
            .triggers
            .iter()
            .position(|t| zuse_automations::validate_triggers(std::slice::from_ref(t)).is_err());
        e.error = Some(match culprit {
            Some(index) if config.triggers.len() > 1 => format!("Trigger {}: {error}", index + 1),
            _ => error,
        });
        return Err(());
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_with(draft: a::AutomationConfig, trigger: usize, cx: &mut App) -> Editor {
        let inputs = FIELDS
            .iter()
            .map(|&(key, placeholder)| (key, cx.new(|cx| ComposerInput::new(placeholder, cx))))
            .collect();
        Editor {
            project: "project".into(),
            device: "device".into(),
            original: None,
            draft,
            inputs,
            trigger,
            gallery: false,
            category: None,
            advanced: false,
            once: false,
            focus_pending: false,
            hook: None,
            copied: None,
            saving: false,
            confirm_delete: false,
            error: None,
            field_errors: BTreeMap::new(),
            _subscriptions: vec![],
        }
    }

    fn fill(editor: &Editor, values: &[(&str, &str)], cx: &mut App) {
        for (key, value) in values {
            editor.inputs[key].update(cx, |input, cx| input.set_text((*value).to_owned(), cx));
        }
    }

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
            let editor = editor_with(draft.clone(), 1, cx);
            fill(&editor, &[("name","Updated triage"),("description","Existing rule"),("prompt","Investigate"),
                ("model","custom-model"),("concurrency","1"),("rate","60"),
                ("window","3600"),("channels","C123, C456"),("keywords","alert"),
                ("bots","B123"),("cloud_project","cloud-project"),("cloud_ref","main"),
                ("slack","T123/C123"),("email","ops@example.test")], cx);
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

    #[gpui::test]
    fn validation_points_at_the_fields_that_need_fixing(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let draft: a::AutomationConfig = serde_json::from_value(serde_json::json!({
                "projectId":"project", "name":"", "enabled":true, "action":"new_session", "prompt":"",
                "agent":{"harness":"claude-code","model":null,"reasoning":null,"modelOptions":{},"sandbox":"workspace-write"},
                "triggers":[{"_tag":"slack","events":[],"channelIds":[],"keywords":[],"includeBotMessages":false}]
            })).unwrap();
            let mut editor = editor_with(draft, 0, cx);
            fill(&editor, &[("concurrency","0"),("rate","60"),("window","3600"),
                ("channels","#general"),("email","not-an-email")], cx);
            assert!(validate(&mut editor, cx).is_err());
            for key in ["name", "prompt", "concurrency", "events", "channels", "email"] {
                assert!(editor.field_errors.contains_key(key), "{key}");
            }
            assert!(!editor.field_errors.contains_key("rate"));
            fill(&editor, &[("name","Bugs"),("prompt","Triage"),("concurrency","1"),
                ("channels","C0123"),("email","ops@example.test")], cx);
            if let a::AutomationTrigger::Slack { events, .. } = &mut editor.draft.triggers[0] {
                events.push("message".into());
            }
            let config = validate(&mut editor, cx).unwrap();
            assert!(editor.field_errors.is_empty());
            assert_eq!(config.name, "Bugs");
        });
    }

    #[gpui::test]
    fn invalid_schedules_are_reported_on_the_cron_field(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let draft: a::AutomationConfig = serde_json::from_value(serde_json::json!({
                "projectId":"project", "name":"Nightly", "enabled":true, "action":"code_scan", "prompt":"Scan",
                "agent":{"harness":"claude-code","model":null,"reasoning":null,"modelOptions":{},"sandbox":"read-only"},
                "triggers":[{"_tag":"schedule","cron":"0 9 * * *","timezone":"UTC"}]
            })).unwrap();
            let mut editor = editor_with(draft, 0, cx);
            fill(&editor, &[("name","Nightly"),("prompt","Scan"),("concurrency","1"),("rate","60"),
                ("window","3600"),("cron","* *"),("timezone","UTC")], cx);
            assert!(validate(&mut editor, cx).is_err());
            assert!(editor.field_errors.contains_key("cron"));
            fill(&editor, &[("cron","0 2 * * *"),("timezone","Mars/Base")], cx);
            assert!(validate(&mut editor, cx).is_err());
            assert!(editor.field_errors.contains_key("timezone"));
            fill(&editor, &[("timezone","Asia/Kolkata")], cx);
            assert!(validate(&mut editor, cx).is_ok());
        });
    }
}
