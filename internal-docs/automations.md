# Project automations

Port source: `swarajbachu/zuse`, branch `feat/durable-agent-automations`,
commit `517c8f8eb7554d2d655543ab0f63b346f1f9388e` (the feature and localization commits).
The old Effect/React services cannot be cherry-picked into this Rust workspace.
This implementation uses the current workspace projects, agent configuration,
account profiles, command ledger and native UI.

## Use

Open a project session's information panel and find **Automations**. Add a name
and instructions, optionally enable a five-field cron schedule and select its
IANA timezone, then save. New definitions inherit that session's agent/model and
access setting. **Read-only code scan** forces read-only access at execution.
Definitions support run, pause/enable, edit and delete; history links to the
resulting sessions and can cancel pending/active runs. Refresh history to see
new results. Active runs must be cancelled before deletion.

Agents use `automation_catalog` to discover definitions, templates, capabilities
and a configuration example, then `automation_save`, `automation_run`,
`automation_runs`, `automation_cancel`, or `automation_delete`. An agent's tools
are scoped to its originating session's project. A terminal MCP connection must
supply `project`. Updates require `id` and `expectedRevision`; refetch after a
revision conflict. Creation uses a single RPC attempt; after a disconnected
save, inspect the catalog before creating again.

## Engine surface

The authenticated host RPC methods are `automation.list`, `.get`, `.save`,
`.delete`, `.run`, `.runs`, `.cancel`, `.dispatch`, `.templates` and `.capabilities`.
They support the current `targetDeviceId` routing. `projectId` is a workspace
space ID; definitions can only be saved on the project's host. The protocol is
in `crates/protocol/src/automation.rs`. Timestamps are UTC epoch milliseconds.

Advanced callers can configure existing-session actions, multiple triggers,
run-once timestamps, rate limits and concurrency. The compact native editor
preserves external event triggers and existing-session choices. Run-once
`onceAt` values require an ISO timestamp with an offset. Cron supports five
fields, lists, ranges, steps, English month/weekday names, and Sunday=0.
Day-of-month and weekday use cron's OR rule when both are restricted.
DST gaps are skipped; each occurrence in a fold has its own UTC identity.
Schedules require a running host. Downtime coalesces each trigger to one
retained scheduled occurrence and advances the next deadline beyond the current
time, avoiding an unbounded catch-up storm.

`automation.run` accepts `{id, requestId}`. Reuse `requestId` on a retry.
`automation.dispatch` accepts `{automationId, eventId, source, prompt, context}`.
Sources are matched against configured triggers. GitHub context uses `event`,
`repository` and `action`; Slack uses `event`, `channelId`, and optional `botId`.
Repository, action, channel, keyword and bot filters are enforced before
admission. Dispatch is an authenticated integration adapter, not a public
webhook endpoint or a provider signature verifier. External evidence is
serialized as untrusted data after the saved instructions.

Definitions, schedule cursors, immutable launch snapshots and event receipts
live in account-profile-local `automations-v1.json`. Writes replace the file
atomically and sync it. Invalid storage fails closed. Occurrence admission and
schedule cursor advancement commit together. The worker persists the exact
command/message IDs before submitting through the host's durable command
ledger, and reuses those IDs after an interrupted admission. The normal engine
crash recovery settles interrupted sessions; the automation worker reconciles
run history on restart. Queue and rate-limit rejections have retained skipped
receipts so redelivery cannot bypass their decision.

Limits: 100 definitions, 20 concurrent runs per definition, 100 active runs per
host, 2,000 retained run/receipt records, an 8 MiB store and seven-day terminal
receipt retention. Capacity pressure leaves schedule cursors unchanged and
retries. Active completion and cancellation continue during schedule pressure.
Definition edits/disable suppress queued work from older revisions; already
admitted runs retain their original settings.

## Remaining old-stack integrations

This is the host runtime migration. The old branch's Cloudflare Durable Object
scheduler, sleeping-cloud-workspace wake-up, public secret-bearing webhook
URLs, GitHub/Slack ingress registration, Slack auto-triage, cloud-machine
launch choices and completion notification outboxes are not migrated. Current
capabilities report public ingress/cloud wake/cloud machines/notifications as
unavailable. GitHub and Slack events can be dispatched by an authenticated
adapter, but this branch does not register provider webhooks automatically.

The old provider-specific spending caps, per-automation MCP selection, system
identities and network/domain restrictions are not represented in this runtime.
Unknown configuration fields are rejected, rather than silently dropped.
Existing legacy automation databases and credentials are not moved or modified.
There is no claim of legacy cloud deployment or data cutover.

## Validation

- `cargo check -p zuse-engine -p zuse-mcp`
- `cargo test -p zuse-engine --lib automations`
- `cargo test -p zuse-engine --test automations`
- `cargo check -p zuse-ui` (requires the native Linux development packages listed
  in `internal-docs/development.md`)

Tests cover cron validation/timezones/DST, run-once cursors, event filters,
deduplication, rate/concurrency decisions, atomic storage/restart/corruption,
revision and host checks, interrupted admission replay, held-work cancellation,
and a real engine-to-mock-harness run across restart.
Native compilation does not establish visual or physical desktop acceptance.
