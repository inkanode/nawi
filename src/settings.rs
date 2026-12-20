//! HKCU\Software\InkaNode\Nawi: DWORD Threshold, Enabled, MouseThreshold, MouseEnabled, ActivityMaxGap, FilterMode; REG_SZ FilterKeys, Language. Reads fall back to the legacy HKCU\Software\InkaNode\Harka and HKCU\Software\AntiRebote.
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::*;

const KEY: PCWSTR = w!("Software\\InkaNode\\Nawi");
const HARKA_KEY: PCWSTR = w!("Software\\InkaNode\\Harka");
const OLD_KEY: PCWSTR = w!("Software\\AntiRebote");
pub const MIN: u32 = 15;
pub const MAX: u32 = 150;
pub const DEFAULT: u32 = 60;
pub const MOUSE_DEFAULT: u32 = 40;
pub const GAP_MAX: u32 = 1000;
/// Most ids kept in the per-key filter list.
pub const KEYS_MAX: usize = 64;

fn get(name: PCWSTR) -> Option<u32> {
    get_in(KEY, name).or_else(|| get_in(HARKA_KEY, name)).or_else(|| get_in(OLD_KEY, name))
}

fn get_in(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut v = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut size))
    };
    r.is_ok().then_some(v)
}

fn set(key: HKEY, name: PCWSTR, v: u32) {
    unsafe {
        let _ = RegSetValueExW(key, name, None, REG_DWORD, Some(&v.to_le_bytes()));
    }
}

pub fn load() -> (u32, bool) {
    let t = get(w!("Threshold")).unwrap_or(DEFAULT).clamp(MIN, MAX);
    let e = get(w!("Enabled")).map_or(true, |v| v != 0);
    (t, e)
}

pub fn load_mouse() -> (u32, bool) {
    let t = get(w!("MouseThreshold")).unwrap_or(MOUSE_DEFAULT).clamp(MIN, MAX);
    let e = get(w!("MouseEnabled")).map_or(true, |v| v != 0);
    (t, e)
}

pub fn load_max_gap() -> u32 {
    get(w!("ActivityMaxGap")).unwrap_or(0).min(GAP_MAX)
}

pub fn save_max_gap(v: u32) {
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, KEY, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).is_ok() {
            set(key, w!("ActivityMaxGap"), v);
            let _ = RegCloseKey(key);
        }
    }
}

pub fn save(threshold: u32, enabled: bool) {
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, KEY, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).is_ok() {
            set(key, w!("Threshold"), threshold);
            set(key, w!("Enabled"), enabled as u32);
            let _ = RegCloseKey(key);
        }
    }
}

pub fn save_mouse(threshold: u32, enabled: bool) {
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, KEY, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).is_ok() {
            set(key, w!("MouseThreshold"), threshold);
            set(key, w!("MouseEnabled"), enabled as u32);
            let _ = RegCloseKey(key);
        }
    }
}

/// Comma-separated decimal ids -> ids in 1..=255. Malformed or out-of-range entries are ignored, duplicates dropped, at most `KEYS_MAX` kept.
pub fn parse_keys(s: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for t in s.split(',') {
        let t = t.trim();
        if t.is_empty() || t.len() > 3 || !t.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(v) = t.parse::<u32>() else { continue };
        if (1..=255).contains(&v) && !out.contains(&v) {
            out.push(v);
            if out.len() == KEYS_MAX {
                break;
            }
        }
    }
    out
}

pub fn format_keys(keys: &[u32]) -> String {
    keys.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

/// Whether the debouncer handles `id`: mode 0 ("Todas excepto") filters everything but the list, mode 1 ("Solo estas") only the list.
pub fn filtered(mode: u32, list: &[u32], id: u32) -> bool {
    list.contains(&id) == (mode == 1)
}

/// `filtered` for every id, as the hook thread looks it up.
pub fn table(mode: u32, list: &[u32]) -> [bool; 256] {
    std::array::from_fn(|i| filtered(mode, list, i as u32))
}

fn get_str(name: PCWSTR) -> Option<String> {
    get_str_in(KEY, name).or_else(|| get_str_in(HARKA_KEY, name))
}

fn get_str_in(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
    r.is_ok().then(|| {
        let n = (size as usize / 2).min(buf.len());
        String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string()
    })
}

/// (mode, ids); missing or unreadable values mean mode 0 with an empty list (everything filtered).
pub fn load_filter() -> (u32, Vec<u32>) {
    let mode = get_in(KEY, w!("FilterMode")).or_else(|| get_in(HARKA_KEY, w!("FilterMode"))).map_or(0, |v| (v == 1) as u32);
    (mode, get_str(w!("FilterKeys")).map_or_else(Vec::new, |s| parse_keys(&s)))
}

pub fn save_filter(mode: u32, keys: &[u32]) {
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, KEY, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).is_ok() {
            set(key, w!("FilterMode"), mode);
            set_str(key, w!("FilterKeys"), &format_keys(keys));
            let _ = RegCloseKey(key);
        }
    }
}

fn set_str(key: HKEY, name: PCWSTR, s: &str) {
    let v: Vec<u8> = s.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect();
    unsafe {
        let _ = RegSetValueExW(key, name, None, REG_SZ, Some(&v));
    }
}

/// Saved UI language code; empty means automatic.
pub fn load_language() -> String {
    get_str(w!("Language")).filter(|s| s.len() <= 16).unwrap_or_default()
}

pub fn save_language(code: &str) {
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, KEY, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).is_ok() {
            set_str(key, w!("Language"), code);
            let _ = RegCloseKey(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_valid_ids() {
        assert_eq!(parse_keys(""), Vec::<u32>::new());
        assert_eq!(parse_keys("32,65, 1 ,4"), [32, 65, 1, 4]);
        assert_eq!(parse_keys("0,256,999,-1,+5,a,3x,,1.5,0x20,0032, 7"), [7]);
        assert_eq!(parse_keys("255,254,255,254"), [255, 254]);
        assert_eq!(parse_keys("99999999999999999999,12"), [12]);
        assert_eq!(parse_keys("\u{0663},9"), [9]);
    }

    #[test]
    fn caps_at_64_unique_entries() {
        let s = (1..=200).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let k = parse_keys(&s);
        assert_eq!((k.len(), k[0], k[63]), (KEYS_MAX, 1, 64));
        let dup = (0..300).map(|_| "5").collect::<Vec<_>>().join(",");
        assert_eq!(parse_keys(&dup), [5]);
    }

    #[test]
    fn format_round_trips() {
        assert_eq!(format_keys(&[]), "");
        assert_eq!(format_keys(&[32, 1, 255]), "32,1,255");
        let k = [32, 1, 255, 8];
        assert_eq!(parse_keys(&format_keys(&k)), k);
    }

    #[test]
    fn filtered_follows_mode_and_list() {
        assert!(filtered(0, &[], 65));
        assert!(!filtered(0, &[65], 65) && filtered(0, &[65], 66));
        assert!(!filtered(1, &[], 65));
        assert!(filtered(1, &[65], 65) && !filtered(1, &[65], 66));
        let t = table(1, &[32, 1]);
        assert!(t[32] && t[1] && !t[65] && !t[255]);
        let t = table(0, &[32]);
        assert!(!t[32] && t[65] && t[255]);
        assert!(table(0, &[]).iter().all(|&b| b));
    }
}
