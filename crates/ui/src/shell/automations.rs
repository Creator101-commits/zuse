//! Project automations: the manager (list, readiness, templates), run
//! history, and the compact section on the session card. The editor lives
//! in `editor.rs`; wording lives in `format.rs`.
use super::*;
use std::collections::HashSet;
use zuse_protocol::automation as a;
mod editor;
mod format;
use editor::Editor;
use format::Tone;

const MANAGER_WIDTH: f32 = 720.0;
/// Rows listed on the session card before "Manage automations".
const SESSION_CARD_ROWS: usize = 5;

#[derive(Default)]
pub(super) struct AutomationsUi {
    project: Option<(String, String)>,
    rows: Vec<a::Automation>,
    error: Option<String>,
    loading: bool,
    loaded: bool,
    manager: bool,
    filter: usize,
    capabilities: serde_json::Value,
    templates: Vec<serde_json::Value>,
    request_task: Option<Task<()>>,
    hook_task: Option<Task<()>>,
    history_task: Option<Task<()>>,
    flash_task: Option<Task<()>>,
    request_generation: u64,
    editor_generation: u64,
    history_generation: u64,
    history_loading: bool,
    expanded_runs: HashSet<String>,
    /// A short confirmation beside one row ("Run started").
    flash: Option<(String, SharedString)>,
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
            self.automations.loaded = false;
            self.automations.capabilities = serde_json::Value::Null;
            self.automations.templates.clear();
        }
        self.automations.request_generation = self.automations.request_generation.wrapping_add(1);
        let generation = self.automations.request_generation;
        self.automations.project = Some((project.clone(), device.clone()));
        let Some(engine) = self.state.read(cx).engine().cloned() else {
            self.automations.error = Some("Zuse isn't connected to its engine yet.".into());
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
                    Ok((mut rows, capabilities, templates)) => {
                        rows.sort_by(|a, b| {
                            b.config
                                .enabled
                                .cmp(&a.config.enabled)
                                .then_with(|| a.config.name.cmp(&b.config.name))
                        });
                        shell.automations.rows = rows;
                        shell.automations.capabilities = capabilities;
                        shell.automations.templates = templates;
                        shell.automations.loaded = true;
                    }
                    Err(e) => shell.automations.error = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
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
        self.automations.filter = 0;
        self.automations.editor = None;
        self.automations.history = None;
        self.refresh_automations(project, space.device_id, cx);
    }

    fn render_automation_manager(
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
        let header = modal_header(
            &theme,
            "Automations",
            &name,
            None,
            vec![
                Some(
                    icon_button(&theme, "automations-refresh", icons::REFRESH, "Refresh")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some((project, device)) = this.automations.project.clone() {
                                this.refresh_automations(project, device, cx);
                            }
                        }))
                        .into_any_element(),
                ),
                (!self.automations.rows.is_empty()).then(|| {
                    popover::btn_primary(&theme, "New automation")
                        .id("automations-new")
                        .on_click(cx.listener(|this, _, _, cx| this.edit_automation(None, cx)))
                        .into_any_element()
                }),
                Some(
                    icon_button(&theme, "automations-manager-close", icons::CLOSE, "Close")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.automations.manager = false;
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
            ],
        );
        let readiness = self.automation_readiness(&theme, cx);
        let list = self.render_automation_list(&theme, cx);
        let card = modal_card(&theme, MANAGER_WIDTH, viewport)
            .id("automations-manager-card")
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.automations.manager = false;
                    cx.notify();
                }
            }))
            .child(header)
            .child(readiness)
            .when_some(self.automations.error.clone(), |card, e| {
                card.child(crate::settings::widgets::error_strip(&theme, e).mt(px(0.0)))
            })
            .child(
                div()
                    .id("automations-manager-scroll")
                    .max_h(viewport.height - px(240.0))
                    .overflow_y_scroll()
                    .child(list),
            );
        popover::modal("automations-manager", viewport, card.into_any_element())
    }

    /// The session card's compact section: each automation with its next
    /// run, a hover "Run now", and a way into the manager.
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
            self.refresh_automations(project.clone(), device.clone(), cx);
        }
        if self.automations.project.as_ref() != Some(&(project.clone(), device)) {
            return vec![];
        }
        let count = self.automations.rows.len();
        let active = self
            .automations
            .rows
            .iter()
            .filter(|a| a.config.enabled)
            .count();
        let (header, open) = self.session_info_section(
            "automations",
            false,
            super::session_info::row_glyph(icons::MAGIC_STICK_3, theme),
            "Automations",
            (count > 0).then(|| SharedString::from(format!("{active}/{count} on"))),
            theme,
            cx,
        );
        let mut rows = vec![header];
        if !open {
            return rows;
        }
        if self.automations.loading && !self.automations.loaded {
            rows.push(
                super::session_info::sub_row(theme)
                    .py(px(4.0))
                    .child("Loading automations…")
                    .into_any_element(),
            );
            return rows;
        }
        if let Some(error) = self.automations.error.clone() {
            rows.push(
                super::session_info::sub_row(theme)
                    .py(px(4.0))
                    .text_color(theme.danger)
                    .child(SharedString::from(error))
                    .into_any_element(),
            );
        }
        let now = chrono::Utc::now().timestamp_millis();
        for automation in self
            .automations
            .rows
            .iter()
            .take(SESSION_CARD_ROWS)
            .cloned()
        {
            let kind = automation
                .config
                .triggers
                .first()
                .map(format::trigger_kind)
                .unwrap_or("manual");
            let group = SharedString::from(format!("session-automation-group-{}", automation.id));
            let meta: SharedString = if !automation.config.enabled {
                "Paused".into()
            } else if let Some((id, flash)) = &self.automations.flash
                && *id == automation.id
            {
                flash.clone()
            } else {
                automation
                    .next_run_at
                    .map(|at| format::relative(at, now))
                    .unwrap_or_default()
                    .into()
            };
            let edit = automation.clone();
            let run_id = automation.id.clone();
            rows.push(
                super::session_info::action_row(
                    theme,
                    SharedString::from(format!("session-automation-{}", automation.id)),
                )
                .group(group.clone())
                .tooltip(crate::settings::widgets::text_tooltip(
                    automation
                        .config
                        .triggers
                        .first()
                        .map(format::describe_trigger)
                        .unwrap_or_default(),
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_session_info_overlay(cx);
                    this.edit_automation(Some(edit.clone()), cx);
                }))
                .child(popover::picker_icon_slot(
                    icon(format::trigger_icon(kind))
                        .size(px(16.0))
                        .text_color(if automation.config.enabled {
                            theme.text_muted
                        } else {
                            theme.text_muted.opacity(0.5)
                        })
                        .into_any_element(),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(!automation.config.enabled, |el| {
                            el.text_color(theme.text_muted)
                        })
                        .child(SharedString::from(automation.config.name.clone())),
                )
                .child(
                    super::session_info::row_meta(theme)
                        .group_hover(group.clone(), |s| s.invisible())
                        .child(meta),
                )
                .when(automation.config.enabled, |row| {
                    row.child(
                        div()
                            .id(SharedString::from(format!(
                                "session-automation-run-{run_id}"
                            )))
                            .size(px(20.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.0))
                            .invisible()
                            .group_hover(group, |s| s.visible())
                            .hover(|s| s.bg(crate::theme::ink(0.08)))
                            .tooltip(crate::settings::widgets::text_tooltip("Run now"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.run_automation_now(run_id.clone(), cx);
                            }))
                            .child(
                                icon(icons::ACTION_PLAY)
                                    .size(px(12.0))
                                    .text_color(theme.text_muted),
                            ),
                    )
                })
                .into_any_element(),
            );
        }
        let manage_project = project.clone();
        let (glyph, title) = if count == 0 {
            (icons::PLUS, "New automation")
        } else if count > SESSION_CARD_ROWS {
            (icons::LIST, "Show all automations")
        } else {
            (icons::SETTINGS_MINIMALISTIC, "Manage automations")
        };
        rows.push(
            super::session_info::action_row(theme, "session-automations-manage")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_automations(manage_project.clone(), cx);
                    if count == 0 {
                        this.edit_automation(None, cx);
                    }
                }))
                .child(popover::picker_icon_slot(super::session_info::row_glyph(
                    glyph, theme,
                )))
                .child(div().flex_1().text_color(theme.text_muted).child(title))
                .into_any_element(),
        );
        rows
    }

    /// The manager's list, filter tabs, empty state or loading skeleton.
    fn render_automation_list(&mut self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        if self.automations.loading && !self.automations.loaded {
            return popover::skeleton_rows("automations-loading", theme, 3, cx.entity_id(), cx);
        }
        if self.automations.rows.is_empty() {
            return self.render_automation_empty(theme, cx);
        }
        let now = chrono::Utc::now().timestamp_millis();
        let active = self
            .automations
            .rows
            .iter()
            .filter(|a| a.config.enabled)
            .count();
        let paused = self.automations.rows.len() - active;
        let filter = self.automations.filter;
        let tabs = segmented(
            theme,
            "automation-filter",
            &[
                ("All", Some(self.automations.rows.len())),
                ("Active", Some(active)),
                ("Paused", Some(paused)),
            ],
            filter,
            cx.listener(|this, index: &usize, _, cx| {
                this.automations.filter = *index;
                cx.notify();
            }),
        );
        let visible: Vec<a::Automation> = self
            .automations
            .rows
            .iter()
            .filter(|a| match filter {
                1 => a.config.enabled,
                2 => !a.config.enabled,
                _ => true,
            })
            .cloned()
            .collect();
        let mut list = div().flex().flex_col().gap(px(2.0));
        if visible.is_empty() {
            list = list.child(
                div()
                    .py(px(24.0))
                    .flex()
                    .justify_center()
                    .text_size(crate::typography::text_sm())
                    .text_color(theme.text_muted)
                    .child(if filter == 1 {
                        "No active automations"
                    } else {
                        "No paused automations"
                    }),
            );
        }
        for automation in visible {
            list = list.child(self.render_automation_row(&automation, now, theme, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(tabs)
            .child(list)
            .into_any_element()
    }

    fn render_automation_row(
        &self,
        automation: &a::Automation,
        now: i64,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let config = &automation.config;
        let kind = config
            .triggers
            .first()
            .map(format::trigger_kind)
            .unwrap_or("manual");
        let mut meta: Vec<AnyElement> = Vec::new();
        if let Some(trigger) = config.triggers.first() {
            let extra = config.triggers.len().saturating_sub(1);
            let text = if extra > 0 {
                format!("{} +{extra}", format::describe_trigger(trigger))
            } else {
                format::describe_trigger(trigger)
            };
            meta.push(SharedString::from(text).into_any_element());
        }
        meta.push(SharedString::from(format::action_title(config.action)).into_any_element());
        if config.enabled
            && let Some(at) = automation.next_run_at
        {
            meta.push(
                div()
                    .id(SharedString::from(format!(
                        "automation-next-{}",
                        automation.id
                    )))
                    .tooltip(crate::settings::widgets::text_tooltip(format::absolute(at)))
                    .child(SharedString::from(format!(
                        "Next {}",
                        format::relative(at, now)
                    )))
                    .into_any_element(),
            );
        }
        if config.cloud_machine.is_some() {
            meta.push(SharedString::from("Cloud machine").into_any_element());
        }
        let flash = self
            .automations
            .flash
            .as_ref()
            .filter(|(id, _)| *id == automation.id)
            .map(|(_, text)| text.clone());
        let enabled = config.enabled;
        let busy = self.automations.busy;
        let edit = automation.clone();
        let history = automation.clone();
        let toggle = automation.clone();
        let run_id = automation.id.clone();
        let wash = theme.ink(0.04);
        div()
            .id(SharedString::from(format!(
                "automation-row-{}",
                automation.id
            )))
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(10.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .cursor_pointer()
            .hover(move |s| s.bg(wash))
            .role(gpui::Role::Button)
            .aria_label(SharedString::from(format!("Edit {}", config.name)))
            .on_click(
                cx.listener(move |this, _, _, cx| this.edit_automation(Some(edit.clone()), cx)),
            )
            .child(icon_tile(theme, format::trigger_icon(kind), enabled))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .child(
                                crate::settings::widgets::row_title(
                                    theme,
                                    SharedString::from(config.name.clone()),
                                )
                                .truncate()
                                .when(!enabled, |el| el.text_color(theme.text_muted)),
                            )
                            .when(!enabled, |el| el.child(pill(theme, "Paused", Tone::Muted))),
                    )
                    .child(crate::settings::widgets::meta_line(theme, meta)),
            )
            .when_some(flash, |row, flash| {
                row.child(
                    div()
                        .flex_none()
                        .text_size(crate::typography::text_xs())
                        .text_color(theme.success)
                        .child(flash),
                )
            })
            .child(
                icon_button(
                    theme,
                    format!("automation-run-{run_id}"),
                    icons::ACTION_PLAY,
                    "Run now",
                )
                .when(!enabled || busy, |b| b.opacity(0.4).cursor_default())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if enabled {
                        this.run_automation_now(run_id.clone(), cx);
                    }
                })),
            )
            .child(
                icon_button(
                    theme,
                    format!("automation-history-{}", history.id),
                    icons::HISTORY,
                    "Run history",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.load_automation_history(history.clone(), cx)
                })),
            )
            .child(
                div()
                    .id(SharedString::from(format!(
                        "automation-toggle-{}",
                        toggle.id
                    )))
                    .flex_none()
                    .pl(px(4.0))
                    .role(gpui::Role::Switch)
                    .aria_label(if enabled {
                        "Pause automation"
                    } else {
                        "Enable automation"
                    })
                    .aria_toggled(if enabled {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .tooltip(crate::settings::widgets::text_tooltip(if enabled {
                        "Pause"
                    } else {
                        "Enable"
                    }))
                    .child(crate::settings::widgets::toggle_switch(
                        theme,
                        enabled,
                        format!("automation-{}", toggle.id),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_automation(&toggle, cx);
                    })),
            )
            .into_any_element()
    }

    fn render_automation_empty(&mut self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let templates: Vec<serde_json::Value> =
            self.automations.templates.iter().take(4).cloned().collect();
        let body = div()
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .gap(px(8.0))
            .pt(px(20.0))
            .pb(px(16.0))
            .child(
                div()
                    .size(px(44.0))
                    .rounded(px(12.0))
                    .bg(theme.ink(0.06))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(icons::MAGIC_STICK_3)
                            .size(px(22.0))
                            .text_color(theme.text),
                    ),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(crate::typography::text_md())
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.text_strong)
                    .child("Put recurring work on autopilot"),
            )
            .child(
                div()
                    .max_w(px(420.0))
                    .text_size(crate::typography::text_sm())
                    .text_color(theme.text_muted)
                    .child(
                        "Run an agent on a schedule, when Slack or GitHub activity arrives, or \
                         from a webhook. Every run gets its own session you can open.",
                    ),
            )
            .child(
                div().mt(px(8.0)).child(
                    popover::btn_primary(theme, "New automation")
                        .id("automation-empty-new")
                        .on_click(cx.listener(|this, _, _, cx| this.edit_automation(None, cx))),
                ),
            );
        let mut column = div().flex().flex_col().child(body.into_any_element());
        if !templates.is_empty() {
            column = column
                .child(
                    div()
                        .mt(px(8.0))
                        .mb(px(8.0))
                        .flex()
                        .items_center()
                        .child(
                            crate::settings::widgets::section_label(theme, "Popular templates")
                                .px(px(0.0))
                                .flex_1(),
                        )
                        .child(
                            button(theme, "Browse all", "automation-empty-browse").on_click(
                                cx.listener(|this, _, _, cx| this.edit_automation(None, cx)),
                            ),
                        ),
                )
                .child(self.template_grid(theme, &templates, false, cx));
        }
        column.into_any_element()
    }

    /// Two-column template cards; picking one opens (or fills) the editor.
    fn template_grid(
        &self,
        theme: &Theme,
        templates: &[serde_json::Value],
        scratch: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut grid = div().flex().flex_wrap().gap(px(10.0));
        if scratch {
            grid = grid.child(
                template_card(
                    theme,
                    "automation-template-scratch",
                    icons::PLUS,
                    "Start from scratch",
                    "A blank automation you configure yourself.",
                    None,
                )
                .on_click(cx.listener(|this, _, _, cx| this.use_automation_template(None, cx))),
            );
        }
        for template in templates.iter().cloned() {
            let id = template["id"].as_str().unwrap_or("template").to_owned();
            let kind = template["trigger"]["_tag"]
                .as_str()
                .unwrap_or("manual")
                .to_owned();
            let name = template["name"].as_str().unwrap_or("Template").to_owned();
            let description = template["description"].as_str().unwrap_or("").to_owned();
            let category = template["category"].as_str().map(str::to_owned);
            grid = grid.child(
                template_card(
                    theme,
                    format!("automation-template-{id}"),
                    format::trigger_icon(&kind),
                    &name,
                    &description,
                    category.as_deref(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.use_automation_template(Some(template.clone()), cx)
                })),
            );
        }
        grid
    }

    fn use_automation_template(
        &mut self,
        template: Option<serde_json::Value>,
        cx: &mut Context<Self>,
    ) {
        if self.automations.editor.is_none() {
            self.edit_automation(None, cx);
        }
        match template {
            Some(template) => self.select_automation_template(template, cx),
            None => self.start_blank_automation(cx),
        }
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
        let (tone, title, detail): (Tone, &str, String) =
            if self.automations.loading && !self.automations.loaded {
                (Tone::Muted, "Checking delivery…", String::new())
            } else if !hosted {
                (
                    Tone::Muted,
                    "Runs on this computer",
                    "Manual runs and schedules work while Zuse is open. Slack, GitHub and webhook \
                 triggers need a cloud project."
                        .into(),
                )
            } else if capabilities["cloudWake"] != true {
                (
                    Tone::Danger,
                    "Cloud delivery unavailable",
                    "Save automations disabled until this project's automation service is ready."
                        .into(),
                )
            } else if capabilities["slackConfigured"] == true && !teams.is_empty() {
                (
                    Tone::Success,
                    "Cloud delivery ready",
                    format!("Schedules and events can wake this workspace. Slack: {teams}."),
                )
            } else {
                (
                    Tone::Success,
                    "Cloud delivery ready",
                    if capabilities["slackConfigured"] == true {
                        "Link a Slack workspace to trigger on Slack messages and alerts.".into()
                    } else {
                        "Schedules, GitHub and webhooks can wake this workspace.".into()
                    },
                )
            };
        let connect = capabilities["slackConnectUrl"]
            .as_str()
            .filter(|url| url.starts_with("https://") && teams.is_empty())
            .map(str::to_owned);
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(9.0))
            .rounded(px(10.0))
            .bg(theme.ink(0.03))
            .border_1()
            .border_color(theme.border)
            .child(status_dot(theme, tone))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(6.0))
                    .text_size(crate::typography::text_xs())
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(SharedString::from(title.to_owned())),
                    )
                    .when(!detail.is_empty(), |el| {
                        el.child(
                            div()
                                .text_color(theme.text_muted)
                                .child(SharedString::from(detail)),
                        )
                    }),
            )
            .when_some(connect, |el, url| {
                el.child(
                    button(theme, "Connect Slack", "automation-connect-slack")
                        .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url))),
                )
            })
    }

    fn toggle_automation(&mut self, automation: &a::Automation, cx: &mut Context<Self>) {
        if self.automations.busy {
            return;
        }
        let mut config = automation.config.clone();
        config.enabled = !config.enabled;
        // Flip the switch now; the refresh after saving (or the error
        // path) reconciles with the host.
        if let Some(row) = self
            .automations
            .rows
            .iter_mut()
            .find(|row| row.id == automation.id)
        {
            row.config.enabled = config.enabled;
        }
        self.automation_operation(
            a::SAVE,
            serde_json::json!({"id":automation.id,"expectedRevision":automation.revision,"config":config}),
            cx,
        );
    }

    pub(super) fn run_automation_now(&mut self, id: String, cx: &mut Context<Self>) {
        self.automations.flash = Some((id.clone(), "Starting…".into()));
        self.automation_operation(
            a::RUN,
            serde_json::json!({"id":id,"requestId":uuid::Uuid::new_v4().to_string()}),
            cx,
        );
    }

    fn set_automation_flash(&mut self, id: String, text: &'static str, cx: &mut Context<Self>) {
        self.automations.flash = Some((id.clone(), text.into()));
        self.automations.flash_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(4))
                .await;
            let _ = this.update(cx, |shell, cx| {
                if shell
                    .automations
                    .flash
                    .as_ref()
                    .is_some_and(|(current, _)| *current == id)
                {
                    shell.automations.flash = None;
                    cx.notify();
                }
            });
        }));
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
                editor.error = Some("Zuse isn't connected to its engine yet.".into());
            }
            self.automations.error = Some("Zuse isn't connected to its engine yet.".into());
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
        let subject = params["id"].as_str().map(str::to_owned);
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
                        if method == a::RUN
                            && let Some(id) = subject.clone()
                        {
                            let skipped = value["status"] == "skipped";
                            shell.set_automation_flash(
                                id,
                                if skipped {
                                    "Skipped (limit reached)"
                                } else {
                                    "Run started"
                                },
                                cx,
                            );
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
                        if method == a::RUN {
                            shell.automations.flash = None;
                        }
                        if !current {
                            cx.notify();
                            return;
                        }
                        if shell.automations.editor_generation == editor_generation
                            && let Some(editor) = shell.automations.editor.as_mut()
                        {
                            editor.saving = false;
                            editor.confirm_delete = false;
                            editor.error = Some(friendly_error(&e.to_string()));
                        } else {
                            shell.automations.error = Some(friendly_error(&e.to_string()));
                            // Undo an optimistic toggle.
                            shell.refresh_automations(project, device, cx);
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
        let keep = self
            .automations
            .history
            .as_ref()
            .filter(|(current, _)| current.id == automation.id)
            .map(|(_, runs)| runs.clone())
            .unwrap_or_default();
        self.automations.history = Some((automation.clone(), keep));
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
                    Err(e) => shell.automations.error = Some(friendly_error(&e.to_string())),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn open_automation_run(&mut self, run: &a::AutomationRun, cx: &mut Context<Self>) {
        if let Some(cloud) = &run.cloud {
            let state = self.state.read(cx);
            if let (Some(engine), Some(subject)) = (state.engine(), state.cloud_user_id()) {
                let target = crate::state::CloudTarget {
                    controller: engine.controller(),
                    subject: subject.to_owned(),
                    workspace: cloud.workspace_id.clone(),
                    initial_session: cloud.chat_id.clone(),
                };
                self.automations.history = None;
                self.automations.manager = false;
                crate::open_cloud_window(target, cx);
            } else {
                self.automations.error = Some("Sign in to open this cloud run.".into());
            }
        } else {
            self.automations.history = None;
            self.automations.manager = false;
            self.open_chat(run.chat_id.clone(), cx);
        }
        cx.notify();
    }

    fn render_automation_history(
        &mut self,
        viewport: gpui::Size<Pixels>,
        automation: a::Automation,
        runs: Vec<a::AutomationRun>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::of(cx).clone();
        let now = chrono::Utc::now().timestamp_millis();
        let completed = runs
            .iter()
            .filter(|r| r.status == a::AutomationRunStatus::Completed)
            .count();
        let failed = runs
            .iter()
            .filter(|r| r.status == a::AutomationRunStatus::Failed)
            .count();
        let subtitle = if runs.is_empty() {
            "Run history".to_owned()
        } else {
            let mut parts = vec![format!(
                "{} run{}",
                runs.len(),
                if runs.len() == 1 { "" } else { "s" }
            )];
            if completed > 0 {
                parts.push(format!("{completed} completed"));
            }
            if failed > 0 {
                parts.push(format!("{failed} failed"));
            }
            parts.join(" · ")
        };
        let from_manager = self.automations.manager;
        let refresh = automation.clone();
        let run_again = automation.id.clone();
        let header = modal_header(
            &theme,
            &automation.config.name,
            &subtitle,
            from_manager.then(|| {
                icon_button(&theme, "automation-history-back", icons::ARROW_LEFT, "Back")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.automations.history = None;
                        cx.notify();
                    }))
                    .into_any_element()
            }),
            vec![
                (automation.config.enabled).then(|| {
                    button(&theme, "Run now", "automation-history-run")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_automation_now(run_again.clone(), cx);
                            if let Some((automation, _)) = this.automations.history.clone() {
                                this.load_automation_history(automation, cx);
                            }
                        }))
                        .into_any_element()
                }),
                Some(
                    icon_button(
                        &theme,
                        "automation-history-refresh",
                        icons::REFRESH,
                        "Refresh",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.load_automation_history(refresh.clone(), cx)
                    }))
                    .into_any_element(),
                ),
                Some(
                    icon_button(&theme, "automation-history-close", icons::CLOSE, "Close")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.automations.history = None;
                            this.automations.manager = false;
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
            ],
        );
        let mut body = div()
            .id("automation-history-scroll")
            .max_h(viewport.height - px(200.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(8.0));
        if runs.is_empty() {
            body = body.child(if self.automations.history_loading {
                popover::skeleton_rows("automation-history-loading", &theme, 3, cx.entity_id(), cx)
            } else {
                empty_note(
                    &theme,
                    icons::HISTORY,
                    "No runs yet",
                    "Runs appear here with their status, output and a link to the session.",
                )
                .into_any_element()
            });
        }
        for run in runs {
            body = body.child(self.render_run_card(&theme, run, now, cx));
        }
        let card = modal_card(&theme, MANAGER_WIDTH, viewport)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.automations.history = None;
                    cx.notify();
                }
            }))
            .child(header)
            .when_some(self.automations.error.clone(), |card, e| {
                card.child(crate::settings::widgets::error_strip(&theme, e).mt(px(0.0)))
            })
            .child(body);
        popover::modal("automation-history", viewport, card.into_any_element())
    }

    fn render_run_card(
        &self,
        theme: &Theme,
        run: a::AutomationRun,
        now: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (status, tone) = format::run_status(run.status);
        let expanded = self.automations.expanded_runs.contains(&run.id);
        let long = run
            .output
            .as_ref()
            .is_some_and(|o| o.len() > 280 || o.lines().count() > 4);
        let mut meta: Vec<AnyElement> = vec![
            div()
                .id(SharedString::from(format!(
                    "automation-run-time-{}",
                    run.id
                )))
                .tooltip(crate::settings::widgets::text_tooltip(format::absolute(
                    run.created_at,
                )))
                .child(SharedString::from(format::relative(run.created_at, now)))
                .into_any_element(),
        ];
        if let (Some(start), Some(end)) = (run.started_at, run.finished_at) {
            meta.push(SharedString::from(format::duration(end - start)).into_any_element());
        } else if let Some(start) = run.started_at.filter(|_| !run.status.terminal()) {
            meta.push(
                SharedString::from(format!("running {}", format::duration(now - start)))
                    .into_any_element(),
            );
        }
        if run.cloud.is_some() {
            meta.push(SharedString::from("Cloud").into_any_element());
        }
        let open = run.clone();
        let cancel = run.id.clone();
        let expand = run.id.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .px(px(14.0))
            .py(px(12.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.ink(0.02))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(pill(theme, status, tone))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(crate::typography::text_sm())
                            .text_color(theme.text)
                            .child(
                                icon(format::trigger_icon(&run.source))
                                    .size(px(14.0))
                                    .text_color(theme.text_muted),
                            )
                            .child(SharedString::from(
                                format::source_title(&run.source).to_owned(),
                            )),
                    )
                    .child(
                        crate::settings::widgets::meta_line(theme, meta)
                            .mt(px(0.0))
                            .flex_1(),
                    )
                    .when(run.started_at.is_some(), |row| {
                        row.child(
                            button(theme, "Open session", format!("automation-open-{}", run.id))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_automation_run(&open, cx)
                                })),
                        )
                    })
                    .when(!run.status.terminal(), |row| {
                        row.child(
                            button(theme, "Cancel", format!("automation-cancel-{}", run.id))
                                .text_color(theme.danger)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.automation_operation(
                                        a::CANCEL,
                                        serde_json::json!({"runId":cancel}),
                                        cx,
                                    )
                                })),
                        )
                    }),
            )
            .when_some(run.output.clone(), |card, output| {
                card.child(
                    div()
                        .text_size(crate::typography::text_sm())
                        .line_height(px(19.0))
                        .text_color(theme.text_muted)
                        .when(!expanded && long, |el| el.max_h(px(76.0)).overflow_hidden())
                        .child(SharedString::from(output)),
                )
                .when(long, |card| {
                    card.child(
                        div()
                            .id(SharedString::from(format!(
                                "automation-run-expand-{}",
                                run.id
                            )))
                            .text_size(crate::typography::text_xs())
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme.text))
                            .child(if expanded { "Show less" } else { "Show more" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.automations.expanded_runs.remove(&expand) {
                                    this.automations.expanded_runs.insert(expand.clone());
                                }
                                cx.notify();
                            })),
                    )
                })
            })
            .when_some(run.error.clone(), |card, error| {
                card.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(6.0))
                        .text_size(crate::typography::text_sm())
                        .text_color(theme.danger)
                        .child(
                            icon(icons::DANGER_TRIANGLE)
                                .mt(px(2.0))
                                .size(px(13.0))
                                .text_color(theme.danger),
                        )
                        .child(SharedString::from(error)),
                )
            })
            .into_any_element()
    }

    pub(super) fn render_automation_overlay(
        &mut self,
        viewport: gpui::Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some((automation, runs)) = self.automations.history.clone() {
            return Some(self.render_automation_history(viewport, automation, runs, cx));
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

/// Engine errors arrive as `code: message`; keep what a person can act on.
fn friendly_error(raw: &str) -> String {
    // Drop leading machine codes ("rpc_failed: ", "automation_x: ") only;
    // keep prefixes people read, such as "Trigger 2: ".
    let mut text = raw.trim();
    while let Some((head, tail)) = text.split_once(": ")
        && !head.is_empty()
        && !head.contains(char::is_whitespace)
    {
        text = tail.trim();
    }
    let mut out = text.to_owned();
    if let Some(first) = out.chars().next() {
        out.replace_range(..first.len_utf8(), &first.to_uppercase().to_string());
    }
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

fn tone_color(theme: &Theme, tone: Tone) -> gpui::Hsla {
    match tone {
        Tone::Success => theme.success,
        Tone::Danger => theme.danger,
        Tone::Active => theme.accent,
        Tone::Muted => theme.text_muted,
    }
}

fn status_dot(theme: &Theme, tone: Tone) -> gpui::Div {
    let color = tone_color(theme, tone);
    div()
        .flex_none()
        .size(px(8.0))
        .rounded_full()
        .bg(color)
        .shadow(vec![gpui::BoxShadow {
            color: color.opacity(0.35),
            offset: gpui::point(px(0.0), px(0.0)),
            blur_radius: px(6.0),
            spread_radius: px(0.0),
            inset: false,
        }])
}

fn pill(theme: &Theme, label: &str, tone: Tone) -> gpui::Div {
    let color = tone_color(theme, tone);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.0))
        .px(px(8.0))
        .py(px(2.0))
        .rounded_full()
        .bg(color.opacity(if tone == Tone::Muted { 0.10 } else { 0.14 }))
        .text_size(crate::typography::text_xs())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(if tone == Tone::Muted {
            theme.text_muted
        } else {
            color
        })
        .when(tone == Tone::Active, |el| {
            el.child(div().size(px(6.0)).rounded_full().bg(color))
        })
        .child(SharedString::from(label.to_owned()))
}

fn icon_tile(theme: &Theme, path: &'static str, enabled: bool) -> gpui::Div {
    div()
        .flex_none()
        .size(px(34.0))
        .rounded(px(9.0))
        .bg(theme.ink(if enabled { 0.07 } else { 0.035 }))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(path).size(px(16.0)).text_color(if enabled {
            theme.text
        } else {
            theme.text_muted.opacity(0.6)
        }))
}

pub(super) fn icon_button(
    theme: &Theme,
    id: impl Into<SharedString>,
    path: &'static str,
    label: &'static str,
) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    let group = SharedString::from(format!("{id}-group"));
    let text = theme.text;
    let hover = theme.ink(0.07);
    div()
        .id(id)
        .group(group.clone())
        .flex_none()
        .size(px(28.0))
        .rounded(px(7.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .role(gpui::Role::Button)
        .aria_label(label)
        .tab_index(0)
        .hover(move |s| s.bg(hover))
        .tooltip(crate::settings::widgets::text_tooltip(label))
        .child(
            icon(path)
                .size(px(15.0))
                .text_color(theme.text_muted)
                .group_hover(group, move |s| s.text_color(text)),
        )
}

/// A segmented control; `on_select` receives the chosen index.
pub(super) fn segmented(
    theme: &Theme,
    id: &'static str,
    tabs: &[(&str, Option<usize>)],
    selected: usize,
    on_select: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> gpui::Div {
    let on_select = std::rc::Rc::new(on_select);
    let track = theme.ink(0.05);
    div()
        .flex_none()
        .h(px(28.0))
        .p(px(2.0))
        .gap(px(2.0))
        .rounded(px(8.0))
        .bg(track)
        .flex()
        .items_center()
        .self_start()
        .children(tabs.iter().enumerate().map(|(index, (label, count))| {
            let active = index == selected;
            let on_select = on_select.clone();
            let text = theme.text;
            div()
                .id((id, index))
                .h(px(24.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(crate::typography::text_xs())
                .font_weight(gpui::FontWeight::MEDIUM)
                .cursor_pointer()
                .role(gpui::Role::Tab)
                .aria_selected(active)
                .tab_index(0)
                .when(active, |tab| {
                    tab.bg(theme.bg).text_color(theme.text).shadow_sm()
                })
                .when(!active, |tab| {
                    tab.text_color(theme.text_muted)
                        .hover(move |s| s.text_color(text))
                })
                .child(SharedString::from(label.to_string()))
                .when_some(*count, |tab, count| {
                    tab.child(
                        div()
                            .text_color(theme.text_muted.opacity(0.8))
                            .child(SharedString::from(count.to_string())),
                    )
                })
                .on_click(move |_, window, cx| on_select(&index, window, cx))
        }))
}

/// A selectable chip: presets, events and other small choices.
pub(super) fn chip(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    label: &str,
    selected: bool,
    leading: Option<&'static str>,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.ink(0.08);
    let accent = theme.accent;
    div()
        .id(id.into())
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(28.0))
        .px(px(10.0))
        .rounded(px(8.0))
        .border_1()
        .text_size(crate::typography::text_xs())
        .cursor_pointer()
        .role(gpui::Role::CheckBox)
        .aria_toggled(if selected {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .tab_index(0)
        .when(selected, |el| {
            el.border_color(accent.opacity(0.55))
                .bg(accent.opacity(0.12))
                .text_color(theme.text_strong)
                .font_weight(gpui::FontWeight::MEDIUM)
        })
        .when(!selected, |el| {
            el.border_color(theme.border)
                .text_color(theme.text_muted)
                .hover(move |s| s.bg(hover))
        })
        .when_some(leading, |el, path| {
            el.child(icon(path).size(px(13.0)).text_color(if selected {
                theme.text
            } else {
                theme.text_muted
            }))
        })
        .child(SharedString::from(label.to_owned()))
}

fn template_card(
    theme: &Theme,
    id: impl Into<SharedString>,
    path: &'static str,
    name: &str,
    description: &str,
    category: Option<&str>,
) -> gpui::Stateful<gpui::Div> {
    let hover_border = theme.border_strong;
    let hover = theme.ink(0.04);
    div()
        .id(id.into())
        .w(px((MANAGER_WIDTH - 40.0 - 10.0) / 2.0 - 1.0))
        .h(px(96.0))
        .flex()
        .gap(px(12.0))
        .p(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme.border)
        .cursor_pointer()
        .role(gpui::Role::Button)
        .tab_index(0)
        .hover(move |s| s.border_color(hover_border).bg(hover))
        .child(icon_tile(theme, path, true).size(px(30.0)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(crate::typography::text_sm())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(theme.text_strong)
                        .truncate()
                        .child(SharedString::from(name.to_owned())),
                )
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_size(crate::typography::text_xs())
                        .line_height(px(16.0))
                        .text_color(theme.text_muted)
                        .child(SharedString::from(description.to_owned())),
                )
                .when_some(category, |el, category| {
                    el.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(theme.text_muted.opacity(0.7))
                            .child(SharedString::from(category.to_owned())),
                    )
                }),
        )
}

fn empty_note(theme: &Theme, path: &'static str, title: &str, body: &str) -> gpui::Div {
    div()
        .py(px(28.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .text_center()
        .child(icon(path).size(px(20.0)).text_color(theme.text_muted))
        .child(
            div()
                .text_size(crate::typography::text_sm())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(SharedString::from(title.to_owned())),
        )
        .child(
            div()
                .max_w(px(360.0))
                .text_size(crate::typography::text_xs())
                .text_color(theme.text_muted)
                .child(SharedString::from(body.to_owned())),
        )
}

/// The modals' shared frame: wide glass card, capped to the viewport.
pub(super) fn modal_card(theme: &Theme, width: f32, viewport: gpui::Size<Pixels>) -> gpui::Div {
    popover::dialog_card(theme)
        .w(px(width.min(f32::from(viewport.width) - 48.0)))
        .max_h(viewport.height - px(64.0))
        .gap(px(14.0))
}

/// Title, muted subtitle, optional leading control and trailing actions.
pub(super) fn modal_header(
    theme: &Theme,
    title: &str,
    subtitle: &str,
    leading: Option<AnyElement>,
    trailing: Vec<Option<AnyElement>>,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .children(leading)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(popover::dialog_title(theme, title).truncate())
                .when(!subtitle.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(crate::typography::text_xs())
                            .text_color(theme.text_muted)
                            .truncate()
                            .child(SharedString::from(subtitle.to_owned())),
                    )
                }),
        )
        .children(trailing.into_iter().flatten())
}

pub(super) fn label(theme: &Theme, text: &str) -> gpui::Div {
    div()
        .mb(px(6.0))
        .text_color(theme.text_muted)
        .text_size(crate::typography::text_xs())
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(SharedString::from(text.to_owned()))
}

pub(super) fn button(
    theme: &Theme,
    title: &str,
    key: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    let key = key.into();
    popover::btn_ghost(theme, title, key.clone())
        .id(key)
        .h(px(28.0))
        .py(px(0.0))
        .flex()
        .items_center()
        .role(gpui::Role::Button)
        .tab_index(0)
}
