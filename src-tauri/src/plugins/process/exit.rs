//! Watch the process itself, independent of any inherited stdout/stderr handles.
use super::Output;
use std::{
    io,
    process::Child,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::Duration,
};

pub(super) struct Watch {
    finished: Receiver<(Child, io::Result<String>)>,
    child: Option<Child>,
}

impl Watch {
    pub fn start(mut child: Child, output: SyncSender<Output>) -> Self {
        let (tx, finished) = mpsc::channel();
        thread::spawn(move || {
            let status = wait(&mut child);
            let _ = tx.send((child, status));
            // A full RPC queue cannot delay exit, even during forced shutdown.
            let _ = output.try_send(Output::Wake);
        });
        Self {
            finished,
            child: None,
        }
    }

    pub fn poll(&mut self) -> Option<io::Result<String>> {
        let (child, status) = self.finished.try_recv().ok()?;
        self.child = Some(child);
        Some(status)
    }

    pub fn reap(&mut self, budget: Duration) -> bool {
        if self.child.is_none() {
            let Ok((child, _)) = self.finished.recv_timeout(budget) else {
                return false;
            };
            self.child = Some(child);
        }
        self.child
            .as_mut()
            .unwrap()
            .try_wait()
            .is_ok_and(|status| status.is_some())
    }
}

#[cfg(windows)]
fn wait(child: &mut Child) -> io::Result<String> {
    // A Job object owns its members independently of their numeric PIDs.
    child.wait().map(|status| status.to_string())
}

#[cfg(unix)]
fn wait(child: &mut Child) -> io::Result<String> {
    // Do not reap the group leader until kill(-pgid, ...) has completed.
    // waitid with WNOWAIT is available on both Linux and macOS.
    let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
    loop {
        // SAFETY: the PID belongs to this Child; waitid initializes siginfo on success.
        if unsafe {
            libc::waitid(
                libc::P_PID,
                child.id() as libc::id_t,
                info.as_mut_ptr(),
                libc::WEXITED | libc::WNOWAIT,
            )
        } == 0
        {
            let info = unsafe { info.assume_init() };
            return Ok(format!(
                "{} ({})",
                unsafe { info.si_status() },
                info.si_code
            ));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[cfg(unix)]
    #[test]
    fn exited_group_leader_can_be_cleaned_before_reaping() {
        let (tx, rx) = mpsc::sync_channel(1);
        let (child, group) = crate::platform::spawn(
            std::path::Path::new("/usr/bin/true"),
            std::path::Path::new("/"),
        )
        .unwrap();
        let mut watch = Watch::start(child, tx);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        watch.poll().unwrap().unwrap();
        let cleanup = group.terminate();
        assert!(watch.reap(Duration::ZERO));
        cleanup.unwrap();
    }

    #[test]
    fn full_output_queue_cannot_block_process_exit() {
        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(Output::Wake).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut watch = Watch::start(child, tx);
        assert!(watch.reap(Duration::from_secs(5)));
        assert!(matches!(rx.try_recv(), Ok(Output::Wake)));
        assert!(watch.poll().is_none());
    }
    #[test]
    fn process_exit_wakes_idle_supervisor_once() {
        let (tx, rx) = mpsc::sync_channel(1);
        let child = Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut watch = Watch::start(child, tx);
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Ok(Output::Wake)
        ));
        assert!(watch.poll().unwrap().is_ok());
        assert!(watch.poll().is_none());
        assert!(watch.reap(Duration::ZERO));
    }
}
