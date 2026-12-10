//! Exact host tab targets. Navigation reuses the workbench's ownership and admission lock.
use crate::{workbench::State, workspaces::Context, AppCore};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostTarget {
    pub context: Context,
    pub host_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub context: Context,
    pub host_id: String,
    pub group_id: String,
}

pub(crate) fn validate(
    state: &State,
    window: &str,
    target: &Target,
    view: Option<&str>,
) -> Result<(), String> {
    validate_host(state, window, &target.context, &target.host_id)?;
    let workspace = &target.context.workspace_id;
    let host = state
        .ui
        .workspaces
        .get(workspace)
        .ok_or("工作台已关闭")?
        .host(window)?;
    let group = host.groups.get(&target.group_id).ok_or("原标签组已关闭")?;
    if view.is_some_and(|id| !group.view_ids.iter().any(|v| v == id)) {
        return Err("页面已移出原标签组".into());
    }
    state
        .ui
        .layout_admission(workspace, window, Some(&target.group_id), view, None)
}

pub(crate) fn validate_host(
    state: &State,
    window: &str,
    context: &Context,
    host_id: &str,
) -> Result<(), String> {
    state.workspaces.validate_owned(window, context)?;
    let workspace = &context.workspace_id;
    if state
        .ui
        .workspaces
        .get(workspace)
        .ok_or("工作台已关闭")?
        .host(window)?
        .id
        != host_id
    {
        return Err("原工作台已移动或替换".into());
    }
    if state.ui.lifecycle.host_closing(workspace, window)
        || state
            .workspaces
            .pending_moves()
            .iter()
            .any(|m| m.workspace_id == *workspace)
    {
        return Err("工作台正在关闭或交接".into());
    }
    Ok(())
}

impl AppCore {
    pub fn select_workspace_tab(&self, window: &str, context: &Context) -> Result<(), String> {
        let mut state = self.workbench_state();
        state.workspaces.validate_owned(window, context)?;
        if self.is_closing()
            || state
                .ui
                .lifecycle
                .host_closing(&context.workspace_id, window)
            || state
                .workspaces
                .pending_moves()
                .iter()
                .any(|m| m.workspace_id == context.workspace_id)
        {
            return Err("工作台正在关闭或交接".into());
        }
        state
            .workspaces
            .activate(window, Some(&context.workspace_id))?;
        drop(state);
        self.workspace_changed();
        Ok(())
    }
}
