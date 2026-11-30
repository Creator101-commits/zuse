//! The review step after a plan-mode turn.
//!
//! Plan mode keeps the agent read-only, so a plan-mode turn ends with a plan
//! the user has to approve before any work happens. Agents finish that turn
//! differently: Codex writes the plan as its final message, Claude proposes it
//! through its exit-plan tool (which Zuse declines while plan mode is on).
//! [`plan_awaiting_review`] reads both shapes off the transcript, so every
//! client (local or cloud chat) offers the same Approve / Keep planning step.
use crate::parts::{MessagePart, MessageStatus};
use crate::schema::{MessageRole, SessionMessageEntry};
use zuse_protocol::ToolCall;

/// The finished assistant turn whose plan waits for the user's verdict, if
/// the transcript ends in one. The caller decides whether the chat is in plan
/// mode and idle; this only answers whether the last turn reads as a plan:
/// a completed assistant entry with a reply or a proposed plan, no error, no
/// open question, and nothing from the user after it.
pub fn plan_awaiting_review(transcript: &[SessionMessageEntry]) -> Option<&SessionMessageEntry> {
    let entry = transcript
        .iter()
        .rev()
        .find(|entry| entry.role != MessageRole::System)?;
    if entry.role != MessageRole::Assistant || entry.status != Some(MessageStatus::Complete) {
        return None;
    }
    let mut proposed = false;
    for part in &entry.parts {
        match part {
            MessagePart::Error { .. }
            | MessagePart::Input {
                resolved: false, ..
            } => return None,
            MessagePart::Text { text, .. } if !text.trim().is_empty() => proposed = true,
            MessagePart::Tool { call, .. } if is_plan_exit(call) => proposed = true,
            _ => {}
        }
    }
    proposed.then_some(entry)
}

/// An agent's own "leave plan mode" tool (Claude's `ExitPlanMode`).
pub fn is_plan_exit(call: &ToolCall) -> bool {
    let name = match call {
        ToolCall::Unknown { name, .. } => name,
        ToolCall::Mcp { tool, .. } => tool,
        _ => return false,
    };
    let name = name.to_ascii_lowercase();
    name.contains("exitplanmode") || name.contains("exit_plan")
}

/// The message Approve sends: the agent implements its plan in the same
/// conversation once plan mode is off.
pub const IMPLEMENT_PLAN_PROMPT: &str = "Implement the plan.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::fold_event_into_parts;
    use zuse_protocol::{AgentEvent, DoneStatus, TodoItem, TodoStatus};

    fn entry(
        role: MessageRole,
        parts: Vec<MessagePart>,
        status: MessageStatus,
    ) -> SessionMessageEntry {
        SessionMessageEntry {
            id: format!("{role:?}-{}", parts.len()),
            role,
            parts,
            created_at: 0,
            device_id: "local".into(),
            status: Some(status),
            continuation_of: None,
            duration_ms: None,
        }
    }

    fn user(text: &str) -> SessionMessageEntry {
        entry(
            MessageRole::User,
            vec![MessagePart::Text {
                id: "t0".into(),
                text: text.into(),
            }],
            MessageStatus::Complete,
        )
    }

    fn folded(events: &[AgentEvent]) -> Vec<MessagePart> {
        let mut parts = Vec::new();
        for event in events {
            fold_event_into_parts(&mut parts, event);
        }
        parts
    }

    fn tool(id: &str, call: ToolCall) -> AgentEvent {
        AgentEvent::ToolCall {
            id: id.into(),
            call,
        }
    }

    #[test]
    fn a_finished_codex_plan_turn_waits_for_review() {
        // The shape of the owner's Codex run: a checklist, read-only
        // inspection, then the plan as the final message.
        let parts = folded(&[
            tool(
                zuse_protocol::LIVE_PLAN_TOOL_ID,
                ToolCall::Todo {
                    items: vec![TodoItem::new("Inspect the composer", TodoStatus::Completed)],
                },
            ),
            tool(
                "c1",
                ToolCall::Exec {
                    command: "rg plan crates/ui".into(),
                },
            ),
            AgentEvent::TextDelta {
                text: "This is the implementation plan; no source changes or tests have run."
                    .into(),
            },
            AgentEvent::Done {
                status: DoneStatus::Completed,
                result: None,
                error: None,
                session_id: None,
            },
        ]);
        let transcript = vec![
            user("Plan the fix"),
            entry(MessageRole::Assistant, parts, MessageStatus::Complete),
        ];
        assert_eq!(
            plan_awaiting_review(&transcript).map(|entry| entry.id.as_str()),
            Some(transcript[1].id.as_str())
        );
    }

    #[test]
    fn a_declined_exit_plan_call_is_a_proposed_plan() {
        let mut parts = folded(&[tool(
            "e1",
            ToolCall::Unknown {
                name: "ExitPlanMode".into(),
                input: Some(serde_json::json!({ "plan": "1. Do it" })),
            },
        )]);
        if let Some(MessagePart::Tool {
            resolved, is_error, ..
        }) = parts.last_mut()
        {
            *resolved = true;
            *is_error = true;
        }
        let transcript = vec![
            user("Plan it"),
            entry(MessageRole::Assistant, parts, MessageStatus::Complete),
        ];
        assert!(plan_awaiting_review(&transcript).is_some());
    }

    #[test]
    fn running_failed_answered_or_questioning_turns_are_not_plans() {
        let text = || MessagePart::Text {
            id: "t0".into(),
            text: "Plan".into(),
        };
        let cases = [
            vec![entry(
                MessageRole::Assistant,
                vec![text()],
                MessageStatus::Streaming,
            )],
            vec![entry(
                MessageRole::Assistant,
                vec![text()],
                MessageStatus::Aborted,
            )],
            vec![entry(
                MessageRole::Assistant,
                vec![
                    text(),
                    MessagePart::Error {
                        id: "e0".into(),
                        message: "boom".into(),
                    },
                ],
                MessageStatus::Complete,
            )],
            vec![entry(
                MessageRole::Assistant,
                vec![
                    text(),
                    MessagePart::Input {
                        id: "i0".into(),
                        request_id: "r".into(),
                        questions: Vec::new(),
                        resolved: false,
                    },
                ],
                MessageStatus::Complete,
            )],
            vec![entry(
                MessageRole::Assistant,
                vec![MessagePart::Text {
                    id: "t0".into(),
                    text: "  ".into(),
                }],
                MessageStatus::Complete,
            )],
            vec![
                entry(
                    MessageRole::Assistant,
                    vec![text()],
                    MessageStatus::Complete,
                ),
                user("Change step two"),
            ],
            Vec::new(),
        ];
        for transcript in cases {
            assert!(
                plan_awaiting_review(&transcript).is_none(),
                "{transcript:?}"
            );
        }
    }
}
