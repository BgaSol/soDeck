//! Shared ownership checks for native plugin resources.
use crate::{workspaces::Context, AppCore};
#[derive(Clone)]
pub(crate) struct Owner {
    pub plugin: String,
    pub instance: String,
    pub view: String,
    pub context: Context,
}
impl AppCore {
    pub(crate) fn resource_admission(
        &self,
        owner: &Owner,
    ) -> Result<crate::workbench::PartGuard<'_, crate::component_ui::Runtime>, String> {
        let ui = self.ui_state();
        let view = ui.resource_view(&owner.view)?;
        if self.is_closing()
            || ui.lifecycle.view_frozen(&owner.view)
            || view.ended_target.is_some()
            || view.context != owner.context
            || view.plugin_instance_id != owner.instance
        {
            return Err(self.text(
                "resources.targetChanged",
                &serde_json::json!({}),
                "资源目标正在关闭或上下文已改变",
            ));
        }
        Ok(ui)
    }
    pub(crate) fn resource_owner(
        &self,
        plugin: &str,
        instance: &str,
        view: &str,
    ) -> Result<Owner, String> {
        if self.is_closing() {
            return Err(self.text(
                "resources.appQuitting",
                &serde_json::json!({}),
                "应用正在退出",
            ));
        }
        let live = self
            .instances
            .lock()
            .unwrap()
            .get(plugin)
            .map(|i| i.view())
            .is_some_and(|p| {
                p.instance_id.as_deref() == Some(instance)
                    && p.status == crate::model::PluginStatus::Running
            });
        if !live {
            return Err(self.text(
                "resources.instanceStopped",
                &serde_json::json!({}),
                "插件实例已停止",
            ));
        }
        let ui = self.ui_state();
        let v = ui.resource_view(view)?;
        if v.plugin_id != plugin || v.plugin_instance_id != instance {
            return Err(self.text(
                "resources.viewNotOwned",
                &serde_json::json!({}),
                "资源视图不属于此插件实例",
            ));
        }
        if v.ended_target.is_some() {
            return Err(self.text(
                "connectionChange.ended",
                &serde_json::json!({}),
                "原连接已结束，请在当前连接中新建页面",
            ));
        }
        if ui.lifecycle.view_frozen(&v.id) {
            return Err(self.text(
                "resources.workspaceClosing",
                &serde_json::json!({}),
                "工作区正在关闭",
            ));
        }
        Ok(Owner {
            plugin: plugin.into(),
            instance: instance.into(),
            view: view.into(),
            context: v.context.clone(),
        })
    }
}
