use super::{command_path, Status};
use crate::login_startup::{message, Language};
use std::path::Path;
#[path = "macos/legacy.rs"]
mod legacy;
#[path = "macos/native.rs"]
mod native;
use native::State;

fn status(enabled: bool, state: &str, reason: impl Into<String>) -> Status {
    let reason = reason.into();
    Status {
        enabled,
        state: state.into(),
        reason: (!reason.is_empty()).then(|| reason.into()),
    }
}

fn combined(language: Language, current: State, old_enabled: Option<bool>) -> Status {
    match (current, old_enabled) {
        (State::Enabled, Some(_)) => status(true, "stale", message(language,"login.the.main.application.login.item.is.enabled.but.the.old.entry.still.needs.cleanup.update.t",serde_json::json!({}),"主应用登录项已开启，旧登记尚待清理，请更新登录项。")),
        (State::Enabled, None) => status(true, "enabled", ""),
        (_, Some(true)) => status(true, "stale", message(language,"login.the.old.login.item.is.still.enabled.update.it.so.the.system.uses.the.sodeck.name.and.icon",serde_json::json!({}),"旧版登录项仍开启。请更新登录项，使系统使用 SoDeck 应用名称和图标；如需系统允许，请在登录项中确认。")),
        (State::RequiresApproval, _) | (_, Some(false)) => status(false, "blocked", message(language,"login.the.system.restricted.the.login.item.or.the.old.entry.was.disabled.allow.sodeck.in.system",serde_json::json!({}),"登录项已被系统限制或旧项已关闭。请在系统设置 → 通用 → 登录项与扩展中允许 SoDeck；应用不会自动重新开启。")),
        (State::NotRegistered, None) => Status::disabled(),
        (State::NotFound, None) => status(false, "unknown", message(language,"login.the.system.did.not.find.the.sodeck.login.item.check.the.application.location.and.read.the",serde_json::json!({}),"系统未找到 SoDeck 主应用登录项，请确认应用安装位置并重新读取。")),
    }
}

fn old_enabled(language: Language, entry: &legacy::Entry) -> Result<bool, String> {
    if !entry.enabled {
        return Ok(false);
    }
    if native::available() {
        match native::legacy_status(language, &entry.path)? {
            State::Enabled => Ok(true),
            State::RequiresApproval => Ok(false),
            _ => Err(message(language,"login.the.system.could.not.confirm.approval.for.the.old.login.item.its.original.file.is.preserv",serde_json::json!({}),"系统无法确认旧登录项授权状态，原文件已保留；请检查系统登录项。").into()),
        }
    } else {
        Ok(true)
    }
}

pub fn read(language: Language) -> Result<Status, String> {
    let bundle = native::bundle(language, &command_path(language)?, false)?;
    let old = legacy::inspect(language, &bundle.executable)?;
    let old = old
        .as_ref()
        .map(|entry| old_enabled(language, entry))
        .transpose()?;
    if native::available() {
        Ok(combined(language, native::status(language)?, old))
    } else {
        Ok(match old {
            Some(true) => status(true, "enabled", ""),
            Some(false) => status(
                false,
                "blocked",
                message(
                    language,
                    "login.the.login.item.is.disabled",
                    serde_json::json!({}),
                    "登录项已被关闭。",
                ),
            ),
            None => Status::disabled(),
        })
    }
}

pub fn set(language: Language, enabled: bool) -> Result<(), String> {
    let bundle = native::bundle(language, &command_path(language)?, enabled)?;
    // Validate ownership before any registration or removal, including disabling.
    let old = legacy::inspect(language, &bundle.executable)?;
    if !native::available() {
        return if enabled {
            native::register_bundle(language, &bundle)?;
            legacy::write(language, &bundle.executable)
        } else if let Some(entry) = old {
            legacy::remove(language, &entry)
        } else {
            Ok(())
        };
    }
    let before = native::status(language)?;
    if !enabled {
        if before != State::NotRegistered {
            native::set(language, false)?;
        }
        if let Some(entry) = old {
            legacy::remove(language, &entry)?;
        }
        return Ok(());
    }
    native::register_bundle(language, &bundle)?;
    if before != State::Enabled {
        native::set(language, true)?;
    }
    if native::status(language)? != State::Enabled {
        return Err(
            message(language,"login.the.system.has.not.approved.the.main.application.login.item.the.old.entry.is.preserved.ap",serde_json::json!({}),"主应用登录项尚未获得系统允许，旧项已保留；请在系统登录项中确认后重试。").into(),
        );
    }
    if let Some(entry) = old {
        // Never bootout: the legacy job may own this application's current process.
        finish_migration(
            language,
            before != State::Enabled,
            || legacy::remove(language, &entry),
            || native::set(language, false),
        )?;
    }
    Ok(())
}

fn finish_migration(
    language: Language,
    created: bool,
    remove: impl FnOnce() -> Result<(), String>,
    undo: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if let Err(error) = remove() {
        return Err(match if created { undo() } else { Ok(()) } {
            Ok(()) => error,
            Err(rollback) => message(language,"login.reverting.the.new.entry.also.failed.check.login.items.two.entries.may.currently.exist",serde_json::json!({"error":error.to_string(),"rollback":rollback.to_string()}),"{error}；新登记回退也未完成：{rollback}。请检查系统登录项，当前可能存在两份登记。"),
        });
    }
    Ok(())
}

pub fn installed(language: Language, executable: &Path) -> Result<(), String> {
    native::bundle(language, executable, true).map(|_| ())
}

pub(super) fn verify(directory: &Path) -> Result<(), String> {
    let language = Language::ZhCn;
    native::bundle(language, &command_path(language)?, false)?;
    if native::available() {
        let _ = native::status(language)?;
    }
    legacy::verify(directory)?;
    if std::env::var("SODECK_TEST_MACOS_LOGIN").as_deref() == Ok("1") {
        verify_registration(directory)?;
    }
    Ok(())
}

fn verify_registration(directory: &Path) -> Result<(), String> {
    let language = Language::ZhCn;
    let bundle = native::bundle(language, &command_path(language)?, true)?;
    let home = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("无法确定测试用户")?);
    let old = legacy::path(language)?;
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || !bundle.path.starts_with(home.join("Applications"))
    {
        return Err(format!(
            "真实登录项验收仅允许在干净 CI 用户的 Applications 安装中运行：bundle={} home={}",
            bundle.path.display(),
            home.display()
        ));
    }
    let service = super::Service::new(false);
    let result = (|| {
        match native::status(language)? {
            State::Enabled => native::set(language, false)?,
            State::NotRegistered | State::NotFound => {}
            State::RequiresApproval => return Err("CI 用户已有待允许的 SoDeck 主应用登录项".into()),
        }
        if let Some(entry) = legacy::inspect(language, &bundle.executable)? {
            legacy::remove(language, &entry)?;
        }
        let clean_read = service.refresh(language);
        if !matches!(clean_read.state.as_str(), "disabled" | "unknown") {
            return Err(format!("无旧项时设置状态读取异常：{clean_read:?}"));
        }
        // Reproduce the exact 2.5.0 disk registration, without bootstrapping the running app.
        legacy::write(language, &bundle.executable)?;
        let original = std::fs::read(&old).map_err(|e| e.to_string())?;
        let before_read = native::status(language)?;
        let legacy_read = service.refresh(language);
        if !matches!(legacy_read.state.as_str(), "stale" | "blocked" | "unknown")
            || (legacy_read.state == "unknown"
                && legacy_read.reason.as_deref()
                    != Some(message(language,"login.the.system.could.not.confirm.approval.for.the.old.login.item.its.original.file.is.preserv",serde_json::json!({}),"系统无法确认旧登录项授权状态，原文件已保留；请检查系统登录项。").as_str()))
        {
            return Err(format!("迁移前设置状态读取异常：{legacy_read:?}"));
        }
        if std::fs::read(&old).map_err(|e| e.to_string())? != original
            || native::status(language)? != before_read
        {
            return Err("读取设置不应修改旧文件或主应用登录项".into());
        }
        let enabled_read = service.set(language, true)?;
        if old.exists() || enabled_read.state != "enabled" {
            return Err("旧登录项未完成迁移".into());
        }
        service.set(language, true)?;
        std::fs::write(directory.join("macos-login-enabled.json"), serde_json::json!({"pid":std::process::id(),"bundle":bundle.path,"state":"enabled","migration":true}).to_string()).map_err(|e|e.to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !directory.join("macos-login-inspected.json").exists() {
            if std::time::Instant::now() >= deadline {
                return Err("登录项系统证据采集未完成".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        service.set(language, false)?;
        let disabled_read = service.set(language, false)?;
        if disabled_read.state != "disabled" {
            return Err("取消主应用登录项未生效".into());
        }
        std::fs::write(directory.join("macos-login-service.json"), serde_json::json!({"enabled":true,"migrated":true,"disabled":true,"processContinued":true,"bundle":bundle.path,"cleanRead":clean_read,"legacyRead":legacy_read,"enabledRead":enabled_read,"disabledRead":disabled_read,"readPreservedRegistration":true}).to_string()).map_err(|e|e.to_string())?;
        Ok(())
    })();
    let cleanup = if native::status(language)? != State::NotRegistered {
        native::set(language, false)
    } else {
        Ok(())
    };
    if let Some(entry) = legacy::inspect(language, &bundle.executable)? {
        legacy::remove(language, &entry)?;
    }
    result.and(cleanup)
}

pub fn launched_at_login() -> bool {
    native::launched_at_login()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_cleanup_only_rolls_back_a_new_registration_and_reports_both_failures() {
        let language = Language::ZhCn;
        use std::cell::Cell;
        let called = Cell::new(false);
        let result = finish_migration(
            language,
            true,
            || Err("旧文件只读".into()),
            || {
                called.set(true);
                Ok(())
            },
        );
        assert!(called.get());
        assert_eq!(result.unwrap_err(), "旧文件只读");
        assert!(finish_migration(
            language,
            false,
            || Err("旧文件只读".into()),
            || panic!("Must retain pre-existing native registration")
        )
        .is_err());
        let error = finish_migration(
            language,
            true,
            || Err("旧文件只读".into()),
            || Err("系统拒绝撤销".into()),
        )
        .unwrap_err();
        assert!(
            error.contains("旧文件只读")
                && error.contains("系统拒绝撤销")
                && error.contains("两份登记")
        );
        assert!(finish_migration(
            language,
            true,
            || Ok(()),
            || panic!("Successful migration must retain new registration")
        )
        .is_ok());
    }
    #[test]
    fn old_and_new_registration_facts_are_not_conflated() {
        let language = Language::ZhCn;
        for (current, old, enabled, state) in [
            (State::NotRegistered, None, false, "disabled"),
            (State::Enabled, None, true, "enabled"),
            (State::RequiresApproval, None, false, "blocked"),
            (State::NotFound, None, false, "unknown"),
            (State::RequiresApproval, Some(true), true, "stale"),
            (State::NotRegistered, Some(false), false, "blocked"),
            (State::Enabled, Some(false), true, "stale"),
            (State::Enabled, Some(true), true, "stale"),
        ] {
            let result = combined(language, current, old);
            assert_eq!((result.enabled, result.state.as_str()), (enabled, state));
        }
    }
}
