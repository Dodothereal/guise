//! Starting supervisors as independent background processes.

use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::paths::DataDir;

/// The program to start supervisors with. Inside an AppImage the running binary lives in a
/// temporary mount that disappears when the manager quits, so use the AppImage file itself.
pub fn self_exe() -> std::path::PathBuf {
    if let Some(app_image) = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).filter(|p| p.is_file()) {
        return app_image;
    }
    std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("guise"))
}

/// Start `exe supervise --data-dir <data> <id> [--url <url>]…` detached from the caller, so the
/// profile keeps running when the manager or the terminal closes. `urls` open once it is up.
pub fn spawn_supervisor(exe: &Path, data: &DataDir, id: &str, urls: &[String]) -> io::Result<Child> {
    let mut cmd = Command::new(exe);
    cmd.arg("supervise").arg("--data-dir").arg(data.root()).arg(id);
    for u in urls {
        cmd.arg("--url").arg(u);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                // A new session: no controlling terminal, no hang-up when the parent goes away.
                libc::setsid();
                Ok(())
            });
        }
        cmd.spawn()
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB);
        match cmd.spawn() {
            Ok(c) => Ok(c),
            // Not allowed to leave the parent's job: start inside it instead.
            Err(_) => {
                cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
                cmd.spawn()
            }
        }
    }
}
