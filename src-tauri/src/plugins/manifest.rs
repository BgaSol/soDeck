use super::localization::text;
use crate::localization::Language;
use crate::{
    model::{Manifest, PluginRecord},
    API_VERSION, TARGET,
};
use semver::Version;
use std::{
    fs,
    path::{Component, Path},
};

pub(crate) fn read_manifest_localized(
    directory: &Path,
    language: Language,
) -> Result<PluginRecord, String> {
    let t =
        |key: &str, args: serde_json::Value, fallback: &str| text(language, key, &args, fallback);
    let directory = directory.canonicalize().map_err(|error| {
        t(
            "manifest.directory",
            serde_json::json!({"error":error.to_string()}),
            "无法打开插件目录：{error}",
        )
    })?;
    let path = directory.join("plugin.json");
    let metadata = fs::metadata(&path).map_err(|error| {
        t(
            "manifest.missing",
            serde_json::json!({"error":error.to_string()}),
            "找不到 plugin.json：{error}",
        )
    })?;
    if metadata.len() > 64 * 1024 {
        return Err(t(
            "manifest.size",
            serde_json::json!({}),
            "插件清单超过 64 KiB",
        ));
    }
    let manifest: Manifest = serde_json::from_slice(
        &fs::read(&path).map_err(|error| error.to_string())?,
    )
    .map_err(|error| {
        t(
            "manifest.format",
            serde_json::json!({"error":error.to_string()}),
            "插件清单格式错误：{error}",
        )
    })?;
    if manifest.id == crate::updates::CORE_ID {
        return Err(t(
            "manifest.reserved",
            serde_json::json!({}),
            "插件 ID 不能使用核心保留名称 sodeck.core",
        ));
    }
    if manifest.id.is_empty()
        || manifest.id.len() > 128
        || !manifest.id.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !manifest
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(t(
            "manifest.id",
            serde_json::json!({}),
            "插件 ID 只能包含字母、数字、点、下划线或短横线，并以字母或数字开头",
        ));
    }
    if manifest.name.trim().is_empty() || manifest.name.len() > 256 {
        return Err(t(
            "manifest.name",
            serde_json::json!({}),
            "插件名称不能为空或过长",
        ));
    }
    Version::parse(&manifest.version).map_err(|_| {
        t(
            "manifest.version",
            serde_json::json!({}),
            "插件版本应为有效的 SemVer（major.minor.patch）",
        )
    })?;
    if !manifest.icon.is_empty() && !crate::plugin_icons::valid_name(&manifest.icon) {
        return Err(t(
            "manifest.icon",
            serde_json::json!({}),
            "插件图标名称无效",
        ));
    }
    crate::plugin_icons::validate_localized(&manifest.icons, language)?;
    if !sodeck_plugin_protocol::supports(&manifest.api_version) {
        return Err(t(
            "manifest.api",
            serde_json::json!({"required":manifest.api_version,"current":API_VERSION}),
            "插件要求核心 API {required}，当前为 {current}",
        ));
    }
    if manifest.target != TARGET {
        return Err(t(
            "manifest.target",
            serde_json::json!({"required":manifest.target,"current":TARGET}),
            "插件适用 {required}，当前平台为 {current}",
        ));
    }
    let relative = Path::new(&manifest.entry);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|p| !matches!(p, Component::Normal(_)))
    {
        return Err(t(
            "manifest.relative",
            serde_json::json!({}),
            "插件入口必须是插件目录内的相对路径",
        ));
    }
    let entry = directory.join(relative).canonicalize().map_err(|error| {
        t(
            "manifest.entryMissing",
            serde_json::json!({"error":error.to_string()}),
            "插件入口不存在：{error}",
        )
    })?;
    if !entry.starts_with(&directory) || !entry.is_file() {
        return Err(t(
            "manifest.entryFile",
            serde_json::json!({}),
            "插件入口必须是插件目录内的文件",
        ));
    }
    if let Some(ui) = &manifest.ui {
        ui.validate_localized(language, &directory)?;
        for action in &ui.actions {
            let s = &action.command;
            if {
                !crate::commands::valid_name(s)
                    || !manifest
                        .commands
                        .as_ref()
                        .is_some_and(|c| c.handlers.contains(s))
            } {
                return Err(t(
                    "manifest.action",
                    serde_json::json!({}),
                    "UI 行为必须引用本插件声明的命令",
                ));
            }
        }
        for view in &ui.views {
            // Singleton recovery and resource-key opens keep their existing creation contracts.
            if view.create_action_id.is_some()
                && (view.container != "editor" || view.instance_policy != "multiple")
            {
                return Err(t(
                    "manifest.createType",
                    serde_json::json!({}),
                    "createActionId 仅用于 editor + multiple 的新建入口",
                ));
            }
            if view
                .create_action_id
                .as_ref()
                .is_some_and(|id| !ui.actions.iter().any(|a| &a.id == id))
            {
                return Err(t(
                    "manifest.createAction",
                    serde_json::json!({}),
                    "createActionId 必须引用本插件的命令行为",
                ));
            }
        }
    }
    if let Some(commands) = &manifest.commands {
        commands.validate().map_err(|_| {
            t(
                "manifest.commands",
                serde_json::json!({}),
                "命令 API、名称或数量无效",
            )
        })?;
    }
    Ok(PluginRecord {
        directory,
        manifest,
        enabled: false,
        pending_update: None,
        previous: None,
        update_error: None,
    })
}
