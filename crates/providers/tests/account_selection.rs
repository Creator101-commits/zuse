use serde_json::json;
use zuse_protocol::RunRequest;
use zuse_providers::{ClaudeHarness, CodexHarness, Harness};

#[test]
fn selected_account_and_credential_changes_require_a_new_process() {
    let request = |account: &str, version: &str| -> RunRequest {
        serde_json::from_value(json!({
            "prompt":"hello", "cwd":"/tmp", "sandbox":"workspace-write",
            "modelOptions":{"zuseAgentAccount":account,"zuseAgentAccountVersion":version}
        }))
        .unwrap()
    };
    for harness in [
        Box::new(ClaudeHarness::new()) as Box<dyn Harness>,
        Box::new(CodexHarness::new()),
    ] {
        let original = request("aaaaaaaaaaaaaaaa", "one");
        let same = request("aaaaaaaaaaaaaaaa", "one");
        assert!(harness.same_runtime(&original, &same));
        for changed in [
            request("bbbbbbbbbbbbbbbb", "one"),
            request("aaaaaaaaaaaaaaaa", "two"),
            request("aaaaaaaaaaaaaaaa", "unavailable"),
        ] {
            assert!(!harness.same_runtime(&original, &changed));
            assert!(!harness.reconfigures_in_place(&original, &changed));
        }
    }
}
