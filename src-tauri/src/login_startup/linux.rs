use super::{command_path, Status};
use glib::{KeyFile, KeyFileFlags};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const GROUP: &str = "Desktop Entry";

fn path() -> Result<PathBuf, String> {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or("无法确定当前用户的配置目录")?;
    Ok(root.join("autostart/com.bgasol.sodeck.desktop"))
}

fn command(executable: &Path) -> Result<String, String> {
    let value = executable
        .to_str()
        .filter(|s| !s.contains(['\n', '\r', '\0']))
        .ok_or("启动路径包含无法登记的字符")?;
    // Exec argument quoting precedes KeyFile's separate string-value escaping.
    let quoted = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`")
        .replace('%', "%%");
    Ok(format!("\"{quoted}\" --login-start"))
}

fn parse(text: &str, executable: &Path) -> Result<Status, String> {
    let file = KeyFile::new();
    file.load_from_data(text, KeyFileFlags::NONE)
        .map_err(|e| format!("Linux 登录项格式无效：{e}"))?;
    let value = |key| {
        file.string(GROUP, key)
            .map_err(|e| format!("Linux 登录项 {key} 无效：{e}"))
    };
    if value("Type")? != "Application" {
        return Err("Linux 登录项 Type 必须为 Application".into());
    }
    let exec = value("Exec")?;
    if exec.trim().is_empty() {
        return Err("Linux 登录项缺少启动命令".into());
    }
    let boolean = |key, default| -> Result<bool, String> {
        if !file.has_key(GROUP, key).map_err(|e| e.to_string())? {
            return Ok(default);
        }
        file.boolean(GROUP, key)
            .map_err(|e| format!("Linux 登录项 {key} 无效：{e}"))
    };
    let hidden = boolean("Hidden", false)?;
    let allowed = boolean("X-GNOME-Autostart-enabled", true)?;
    if hidden || !allowed {
        return Ok(Status {
            reason: Some("已被系统启动项标记为禁用".into()),
            ..Status::disabled()
        });
    }
    if exec != command(executable)? {
        return Ok(Status {
            enabled: true,
            state: "stale".into(),
            reason: Some("登记命令与当前程序不一致。更新登录项可登记当前位置。".into()),
        });
    }
    Ok(Status {
        enabled: true,
        state: "enabled".into(),
        reason: None,
    })
}

fn read_at(path: &Path, executable: &Path) -> Result<Status, String> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text, executable),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Status::disabled()),
        Err(e) => Err(format!("无法读取 Linux 登录启动项：{e}")),
    }
}

pub fn read() -> Result<Status, String> {
    read_at(&path()?, &command_path()?)
}

fn content(executable: &Path) -> Result<String, String> {
    let file = KeyFile::new();
    file.set_string(GROUP, "Type", "Application");
    file.set_string(GROUP, "Name", "SoDeck");
    file.set_string(GROUP, "Exec", &command(executable)?);
    file.set_boolean(GROUP, "X-GNOME-Autostart-enabled", true);
    Ok(file.to_data().into())
}

fn set_at(path: &Path, executable: Option<&Path>) -> Result<(), String> {
    let Some(executable) = executable else {
        return fs::remove_file(path)
            .or_else(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(e)
                }
            })
            .map_err(|e| format!("无法关闭 Linux 登录启动项：{e}"));
    };
    let text = content(executable)?;
    fs::create_dir_all(path.parent().ok_or("Linux 登录启动项路径无效")?)
        .map_err(|e| e.to_string())?;
    crate::storage::atomic_write(path, |file| {
        use io::Write;
        file.write_all(text.as_bytes())
    })
    .map_err(|e| format!("无法提交 Linux 登录启动项：{e}"))
}

pub fn set(enabled: bool) -> Result<(), String> {
    set_at(
        &path()?,
        if enabled { Some(command_path()?) } else { None }.as_deref(),
    )
}

pub fn installed(executable: &Path) -> Result<(), String> {
    if std::env::var_os("APPIMAGE").is_some()
        && executable.is_file()
        && !executable.starts_with(std::env::temp_dir())
    {
        return Ok(());
    }
    if executable == Path::new("/usr/bin/sodeck")
        || executable == Path::new("/usr/local/bin/sodeck")
    {
        return Ok(());
    }
    Err("请先安装 DEB/RPM，或把 AppImage 放在固定目录，再开启登录启动。".into())
}

pub(super) fn verify(directory: &Path) -> Result<(), String> {
    let temp = tempfile::tempdir_in(directory).map_err(|e| e.to_string())?;
    let path = temp.path().join("login-test.desktop");
    let executable = directory.join("中文 space $ `%/SoDeck.AppImage");
    set_at(&path, Some(&executable))?;
    if read_at(&path, &executable)?.state != "enabled" {
        return Err("登录登记读回不一致".into());
    }
    set_at(&path, None)?;
    if read_at(&path, &executable)?.state != "disabled" {
        return Err("登录登记未移除".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXE: &str = "/usr/bin/sodeck";
    fn state(text: &str) -> String {
        parse(text, Path::new(EXE)).unwrap().state
    }
    #[test]
    fn keyfile_groups_whitespace_and_disabled_flags_are_respected() {
        let base = content(Path::new(EXE)).unwrap();
        assert_eq!(
            state(&base.replace('=', " = ").replace('\n', "\r\n")),
            "enabled"
        );
        for extra in ["Hidden = true\n", "X-GNOME-Autostart-enabled = false\n"] {
            assert_eq!(state(&format!("{base}{extra}")), "disabled");
        }
        assert_eq!(
            state(&format!(
                "{base}[Desktop Action Debug]\nHidden=true\nExec=other\n"
            )),
            "enabled"
        );
        assert_eq!(
            state(&base.replace("X-GNOME-Autostart-enabled=true\n", "")),
            "enabled"
        );
        assert_eq!(state(&format!("{base}Hidden=false\n")), "enabled");
        assert_eq!(state(&base.replace(EXE, "/old/sodeck")), "stale");
    }
    #[test]
    fn invalid_registration_is_an_error_and_never_rewritten() {
        let base = content(Path::new(EXE)).unwrap();
        for text in [
            String::new(),
            "[Other]\nExec=x\n".into(),
            base.replace("Type=Application", "Type=Link"),
            base.replace("Exec=", "Missing="),
            base.replace(&command(Path::new(EXE)).unwrap(), ""),
            format!("{base}Hidden=perhaps\n"),
            base.replace(EXE, r"/bad\q"),
        ] {
            assert!(parse(&text, Path::new(EXE)).is_err(), "{text}");
        }
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("entry.desktop");
        fs::write(&path, "broken").unwrap();
        assert!(read_at(&path, Path::new(EXE)).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken");
        assert!(read_at(temp.path(), Path::new(EXE)).is_err());
    }
    #[test]
    fn old_and_new_keyfile_escaping_preserve_exec_arguments() {
        for value in [
            EXE,
            "/中文 space/SoDeck.AppImage",
            "/a\\b\"c$d`e%/SoDeck.AppImage",
        ] {
            let executable = Path::new(value);
            let text = content(executable).unwrap();
            assert_eq!(parse(&text, executable).unwrap().state, "enabled");
            let old = value
                .replace('\\', "\\\\\\\\")
                .replace('"', "\\\\\"")
                .replace('$', "\\\\$")
                .replace('`', "\\\\`")
                .replace('%', "%%");
            let old = format!(
                "[Desktop Entry]\nType=Application\nName=SoDeck\nExec=\"{old}\" --login-start\n"
            );
            assert_eq!(parse(&old, executable).unwrap().state, "enabled");
            let file = KeyFile::new();
            file.load_from_data(&text, KeyFileFlags::NONE).unwrap();
            assert_eq!(
                file.string(GROUP, "Exec").unwrap(),
                command(executable).unwrap()
            );
        }
        assert_eq!(
            command(Path::new("/a\\b\"c$d`e%/app")).unwrap(),
            "\"/a\\\\b\\\"c\\$d\\`e%%/app\" --login-start"
        );
        for value in ["/bad\napp", "/bad\rapp", "/bad\0app"] {
            assert!(content(Path::new(value)).is_err());
        }
    }
    #[test]
    fn isolated_io_uses_production_paths_and_preserves_failed_target() {
        let temp = tempfile::tempdir().unwrap();
        verify(temp.path()).unwrap();
        let target = temp.path().join("entry.desktop");
        set_at(&target, None).unwrap();
        fs::create_dir(&target).unwrap();
        assert!(set_at(&target, Some(Path::new(EXE))).is_err());
        assert!(target.is_dir());
    }
}
