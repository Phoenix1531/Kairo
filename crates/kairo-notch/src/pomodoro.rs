//! The Pomodoro timer: focus, then a break, round after round, a long break
//! every few rounds. Times are Unix milliseconds, passed in so it can be
//! tested without waiting.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Focus,
    ShortBreak,
    LongBreak,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Focus => "focus",
            Phase::ShortBreak => "short-break",
            Phase::LongBreak => "long-break",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Phase::Focus => "Focus",
            Phase::ShortBreak => "Short break",
            Phase::LongBreak => "Long break",
        }
    }
}

/// Lengths in minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lengths {
    pub focus: u32,
    pub short_break: u32,
    pub long_break: u32,
    /// Focus rounds before a long break.
    pub rounds: u32,
}

impl Lengths {
    fn of(&self, phase: Phase) -> i64 {
        let minutes = match phase {
            Phase::Focus => self.focus,
            Phase::ShortBreak => self.short_break,
            Phase::LongBreak => self.long_break,
        };
        i64::from(minutes.max(1)) * 60_000
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timer {
    pub phase: Phase,
    /// When the phase ends, while running.
    pub ends_at: Option<i64>,
    /// Time left while paused.
    pub left: i64,
    /// Focus rounds finished since the last long break.
    pub done: u32,
    /// Started at least once since the last reset.
    pub started: bool,
}

/// What happened when a phase ran out, to tell the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finished {
    pub was: Phase,
    pub next: Phase,
    /// The next phase started by itself (breaks do; focus waits for you).
    pub running: bool,
}

impl Timer {
    pub fn new(lengths: &Lengths) -> Timer {
        Timer { phase: Phase::Focus, ends_at: None, left: lengths.of(Phase::Focus), done: 0, started: false }
    }

    pub fn running(&self) -> bool {
        self.ends_at.is_some()
    }

    pub fn left_at(&self, now: i64) -> i64 {
        self.ends_at.map_or(self.left, |end| (end - now).max(0))
    }

    /// Start, or pause.
    pub fn toggle(&mut self, now: i64) {
        match self.ends_at.take() {
            Some(end) => self.left = (end - now).max(0),
            None => {
                self.ends_at = Some(now + self.left);
                self.started = true;
            }
        }
    }

    pub fn reset(&mut self, lengths: &Lengths) {
        *self = Timer::new(lengths);
    }

    /// Ends the phase now and moves on, as if it had run out.
    pub fn skip(&mut self, lengths: &Lengths, now: i64) -> Finished {
        self.advance(lengths, now)
    }

    /// Moves on if the phase has run out by `now`.
    pub fn tick(&mut self, lengths: &Lengths, now: i64) -> Option<Finished> {
        match self.ends_at {
            Some(end) if end <= now => Some(self.advance(lengths, end)),
            _ => None,
        }
    }

    fn advance(&mut self, lengths: &Lengths, at: i64) -> Finished {
        let was = self.phase;
        let next = match was {
            Phase::Focus => {
                self.done += 1;
                if self.done >= lengths.rounds.max(1) { Phase::LongBreak } else { Phase::ShortBreak }
            }
            Phase::LongBreak => {
                self.done = 0;
                Phase::Focus
            }
            Phase::ShortBreak => Phase::Focus,
        };
        self.phase = next;
        self.left = lengths.of(next);
        // Breaks start by themselves; the next focus waits until you're back.
        let running = next != Phase::Focus;
        self.ends_at = running.then_some(at + self.left);
        Finished { was, next, running }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const L: Lengths = Lengths { focus: 25, short_break: 5, long_break: 15, rounds: 2 };
    const MIN: i64 = 60_000;

    #[test]
    fn runs_pauses_and_cycles() {
        let mut t = Timer::new(&L);
        assert_eq!(t.left_at(0), 25 * MIN);
        t.toggle(0);
        assert_eq!(t.left_at(10 * MIN), 15 * MIN);
        t.toggle(10 * MIN);
        assert!(!t.running());
        assert_eq!(t.left_at(99 * MIN), 15 * MIN);
        t.toggle(20 * MIN);
        assert_eq!(t.tick(&L, 34 * MIN), None);
        let f = t.tick(&L, 36 * MIN).unwrap();
        assert_eq!(f, Finished { was: Phase::Focus, next: Phase::ShortBreak, running: true });
        // The break counts from when focus ended, not from the tick.
        assert_eq!(t.left_at(36 * MIN), 4 * MIN);
        let f = t.tick(&L, 40 * MIN).unwrap();
        assert_eq!((f.next, f.running), (Phase::Focus, false));
        assert_eq!(t.left_at(50 * MIN), 25 * MIN);
        t.toggle(50 * MIN);
        // Second round: a long break, then the count starts over.
        assert_eq!(t.skip(&L, 51 * MIN).next, Phase::LongBreak);
        assert_eq!(t.skip(&L, 52 * MIN).next, Phase::Focus);
        assert_eq!(t.done, 0);
        t.reset(&L);
        assert!(!t.started && !t.running());
    }
}
