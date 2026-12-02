//! Static plugin presentation assets, independent of plugin process/UI lifetime.
use crate::updates::localization::text as update_text;
use crate::{component_ui::resource_localized, model::Manifest, AppCore};
use sodeck_plugin_protocol::localization::Language;
use std::{collections::BTreeMap, fs};

pub const MAX_BYTES: u64 = 32 * 1024;
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
pub fn valid_path(path: &str) -> bool {
    path.len() <= 256
        && path.ends_with(".svg")
        && !path.contains(['\\', ':', '%', '?', '#'])
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}
pub fn validate(icons: &BTreeMap<String, String>) -> Result<(), String> {
    validate_localized(icons, Language::En)
}
pub(crate) fn validate_localized(
    icons: &BTreeMap<String, String>,
    language: Language,
) -> Result<(), String> {
    if icons.len() > 32
        || icons
            .iter()
            .any(|(name, path)| !valid_name(name) || !valid_path(path))
    {
        return Err(update_text(
            language,
            "icons.invalidDeclaration",
            &serde_json::json!({}),
            "Invalid plugin icon declarations",
        ));
    }
    Ok(())
}
pub fn url(manifest: &Manifest, name: &str) -> Option<String> {
    manifest
        .icons
        .contains_key(name)
        .then(|| format!("{}/icons/{}/{}", manifest.id, manifest.version, name))
}
impl AppCore {
    pub fn icon_resource(
        &self,
        plugin: &str,
        version: &str,
        name: &str,
    ) -> Result<(Vec<u8>, &'static str), String> {
        let p = self
            .snapshot()
            .plugins
            .into_iter()
            .find(|p| p.manifest.id == plugin)
            .ok_or_else(|| {
                update_text(
                    self.locale().language,
                    "icons.notInstalled",
                    &serde_json::json!({}),
                    "The plugin is not installed",
                )
            })?;
        let result = (|| {
            if p.manifest.version != version {
                return Err(update_text(
                    self.locale().language,
                    "icons.versionChanged",
                    &serde_json::json!({}),
                    "The icon resource version changed",
                ));
            }
            let relative = p.manifest.icons.get(name).ok_or_else(|| {
                update_text(
                    self.locale().language,
                    "icons.notDeclared",
                    &serde_json::json!({}),
                    "The icon is not declared",
                )
            })?;
            if !valid_name(name) || !valid_path(relative) {
                return Err(update_text(
                    self.locale().language,
                    "icons.invalidDeclaration",
                    &serde_json::json!({}),
                    "Invalid icon declaration",
                ));
            }
            let path = resource_localized(self.locale().language, &p.directory, relative)?;
            if fs::metadata(&path).map_err(|e| e.to_string())?.len() > MAX_BYTES {
                return Err(update_text(
                    self.locale().language,
                    "icons.tooLarge",
                    &serde_json::json!({}),
                    "The icon exceeds 32 KiB",
                ));
            }
            Ok((fs::read(path).map_err(|e| e.to_string())?, "image/svg+xml"))
        })();
        if let Err(error) = &result {
            self.log(
                None,
                "warn",
                &format!("插件 {plugin} 图标 {name} 无法读取：{error}"),
                None,
            );
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icon_validation_and_lookup_localize_without_changing_declarations() {
        let icons = BTreeMap::from([("terminal".into(), "../用户.svg".into())]);
        let before = icons.clone();
        assert_eq!(
            validate_localized(&icons, Language::En).unwrap_err(),
            "Invalid plugin icon names, package SVG paths or icon count"
        );
        assert_eq!(
            validate_localized(&icons, Language::ZhCn).unwrap_err(),
            "插件图标名称、包内 SVG 路径或数量无效"
        );
        assert_eq!(icons, before);
        let root = tempfile::tempdir().unwrap();
        let core = AppCore::open(root.path().to_owned(), "0.2.0".into()).unwrap();
        core.set_language("en").unwrap();
        assert_eq!(
            core.icon_resource("user.plugin", "1.0.0", "terminal")
                .unwrap_err(),
            "The plugin is not installed."
        );
        core.set_language("zh-CN").unwrap();
        assert_eq!(
            core.icon_resource("user.plugin", "1.0.0", "terminal")
                .unwrap_err(),
            "插件未安装"
        );
    }
}
