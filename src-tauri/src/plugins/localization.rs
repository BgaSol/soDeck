use crate::AppCore;
use serde_json::Value;
use sodeck_plugin_protocol::{localization::Language, ApiError};
use std::sync::{OnceLock, Weak};

#[derive(Clone)]
pub(super) struct Localizer(pub Weak<AppCore>);
impl Localizer {
    pub(super) fn language(&self) -> Language {
        self.0
            .upgrade()
            .map(|core| core.locale().language)
            .unwrap_or(Language::En)
    }
    pub(super) fn text(&self, key: &str, args: &Value, fallback: &str) -> String {
        text(self.language(), key, args, fallback)
    }
    pub(super) fn timeout(&self) -> ApiError {
        let mut error = ApiError::timeout();
        error.message = self.text(
            "request.timeout",
            &serde_json::json!({}),
            "Plugin request timed out; the result is unconfirmed",
        );
        error
    }
    pub(super) fn busy(&self) -> ApiError {
        let mut error = ApiError::busy();
        error.message = self.text(
            "request.queueFull",
            &serde_json::json!({}),
            "The plugin request queue is full",
        );
        error
    }
}
pub(crate) fn text(language: Language, key: &str, args: &Value, fallback: &str) -> String {
    static CATALOGS: OnceLock<Value> = OnceLock::new();
    let catalogs = CATALOGS.get_or_init(|| serde_json::json!({
        "zh-CN":serde_json::from_str::<Value>(include_str!("locales/zh-CN.json")).expect("Chinese plugin runtime catalog"),
        "en":serde_json::from_str::<Value>(include_str!("locales/en.json")).expect("English plugin runtime catalog"),
    }));
    sodeck_plugin_protocol::localization::translate(catalogs, language, key, args, fallback)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_feedback_reads_current_language_without_changing_recovery_facts() {
        let root = tempfile::tempdir().unwrap();
        let core = AppCore::open(root.path().to_owned(), "test".into()).unwrap();
        let localizer = Localizer(std::sync::Arc::downgrade(&core));
        core.set_language("en").unwrap();
        let timeout = localizer.timeout();
        assert_eq!(
            timeout.message,
            "The plugin request timed out; the result is unconfirmed."
        );
        let original = ApiError::timeout();
        assert_eq!(timeout.code, original.code);
        assert_eq!(timeout.data, original.data);
        let busy = localizer.busy();
        assert_eq!(busy.code, ApiError::busy().code);
        assert_eq!(busy.data, ApiError::busy().data);
        core.set_language("zh-CN").unwrap();
        assert_eq!(localizer.timeout().message, "组件请求超时，结果待确认");
        assert_eq!(
            timeout.message,
            "The plugin request timed out; the result is unconfirmed."
        );
        assert_eq!(
            localizer.text(
                "process.spawn",
                &serde_json::json!({"error":"原始 <>& {error}"}),
                ""
            ),
            "无法启动插件程序：原始 <>& {error}"
        );
    }
}
