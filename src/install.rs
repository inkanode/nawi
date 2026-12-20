//! Built-in installer / uninstaller: copies the exe to <dir>\Nawi.exe, registers startup, shortcuts and the uninstall entry.
//! Also moves an older Harka install over to Nawi (`migrate_from_harka`).
use crate::{i18n, startup};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, RPC_E_CHANGED_MODE, WIN32_ERROR};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, GetCurrentProcessId};
use windows::Win32::UI::Shell::*;

const NAME: &str = "Nawi";
const SETTINGS_KEY: &str = r"Software\InkaNode\Nawi";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Nawi";
const EXE_NAME: &str = "Nawi.exe";
const HARKA: &str = "Harka";
const HARKA_SETTINGS_KEY: &str = r"Software\InkaNode\Harka";
const HARKA_UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Harka";

#[derive(Debug, PartialEq, Clone)]
pub enum Val {
    Str(String),
    Dword(u32),
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn norm(p: &str) -> String {
    let p = p.strip_prefix(r"\\?\").unwrap_or(p);
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// True when `exe` is `<dir>\Nawi.exe` (case-insensitive).
pub fn is_installed_exe(exe: &str, dir: &str) -> bool {
    norm(exe) == norm(&format!("{}\\{EXE_NAME}", dir.trim_end_matches(['\\', '/'])))
}

/// Installer mode: started without arguments from outside the install dir.
pub fn installer_mode(args_len: usize, exe: &str, dir: &str) -> bool {
    args_len == 0 && !is_installed_exe(exe, dir)
}

/// True when the last path component of `d` is `name` (case-insensitive) and something precedes it.
fn named(d: &str, name: &str) -> bool {
    let (b, n) = (d.as_bytes(), name.len());
    b.len() > n + 1 && matches!(b[b.len() - n - 1], b'\\' | b'/') && b[b.len() - n..].eq_ignore_ascii_case(name.as_bytes())
}

/// Only folders literally named `name` (with a drive-rooted parent) may be removed.
fn safe_to_remove_named(dir: &str, name: &str) -> bool {
    let d = dir.trim_end_matches(['\\', '/']);
    let b = d.as_bytes();
    named(d, name) && b.len() > name.len() + 2 && b[1] == b':' && !d.contains('"') && !d.contains('%')
}

/// Only folders literally named "Nawi" (with a drive-rooted parent) may be removed on uninstall.
#[cfg(test)]
fn safe_to_remove(dir: &str) -> bool {
    safe_to_remove_named(dir, NAME)
}

/// The picked folder becomes `<picked>\Nawi` unless it is already named Nawi.
pub fn normalize_dir(picked: &str) -> String {
    let d = picked.trim_end_matches(['\\', '/']);
    if named(d, NAME) {
        d.to_string()
    } else {
        format!("{d}\\{NAME}")
    }
}

pub fn uninstall_values(exe: &str, dir: &str, size_kb: u32) -> Vec<(&'static str, Val)> {
    vec![
        ("DisplayName", Val::Str(NAME.into())),
        ("DisplayIcon", Val::Str(format!("{exe},0"))),
        ("DisplayVersion", Val::Str(env!("CARGO_PKG_VERSION").into())),
        ("Publisher", Val::Str("InkaNode".into())),
        ("InstallLocation", Val::Str(dir.into())),
        ("UninstallString", Val::Str(format!("\"{exe}\" --uninstall"))),
        ("EstimatedSize", Val::Dword(size_kb)),
        ("NoModify", Val::Dword(1)),
        ("NoRepair", Val::Dword(1)),
    ]
}

pub fn default_dir() -> String {
    default_dir_named(NAME)
}

fn default_dir_named(name: &str) -> String {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| format!(r"C:\{name}-data"));
    format!(r"{base}\Programs\{name}")
}

// ---------- registry ----------

fn reg_write(subkey: &str, vals: &[(&str, Val)]) -> Result<(), String> {
    unsafe {
        let mut key = HKEY::default();
        let sk = wide(subkey);
        RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None)
            .ok()
            .map_err(|e| i18n::fill(i18n::t().e_reg, e))?;
        let mut res = Ok(());
        for (name, v) in vals {
            let n = wide(name);
            let r = match v {
                Val::Dword(d) => RegSetValueExW(key, PCWSTR(n.as_ptr()), None, REG_DWORD, Some(&d.to_le_bytes())),
                Val::Str(s) => {
                    let bytes: Vec<u8> = wide(s).iter().flat_map(|u| u.to_le_bytes()).collect();
                    RegSetValueExW(key, PCWSTR(n.as_ptr()), None, REG_SZ, Some(&bytes))
                }
            };
            if let Err(e) = r.ok() {
                res = Err(i18n::fill(i18n::t().e_reg, e));
            }
        }
        let _ = RegCloseKey(key);
        res
    }
}

pub fn install_dir() -> Option<String> {
    reg_str(SETTINGS_KEY, "InstallDir")
}

fn reg_str(subkey: &str, name: &str) -> Option<String> {
    unsafe {
        let sk = wide(subkey);
        let n = wide(name);
        let mut size = 0u32;
        let r = RegGetValueW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_SZ, None, None, Some(&mut size));
        if r.is_err() || size < 4 {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        let r = RegGetValueW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size));
        if r.is_err() {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        (!s.is_empty()).then_some(s)
    }
}

/// Registered install dir, or the default one.
pub fn target_dir() -> String {
    install_dir().unwrap_or_else(default_dir)
}

pub fn should_run_installer() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    installer_mode(std::env::args_os().len() - 1, &exe.to_string_lossy(), &target_dir())
}

// ---------- shortcuts ----------

struct Com(bool);
impl Com {
    fn init() -> Com {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Com(hr.is_ok() && hr != RPC_E_CHANGED_MODE)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn make_shortcut(lnk: &Path, exe: &Path, dir: &Path) -> Result<(), String> {
    let _com = Com::init();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| i18n::fill(i18n::t().e_lnk, e))?;
        let exe_w = wide(&exe.to_string_lossy());
        let dir_w = wide(&dir.to_string_lossy());
        let desc = wide(NAME);
        link.SetPath(PCWSTR(exe_w.as_ptr())).map_err(|e| e.to_string())?;
        link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr())).map_err(|e| e.to_string())?;
        link.SetIconLocation(PCWSTR(exe_w.as_ptr()), 0).map_err(|e| e.to_string())?;
        link.SetDescription(PCWSTR(desc.as_ptr())).map_err(|e| e.to_string())?;
        let file: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        if let Some(parent) = lnk.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let lnk_w: Vec<u16> = lnk.as_os_str().encode_wide().chain(Some(0)).collect();
        file.Save(PCWSTR(lnk_w.as_ptr()), true).map_err(|e| i18n::fill(i18n::t().e_lnk, e))
    }
}

fn start_menu_lnk() -> Option<PathBuf> {
    start_menu_lnk_named(NAME)
}

fn start_menu_lnk_named(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(format!(r"Microsoft\Windows\Start Menu\Programs\{name}.lnk")))
}

fn desktop_lnk() -> Option<PathBuf> {
    desktop_lnk_named(NAME)
}

fn desktop_lnk_named(name: &str) -> Option<PathBuf> {
    unsafe {
        let p: PWSTR = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        Some(PathBuf::from(s?).join(format!("{name}.lnk")))
    }
}

// ---------- processes ----------

fn stop_others() {
    let pid = unsafe { GetCurrentProcessId() }.to_string();
    let filter = format!("PID ne {pid}");
    startup::run("taskkill.exe", &["/F", "/FI", &format!("IMAGENAME eq {EXE_NAME}"), "/FI", &filter]);
}

fn stop_old() {
    for exe in ["AntiRebote.exe", "Harka.exe"] {
        startup::run("taskkill.exe", &["/F", "/IM", exe]);
    }
}

// ---------- install / uninstall ----------

pub fn install(dir: &str, autostart: bool, desktop_shortcut: bool) -> Result<(), String> {
    let dir_p = Path::new(dir);
    if !dir_p.is_absolute() {
        return Err(i18n::t().e_dir.into());
    }
    let cur = std::env::current_exe().map_err(|e| i18n::fill(i18n::t().e_exe, e))?;
    stop_old();
    stop_others();
    std::fs::create_dir_all(dir_p).map_err(|e| i18n::fill(i18n::t().e_mkdir, e))?;
    let exe = dir_p.join(EXE_NAME);
    if !is_installed_exe(&cur.to_string_lossy(), dir) {
        let mut last = None;
        for _ in 0..8 {
            match std::fs::copy(&cur, &exe) {
                Ok(_) => {
                    last = None;
                    break;
                }
                Err(e) => {
                    last = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            }
        }
        if let Some(e) = last {
            return Err(i18n::fill(i18n::t().e_copy, e));
        }
    }
    let exe_s = exe.to_string_lossy().into_owned();
    migrate_from_harka(&exe);
    startup::run("schtasks.exe", &["/Delete", "/TN", startup::OLD_TASK, "/F"]);
    if autostart {
        if !startup::enable(&exe) {
            return Err(i18n::t().e_task.into());
        }
    } else {
        startup::disable();
    }
    let start = start_menu_lnk().ok_or(i18n::t().e_startmenu)?;
    make_shortcut(&start, &exe, dir_p)?;
    if desktop_shortcut {
        let d = desktop_lnk().ok_or(i18n::t().e_desktop)?;
        make_shortcut(&d, &exe, dir_p)?;
    } else if let Some(d) = desktop_lnk() {
        let _ = std::fs::remove_file(d);
    }
    let size_kb = std::fs::metadata(&exe).map_or(0, |m| (m.len() / 1024) as u32);
    reg_write(UNINSTALL_KEY, &uninstall_values(&exe_s, dir, size_kb))?;
    reg_write(SETTINGS_KEY, &[("InstallDir", Val::Str(dir.into()))])
}

/// Settings keys to delete on uninstall as (subkey, only_if_empty); nothing when settings are kept.
pub fn settings_cleanup(keep_settings: bool) -> Vec<(&'static str, bool)> {
    if keep_settings {
        return Vec::new();
    }
    vec![(SETTINGS_KEY, false), (HARKA_SETTINGS_KEY, false), (r"Software\InkaNode", true), (r"Software\AntiRebote", false)]
}

fn reg_gone(e: WIN32_ERROR) -> Result<(), String> {
    if e == ERROR_SUCCESS || e == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(i18n::fill(i18n::t().e_reg, windows::core::Error::from(e)))
    }
}

fn key_is_empty(sub: &str) -> bool {
    unsafe {
        let mut key = HKEY::default();
        let sk = wide(sub);
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), None, KEY_READ, &mut key).is_err() {
            return false;
        }
        let (mut subs, mut vals) = (0u32, 0u32);
        let r = RegQueryInfoKeyW(key, None, None, None, Some(&mut subs), None, None, Some(&mut vals), None, None, None, None);
        let _ = RegCloseKey(key);
        r.is_ok() && subs == 0 && vals == 0
    }
}

/// Removes shortcuts, startup task and registry entries. The install folder is removed later by `remove_dir_later`.
pub fn uninstall(keep_settings: bool) -> Result<(), String> {
    stop_others();
    startup::disable();
    for l in [start_menu_lnk(), desktop_lnk()].into_iter().flatten() {
        match std::fs::remove_file(&l) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(i18n::fill(i18n::t().e_lnk_del, e)),
            _ => {}
        }
    }
    unsafe {
        let k = wide(UNINSTALL_KEY);
        reg_gone(RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr())))?;
        let s = wide(SETTINGS_KEY);
        let n = wide("InstallDir");
        reg_gone(RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(s.as_ptr()), PCWSTR(n.as_ptr())))?;
        for (sub, only_empty) in settings_cleanup(keep_settings) {
            if only_empty && !key_is_empty(sub) {
                continue;
            }
            let w = wide(sub);
            reg_gone(RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())))?;
        }
    }
    Ok(())
}

// ---------- migration from Harka ----------

fn key_exists(sub: &str) -> bool {
    unsafe {
        let mut key = HKEY::default();
        let sk = wide(sub);
        let ok = RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), None, KEY_READ, &mut key).is_ok();
        if ok {
            let _ = RegCloseKey(key);
        }
        ok
    }
}

/// Copies every Harka setting into a new Nawi key, except the old install folder.
fn copy_harka_settings() {
    unsafe {
        let (src_w, dst_w) = (wide(HARKA_SETTINGS_KEY), wide(SETTINGS_KEY));
        let (mut src, mut dst) = (HKEY::default(), HKEY::default());
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(src_w.as_ptr()), None, KEY_READ, &mut src).is_err() {
            return;
        }
        if RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(dst_w.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_ALL_ACCESS, None, &mut dst, None).is_ok() {
            let _ = RegCopyTreeW(src, PCWSTR::null(), dst);
            let n = wide("InstallDir");
            let _ = RegDeleteValueW(dst, PCWSTR(n.as_ptr()));
            let _ = RegCloseKey(dst);
        }
        let _ = RegCloseKey(src);
    }
}

/// The Harka folder to delete: the recorded one (or the default), only when it is a removable "Harka" folder that does not hold `exe`.
fn harka_dir_to_remove(recorded: Option<String>, default: String, exe: &str) -> Option<String> {
    let d = recorded.unwrap_or(default);
    (safe_to_remove_named(&d, HARKA) && !norm(exe).starts_with(&format!("{}\\", norm(&d)))).then_some(d)
}

/// Moves a Harka install over to Nawi at `exe` (the installed Nawi.exe): stops Harka, copies its settings when Nawi has
/// none, swaps its startup task, shortcuts and uninstall entry for Nawi's, then deletes Harka's key and folder.
/// Does nothing once Harka's registry keys are gone.
pub fn migrate_from_harka(exe: &Path) {
    let settings = key_exists(HARKA_SETTINGS_KEY);
    let uninstall = key_exists(HARKA_UNINSTALL_KEY);
    if !settings && !uninstall {
        return; // checked on every start, so only registry reads here
    }
    let task = startup::task_exists(startup::HARKA_TASK);
    let lnks = [start_menu_lnk_named(HARKA), desktop_lnk_named(HARKA)].map(|l| l.filter(|p| p.exists()));
    startup::run("taskkill.exe", &["/F", "/IM", "Harka.exe"]);
    let recorded = reg_str(HARKA_UNINSTALL_KEY, "InstallLocation").or_else(|| reg_str(HARKA_SETTINGS_KEY, "InstallDir"));
    if settings && !key_exists(SETTINGS_KEY) {
        copy_harka_settings();
    }
    let dir = exe.parent().unwrap_or(exe);
    if task {
        startup::run("schtasks.exe", &["/Delete", "/TN", startup::HARKA_TASK, "/F"]);
        startup::enable(exe);
    }
    for (old, new) in lnks.into_iter().zip([start_menu_lnk(), desktop_lnk()]) {
        if let Some(old) = old {
            let _ = std::fs::remove_file(old);
            if let Some(new) = new {
                let _ = make_shortcut(&new, exe, dir);
            }
        }
    }
    unsafe {
        if uninstall {
            let size_kb = std::fs::metadata(exe).map_or(0, |m| (m.len() / 1024) as u32);
            let _ = reg_write(UNINSTALL_KEY, &uninstall_values(&exe.to_string_lossy(), &dir.to_string_lossy(), size_kb));
            let k = wide(HARKA_UNINSTALL_KEY);
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()));
        }
        let k = wide(HARKA_SETTINGS_KEY);
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()));
    }
    if let Some(d) = harka_dir_to_remove(recorded, default_dir_named(HARKA), &exe.to_string_lossy()) {
        remove_named_dir_later(&d, HARKA);
    }
}

/// Spawns a detached cmd that deletes the install folder once this process has exited.
pub fn remove_dir_later(dir: &str) {
    remove_named_dir_later(dir, NAME);
}

fn remove_named_dir_later(dir: &str, name: &str) {
    if safe_to_remove_named(dir, name) {
        if let Some(cmd) = startup::sys_path("cmd.exe") {
            let _ = Command::new(cmd)
                .raw_arg(format!("/c timeout /t 2 /nobreak >nul & rmdir /s /q \"{dir}\""))
                .creation_flags(CREATE_NO_WINDOW.0)
                .spawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_detection_is_case_insensitive() {
        let dir = r"C:\Users\A\AppData\Local\Programs\Nawi";
        assert!(!installer_mode(0, r"c:\users\a\appdata\local\programs\NAWI\nawi.exe", dir));
        assert!(!installer_mode(0, r"C:\Users\A\AppData\Local\Programs\Nawi\Nawi.exe", &format!("{dir}\\")));
        assert!(installer_mode(0, r"C:\Users\A\Downloads\Nawi.exe", dir));
        assert!(!installer_mode(1, r"C:\Users\A\Downloads\Nawi.exe", dir));
        assert!(is_installed_exe(r"\\?\C:\X\Nawi\Nawi.exe", r"c:\x\nawi"));
    }

    #[test]
    fn removal_safety_check() {
        assert!(safe_to_remove(r"C:\Users\A\AppData\Local\Programs\Nawi"));
        assert!(safe_to_remove(r"d:\apps\nawi\"));
        assert!(safe_to_remove(r"C:\Nawi"));
        assert!(!safe_to_remove(r"C:\Users\A\Documents"));
        assert!(!safe_to_remove(r"C:\Nawi2"));
        assert!(!safe_to_remove(r"C:\Users\A\MyNawi"));
        assert!(!safe_to_remove(r"\Nawi"));
        assert!(!safe_to_remove(r"C:\x\Nawi&calc"));
        assert!(!safe_to_remove(r#"C:\x"\Nawi"#));
        assert!(!safe_to_remove(""));
    }

    #[test]
    fn picked_folder_gets_nawi_suffix() {
        assert_eq!(normalize_dir(r"D:\Apps"), r"D:\Apps\Nawi");
        assert_eq!(normalize_dir(r"D:\Apps\"), r"D:\Apps\Nawi");
        assert_eq!(normalize_dir(r"D:\Apps\nawi"), r"D:\Apps\nawi");
        assert_eq!(normalize_dir(r"D:\MyNawi"), r"D:\MyNawi\Nawi");
        assert_eq!(normalize_dir(r"D:\"), r"D:\Nawi");
    }

    #[test]
    fn uninstall_entry_values() {
        let v = uninstall_values(r"C:\P\Nawi\Nawi.exe", r"C:\P\Nawi", 1234);
        let get = |k: &str| v.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
        assert_eq!(get("DisplayName"), Some(Val::Str("Nawi".into())));
        assert_eq!(get("DisplayIcon"), Some(Val::Str(r"C:\P\Nawi\Nawi.exe,0".into())));
        assert_eq!(get("UninstallString"), Some(Val::Str(r#""C:\P\Nawi\Nawi.exe" --uninstall"#.into())));
        assert_eq!(get("InstallLocation"), Some(Val::Str(r"C:\P\Nawi".into())));
        assert_eq!(get("Publisher"), Some(Val::Str("InkaNode".into())));
        assert_eq!(get("DisplayVersion"), Some(Val::Str(env!("CARGO_PKG_VERSION").into())));
        assert_eq!(get("EstimatedSize"), Some(Val::Dword(1234)));
        assert_eq!(get("NoModify"), Some(Val::Dword(1)));
        assert_eq!(get("NoRepair"), Some(Val::Dword(1)));
    }

    #[test]
    fn harka_folder_removal() {
        let def = || r"C:\U\AppData\Local\Programs\Harka".to_string();
        let exe = r"C:\U\AppData\Local\Programs\Nawi\Nawi.exe";
        assert_eq!(harka_dir_to_remove(None, def(), exe), Some(def()));
        assert_eq!(harka_dir_to_remove(Some(r"D:\Apps\Harka\".into()), def(), exe).as_deref(), Some(r"D:\Apps\Harka\"));
        assert_eq!(harka_dir_to_remove(Some(r"D:\Apps".into()), def(), exe), None);
        assert_eq!(harka_dir_to_remove(Some(r"D:\Apps\Nawi".into()), def(), exe), None);
        assert_eq!(harka_dir_to_remove(Some(r"D:\Harka".into()), def(), r"D:\Harka\Nawi\Nawi.exe"), None);
        assert_eq!(harka_dir_to_remove(Some(r"D:\Harka".into()), def(), r"D:\Harka2\Nawi.exe").as_deref(), Some(r"D:\Harka"));
        assert!(!safe_to_remove(r"C:\x\Harka") && safe_to_remove_named(r"C:\x\Harka", HARKA));
    }

    #[test]
    fn cleanup_keys_depend_on_keep_settings() {
        assert!(settings_cleanup(true).is_empty());
        let all = settings_cleanup(false);
        assert_eq!(all[0], (r"Software\InkaNode\Nawi", false));
        assert!(all.contains(&(r"Software\InkaNode\Harka", false)));
        assert!(all.contains(&(r"Software\InkaNode", true)));
        assert!(all.contains(&(r"Software\AntiRebote", false)));
    }
}
