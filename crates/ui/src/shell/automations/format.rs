//! Human wording for automations: schedules, triggers, actions, run states
//! and times. Pure functions so the copy is unit tested.
use chrono::{DateTime, TimeZone, Utc};
use zuse_protocol::automation as a;

pub(super) const SLACK_EVENTS: &[(&str, &str)] = &[
    ("message", "Messages"),
    ("mention", "Mentions"),
    ("reaction", "Reactions"),
];
pub(super) const GITHUB_EVENTS: &[(&str, &str)] = &[
    ("issues", "Issues"),
    ("issue_comment", "Issue comments"),
    ("pull_request", "Pull requests"),
    ("pull_request_review", "Reviews"),
    ("pull_request_review_comment", "Review comments"),
    ("check_run", "Check runs"),
    ("push", "Pushes"),
];
/// One-click schedules; the cron stays editable underneath.
pub(super) const SCHEDULE_PRESETS: &[(&str, &str)] = &[
    ("Every hour", "0 * * * *"),
    ("Every day", "0 9 * * *"),
    ("Weekdays", "0 9 * * MON-FRI"),
    ("Every week", "0 9 * * MON"),
];

pub(super) fn trigger_kind(t: &a::AutomationTrigger) -> &'static str {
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

pub(super) fn trigger_icon(kind: &str) -> &'static str {
    match kind {
        "schedule" => crate::icons::CLOCK_CIRCLE,
        "slack" => crate::icons::CHAT_ROUND_LINE,
        "github" => crate::icons::SITE_GITHUB,
        "webhook" => crate::icons::GLOBAL,
        "security_scan" => crate::icons::ALERT_CIRCLE,
        "snapshot_build" => crate::icons::ACTION_BUILD,
        _ => crate::icons::ACTION_PLAY,
    }
}

pub(super) fn trigger_title(kind: &str) -> &'static str {
    match kind {
        "schedule" => "Schedule",
        "slack" => "Slack",
        "github" => "GitHub",
        "webhook" => "Webhook",
        "security_scan" => "Security scan",
        "snapshot_build" => "Snapshot build",
        _ => "Manual",
    }
}

fn labels(values: &[String], table: &[(&str, &str)]) -> String {
    let names: Vec<String> = values
        .iter()
        .map(|v| {
            table
                .iter()
                .find(|(id, _)| id == v)
                .map(|(_, label)| label.to_lowercase())
                .unwrap_or_else(|| v.replace('_', " "))
        })
        .collect();
    join_or(&names)
}

fn join_or(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn scope(items: &[String], noun: &str) -> String {
    match items {
        [] => String::new(),
        [one] => format!(" in {one}"),
        [first, rest @ ..] => format!(" in {first} +{} {noun}", rest.len()),
    }
}

/// "Weekdays at 09:00 UTC", "Slack messages in C123", "Manual".
pub(super) fn describe_trigger(t: &a::AutomationTrigger) -> String {
    match t {
        a::AutomationTrigger::Manual {} => "Run manually".into(),
        a::AutomationTrigger::Schedule {
            cron,
            timezone,
            once_at,
        } => match once_at {
            Some(at) => chrono::DateTime::parse_from_rfc3339(at)
                .map(|at| format!("Once on {}", at.format("%b %-d, %Y at %H:%M")))
                .unwrap_or_else(|_| "Once (invalid time)".into()),
            None => match describe_cron(cron) {
                Some(text) => format!("{text} {}", short_zone(timezone)),
                None => format!("Cron {cron} {}", short_zone(timezone)),
            },
        },
        a::AutomationTrigger::Slack {
            events,
            channel_ids,
            alerts_only,
            ..
        } => {
            let what = if *alerts_only {
                "production alerts".to_owned()
            } else if events.is_empty() {
                "events".to_owned()
            } else {
                labels(events, SLACK_EVENTS)
            };
            format!("Slack {what}{}", scope(channel_ids, "channels"))
        }
        a::AutomationTrigger::Github {
            events,
            repositories,
            ..
        } => {
            let what = if events.is_empty() {
                "events".to_owned()
            } else {
                labels(events, GITHUB_EVENTS)
            };
            format!("GitHub {what}{}", scope(repositories, "repos"))
        }
        a::AutomationTrigger::Webhook {} => "Incoming webhook".into(),
        a::AutomationTrigger::SecurityScan {} => "When a security scan completes".into(),
        a::AutomationTrigger::SnapshotBuild {} => "When a snapshot build completes".into(),
    }
}

fn short_zone(zone: &str) -> String {
    if zone.is_empty() {
        return String::new();
    }
    format!("({zone})")
}

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn weekday(field: &str) -> Option<&'static str> {
    let upper = field.to_ascii_uppercase();
    let index = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"]
        .iter()
        .position(|d| *d == upper)
        .or_else(|| field.parse::<usize>().ok().filter(|d| *d <= 6))?;
    Some(WEEKDAYS[index])
}

/// Plain wording for the common cron shapes; `None` for anything unusual,
/// where the raw expression is clearer than a paraphrase.
pub(super) fn describe_cron(cron: &str) -> Option<String> {
    let f: Vec<&str> = cron.split_whitespace().collect();
    let [minute, hour, day, month, week] = f.as_slice() else {
        return None;
    };
    let num = |s: &str| s.parse::<u32>().ok();
    if let Some(step) = minute.strip_prefix("*/").and_then(num)
        && [*hour, *day, *month, *week] == ["*"; 4]
    {
        return Some(format!("Every {step} minutes"));
    }
    if *month != "*" {
        return None;
    }
    let m = num(minute)?;
    if m > 59 {
        return None;
    }
    if *hour == "*" && *day == "*" && *week == "*" {
        return Some(if m == 0 {
            "Every hour".into()
        } else {
            format!("Every hour at :{m:02}")
        });
    }
    if let Some(step) = hour.strip_prefix("*/").and_then(num)
        && *day == "*"
        && *week == "*"
    {
        return Some(format!("Every {step} hours"));
    }
    let h = num(hour).filter(|h| *h <= 23)?;
    let at = format!("at {h:02}:{m:02}");
    match (*day, *week) {
        ("*", "*") => Some(format!("Every day {at}")),
        ("*", "MON-FRI" | "mon-fri" | "1-5") => Some(format!("Weekdays {at}")),
        ("*", "SAT,SUN" | "sat,sun" | "0,6" | "6,0") => Some(format!("Weekends {at}")),
        ("*", w) => weekday(w).map(|d| format!("Every {d} {at}")),
        (d, "*") => num(d)
            .filter(|d| (1..=31).contains(d))
            .map(|d| format!("Monthly on day {d} {at}")),
        _ => None,
    }
}

pub(super) fn action_title(action: a::AutomationAction) -> &'static str {
    match action {
        a::AutomationAction::NewSession => "New session",
        a::AutomationAction::ExistingSession => "Existing session",
        a::AutomationAction::AutoTriage => "Slack triage",
        a::AutomationAction::CodeScan => "Read-only scan",
    }
}

pub(super) fn action_description(action: a::AutomationAction) -> &'static str {
    match action {
        a::AutomationAction::NewSession => "Start a fresh agent session for every run.",
        a::AutomationAction::ExistingSession => "Send each run into one ongoing session.",
        a::AutomationAction::AutoTriage => {
            "Investigate in an isolated worktree and reply in the Slack thread."
        }
        a::AutomationAction::CodeScan => "Review the code without changing files.",
    }
}

pub(super) fn action_icon(action: a::AutomationAction) -> &'static str {
    match action {
        a::AutomationAction::NewSession => crate::icons::PEN_NEW_SQUARE,
        a::AutomationAction::ExistingSession => crate::icons::CHAT_ROUND_LINE,
        a::AutomationAction::AutoTriage => crate::icons::TOOL_AGENT,
        a::AutomationAction::CodeScan => crate::icons::EYE,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tone {
    Success,
    Danger,
    Active,
    Muted,
}

pub(super) fn run_status(status: a::AutomationRunStatus) -> (&'static str, Tone) {
    use a::AutomationRunStatus as S;
    match status {
        S::Queued => ("Queued", Tone::Muted),
        S::Running => ("Running", Tone::Active),
        S::Cancelling => ("Cancelling", Tone::Active),
        S::Completed => ("Completed", Tone::Success),
        S::Failed => ("Failed", Tone::Danger),
        S::Cancelled => ("Cancelled", Tone::Muted),
        S::Skipped => ("Skipped", Tone::Muted),
    }
}

pub(super) fn source_title(source: &str) -> &str {
    match source {
        "manual" => "Manual run",
        "schedule" => "Scheduled",
        "slack" => "Slack",
        "github" => "GitHub",
        "webhook" => "Webhook",
        "security_scan" => "Security scan",
        "snapshot_build" => "Snapshot build",
        other => other,
    }
}

/// "in 3h", "in 2d", "5m ago", "just now".
pub(super) fn relative(ms: i64, now: i64) -> String {
    let delta = ms - now;
    let secs = delta.unsigned_abs() / 1000;
    let unit = if secs < 45 {
        return "just now".into();
    } else if secs < 3600 {
        format!("{}m", (secs + 30) / 60)
    } else if secs < 86_400 {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        if h < 6 && m > 0 {
            format!("{h}h {m}m")
        } else {
            format!("{h}h")
        }
    } else if secs < 86_400 * 14 {
        format!("{}d", secs / 86_400)
    } else {
        return absolute(ms);
    };
    if delta >= 0 {
        format!("in {unit}")
    } else {
        format!("{unit} ago")
    }
}

pub(super) fn absolute(ms: i64) -> String {
    let Some(at) = Utc.timestamp_millis_opt(ms).single() else {
        return String::new();
    };
    let local: DateTime<chrono::Local> = at.with_timezone(&chrono::Local);
    local.format("%b %-d, %H:%M").to_string()
}

pub(super) fn duration(ms: i64) -> String {
    let secs = (ms.max(0) + 500) / 1000;
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m {:02}s", secs / 60, secs % 60),
        _ => format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60),
    }
}

/// The host's IANA zone, falling back to UTC.
pub(super) fn local_timezone() -> String {
    iana_time_zone::get_timezone()
        .ok()
        .filter(|z| z.parse::<chrono_tz::Tz>().is_ok())
        .unwrap_or_else(|| "UTC".into())
}

/// The next `count` occurrences of a schedule, or the validation error.
pub(super) fn upcoming(
    trigger: &a::AutomationTrigger,
    now: i64,
    count: usize,
) -> Result<Vec<i64>, String> {
    zuse_automations::schedule::validate(trigger)?;
    let mut out = Vec::new();
    let mut cursor = now;
    while out.len() < count {
        match zuse_automations::schedule::next(trigger, cursor)? {
            Some(at) => {
                out.push(at);
                cursor = at;
            }
            None => break,
        }
    }
    Ok(out)
}

/// An occurrence in the schedule's own zone: "Mon, Nov 16 · 09:00".
pub(super) fn in_zone(ms: i64, zone: &str) -> String {
    let Some(at) = Utc.timestamp_millis_opt(ms).single() else {
        return String::new();
    };
    match zone.parse::<chrono_tz::Tz>() {
        Ok(tz) => at
            .with_timezone(&tz)
            .format("%a, %b %-d · %H:%M")
            .to_string(),
        Err(_) => at.format("%a, %b %-d · %H:%M UTC").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_crons_read_naturally() {
        for (cron, text) in [
            ("0 9 * * MON-FRI", "Weekdays at 09:00"),
            ("30 7 * * *", "Every day at 07:30"),
            ("0 * * * *", "Every hour"),
            ("15 * * * *", "Every hour at :15"),
            ("*/10 * * * *", "Every 10 minutes"),
            ("0 */4 * * *", "Every 4 hours"),
            ("0 9 * * MON", "Every Monday at 09:00"),
            ("0 9 * * 0", "Every Sunday at 09:00"),
            ("0 18 1 * *", "Monthly on day 1 at 18:00"),
        ] {
            assert_eq!(describe_cron(cron).as_deref(), Some(text), "{cron}");
        }
        for cron in [
            "0 9 * 1 *",
            "0 9 1 * MON",
            "bad",
            "61 9 * * *",
            "0 9 * * FOO",
        ] {
            assert_eq!(describe_cron(cron), None, "{cron}");
        }
    }

    #[test]
    fn triggers_summarize_their_filters() {
        let slack = a::AutomationTrigger::Slack {
            events: vec!["message".into(), "mention".into()],
            channel_ids: vec!["C1".into(), "C2".into()],
            keywords: vec![],
            include_bot_messages: false,
            bot_ids: vec![],
            alerts_only: false,
        };
        assert_eq!(
            describe_trigger(&slack),
            "Slack messages or mentions in C1 +1 channels"
        );
        let github = a::AutomationTrigger::Github {
            events: vec!["issues".into()],
            repositories: vec!["acme/app".into()],
            actions: vec![],
        };
        assert_eq!(describe_trigger(&github), "GitHub issues in acme/app");
        let schedule = a::AutomationTrigger::Schedule {
            cron: "0 9 * * MON-FRI".into(),
            timezone: "UTC".into(),
            once_at: None,
        };
        assert_eq!(describe_trigger(&schedule), "Weekdays at 09:00 (UTC)");
    }

    #[test]
    fn times_are_relative_and_durations_compact() {
        let now = 1_800_000_000_000;
        assert_eq!(relative(now + 10_000, now), "just now");
        assert_eq!(relative(now + 5 * 60_000, now), "in 5m");
        assert_eq!(relative(now - 3 * 3_600_000, now), "3h ago");
        assert_eq!(relative(now + 2 * 86_400_000, now), "in 2d");
        assert_eq!(duration(64_000), "1m 04s");
        assert_eq!(duration(9_400), "9s");
        assert_eq!(duration(3_723_000), "1h 02m");
    }

    #[test]
    fn upcoming_lists_occurrences_or_explains_errors() {
        let t = a::AutomationTrigger::Schedule {
            cron: "0 9 * * *".into(),
            timezone: "UTC".into(),
            once_at: None,
        };
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-13T10:00:00Z")
            .unwrap()
            .timestamp_millis();
        let next = upcoming(&t, now, 3).unwrap();
        assert_eq!(next.len(), 3);
        assert_eq!(in_zone(next[0], "UTC"), "Sat, Nov 14 · 09:00");
        let bad = a::AutomationTrigger::Schedule {
            cron: "* *".into(),
            timezone: "UTC".into(),
            once_at: None,
        };
        assert!(upcoming(&bad, now, 3).is_err());
    }
}
