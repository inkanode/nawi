//! Pure debounce decision logic (no Win32), ported from Decide/Flush in AntiRebote.cs.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pend {
    pub scan: u32,
    pub flags: u32,
    pub up_time: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Pass,
    Drop,
    /// Real new press: send the held key-up first, then this key-down.
    Replay(Pend),
}

/// Something worth showing to the user: a blocked bounce, or a near miss that passed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub gap: u32,
    pub blocked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub action: Action,
    pub note: Option<Note>,
}

/// Extra window above the threshold in which a passed press is still reported.
const NEAR_MS: u32 = 100;

pub struct Decider {
    pending: [Option<Pend>; 256],
    last_up: [Option<u32>; 256],
    pub threshold: u32,
    pub blocked: u32,
}

impl Decider {
    pub const fn new(threshold: u32) -> Self {
        Decider { pending: [None; 256], last_up: [None; 256], threshold, blocked: 0 }
    }

    pub fn next_delay(&self, now: u32) -> Option<u32> {
        self.pending
            .iter()
            .flatten()
            .map(|p| self.threshold.saturating_sub(now.wrapping_sub(p.up_time)))
            .min()
    }

    pub fn forget_up(&mut self, vk: u32) {
        if let Some(p) = self.pending.get_mut(vk as usize) {
            *p = None;
            self.last_up[vk as usize] = None;
        }
    }

    pub fn clear_history(&mut self) {
        self.last_up.fill(None);
    }

    pub fn restore_pending(&mut self, vk: u32, held: Pend) {
        self.pending[vk as usize].get_or_insert(held);
    }

    pub fn decide(&mut self, vk: u32, scan: u32, flags: u32, up: bool, time: u32) -> Outcome {
        let pass = Outcome { action: Action::Pass, note: None };
        let i = vk as usize;
        if i >= 256 {
            return pass;
        }
        if up {
            self.pending[i] = Some(Pend { scan, flags, up_time: time });
            self.last_up[i] = Some(time);
            return Outcome { action: Action::Drop, note: None };
        }
        let last = self.last_up[i].take();
        let near = self.threshold + NEAR_MS;
        match self.pending[i].take() {
            None => {
                // The key-up was already released by the timer; report a close call.
                let note = last
                    .map(|u| time.wrapping_sub(u))
                    .filter(|g| *g < near)
                    .map(|gap| Note { gap, blocked: false });
                Outcome { action: Action::Pass, note }
            }
            Some(held) => {
                let gap = time.wrapping_sub(held.up_time);
                if gap < self.threshold {
                    self.blocked = self.blocked.saturating_add(1);
                    Outcome { action: Action::Drop, note: Some(Note { gap, blocked: true }) }
                } else {
                    Outcome { action: Action::Replay(held), note: Some(Note { gap, blocked: false }) }
                }
            }
        }
    }

    /// Removes and hands over every pending key-up that is old enough (or all of them).
    pub fn drain_due(&mut self, now: u32, all: bool, mut f: impl FnMut(u32, Pend)) {
        for vk in 0..256 {
            if let Some(p) = self.pending[vk] {
                if all || now.wrapping_sub(p.up_time) >= self.threshold {
                    self.pending[vk] = None;
                    f(vk as u32, p);
                }
            }
        }
    }

    /// Hands over the pending key-up of every id `pick` selects and forgets their history (their filter was switched off).
    pub fn drain_ids(&mut self, pick: impl Fn(u32) -> bool, mut f: impl FnMut(u32, Pend)) {
        for vk in 0..256 {
            if pick(vk as u32) {
                self.last_up[vk] = None;
                if let Some(p) = self.pending[vk].take() {
                    f(vk as u32, p);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d() -> Decider {
        Decider::new(40)
    }

    fn act(o: Outcome) -> &'static str {
        match o.action {
            Action::Pass => "pass",
            Action::Drop => "drop",
            Action::Replay(_) => "replay",
        }
    }

    #[test]
    fn selftest_sequence() {
        let mut d = d();
        assert_eq!(act(d.decide(32, 57, 0, false, 1000)), "pass"); // press
        assert_eq!(act(d.decide(32, 57, 0, true, 1005)), "drop"); // bounce up held back
        let o = d.decide(32, 57, 0, false, 1012); // bounce down within 7 ms
        assert_eq!(act(o), "drop");
        assert_eq!(o.note, Some(Note { gap: 7, blocked: true }));
        assert_eq!(act(d.decide(32, 57, 0, false, 1500)), "pass"); // auto-repeat
        assert_eq!(act(d.decide(32, 57, 0, true, 1600)), "drop"); // real release held
        let o = d.decide(32, 57, 0, false, 1700); // next press replays
        assert_eq!(o.action, Action::Replay(Pend { scan: 57, flags: 0, up_time: 1600 }));
        assert_eq!(d.blocked, 1);
        assert_eq!(d.next_delay(1700), None);
    }

    #[test]
    fn auto_repeat_has_no_note() {
        let mut d = d();
        d.decide(32, 57, 0, true, 1000);
        d.decide(32, 57, 0, false, 1010); // bounce, consumes the up
        for t in [1500, 1533, 1566] {
            let o = d.decide(32, 57, 0, false, t);
            assert_eq!((act(o), o.note), ("pass", None));
        }
    }

    #[test]
    fn near_miss_replay_and_timer_released() {
        let mut d = d();
        d.decide(65, 30, 0, true, 2000);
        let o = d.decide(65, 30, 0, false, 2070); // 70 ms: replay, < 140
        assert_eq!(act(o), "replay");
        assert_eq!(o.note, Some(Note { gap: 70, blocked: false }));

        d.decide(65, 30, 0, true, 3000);
        let mut released = vec![];
        d.drain_due(3045, false, |vk, p| released.push((vk, p.up_time)));
        assert_eq!(released, vec![(65, 3000)]);
        let o = d.decide(65, 30, 0, false, 3100); // timer already released: plain pass, gap 100
        assert_eq!((act(o), o.note), ("pass", Some(Note { gap: 100, blocked: false })));

        d.decide(65, 30, 0, true, 4000);
        let o = d.decide(65, 30, 0, false, 4200); // every replay is recorded
        assert_eq!((act(o), o.note), ("replay", Some(Note { gap: 200, blocked: false })));

        d.decide(65, 30, 0, true, 5000);
        d.drain_due(5040, false, |_, _| {});
        let o = d.decide(65, 30, 0, false, 5140); // the near-miss cutoff is strict
        assert_eq!((act(o), o.note), ("pass", None));
    }

    #[test]
    fn tick_wraparound() {
        let mut d = d();
        d.decide(66, 48, 0, true, 0xFFFF_FFF0);
        assert_eq!(d.next_delay(0x10), Some(8));
        let o = d.decide(66, 48, 0, false, 0x10); // 32 ms across the wrap
        assert_eq!(o.note, Some(Note { gap: 32, blocked: true }));
        assert_eq!(act(o), "drop");

        d.decide(66, 48, 0, true, 0xFFFF_FFF0);
        let mut n = 0;
        d.drain_due(0x10, false, |_, _| n += 1); // age 32 < 40: not due
        assert_eq!(n, 0);
        d.drain_due(0x20, false, |_, _| n += 1); // age 48: due
        assert_eq!(n, 1);
    }

    #[test]
    fn drain_all_flushes_everything() {
        let mut d = d();
        d.decide(1, 1, 0, true, 10);
        d.decide(2, 2, 1, true, 11);
        let mut n = 0;
        d.drain_due(12, true, |_, _| n += 1);
        assert_eq!(n, 2);
        assert_eq!(d.next_delay(12), None);
    }

    #[test]
    fn drain_ids_releases_only_picked() {
        let mut d = d();
        d.decide(1, 1, 0, true, 10);
        d.decide(2, 2, 0, true, 11);
        let mut got = vec![];
        d.drain_ids(|id| id == 1, |vk, p| got.push((vk, p.up_time)));
        assert_eq!(got, vec![(1, 10)]);
        assert_eq!(act(d.decide(1, 1, 0, false, 12)), "pass"); // no pending, no history: no note
        assert_eq!(d.decide(1, 1, 0, false, 13).note, None);
        let o = d.decide(2, 2, 0, false, 12);
        assert_eq!(act(o), "drop");
    }
}
