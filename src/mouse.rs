//! Pure mouse-button mapping (no hook, no SendInput): WH_MOUSE_LL messages <-> Decider ids, names, input flags.
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Decider ids: VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2.
pub const IDS: [u32; 5] = [1, 2, 4, 5, 6];

/// (id, is_up) for a button message of the low-level hook; None for move, wheel and anything else.
pub fn button(msg: u32, mouse_data: u32) -> Option<(u32, bool)> {
    let x = match mouse_data >> 16 {
        1 => Some(5),
        2 => Some(6),
        _ => None,
    };
    match msg {
        WM_LBUTTONDOWN => Some((1, false)),
        WM_LBUTTONUP => Some((1, true)),
        WM_RBUTTONDOWN => Some((2, false)),
        WM_RBUTTONUP => Some((2, true)),
        WM_MBUTTONDOWN => Some((4, false)),
        WM_MBUTTONUP => Some((4, true)),
        WM_XBUTTONDOWN => x.map(|id| (id, false)),
        WM_XBUTTONUP => x.map(|id| (id, true)),
        _ => None,
    }
}

/// Button name in the current UI language.
pub fn name(id: u32) -> &'static str {
    let n = &crate::i18n::t().names;
    match id {
        1 => n.lclick,
        2 => n.rclick,
        4 => n.mclick,
        5 => n.x1,
        _ => n.x2,
    }
}

/// (dwFlags, mouseData) of the SendInput event that presses or releases `id`; never moves the cursor.
pub fn input(id: u32, up: bool) -> (MOUSE_EVENT_FLAGS, u32) {
    match (id, up) {
        (1, false) => (MOUSEEVENTF_LEFTDOWN, 0),
        (1, true) => (MOUSEEVENTF_LEFTUP, 0),
        (2, false) => (MOUSEEVENTF_RIGHTDOWN, 0),
        (2, true) => (MOUSEEVENTF_RIGHTUP, 0),
        (4, false) => (MOUSEEVENTF_MIDDLEDOWN, 0),
        (4, true) => (MOUSEEVENTF_MIDDLEUP, 0),
        (n, up) => (if up { MOUSEEVENTF_XUP } else { MOUSEEVENTF_XDOWN }, n - 4),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_hook_messages_to_ids() {
        assert_eq!(button(WM_LBUTTONDOWN, 0), Some((1, false)));
        assert_eq!(button(WM_LBUTTONUP, 0), Some((1, true)));
        assert_eq!(button(WM_RBUTTONDOWN, 0), Some((2, false)));
        assert_eq!(button(WM_RBUTTONUP, 0), Some((2, true)));
        assert_eq!(button(WM_MBUTTONDOWN, 0), Some((4, false)));
        assert_eq!(button(WM_MBUTTONUP, 0), Some((4, true)));
        assert_eq!(button(WM_XBUTTONDOWN, 1 << 16), Some((5, false)));
        assert_eq!(button(WM_XBUTTONUP, 2 << 16), Some((6, true)));
        assert_eq!(button(WM_XBUTTONDOWN, 3 << 16), None);
        assert_eq!(button(WM_MOUSEMOVE, 0), None);
        assert_eq!(button(WM_MOUSEWHEEL, 120 << 16), None);
        assert_eq!(IDS, [VK_LBUTTON.0 as u32, VK_RBUTTON.0 as u32, VK_MBUTTON.0 as u32, VK_XBUTTON1.0 as u32, VK_XBUTTON2.0 as u32]);
    }

    #[test]
    fn names_and_input_cover_every_button() {
        let names: Vec<_> = IDS.iter().map(|&i| name(i)).collect();
        let n = &crate::i18n::t().names;
        assert_eq!(names, [n.lclick, n.rclick, n.mclick, n.x1, n.x2]);
        for id in IDS {
            let (down, up) = (input(id, false), input(id, true));
            assert_ne!(down.0, up.0);
            assert_eq!(down.1, up.1);
            assert!(down.0 .0 & MOUSEEVENTF_MOVE.0 == 0 && up.0 .0 & MOUSEEVENTF_MOVE.0 == 0);
        }
        assert_eq!(input(5, true), (MOUSEEVENTF_XUP, 1));
        assert_eq!(input(6, false), (MOUSEEVENTF_XDOWN, 2));
        assert_eq!(input(1, true), (MOUSEEVENTF_LEFTUP, 0));
    }
}
