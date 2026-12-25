pub(crate) mod locale;
#[path = "platform/private_files.rs"]
mod private_files;
pub(crate) use private_files::secure_directory;
use std::{
    io,
    path::Path,
    process::{Child, Command, Stdio},
};

#[cfg(windows)]
mod native {
    use super::*;
    use std::os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    };
    use windows_sys::Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD,
                THREADENTRY32,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
                SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            },
            Threading::{
                OpenThread, ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME,
            },
        },
    };

    pub struct ProcessGroup {
        job: OwnedHandle,
    }

    fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
        }
    }

    fn resume(child: &Child) -> io::Result<()> {
        let snapshot = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        let mut has_thread = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) } != 0;
        while has_thread {
            if entry.th32OwnerProcessID == child.id() {
                let thread =
                    owned(unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) })?;
                if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                return Ok(());
            }
            has_thread = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) } != 0;
        }
        Err(io::Error::other("无法找到插件主线程"))
    }

    pub fn spawn(entry: &Path, directory: &Path) -> io::Result<(Child, ProcessGroup)> {
        let job = owned(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) })?;
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                &limits as *const _ as _,
                std::mem::size_of_val(&limits) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // Assign the process before its first instruction, so children cannot escape the Job race.
        let mut child = Command::new(entry)
            .current_dir(directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .spawn()?;
        let group = ProcessGroup { job };
        let result = if unsafe {
            AssignProcessToJobObject(group.job.as_raw_handle(), child.as_raw_handle())
        } == 0
        {
            Err(io::Error::last_os_error())
        } else {
            resume(&child)
        };
        if let Err(error) = result {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok((child, group))
    }

    impl ProcessGroup {
        pub fn terminate(&self) -> io::Result<()> {
            if unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) } == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
    }
}

#[cfg(unix)]
mod native {
    use super::*;
    use std::os::unix::process::CommandExt;

    pub struct ProcessGroup {
        pid: i32,
    }

    pub fn spawn(entry: &Path, directory: &Path) -> io::Result<(Child, ProcessGroup)> {
        let child = Command::new(entry)
            .current_dir(directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()?;
        let group = ProcessGroup {
            pid: child.id() as i32,
        };
        Ok((child, group))
    }

    impl ProcessGroup {
        pub fn terminate(&self) -> io::Result<()> {
            if unsafe { libc::kill(-self.pid, libc::SIGKILL) } == 0 {
                return Ok(());
            }
            let error = io::Error::last_os_error();
            // Darwin excludes zombies when signalling a process group. A leader
            // retained by WNOWAIT can therefore produce EPERM on a clean exit.
            #[cfg(target_os = "macos")]
            if error.raw_os_error() == Some(libc::EPERM) && self.only_exited_leader() {
                return Ok(());
            }
            if error.raw_os_error() == Some(libc::ESRCH) {
                Ok(())
            } else {
                Err(error)
            }
        }

        #[cfg(target_os = "macos")]
        fn only_exited_leader(&self) -> bool {
            let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
            // SAFETY: observe our own child without consuming its exit status.
            let result = unsafe {
                libc::waitid(
                    libc::P_PID,
                    self.pid as libc::id_t,
                    info.as_mut_ptr(),
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            if result != 0 || unsafe { info.assume_init() }.si_pid != self.pid {
                return false;
            }
            // Two slots distinguish a lone leader from any larger group.
            // A failed or empty listing is not proof of successful cleanup.
            let mut members = [0 as libc::pid_t; 2];
            // SAFETY: the buffer size is in bytes, the result is a PID count.
            let count = unsafe {
                libc::proc_listpgrppids(
                    self.pid,
                    members.as_mut_ptr().cast(),
                    std::mem::size_of_val(&members) as libc::c_int,
                )
            };
            count == 1 && members[0] == self.pid
        }
    }
}

pub use native::spawn;
pub(crate) fn valid_data_component(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0', ':'])
}
pub(crate) fn private_directory(path: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true);
    builder.create(path)?;
    let attrs = std::fs::symlink_metadata(path)?;
    if attrs.file_type().is_symlink() || !attrs.is_dir() {
        return Err(io::Error::other("插件数据路径不是普通目录"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}
pub(crate) fn process_exists(pid: u32) -> bool {
    #[cfg(unix)]
    {
        (unsafe { libc::kill(pid as i32, 0) == 0 })
            || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{
                GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        };
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return io::Error::last_os_error().raw_os_error() != Some(87);
        }
        let mut code = 0;
        let known = unsafe { GetExitCodeProcess(handle, &mut code) } != 0;
        unsafe {
            CloseHandle(handle);
        }
        !known || code == 259
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn plugin_data_components_reject_both_platforms_path_syntax() {
        for name in [
            "",
            ".",
            "..",
            "../escape",
            "a/b",
            "a\\b",
            "C:\\escape",
            "C:escape",
            "a:b",
            "a\0b",
        ] {
            assert!(!super::valid_data_component(name), "{name:?}");
        }
        for name in ["evidence", "output.jsonl", "服务器 日志"] {
            assert!(super::valid_data_component(name), "{name:?}");
        }
    }
}
