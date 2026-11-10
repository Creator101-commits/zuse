use super::*;
use zuse_protocol::automation as a;
impl EngineRpc {
    pub(super) async fn automation_rpc(
        &self,
        method: &str,
        mut params: serde_json::Value,
    ) -> Result<RpcReply, RpcError> {
        // Device routing is handled by EngineRpc before this local handler.
        if let Some(p) = params.as_object_mut() {
            p.remove("targetDeviceId");
        }
        let service = self
            .automations
            .as_ref()
            .ok_or_else(|| RpcError::Failed("Automations are unavailable on this engine".into()))?;
        let fail = |s| RpcError::Failed(s);
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Id {
            id: String,
        }
        match method {
            a::LIST => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct P {
                    project_id: Option<String>,
                }
                let p: P = parse_params(params)?;
                RpcReply::value(&service.list(p.project_id.as_deref()))
            }
            a::GET => {
                let p: Id = parse_params(params)?;
                RpcReply::value(&service.get(&p.id).map_err(fail)?)
            }
            a::SAVE => {
                let p: a::AutomationSave = parse_params(params)?;
                RpcReply::value(&service.save(p).await.map_err(fail)?)
            }
            a::DELETE => {
                let p: Id = parse_params(params)?;
                service.delete(&p.id).await.map_err(fail)?;
                RpcReply::value(&serde_json::json!({"ok":true}))
            }
            a::RUN => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct P {
                    id: String,
                    request_id: String,
                }
                let p: P = parse_params(params)?;
                RpcReply::value(
                    &service
                        .dispatch(a::AutomationDispatch {
                            automation_id: p.id,
                            event_id: p.request_id,
                            source: "manual".into(),
                            prompt: String::new(),
                            context: Default::default(),
                        })
                        .await
                        .map_err(fail)?,
                )
            }
            a::DISPATCH => {
                let p: a::AutomationDispatch = parse_params(params)?;
                RpcReply::value(&service.dispatch(p).await.map_err(fail)?)
            }
            a::RUNS => {
                #[derive(Deserialize)]
                struct P {
                    id: String,
                    limit: Option<usize>,
                }
                let p: P = parse_params(params)?;
                RpcReply::value(&service.runs(&p.id, p.limit.unwrap_or(50)))
            }
            a::CANCEL => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct P {
                    run_id: String,
                }
                let p: P = parse_params(params)?;
                RpcReply::value(&service.cancel(&p.run_id).await.map_err(fail)?)
            }
            a::CAPABILITIES => RpcReply::value(
                &serde_json::json!({"environment":"host","schedules":true,"eventDispatch":true,"publicWebhookIngress":false,"cloudWake":false,"cloudMachines":false,"networkIsolation":false,"spendLimits":false,"mcpSelection":false,"systemIdentity":false,"emailNotifications":false,"slackNotifications":false}),
            ),
            a::TEMPLATES => RpcReply::value(&serde_json::json!([
                {"id":"daily-review","name":"Daily code review","description":"Review recent changes for bugs and missing tests.","action":"code_scan","prompt":"Review recent commits. Identify actionable bugs and missing tests, with file references. Do not modify files.","trigger":{"_tag":"schedule","cron":"0 9 * * MON-FRI","timezone":"UTC"}},
                {"id":"issue-triage","name":"Issue triage","description":"Investigate a new GitHub issue and suggest next steps.","action":"new_session","prompt":"Investigate the issue described in the trigger evidence. Locate the relevant code, summarize the cause and suggest a focused fix.","trigger":{"_tag":"github","events":["issues"],"repositories":[],"actions":["opened"]}},
                {"id":"manual-task","name":"Reusable task","description":"Run a saved prompt in a fresh project session.","action":"new_session","prompt":"Review this project and report the most useful next steps.","trigger":{"_tag":"manual"}}
            ])),
            _ => Err(RpcError::BadParams("Unknown automation method".into())),
        }
    }
}
