//! Project automations, owned and executed by the project's host engine.
use crate::ChatConfig;
use serde::{Deserialize, Serialize};

pub const LIST: &str = "automation.list";
pub const GET: &str = "automation.get";
pub const SAVE: &str = "automation.save";
pub const DELETE: &str = "automation.delete";
pub const RUN: &str = "automation.run";
pub const RUNS: &str = "automation.runs";
pub const CANCEL: &str = "automation.cancel";
pub const DISPATCH: &str = "automation.dispatch";
pub const CAPABILITIES: &str = "automation.capabilities";
pub const TEMPLATES: &str = "automation.templates";
pub fn handles(method: &str) -> bool {
    matches!(
        method,
        LIST | GET | SAVE | DELETE | RUN | RUNS | CANCEL | DISPATCH | CAPABILITIES | TEMPLATES
    )
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "_tag", rename_all = "snake_case", deny_unknown_fields)]
pub enum AutomationTrigger {
    #[serde(rename_all = "camelCase")]
    Schedule {
        cron: String,
        timezone: String,
        #[serde(default)]
        once_at: Option<String>,
    },
    Manual {},
    Webhook {},
    SecurityScan {},
    SnapshotBuild {},
    Github {
        events: Vec<String>,
        repositories: Vec<String>,
        actions: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Slack {
        events: Vec<String>,
        channel_ids: Vec<String>,
        keywords: Vec<String>,
        include_bot_messages: bool,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationAction {
    NewSession,
    ExistingSession,
    CodeScan,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutomationConfig {
    pub project_id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub enabled: bool,
    pub triggers: Vec<AutomationTrigger>,
    pub action: AutomationAction,
    #[serde(default)]
    pub session_id: Option<String>,
    pub prompt: String,
    pub agent: ChatConfig,
    #[serde(default)]
    pub queue: AutomationQueue,
    #[serde(default)]
    pub rate_limit: AutomationRateLimit,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutomationQueue {
    pub enabled: bool,
    pub max_concurrency: usize,
}
impl Default for AutomationQueue {
    fn default() -> Self {
        Self {
            enabled: true,
            max_concurrency: 1,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutomationRateLimit {
    pub count: usize,
    pub window_seconds: i64,
}
impl Default for AutomationRateLimit {
    fn default() -> Self {
        Self {
            count: 60,
            window_seconds: 3600,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Automation {
    pub id: String,
    pub revision: u64,
    pub config: AutomationConfig,
    pub created_at: i64,
    pub updated_at: i64,
    pub next_run_at: Option<i64>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationRunStatus {
    Queued,
    Running,
    Cancelling,
    Completed,
    Failed,
    Cancelled,
    Skipped,
}
impl AutomationRunStatus {
    pub fn terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Skipped
        )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRun {
    pub id: String,
    pub automation_id: String,
    pub revision: u64,
    pub event_id: String,
    pub source: String,
    pub status: AutomationRunStatus,
    pub chat_id: String,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub error: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutomationDispatch {
    pub automation_id: String,
    pub event_id: String,
    pub source: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub context: std::collections::BTreeMap<String, String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutomationSave {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub expected_revision: Option<u64>,
    pub config: AutomationConfig,
}
