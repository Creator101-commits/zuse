use super::*;
use zuse_protocol::automation as a;

#[derive(Default)]
pub(super) struct AutomationsUi {
    project: Option<(String, String)>,
    rows: Vec<a::Automation>,
    error: Option<String>,
    loading: bool,
    request_task: Option<Task<()>>,
    mutation_task: Option<Task<()>>,
    busy: bool,
    editor: Option<Editor>,
    history: Option<(a::Automation, Vec<a::AutomationRun>)>,
}
struct Editor {
    project: String,
    device: String,
    original: Option<a::Automation>,
    name: Entity<ComposerInput>,
    prompt: Entity<ComposerInput>,
    cron: Entity<ComposerInput>,
    timezone: Entity<ComposerInput>,
    scheduled: bool,
    scan: bool,
    enabled: bool,
    saving: bool,
    error: Option<String>,
    subscriptions: Vec<Subscription>,
    focus_pending: bool,
}
impl Shell {
    pub(super) fn refresh_automations(
        &mut self,
        project: String,
        device: String,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.state.read(cx).engine().cloned() else {
            return;
        };
        self.automations.loading = true;
        self.automations.project = Some((project.clone(), device.clone()));
        self.automations.error = None;
        self.automations.request_task = Some(cx.spawn(async move |this, cx| {
            let result = engine
                .client()
                .call_as::<Vec<a::Automation>>(
                    a::LIST,
                    serde_json::json!({"projectId":project,"targetDeviceId":device}),
                )
                .await;
            let _ = this.update(cx, |shell, cx| {
                if shell.automations.project.as_ref() != Some(&(project, device)) {
                    return;
                }
                shell.automations.loading = false;
                match result {
                    Ok(rows) => shell.automations.rows = rows,
                    Err(e) => shell.automations.error = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub(super) fn render_session_automations(
        &mut self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(chat) = self.state.read(cx).selected_chat_row().cloned() else {
            return vec![];
        };
        let Some(project) = chat.space_id.clone() else {
            return vec![];
        };
        let device = chat.device_id.clone();
        if self.automations.project.as_ref() != Some(&(project.clone(), device.clone())) {
            self.automations.rows.clear();
            self.refresh_automations(project.clone(), device.clone(), cx);
        }
        let mut rows = vec![
            div()
                .mt(px(10.0))
                .text_color(theme.text_muted)
                .text_size(px(11.0))
                .child("Automations")
                .into_any_element(),
        ];
        if self.automations.loading {
            rows.push(div().child("Loading…").into_any_element());
        }
        if let Some(error) = self.automations.error.clone() {
            rows.push(
                div()
                    .text_color(theme.danger)
                    .text_size(px(11.0))
                    .child(SharedString::from(error))
                    .into_any_element(),
            );
        }
        for automation in self.automations.rows.clone() {
            let edit = automation.clone();
            let run = automation.clone();
            let toggle = automation.clone();
            let history = automation.clone();
            rows.push(div().flex().items_center().gap(px(6.0)).py(px(4.0))
                .child(div().id(SharedString::from(format!("automation-edit-{}",automation.id))).flex_1().min_w_0().truncate().cursor_pointer()
                    .on_click(cx.listener(move |this,_,_,cx|this.edit_automation(Some(edit.clone()),cx))).child(SharedString::from(automation.config.name)))
                .child(button(theme,"Run",SharedString::from(format!("automation-run-{}",automation.id)))
                    .on_click(cx.listener(move |this,_,_,cx|this.automation_operation(a::RUN,serde_json::json!({"id":run.id,"requestId":uuid::Uuid::new_v4().to_string()}),cx))))
                .child(button(theme,if automation.config.enabled { "Pause" } else { "Enable" },SharedString::from(format!("automation-toggle-{}",automation.id)))
                    .on_click(cx.listener(move |this,_,_,cx| { let mut config=toggle.config.clone();config.enabled=!config.enabled;
                        this.automation_operation(a::SAVE,serde_json::json!({"id":toggle.id,"expectedRevision":toggle.revision,"config":config}),cx); })))
                .child(button(theme,"History",SharedString::from(format!("automation-history-{}",automation.id)))
                    .on_click(cx.listener(move |this,_,_,cx|this.load_automation_history(history.clone(),cx))))
                .into_any_element());
        }
        rows.push(
            div()
                .flex()
                .gap(px(8.0))
                .child(
                    button(theme, "Add automation", "automation-add")
                        .on_click(cx.listener(|this, _, _, cx| this.edit_automation(None, cx))),
                )
                .child(
                    button(theme, "Refresh", "automation-refresh").on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some((project, device)) = this.automations.project.clone() {
                                this.refresh_automations(project, device, cx);
                            }
                        },
                    )),
                )
                .into_any_element(),
        );
        rows
    }
    fn edit_automation(&mut self, original: Option<a::Automation>, cx: &mut Context<Self>) {
        if self.automations.busy {
            return;
        }
        let Some((project, device)) = self.automations.project.clone() else {
            return;
        };
        let input = |placeholder: &'static str, text: String, cx: &mut Context<Self>| {
            let entity = cx.new(|cx| ComposerInput::new(placeholder, cx));
            entity.update(cx, |input, cx| input.set_text(text, cx));
            entity
        };
        let schedule = original.as_ref().and_then(|a| {
            a.config.triggers.iter().find_map(|t| match t {
                a::AutomationTrigger::Schedule {
                    cron,
                    timezone,
                    once_at: None,
                } => Some((cron.clone(), timezone.clone())),
                _ => None,
            })
        });
        let name = input(
            "Automation name",
            original
                .as_ref()
                .map(|a| a.config.name.clone())
                .unwrap_or_default(),
            cx,
        );
        let prompt = input(
            "What should the agent do?",
            original
                .as_ref()
                .map(|a| a.config.prompt.clone())
                .unwrap_or_default(),
            cx,
        );
        let cron = input(
            "0 9 * * MON-FRI",
            schedule
                .as_ref()
                .map(|s| s.0.clone())
                .unwrap_or_else(|| "0 9 * * MON-FRI".into()),
            cx,
        );
        let timezone = input(
            "IANA timezone",
            schedule
                .as_ref()
                .map(|s| s.1.clone())
                .unwrap_or_else(|| "UTC".into()),
            cx,
        );
        let subscriptions = [&name, &prompt, &cron, &timezone]
            .into_iter()
            .map(|input| {
                cx.subscribe(
                    input,
                    |_: &mut Shell, _, _: &crate::composer::ComposerInputEvent, cx| cx.notify(),
                )
            })
            .collect();
        let scan = original
            .as_ref()
            .is_some_and(|a| a.config.action == a::AutomationAction::CodeScan);
        let enabled = original.as_ref().is_none_or(|a| a.config.enabled);
        self.close_session_info_overlay(cx);
        self.automations.editor = Some(Editor {
            project,
            device,
            original,
            name,
            prompt,
            cron,
            timezone,
            scheduled: schedule.is_some(),
            scan,
            enabled,
            saving: false,
            error: None,
            subscriptions,
            focus_pending: true,
        });
        cx.notify();
    }
    fn save_automation(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if editor.saving {
            return;
        }
        let mut config = if let Some(original) = &editor.original {
            original.config.clone()
        } else {
            let agent = self
                .state
                .read(cx)
                .selected_chat_row()
                .and_then(|c| c.config.clone());
            let Some(agent) = agent else {
                editor.error = Some("Choose an agent for this session first".into());
                cx.notify();
                return;
            };
            a::AutomationConfig {
                project_id: editor.project.clone(),
                name: String::new(),
                description: String::new(),
                enabled: true,
                triggers: vec![],
                action: a::AutomationAction::NewSession,
                session_id: None,
                prompt: String::new(),
                agent,
                queue: Default::default(),
                rate_limit: Default::default(),
            }
        };
        config.name = editor.name.read(cx).text().trim().to_owned();
        config.prompt = editor.prompt.read(cx).text().to_owned();
        config.enabled = editor.enabled;
        // Preserve external/event triggers when editing through the compact native form.
        config.triggers.retain(|t| {
            !matches!(
                t,
                a::AutomationTrigger::Schedule { once_at: None, .. }
                    | a::AutomationTrigger::Manual {}
            )
        });
        if editor.scheduled {
            config.triggers.push(a::AutomationTrigger::Schedule {
                cron: editor.cron.read(cx).text().trim().to_owned(),
                timezone: editor.timezone.read(cx).text().trim().to_owned(),
                once_at: None,
            });
        } else if config.triggers.is_empty() {
            config.triggers.push(a::AutomationTrigger::Manual {});
        }
        if config.action != a::AutomationAction::ExistingSession {
            config.action = if editor.scan {
                a::AutomationAction::CodeScan
            } else {
                a::AutomationAction::NewSession
            };
        }
        let params = serde_json::json!({"id":editor.original.as_ref().map(|a|&a.id),"expectedRevision":editor.original.as_ref().map(|a|a.revision),"config":config});
        editor.saving = true;
        self.automation_operation(a::SAVE, params, cx);
    }
    fn automation_operation(
        &mut self,
        method: &'static str,
        mut params: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        if self.automations.busy {
            return;
        }
        let Some(engine) = self.state.read(cx).engine().cloned() else {
            return;
        };
        let target = self
            .automations
            .editor
            .as_ref()
            .map(|e| (e.project.clone(), e.device.clone()))
            .or_else(|| self.automations.project.clone());
        let Some((project, device)) = target else {
            return;
        };
        params["targetDeviceId"] = serde_json::json!(device);
        self.automations.busy = true;
        self.automations.mutation_task = Some(cx.spawn(async move |this, cx| {
            let result = engine.client().call(method, params).await;
            let _ = this.update(cx, |shell, cx| {
                shell.automations.busy = false;
                match result {
                    Ok(_) => {
                        if method == a::SAVE || method == a::DELETE {
                            shell.automations.editor = None;
                        }
                        shell.refresh_automations(project, device, cx);
                    }
                    Err(e) => {
                        if let Some(editor) = shell.automations.editor.as_mut() {
                            editor.saving = false;
                            editor.error = Some(e.to_string());
                        } else {
                            shell.automations.error = Some(e.to_string());
                        }
                        cx.notify();
                    }
                }
            });
        }));
        cx.notify();
    }
    fn load_automation_history(&mut self, automation: a::Automation, cx: &mut Context<Self>) {
        let Some(engine) = self.state.read(cx).engine().cloned() else {
            return;
        };
        let Some((_, device)) = self.automations.project.clone() else {
            return;
        };
        self.close_session_info_overlay(cx);
        self.automations.history = Some((automation.clone(), vec![]));
        self.automations.request_task = Some(cx.spawn(async move |this, cx| {
            let result = engine
                .client()
                .call_as::<Vec<a::AutomationRun>>(
                    a::RUNS,
                    serde_json::json!({"id":automation.id,"limit":50,"targetDeviceId":device}),
                )
                .await;
            let _ = this.update(cx, |shell, cx| {
                if !shell
                    .automations
                    .history
                    .as_ref()
                    .is_some_and(|(current, _)| current.id == automation.id)
                {
                    return;
                }
                match result {
                    Ok(runs) => shell.automations.history = Some((automation, runs)),
                    Err(e) => shell.automations.error = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub(super) fn render_automation_overlay(
        &mut self,
        viewport: gpui::Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = Theme::of(cx).clone();
        if let Some((automation, runs)) = self.automations.history.clone() {
            let mut card = popover::dialog_card(&theme)
                .w(px(560.0))
                .child(popover::dialog_title(
                    &theme,
                    &format!("{} · Run history", automation.config.name),
                ));
            let mut body = div()
                .id("automation-history-scroll")
                .max_h(px(360.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(8.0));
            if runs.is_empty() {
                body = body.child("No runs yet");
            }
            for run in runs {
                let status = format!(
                    "{:?} · {} · {}",
                    run.status,
                    run.source,
                    chrono::DateTime::from_timestamp_millis(run.created_at)
                        .map(|d| d.format("%b %d %H:%M UTC").to_string())
                        .unwrap_or_default()
                );
                let chat = run.chat_id.clone();
                let id = run.id.clone();
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(div().flex_1().child(SharedString::from(status)))
                                .child(
                                    button(
                                        &theme,
                                        "Open session",
                                        SharedString::from(format!("automation-open-{}", run.id)),
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.automations.history = None;
                                            this.open_chat(chat.clone(), cx);
                                        },
                                    )),
                                )
                                .when(!run.status.terminal(), |row| {
                                    row.child(
                                        button(
                                            &theme,
                                            "Cancel",
                                            SharedString::from(format!(
                                                "automation-cancel-{}",
                                                run.id
                                            )),
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.automation_operation(
                                                    a::CANCEL,
                                                    serde_json::json!({"runId":id}),
                                                    cx,
                                                )
                                            }),
                                        ),
                                    )
                                }),
                        )
                        .when_some(run.error, |row, error| {
                            row.child(
                                div()
                                    .text_color(theme.danger)
                                    .child(SharedString::from(error)),
                            )
                        }),
                );
            }
            let refresh = automation.clone();
            card = card
                .child(body)
                .when_some(self.automations.error.clone(), |card, e| {
                    card.child(SharedString::from(e))
                })
                .child(
                    div()
                        .mt(px(12.0))
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            button(&theme, "Refresh", "automation-history-refresh").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.load_automation_history(refresh.clone(), cx)
                                }),
                            ),
                        )
                        .child(
                            button(&theme, "Close", "automation-history-close").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.automations.history = None;
                                    cx.notify();
                                }),
                            ),
                        ),
                );
            return Some(popover::modal(
                "automation-history",
                viewport,
                card.into_any_element(),
            ));
        }
        let editor = self.automations.editor.as_mut()?;
        if std::mem::take(&mut editor.focus_pending) {
            window.focus(&editor.name.focus_handle(cx), cx);
        }
        let _ = &editor.subscriptions;
        let mut card = popover::dialog_card(&theme)
            .w(px(480.0))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !this.automations.busy {
                    this.automations.editor = None;
                    cx.notify();
                }
            }))
            .child(popover::dialog_title(
                &theme,
                if editor.original.is_some() {
                    "Edit automation"
                } else {
                    "Add automation"
                },
            ))
            .child(label(&theme, "Name"))
            .child(popover::dialog_field(
                editor.name.clone().into_any_element(),
            ))
            .child(label(&theme, "Instructions"))
            .child(popover::dialog_field(
                div()
                    .h(px(100.0))
                    .overflow_hidden()
                    .child(editor.prompt.clone())
                    .into_any_element(),
            ));
        for (id, title, value) in [
            (
                "automation-scheduled",
                "Run on a schedule",
                editor.scheduled,
            ),
            ("automation-scan", "Read-only code scan", editor.scan),
            ("automation-enabled", "Enabled", editor.enabled),
        ] {
            card = card.child(
                button(
                    &theme,
                    &format!("{} {title}", if value { "✓" } else { "○" }),
                    id,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(e) = this.automations.editor.as_mut() {
                        match id {
                            "automation-scheduled" => e.scheduled = !e.scheduled,
                            "automation-scan" => e.scan = !e.scan,
                            _ => e.enabled = !e.enabled,
                        }
                    }
                    cx.notify();
                })),
            );
        }
        if editor.scheduled {
            card = card
                .child(label(&theme, "Cron · minute hour day month weekday"))
                .child(popover::dialog_field(
                    editor.cron.clone().into_any_element(),
                ))
                .child(label(&theme, "Timezone"))
                .child(popover::dialog_field(
                    editor.timezone.clone().into_any_element(),
                ));
        }
        card=card.child(div().mt(px(8.0)).text_size(px(11.0)).text_color(theme.text_muted).child("Runs on this project's host while Zuse is running. New automations inherit this session's agent and access setting."));
        if let Some(error) = editor.error.clone() {
            card = card.child(
                div()
                    .text_color(theme.danger)
                    .child(SharedString::from(error)),
            );
        }
        let original = editor.original.clone();
        let saving = editor.saving;
        card = card.child(
            div()
                .mt(px(14.0))
                .flex()
                .justify_end()
                .gap(px(8.0))
                .when_some(original, |row, a| {
                    row.child(
                        button(&theme, "Delete", "automation-delete")
                            .text_color(theme.danger)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.automation_operation(
                                    a::DELETE,
                                    serde_json::json!({"id":a.id}),
                                    cx,
                                )
                            })),
                    )
                })
                .child(
                    button(&theme, "Cancel", "automation-editor-close").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.automations.editor = None;
                            cx.notify();
                        },
                    )),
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
fn label(theme: &Theme, text: &'static str) -> gpui::Div {
    div()
        .mt(px(8.0))
        .mb(px(4.0))
        .text_color(theme.text_muted)
        .text_size(px(11.0))
        .child(text)
}

fn button(theme: &Theme, title: &str, key: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
    let key = key.into();
    popover::btn_ghost(theme, title, key.clone()).id(key)
}
