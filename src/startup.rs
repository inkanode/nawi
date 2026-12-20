//! "Iniciar con Windows" via a scheduled task (runs with highest privileges at logon).
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const TASK: &str = "Nawi";
pub const HARKA_TASK: &str = "Harka";
pub const OLD_TASK: &str = "AntiRebote";

/// The process is elevated, so resolve tools from the Windows system directory.
pub fn sys_path(file: &str) -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    (len != 0 && len < buf.len()).then(|| PathBuf::from(OsString::from_wide(&buf[..len])).join(file))
}

pub fn run(file: &str, args: &[&str]) -> bool {
    let Some(exe) = sys_path(file) else { return false };
    Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn exists() -> bool {
    task_exists(TASK)
}

pub fn task_exists(name: &str) -> bool {
    run("schtasks.exe", &["/Query", "/TN", name])
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

pub fn set(on: bool) {
    if !on {
        disable();
    } else if let Ok(exe) = std::env::current_exe() {
        enable(&exe);
    }
}

pub fn disable() -> bool {
    run("schtasks.exe", &["/Delete", "/TN", TASK, "/F"])
}

/// Registers the logon task for `exe` (with --hidden) and removes the legacy tasks.
pub fn enable(exe: &Path) -> bool {
    for old in [OLD_TASK, HARKA_TASK] {
        run("schtasks.exe", &["/Delete", "/TN", old, "/F"]);
    }
    let mut quoted = String::new();
    for ch in exe.to_string_lossy().chars() {
        quoted.push(ch);
        if matches!(ch, '\'' | '‘' | '’' | '‚' | '‛') {
            quoted.push(ch);
        }
    }
    let ps = format!(
        "$a=New-ScheduledTaskAction -Execute '{quoted}' -Argument '--hidden';\
         $t=New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME;\
         $p=New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Highest;\
         $s=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero);\
         Register-ScheduledTask -TaskName {TASK} -Action $a -Trigger $t -Principal $p -Settings $s -Force | Out-Null"
    );
    let utf16: Vec<u8> = ps.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    run(r"WindowsPowerShell\v1.0\powershell.exe", &["-NoProfile", "-EncodedCommand", &base64(&utf16)])
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_vectors() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foob"), "Zm9vYg==");
    }
}
