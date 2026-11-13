use super::*;
use zuse_protocol::automation as a;
mod editor;
use editor::Editor;

#[derive(Default)]
pub(super) struct AutomationsUi {
    project: Option<(String, String)>,
    rows: Vec<a::Automation>,
    error: Option<String>,
    loading: bool,
    manager: bool,
    capabilities: serde_json::Value,
    templates: Vec<serde_json::Value>,
    request_task: Option<Task<()>>,
    hook_task: Option<Task<()>>,
    history_task: Option<Task<()>>,
    request_generation: u64,
    editor_generation: u64,
    history_generation: u64,
    history_loading: bool,
    mutation_task: Option<Task<()>>,
    busy: bool,
    editor: Option<Editor>,
    history: Option<(a::Automation, Vec<a::AutomationRun>)>,
}
impl Shell {
    pub(super) fn refresh_automations(
        &mut self,
        project: String,
        device: String,
        cx: &mut Context<Self>,
    ) {
        if self.automations.project.as_ref() != Some(&(project.clone(), device.clone())) {
            self.automations.rows.clear();
            self.automations.capabilities = serde_json::Value::Null;
            self.automations.templates.clear();
        }
        self.automations.request_generation = self.automations.request_generation.wrapping_add(1);
        let generation = self.automations.request_generation;
        self.automations.project = Some((project.clone(), device.clone()));
        let Some(engine) = self.state.read(cx).engine().cloned() else {
            self.automations.error = Some("Engine is not connected".into());
            self.automations.loading = false;
            cx.notify();
            return;
        };
        self.automations.loading = true;
        self.automations.error = None;
        self.automations.request_task = Some(cx.spawn(async move |this, cx| {
            let result = futures::try_join!(
                engine.client().call_as::<Vec<a::Automation>>(
                    a::LIST,
                    serde_json::json!({"projectId":project,"targetDeviceId":device})
                ),
                engine.client().call(
                    a::CAPABILITIES,
                    serde_json::json!({"targetDeviceId":device})
                ),
                engine.client().call_as::<Vec<serde_json::Value>>(
                    a::TEMPLATES,
                    serde_json::json!({"targetDeviceId":device})
                ),
            );
            let _ = this.update(cx, |shell, cx| {
                if shell.automations.request_generation != generation
                    || shell.automations.project.as_ref() != Some(&(project, device))
                {
                    return;
                }
                shell.automations.loading = false;
                match result {
                    Ok((rows, capabilities, templates)) => {
                        shell.automations.rows = rows;
                        shell.automations.capabilities = capabilities;
                        shell.automations.templates = templates;
                    }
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
        if !self.automations.manager
            && self.automations.editor.is_none()
            && self.automations.history.is_none()
            && self.automations.project.as_ref() != Some(&(project.clone(), device.clone()))
        {
            self.automations.rows.clear();
            self.refresh_automations(project.clone(), device.clone(), cx);
        }
        if self.automations.manager || self.automations.project.as_ref() != Some(&(project, device))
        {
            return vec![];
        }
        self.render_automation_list(theme, cx)
    }
    fn render_automation_list(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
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
            if let Some(editor) = self.automations.editor.as_mut() {
                editor.saving = false;
                editor.error = Some("Engine is not connected".into());
            }
            self.automations.error = Some("Engine is not connected".into());
            cx.notify();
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
        let editor_generation = self.automations.editor_generation;
        params["targetDeviceId"] = serde_json::json!(device);
        self.automations.busy = true;
        self.automations.mutation_task = Some(cx.spawn(async move |this, cx| {
            let result = engine.client().call(method, params).await;
            let _ = this.update(cx, |shell, cx| {
                shell.automations.busy = false;
                let current =
                    shell.automations.project.as_ref() == Some(&(project.clone(), device.clone()));
                match result {
                    Ok(value) => {
                        if shell.automations.editor_generation == editor_generation
                            && (method == a::SAVE || method == a::DELETE)
                        {
                            shell.automations.editor = None;
                            shell.automations.hook_task = None;
                        }
                        if current {
                            if method == a::CANCEL {
                                if let Ok(run) = serde_json::from_value::<a::AutomationRun>(value)
                                    && let Some((_, runs)) = shell.automations.history.as_mut()
                                    && let Some(saved) = runs.iter_mut().find(|r| r.id == run.id)
                                {
                                    *saved = run;
                                }
                            } else {
                                shell.refresh_automations(project, device, cx);
                            }
                        }
                        cx.notify();
                    }
                    Err(e) => {
                        if !current {
                            cx.notify();
                            return;
                        }
                        if shell.automations.editor_generation == editor_generation
                            && let Some(editor) = shell.automations.editor.as_mut()
                        {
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
        let target = self.automations.project.clone();
        self.automations.history_generation = self.automations.history_generation.wrapping_add(1);
        let generation = self.automations.history_generation;
        self.automations.history_loading = true;
        self.automations.error = None;
        self.close_session_info_overlay(cx);
        self.automations.history = Some((automation.clone(), vec![]));
        self.automations.history_task = Some(cx.spawn(async move |this, cx| {
            let result = engine
                .client()
                .call_as::<Vec<a::AutomationRun>>(
                    a::RUNS,
                    serde_json::json!({"id":automation.id,"limit":50,"targetDeviceId":device}),
                )
                .await;
            let _ = this.update(cx, |shell, cx| {
                if shell.automations.history_generation != generation
                    || shell.automations.project != target
                    || !shell
                        .automations
                        .history
                        .as_ref()
                        .is_some_and(|(current, _)| current.id == automation.id)
                {
                    return;
                }
                shell.automations.history_loading = false;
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
                body = body.child(if self.automations.history_loading {
                    "Loading run history…"
                } else {
                    "No runs yet"
                });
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
                let cloud = run.cloud.clone();
                let id = run.id.clone();
                body =
                    body.child(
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
                                    .when(run.started_at.is_some(), |row| {
                                        row.child(
                                            button(
                                                &theme,
                                                "Open session",
                                                SharedString::from(format!(
                                                    "automation-open-{}",
                                                    run.id
                                                )),
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(cloud) = &cloud {
                                                    let state = this.state.read(cx);
                                                    if let (Some(engine), Some(subject)) =
                                                        (state.engine(), state.cloud_user_id())
                                                    {
                                                        let target = crate::state::CloudTarget {
                                                            controller: engine.controller(),
                                                            subject: subject.to_owned(),
                                                            workspace: cloud.workspace_id.clone(),
                                                            initial_session: cloud.chat_id.clone(),
                                                        };
                                                        this.automations.history = None;
                                                        this.automations.manager = false;
                                                        crate::open_cloud_window(target, cx);
                                                        cx.notify();
                                                    } else {
                                                        this.automations.error = Some(
                                                            "Sign in to open the cloud run session"
                                                                .into(),
                                                        );
                                                        cx.notify();
                                                    }
                                                } else {
                                                    this.automations.history = None;
                                                    this.automations.manager = false;
                                                    this.open_chat(chat.clone(), cx);
                                                }
                                            })),
                                        )
                                    })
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
                            .when_some(run.output, |row, output| {
                                row.child(
                                    div()
                                        .max_h(px(120.0))
                                        .overflow_hidden()
                                        .text_color(theme.text_muted)
                                        .child(SharedString::from(output)),
                                )
                            })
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
        if self.automations.editor.is_some() {
            return self.render_automation_editor(viewport, window, cx);
        }
        if self.automations.manager {
            return Some(self.render_automation_manager(viewport, cx));
        }
        None
    }
}
fn label(theme: &Theme, text: &str) -> gpui::Div {
    div()
        .mt(px(8.0))
        .mb(px(4.0))
        .text_color(theme.text_muted)
        .text_size(px(11.0))
        .child(SharedString::from(text.to_owned()))
}

fn button(theme: &Theme, title: &str, key: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
    let key = key.into();
    popover::btn_ghost(theme, title, key.clone())
        .id(key)
        .h(px(28.0))
        .py(px(0.0))
}
