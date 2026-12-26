//! Repeat modes, the shuffle toggle and next/previous navigation — same rules as
//! PlayerViewModel.Advance / PlayPrev, with shuffle split out of the repeat cycle.

use serde::{Deserialize, Serialize};

/// Variant names match the C# enum so a settings file stays readable the same way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    /// play through, then stop
    #[default]
    None,
    /// loop the queue one by one
    RepeatAll,
    /// repeat the current track
    RepeatOne,
    /// Legacy value: older settings files stored shuffle as a fourth repeat mode.
    /// Never kept in memory — loading turns it into shuffle = true and RepeatMode::None.
    #[serde(rename = "Shuffle")]
    LegacyShuffle,
}

impl RepeatMode {
    /// None -> RepeatAll -> RepeatOne -> None
    pub fn cycle(self) -> Self {
        match self {
            RepeatMode::None => RepeatMode::RepeatAll,
            RepeatMode::RepeatAll => RepeatMode::RepeatOne,
            RepeatMode::RepeatOne | RepeatMode::LegacyShuffle => RepeatMode::None,
        }
    }
}

/// Index of the track to play after the current one, or None to stop.
/// auto is true when the track ended by itself (RepeatOne only replays on auto-advance).
/// With shuffle on, the next track is a random other track; at the end of the list it keeps
/// going when repeat is All, otherwise it stops (manual "next" still jumps to a random track).
/// rng(n) returns a value in 0..n.
pub fn next_index(
    current: usize,
    len: usize,
    mode: RepeatMode,
    shuffle: bool,
    auto: bool,
    rng: &mut dyn FnMut(usize) -> usize,
) -> Option<usize> {
    if len == 0 || current >= len {
        return None;
    }
    let mode = if mode == RepeatMode::LegacyShuffle { RepeatMode::None } else { mode };
    if auto && mode == RepeatMode::RepeatOne {
        return Some(current);
    }
    if shuffle {
        if len == 1 {
            return if mode == RepeatMode::RepeatAll || !auto { Some(0) } else { None };
        }
        if auto && mode != RepeatMode::RepeatAll && current + 1 >= len {
            return None;
        }
        // Pick among the len-1 other tracks so the current one is never chosen.
        let mut n = rng(len - 1) % (len - 1);
        if n >= current {
            n += 1;
        }
        return Some(n);
    }
    let next = current + 1;
    if next >= len {
        if mode == RepeatMode::RepeatAll { Some(0) } else { None }
    } else {
        Some(next)
    }
}

/// Index of the previous track, or None to stay where we are.
pub fn prev_index(current: usize, len: usize, mode: RepeatMode, shuffle: bool) -> Option<usize> {
    if len == 0 || current >= len {
        return None;
    }
    if current == 0 {
        if mode == RepeatMode::RepeatAll || shuffle {
            Some(len - 1)
        } else {
            None
        }
    } else {
        Some(current - 1)
    }
}

/// Small xorshift PRNG (no external dependency needed for shuffle).
pub struct Rng(u64);

impl Rng {
    pub fn from_time() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self(nanos | 1)
    }

    pub fn below(&mut self, n: usize) -> usize {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x % n.max(1) as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zero(_: usize) -> usize {
        0
    }

    #[test]
    fn repeat_cycle_is_none_all_one() {
        let mut m = RepeatMode::None;
        let mut seen = vec![m];
        for _ in 0..3 {
            m = m.cycle();
            seen.push(m);
        }
        assert_eq!(seen, vec![RepeatMode::None, RepeatMode::RepeatAll, RepeatMode::RepeatOne, RepeatMode::None]);
        assert_eq!(RepeatMode::LegacyShuffle.cycle(), RepeatMode::None);
    }

    #[test]
    fn sequential_advance_stops_at_end_without_repeat() {
        assert_eq!(next_index(0, 3, RepeatMode::None, false, true, &mut zero), Some(1));
        assert_eq!(next_index(2, 3, RepeatMode::None, false, true, &mut zero), None);
        assert_eq!(next_index(2, 3, RepeatMode::RepeatOne, false, true, &mut zero), Some(2));
        // manual "next" in RepeatOne moves on
        assert_eq!(next_index(2, 3, RepeatMode::RepeatOne, false, false, &mut zero), None);
        assert_eq!(next_index(1, 3, RepeatMode::RepeatOne, false, false, &mut zero), Some(2));
    }

    #[test]
    fn repeat_all_wraps() {
        assert_eq!(next_index(2, 3, RepeatMode::RepeatAll, false, true, &mut zero), Some(0));
        assert_eq!(prev_index(0, 3, RepeatMode::RepeatAll, false), Some(2));
        assert_eq!(prev_index(0, 3, RepeatMode::None, false), None);
        assert_eq!(prev_index(0, 3, RepeatMode::RepeatOne, false), None);
        assert_eq!(prev_index(2, 3, RepeatMode::None, false), Some(1));
        assert_eq!(prev_index(0, 3, RepeatMode::None, true), Some(2));
    }

    #[test]
    fn shuffle_never_repeats_current_and_stays_in_range() {
        let mut rng = Rng(12345);
        for cur in 0..5 {
            for _ in 0..200 {
                let n = next_index(cur, 5, RepeatMode::RepeatAll, true, true, &mut |n| rng.below(n)).unwrap();
                assert!(n < 5 && n != cur);
            }
        }
        assert_eq!(next_index(0, 0, RepeatMode::None, true, true, &mut zero), None);
    }

    #[test]
    fn shuffle_with_every_repeat_mode() {
        // shuffle + no repeat: random while tracks remain, stop after the last one ends by itself
        let n = next_index(0, 3, RepeatMode::None, true, true, &mut zero).unwrap();
        assert!(n != 0 && n < 3);
        assert_eq!(next_index(2, 3, RepeatMode::None, true, true, &mut zero), None);
        // manual next at the end still picks a random track
        let n = next_index(2, 3, RepeatMode::None, true, false, &mut zero).unwrap();
        assert!(n != 2 && n < 3);
        // shuffle + repeat all: keeps going after the last track
        let n = next_index(2, 3, RepeatMode::RepeatAll, true, true, &mut zero).unwrap();
        assert!(n != 2 && n < 3);
        // shuffle + repeat one: auto end replays, manual next goes to a random other track
        assert_eq!(next_index(1, 3, RepeatMode::RepeatOne, true, true, &mut zero), Some(1));
        let n = next_index(1, 3, RepeatMode::RepeatOne, true, false, &mut zero).unwrap();
        assert!(n != 1 && n < 3);
        // single-track lists
        assert_eq!(next_index(0, 1, RepeatMode::RepeatAll, true, true, &mut zero), Some(0));
        assert_eq!(next_index(0, 1, RepeatMode::None, true, true, &mut zero), None);
        // legacy mode value behaves as no repeat
        assert_eq!(next_index(2, 3, RepeatMode::LegacyShuffle, false, true, &mut zero), None);
    }
}
