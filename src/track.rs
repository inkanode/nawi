//! Pure per-key press tracking for the activity log (no Win32): collapses autorepeat, reports each press's duration (down to up) at its release.

pub struct Tracker {
    down_at: [Option<u32>; 256],
}

impl Tracker {
    pub const fn new() -> Self {
        Tracker { down_at: [None; 256] }
    }

    /// Some(duration in ms): release of a tracked press. None: no press pending (unseen down or duplicate up).
    pub fn up(&mut self, vk: u32, time: u32) -> Option<u32> {
        self.down_at.get_mut(vk as usize)?.take().map(|d| time.wrapping_sub(d))
    }

    /// False: autorepeat (down with no up in between). True: a real press, remembered until its up.
    pub fn press(&mut self, vk: u32, time: u32) -> bool {
        match self.down_at.get_mut(vk as usize) {
            Some(d @ None) => {
                *d = Some(time);
                true
            }
            _ => false,
        }
    }

    /// Forgets the given ids only (their filter was switched off).
    pub fn forget(&mut self, ids: &[u32]) {
        for &i in ids {
            if let Some(d) = self.down_at.get_mut(i as usize) {
                *d = None;
            }
        }
    }

    /// Forgets pending presses (filter paused: events were not seen).
    pub fn clear(&mut self) {
        self.down_at.fill(None);
    }
}

/// Keys physically held right now, in press order (raw hook events; autorepeat and duplicate ups are no-ops).
pub struct Held(Vec<(u32, String)>);

impl Held {
    pub const fn new() -> Self {
        Held(Vec::new())
    }

    /// True when the set changed. `name` runs only for a new press.
    pub fn down(&mut self, vk: u32, name: impl FnOnce() -> String) -> bool {
        if self.0.iter().any(|k| k.0 == vk) {
            return false;
        }
        self.0.push((vk, name()));
        true
    }

    pub fn up(&mut self, vk: u32) -> bool {
        self.retain(|k| k != vk)
    }

    /// Drops keys for which `alive` is false.
    pub fn prune(&mut self, alive: impl Fn(u32) -> bool) -> bool {
        self.retain(alive)
    }

    pub fn clear(&mut self) -> bool {
        self.retain(|_| false)
    }

    pub fn forget(&mut self, ids: &[u32]) -> bool {
        self.retain(|k| !ids.contains(&k))
    }

    pub fn names(&self) -> Vec<String> {
        self.0.iter().map(|k| k.1.clone()).collect()
    }

    fn retain(&mut self, keep: impl Fn(u32) -> bool) -> bool {
        let n = self.0.len();
        self.0.retain(|k| keep(k.0));
        self.0.len() != n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_down_up_autorepeat_duplicate_up() {
        let mut h = Held::new();
        assert!(h.down(0x41, || "A".into()));
        assert!(h.down(0x10, || "Shift".into()));
        assert!(!h.down(0x41, || unreachable!()));
        assert_eq!(h.names(), ["A", "Shift"]);
        assert!(h.up(0x41));
        assert!(!h.up(0x41));
        assert_eq!(h.names(), ["Shift"]);
        assert!(h.down(0x41, || "A".into()));
        assert_eq!(h.names(), ["Shift", "A"]);
    }

    #[test]
    fn held_prune_and_clear() {
        let mut h = Held::new();
        h.down(1, || "a".into());
        h.down(2, || "b".into());
        assert!(h.prune(|vk| vk == 2));
        assert!(!h.prune(|vk| vk == 2));
        assert_eq!(h.names(), ["b"]);
        assert!(h.clear());
        assert!(!h.clear());
    }

    #[test]
    fn duration_of_a_press_per_key() {
        let mut t = Tracker::new();
        assert!(t.press(0x41, 100));
        assert!(t.press(0x42, 110));
        assert_eq!(t.up(0x41, 150), Some(50));
        assert_eq!(t.up(0x42, 115), Some(5));
        assert_eq!(t.up(0x41, 160), None);
        assert!(t.press(0x41, 200));
        assert_eq!(t.up(0x41, 230), Some(30));
    }

    #[test]
    fn autorepeat_is_collapsed_and_duration_starts_at_first_down() {
        let mut t = Tracker::new();
        assert!(t.press(0x41, 100));
        assert!(!t.press(0x41, 600));
        assert!(!t.press(0x41, 633));
        assert_eq!(t.up(0x41, 700), Some(600));
    }

    #[test]
    fn duration_survives_tick_wrap() {
        let mut t = Tracker::new();
        t.press(0x10, u32::MAX - 5);
        assert_eq!(t.up(0x10, 4), Some(10));
    }

    #[test]
    fn clear_drops_pending_press() {
        let mut t = Tracker::new();
        t.press(0x10, 10);
        t.clear();
        assert_eq!(t.up(0x10, 20), None);
        assert!(t.press(0x10, 30));
    }

    #[test]
    fn up_without_press_and_out_of_range_are_ignored() {
        let mut t = Tracker::new();
        assert_eq!(t.up(0x41, 10), None);
        assert_eq!(t.up(999, 10), None);
        assert!(!t.press(999, 10));
    }

    #[test]
    fn forget_only_touches_given_ids() {
        let mut t = Tracker::new();
        t.press(1, 10);
        t.press(0x41, 10);
        t.forget(&[1, 2]);
        assert_eq!(t.up(1, 20), None);
        assert_eq!(t.up(0x41, 20), Some(10));
        let mut h = Held::new();
        h.down(1, || "Left click".into());
        h.down(0x41, || "A".into());
        assert!(h.forget(&[1, 2]));
        assert!(!h.forget(&[1, 2]));
        assert_eq!(h.names(), ["A"]);
    }
}
