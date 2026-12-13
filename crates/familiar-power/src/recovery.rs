//! Count closely spaced failed starts without wearing the flash.

const MARKER: u32 = 0x4657_4400;
const LIMIT: u8 = 3;

/// Fault count carried across watchdog resets and panics in one power cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failures(u8);

impl Failures {
    /// Power-on and explicit resets always give the app a fresh start.
    /// Retained memory can contain arbitrary bits after power loss.
    pub fn after_reset(retained: u32, fault: bool) -> Self {
        let count = retained.wrapping_sub(MARKER);
        Self(if !fault {
            0
        } else if count <= u32::from(LIMIT) {
            count as u8 + 1
        } else {
            1
        })
    }

    /// A repeated failure within recovery itself must skip panel setup.
    pub fn skip_panel(self) -> bool {
        self.0 > LIMIT
    }

    /// Hold off normal startup until a physical retry.
    pub fn recovery(self) -> bool {
        self.0 >= LIMIT
    }

    /// Store only in volatile, reset-retained hardware memory.
    pub fn retained(self) -> u32 {
        MARKER + u32::from(self.0.min(LIMIT))
    }

    /// Clear the history after a minute of successful service.
    pub fn needs_clear(self, healthy_ms: u64) -> bool {
        self.0 != 0 && !self.recovery() && healthy_ms >= 60_000
    }

    /// Count including the most recent reset.
    pub fn count(self) -> u8 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_faults_pause_startup_and_a_fourth_skips_the_display() {
        let mut failures = Failures::after_reset(0, false);
        for expected in 1..=6 {
            failures = Failures::after_reset(failures.retained(), true);
            assert_eq!(failures.count(), expected.min(4));
            assert_eq!(failures.recovery(), expected >= 3);
            assert_eq!(failures.skip_panel(), expected >= 4);
        }
        assert_eq!(Failures::after_reset(failures.retained(), false).count(), 0);
    }

    #[test]
    fn random_retained_data_does_not_force_recovery() {
        for word in [0, u32::MAX, MARKER - 1, MARKER + 4] {
            let first = Failures::after_reset(word, true);
            assert_eq!(first.count(), 1);
            assert!(!first.needs_clear(59_999));
            assert!(first.needs_clear(60_000));
        }
    }
}
