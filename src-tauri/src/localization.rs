use crate::AppCore;
use serde_json::Value;
use std::collections::HashMap;

pub fn project_settings(
    page: &Value,
    catalogs: &Value,
    language: Language,
    page_id: &str,
) -> Value {
    let mut page = page.clone();
    let prefix = format!("settings.{page_id}");
    project_text(
        &mut page,
        "title",
        catalogs,
        language,
        &format!("{prefix}.title"),
    );
    if let Some(groups) = page["groups"].as_array_mut() {
        for group in groups {
            let id = group["id"].as_str().unwrap_or_default().to_owned();
            project_text(
                group,
                "title",
                catalogs,
                language,
                &format!("{prefix}.groups.{id}.title"),
            );
            if let Some(fields) = group["fields"].as_array_mut() {
                for field in fields {
                    let key = field["key"].as_str().unwrap_or_default().to_owned();
                    let base = format!("{prefix}.fields.{key}");
                    for name in ["title", "description", "unit"] {
                        project_text(field, name, catalogs, language, &format!("{base}.{name}"));
                    }
                    if let Some(options) = field["options"].as_array_mut() {
                        for (i, choice) in options.iter_mut().enumerate() {
                            project_text(
                                choice,
                                "title",
                                catalogs,
                                language,
                                &format!("{base}.options.{i}.title"),
                            );
                        }
                    }
                    if let Some(presets) = field["presets"].as_array_mut() {
                        for choice in presets {
                            let id = choice["id"].as_str().unwrap_or_default().to_owned();
                            project_text(
                                choice,
                                "title",
                                catalogs,
                                language,
                                &format!("{base}.presets.{id}.title"),
                            );
                        }
                    }
                }
            }
        }
    }
    page
}
fn project_text(value: &mut Value, name: &str, catalogs: &Value, language: Language, key: &str) {
    if let Some(source) = value[name].as_str() {
        value[name] = Value::String(sodeck_plugin_protocol::localization::translate(
            catalogs,
            language,
            key,
            &serde_json::json!({}),
            source,
        ));
    }
}
pub fn project_workbench(value: &mut Value, catalogs: &HashMap<String, Value>, language: Language) {
    for (kind, prefix) in [("definitions", "views"), ("actions", "actions")] {
        if let Some(items) = value[kind].as_object_mut() {
            for item in items.values_mut() {
                let plugin = item["pluginId"].as_str().unwrap_or_default();
                let Some(catalog) = catalogs.get(plugin) else {
                    continue;
                };
                let key = format!("{prefix}.{}.title", item["id"].as_str().unwrap_or_default());
                project_text(item, "title", catalog, language, &key);
                project_text(item, "pluginName", catalog, language, "plugin.name");
            }
        }
    }
    if let Some(workspaces) = value["workspaces"].as_object_mut() {
        for workspace in workspaces.values_mut() {
            for kind in ["views", "otherViews"] {
                if let Some(views) = workspace[kind].as_array_mut() {
                    for view in views {
                        let plugin = view["pluginId"].as_str().unwrap_or_default();
                        let Some(catalog) = catalogs.get(plugin) else {
                            continue;
                        };
                        if let Some(key) = view["titleMessage"]["key"].as_str() {
                            let translated = sodeck_plugin_protocol::localization::translate(
                                catalog,
                                language,
                                key,
                                &view["titleMessage"]["args"],
                                view["title"].as_str().unwrap_or_default(),
                            );
                            view["title"] = Value::String(translated);
                        }
                    }
                }
            }
        }
    }
}
pub use sodeck_plugin_protocol::localization::{Language, LocaleState, Preference, SystemFallback};

pub fn resolve(preference: &str, system: Result<Vec<String>, String>) -> LocaleState {
    let preference = Preference::parse(preference).unwrap_or_default();
    let (language, system_fallback) = match preference {
        Preference::ZhCn => (Language::ZhCn, None),
        Preference::En => (Language::En, None),
        Preference::System => match system {
            Err(_) => (Language::En, Some(SystemFallback::Unavailable)),
            Ok(names) => names
                .iter()
                .find_map(|name| {
                    let family = name.split(['-', '_', '.', '@']).next().unwrap_or_default();
                    if family.eq_ignore_ascii_case("zh") {
                        Some((Language::ZhCn, None))
                    } else if family.eq_ignore_ascii_case("en") {
                        Some((Language::En, None))
                    } else {
                        None
                    }
                })
                .unwrap_or((Language::En, Some(SystemFallback::Unsupported))),
        },
    };
    LocaleState {
        preference,
        language,
        revision: "1".into(),
        system_fallback,
    }
}
pub fn detected(preference: &str) -> LocaleState {
    resolve(
        preference,
        if preference == "system" || Preference::parse(preference).is_none() {
            crate::platform::locale::preferred_languages()
        } else {
            Ok(Vec::new())
        },
    )
}

impl AppCore {
    pub fn locale(&self) -> LocaleState {
        self.locale.lock().unwrap().clone()
    }
    pub fn set_language(&self, language: &str) -> Result<LocaleState, String> {
        if Preference::parse(language).is_none() {
            return Err("Unsupported language preference".into());
        }
        let state = {
            let _commit = self.locale_commit.lock().unwrap();
            self.store.lock().unwrap().set_language(language)?;
            let next = detected(language);
            let mut locale = self.locale.lock().unwrap();
            Self::replace_locale(&mut locale, next);
            let state = locale.clone();
            drop(locale);
            self.update_language_owners(state.language);
            state
        };
        self.event("core-locale-changed", serde_json::json!(state));
        Ok(state)
    }
    pub fn refresh_system_language(&self) {
        let changed = {
            let _commit = self.locale_commit.lock().unwrap();
            if self.locale().preference != Preference::System {
                return;
            }
            let next = detected("system");
            let mut locale = self.locale.lock().unwrap();
            let changed = Self::replace_locale(&mut locale, next).then(|| locale.clone());
            drop(locale);
            if let Some(state) = &changed {
                self.update_language_owners(state.language);
            }
            changed
        };
        if let Some(state) = changed {
            self.event("core-locale-changed", serde_json::json!(state));
        }
    }
    fn replace_locale(current: &mut LocaleState, mut next: LocaleState) -> bool {
        if current.preference == next.preference
            && current.language == next.language
            && current.system_fallback == next.system_fallback
        {
            return false;
        }
        next.revision = (current.revision_number().unwrap_or(0) + 1).to_string();
        *current = next;
        true
    }
    pub fn text(&self, key: &str, args: &Value, fallback: &str) -> String {
        text(self.locale().language, key, args, fallback)
    }
    fn update_language_owners(&self, language: Language) {
        self.store.lock().unwrap().set_ui_language(language);
        self.settings.lock().unwrap().set_ui_language(language);
        let mut workbench = self.workbench.lock().unwrap();
        workbench.workspaces.set_ui_language(language);
        workbench.ui.set_ui_language(language);
    }
}

pub fn text(language: Language, key: &str, args: &Value, fallback: &str) -> String {
    static CATALOGS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let catalogs = CATALOGS.get_or_init(||serde_json::json!({"zh-CN":serde_json::from_str::<Value>(include_str!("../../src/locales/zh-CN.json")).expect("Chinese catalog"),"en":serde_json::from_str::<Value>(include_str!("../../src/locales/en.json")).expect("English catalog")}));
    sodeck_plugin_protocol::localization::translate(catalogs, language, key, args, fallback)
}

/// A live storage status keeps its source identity; rendered logs and messages stay strings.
#[derive(Clone, Debug)]
pub(crate) struct SourceText {
    key: &'static str,
    args: Value,
    fallback: &'static str,
}
impl SourceText {
    pub(crate) fn new(key: &'static str, args: Value, fallback: &'static str) -> Self {
        Self {
            key,
            args,
            fallback,
        }
    }
    pub(crate) fn render(&self, language: Language) -> String {
        text(language, self.key, &self.args, self.fallback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_resolution_uses_order_and_handles_unknown_values() {
        for preference in ["system", "future-value"] {
            assert_eq!(
                resolve(
                    preference,
                    Ok(vec![
                        "fr-FR".into(),
                        "ZH_hant_TW.UTF-8".into(),
                        "en-US".into()
                    ])
                )
                .language,
                Language::ZhCn
            );
            assert_eq!(
                resolve(preference, Ok(vec!["C".into()])).system_fallback,
                Some(SystemFallback::Unsupported)
            );
            assert_eq!(
                resolve(preference, Err("unavailable".into())).system_fallback,
                Some(SystemFallback::Unavailable)
            );
        }
        assert_eq!(
            resolve("zh-CN", Err("unavailable".into())).language,
            Language::ZhCn
        );
    }
    #[test]
    fn missing_and_unknown_preferences_use_system_without_discarding_other_fields() {
        for raw in [
            serde_json::json!({"theme":"dark"}),
            serde_json::json!({"theme":"dark","language":"future"}),
            serde_json::json!({"theme":"dark","language":42}),
        ] {
            let preferences: crate::model::Preferences = serde_json::from_value(raw).unwrap();
            assert_eq!(preferences.theme, "dark");
            assert_eq!(
                resolve(&preferences.language, Ok(vec!["en-US".into()])).preference,
                Preference::System
            );
        }
    }
    #[test]
    fn persistence_failure_and_invalid_input_never_change_the_effective_state() {
        let root = tempfile::tempdir().unwrap();
        let core = AppCore::open(root.path().to_owned(), "test".into()).unwrap();
        let before = core.locale();
        assert!(core.set_language("fr").is_err());
        std::fs::create_dir(root.path().join("preferences.json")).unwrap();
        assert!(core.set_language("zh-CN").is_err());
        assert_eq!(core.locale(), before);
        assert_eq!(core.snapshot().preferences.language, "system");
    }
    #[test]
    fn explicit_choices_persist_and_app_instances_are_independent() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let first = AppCore::open(a.path().to_owned(), "test".into()).unwrap();
        let second = AppCore::open(b.path().to_owned(), "test".into()).unwrap();
        first.set_language("zh-CN").unwrap();
        second.set_language("en").unwrap();
        first.refresh_system_language();
        assert_eq!(first.locale().language, Language::ZhCn);
        assert_eq!(second.locale().language, Language::En);
        let value: Value =
            serde_json::from_slice(&std::fs::read(a.path().join("preferences.json")).unwrap())
                .unwrap();
        assert_eq!(value["language"], "zh-CN");
    }
    #[test]
    fn translated_settings_do_not_change_the_source_token_or_field_values() {
        let page = serde_json::json!({"title":"终端","groups":[{"id":"text","title":"文字","fields":[{"key":"size","title":"字号","default":14,"options":[{"value":14,"title":"小"}]}]}]});
        let catalogs = serde_json::json!({"en":{"settings.appearance.title":"Terminal","settings.appearance.fields.size.title":"Size"}});
        let before = page.to_string();
        let projected = project_settings(&page, &catalogs, Language::En, "appearance");
        assert_eq!(projected["title"], "Terminal");
        assert_eq!(projected["groups"][0]["fields"][0]["default"], 14);
        assert_eq!(page.to_string(), before);
    }
    #[test]
    fn existing_storage_and_workspace_owners_follow_language_without_recreating_state() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("plugins.json"), b"invalid plugins fixture").unwrap();
        std::fs::write(
            root.path().join("component-settings.json"),
            b"invalid settings fixture",
        )
        .unwrap();
        std::fs::write(root.path().join("ui-layout.json"), b"invalid ui layout").unwrap();
        let core = AppCore::open(root.path().to_owned(), "test".into()).unwrap();
        core.set_language("en").unwrap();
        let before = core.workspace_projection("main").unwrap();
        assert_eq!(
            core.workspace_projection("missing").err().unwrap(),
            "The window is closed"
        );
        assert_eq!(
            core.store.lock().unwrap().set_theme("unknown").unwrap_err(),
            "Unknown theme setting"
        );
        assert_eq!(
            core.ui_state().save_widths(1, 280).unwrap_err(),
            "The original component layout file is invalid and was not overwritten"
        );
        assert!(core.ui_snapshot("main").unwrap()["error"]
            .as_str()
            .unwrap()
            .starts_with("Component layout could not be read."));
        assert!(core
            .snapshot()
            .storage_errors
            .iter()
            .any(|error| error.starts_with("The configuration could not be read.")));
        assert!(core
            .snapshot()
            .storage_errors
            .iter()
            .any(|error| error.starts_with("Component settings could not be read.")));
        core.set_language("zh-CN").unwrap();
        assert_eq!(
            core.workspace_projection("missing").err().unwrap(),
            "窗口已关闭"
        );
        assert_eq!(
            core.store.lock().unwrap().set_theme("unknown").unwrap_err(),
            "未知的主题设置"
        );
        assert_eq!(
            core.ui_state().save_widths(1, 280).unwrap_err(),
            "组件布局原文件异常，未覆盖"
        );
        assert!(core.ui_snapshot("main").unwrap()["error"]
            .as_str()
            .unwrap()
            .starts_with("组件布局无法读取"));
        assert!(core
            .snapshot()
            .storage_errors
            .iter()
            .any(|error| error.starts_with("组件设置无法读取")));
        assert_eq!(
            core.workspace_projection("main").unwrap().revision,
            before.revision
        );
        assert_eq!(
            std::fs::read(root.path().join("plugins.json")).unwrap(),
            b"invalid plugins fixture"
        );
        assert_eq!(
            std::fs::read(root.path().join("component-settings.json")).unwrap(),
            b"invalid settings fixture"
        );
    }
}
