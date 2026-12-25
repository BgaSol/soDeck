use crate::{
    commands::{self, Decision},
    rules::{Rule, Target},
    runtime::App,
    service::Service,
};
use serde_json::{json, Value};
use sodeck_plugin_client::{
    protocol::{
        localization::Language,
        network::{FailureCode, FailureStage},
    },
    Client,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Creation {
    pub context: Value,
    pub manager: String,
    pub command: String,
    pub targets: Vec<Target>,
    pub phase: &'static str,
    pub run: Option<String>,
    pub cancelled: bool,
}
impl Creation {
    pub fn summary(&self) -> Value {
        json!({"commandId":self.command,"phase":self.phase,"targets":self.targets.iter().map(Target::value).collect::<Vec<_>>(),"cancelled":self.cancelled})
    }
}
pub fn busy(language: Language) -> String {
    crate::localization::text(
        language,
        "selection.busy",
        &json!({}),
        "changeBusy：正在选择隧道地址，请等待原请求完成",
    )
}
pub fn parse_targets(value: &Value, language: Language) -> Result<Vec<Target>, String> {
    let invalid = || {
        crate::localization::text(
            language,
            "selection.invalid",
            &json!({}),
            "invalidParams：需要一个或两个不同地址族、相同端口的明确目标",
        )
    };
    let values = value
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 2)
        .ok_or_else(invalid)?;
    let targets = values
        .iter()
        .map(|v| Target::literal_localized(v, language).map_err(|_| invalid()))
        .collect::<Result<Vec<_>, _>>()?;
    if targets.len() == 2
        && (targets[0].port != targets[1].port
            || targets[0].host.contains(':') == targets[1].host.contains(':'))
    {
        return Err(invalid());
    }
    Ok(targets)
}
pub fn guard(
    a: &App,
    context: &Value,
    targets: &[Target],
    owner: Option<&str>,
    language: Language,
) -> Result<(), String> {
    if a.creation.as_ref().is_some_and(|s| {
        s.context["serverId"] == context["serverId"]
            && Some(s.command.as_str()) != owner
            && targets.iter().any(|t| s.targets.contains(t))
    }) {
        return Err(busy(language));
    }
    Ok(())
}
pub fn cancel(service: &Service, view: &str) {
    let mut a = service.state.lock().unwrap();
    if let Some(s) = a
        .creation
        .as_mut()
        .filter(|s| s.manager == view && s.phase != "committing")
    {
        s.cancelled = true;
        if let Some(id) = s.run.clone() {
            let _ = a.stop(&id);
        }
        a.changed_view(view);
    }
    drop(a);
    service.changed();
}
pub fn ensure(
    service: &Arc<Service>,
    client: &Client,
    context: &Value,
    targets: &[Target],
    name: &str,
    selected: &Value,
    command: &str,
) -> Result<Value, String> {
    let language = client.locale().language;
    let manager = {
        let _gate = service.changes.try_lock().map_err(|_| busy(language))?;
        let mut a = service.state.lock().unwrap();
        guard(&a, context, targets, None, language)?;
        let decision = commands::decide_targets(language, &a, context, targets, selected, true)?;
        if targets.len() == 1 || !matches!(decision, Decision::Create) {
            drop(a);
            drop(_gate);
            return service.ensure_targets(context, targets, name, selected, None, None, true);
        }
        if a.creation.is_some() {
            return Err(busy(language));
        }
        let manager = a
            .views
            .iter()
            .find(|(_, v)| v.kind == "manager" && v.context == *context)
            .map(|(id, _)| id.clone())
            .ok_or_else(|| {
                crate::localization::text(
                    language,
                    "manager.notReady",
                    &json!({}),
                    "managerNotReady：网络隧道后台尚未就绪",
                )
            })?;
        a.creation = Some(Creation {
            context: context.clone(),
            manager: manager.clone(),
            command: command.into(),
            targets: targets.to_vec(),
            phase: "checkingPrimary",
            run: None,
            cancelled: false,
        });
        a.changed_view(&manager);
        manager
    };
    service.changed();
    let result = (|| {
        let deadline = Instant::now() + Duration::from_secs(25);
        let mut chosen = targets[0].clone();
        for (index, target) in targets.iter().enumerate() {
            if Instant::now() >= deadline {
                return Err(crate::localization::text(
                    language,
                    "selection.timeout",
                    &json!({}),
                    "tunnelStateUnknown：地址检查超时，请查询原请求",
                ));
            }
            let id = format!("probe-{command}-{index}");
            let rule = Rule::parse_localized(
                &json!({"id":id,"serverId":context["serverId"],"revision":0,"name":"","type":"tcpForward","bind":{"host":"127.0.0.1","port":0},"target":target.value()}),
                language,
            )?;
            {
                let mut a = service.state.lock().unwrap();
                let s = a.creation.as_mut().unwrap();
                if s.cancelled {
                    return Err(crate::localization::text(
                        language,
                        "selection.cancelled",
                        &json!({}),
                        "cancelled：地址检查已取消",
                    ));
                }
                s.phase = if index == 0 {
                    "checkingPrimary"
                } else {
                    "checkingAlternative"
                };
                s.run = Some(id.clone());
                a.start_rule(&manager, rule.clone(), language, true)?;
                a.changed_view(&manager);
            }
            service.changed();
            let attempt = (|| {
                let (listener, snapshot) = loop {
                    let a = service.state.lock().unwrap();
                    let s = a.creation.as_ref().unwrap();
                    if s.cancelled
                        || client.is_closed()
                        || a.views.get(&manager).is_none_or(|v| v.context != *context)
                        || Instant::now() >= deadline
                    {
                        return Err(crate::failure::cancelled(language, FailureStage::Check));
                    }
                    let Some(r) = a.runs.get(&id) else {
                        return Err(crate::failure::cancelled(language, FailureStage::Check));
                    };
                    if r.query_error.is_none() && r.snapshot["state"] == "running" {
                        break (r.listener.clone(), r.snapshot.clone());
                    }
                    if r.snapshot["state"] == "failed" {
                        return Err(crate::failure::read(language, &r.snapshot));
                    }
                    let _ = service
                        .selection_changed
                        .wait_timeout(a, deadline.saturating_duration_since(Instant::now()))
                        .unwrap();
                    if client.is_closed() {
                        return Err(crate::failure::cancelled(language, FailureStage::Check));
                    }
                };
                crate::checks::check_until(
                    client,
                    &listener,
                    &snapshot,
                    &rule.value(),
                    &Value::Null,
                    deadline.min(Instant::now() + Duration::from_secs(11)),
                )
            })();
            {
                let mut a = service.state.lock().unwrap();
                a.creation.as_mut().unwrap().phase = "closingProbe";
                a.stop(&id)?;
                a.changed_view(&manager);
            }
            service.changed();
            // A result (including a timeout) never substitutes for actual resource release.
            loop {
                let mut a = service.state.lock().unwrap();
                if a.runs
                    .get(&id)
                    .is_none_or(|r| r.released && r.snapshot["cleanupComplete"] == true)
                {
                    a.runs.remove(&id);
                    a.creation.as_mut().unwrap().run = None;
                    break;
                }
                if client.is_closed() {
                    return Err(crate::localization::text(
                        language,
                        "selection.cancelled",
                        &json!({}),
                        "cancelled：地址检查已取消",
                    ));
                }
                drop(service.selection_changed.wait(a).unwrap());
            }
            match attempt {
                Ok(_) => {
                    chosen = target.clone();
                    break;
                }
                Err(failure)
                    if matches!(
                        failure.code,
                        FailureCode::ConnectionRefused | FailureCode::TargetConnectFailed
                    ) || failure.code == FailureCode::Timeout
                        && failure.stage == FailureStage::TargetConnect => {}
                Err(failure) => return Err(format!("tunnelStateUnknown：{}", failure.message)),
            }
        }
        {
            let mut a = service.state.lock().unwrap();
            let s = a.creation.as_mut().unwrap();
            if s.cancelled {
                return Err(crate::localization::text(
                    language,
                    "selection.cancelled",
                    &json!({}),
                    "cancelled：地址检查已取消",
                ));
            }
            s.phase = "committing";
            a.changed_view(&manager);
        }
        service.publish();
        service.ensure_targets(
            context,
            targets,
            name,
            selected,
            Some(chosen),
            Some(command),
            true,
        )
    })();
    {
        let mut a = service.state.lock().unwrap();
        a.creation = None;
        a.changed_view(&manager);
    }
    service.changed();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_bounded_literal_dual_stack_set_is_accepted() {
        let l = Language::ZhCn;
        assert!(parse_targets(
            &json!([{"host":"127.0.0.1","port":80},{"host":"::1","port":80}]),
            l
        )
        .is_ok());
        for value in [
            json!([]),
            json!([{"host":"localhost","port":80}]),
            json!([{"host":"0.0.0.0","port":80}]),
            json!([{"host":"127.0.0.1","port":80},{"host":"127.0.0.2","port":80}]),
            json!([{"host":"127.0.0.1","port":80},{"host":"::1","port":81}]),
        ] {
            assert!(parse_targets(&value, l).is_err());
        }
    }
}
