//! Display policy for the watch. Panel register levels are not percentages.

/// One power sample. Source, voltage and charger status are independent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Supply {
    pub external: bool,
    pub battery_mv: Option<u16>,
    /// `Some(true)` while charging, `Some(false)` when idle, `None` if unknown.
    pub charging: Option<bool>,
}

impl Supply {
    /// Ignore missing batteries and implausible ADC readings.
    pub fn new(external: bool, battery_mv: Option<u16>) -> Self {
        Self {
            external,
            battery_mv: battery_mv.filter(|mv| (2500..=4500).contains(mv)),
            charging: None,
        }
    }

    /// Attach a charge indication sampled on external power. An idle charger
    /// alone cannot tell whether the battery is full.
    #[must_use]
    pub fn with_charging(mut self, charging: Option<bool>) -> Self {
        self.charging = charging.filter(|_| self.external);
        self
    }
}

/// Two consecutive low readings request a shorter display timeout. Hysteresis
/// keeps a sag during a sound or a bright frame from switching modes repeatedly.
#[derive(Default)]
pub struct Monitor {
    pub latest: Option<Supply>,
    low_count: u8,
}

impl Monitor {
    pub fn sample(&mut self, reading: Option<Supply>) {
        self.latest = reading;
        match reading {
            Some(Supply { external: true, .. }) => self.low_count = 0,
            Some(Supply {
                battery_mv: Some(mv),
                ..
            }) if mv <= 3500 => {
                self.low_count = (self.low_count + 1).min(2);
            }
            Some(Supply {
                battery_mv: Some(mv),
                ..
            }) if mv >= 3650 => self.low_count = 0,
            _ if !self.reserve() => self.low_count = 0,
            _ => {}
        }
    }

    pub const fn reserve(&self) -> bool {
        self.low_count == 2
    }
}

/// The renderer samples poses by time, independently of this presentation rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Active,
    Watching,
    Dim,
    Off,
}

impl Display {
    /// A cable never extends the timeout. Keep live play and its inputs smooth.
    pub const fn choose(idle_ms: u64, playing: bool, reserve: bool) -> Self {
        match idle_ms {
            _ if playing => Self::Active,
            120_000.. => Self::Off,
            30_000.. if reserve => Self::Off,
            30_000.. => Self::Dim,
            10_000.. if reserve => Self::Dim,
            10_000.. => Self::Watching,
            _ => Self::Active,
        }
    }

    /// Number of panel scans between renders. There is no scan clock while off.
    pub const fn scans(self) -> Option<u8> {
        match self {
            Self::Active => Some(1),
            Self::Watching => Some(2),
            Self::Dim => Some(4),
            Self::Off => None,
        }
    }

    /// Apply a gentle night cap when the clock is valid.
    pub const fn brightness(self, night: bool, reserve: bool) -> u8 {
        match self {
            Self::Off => 0,
            Self::Dim => 32,
            _ if reserve => 64,
            _ if night => 88,
            Self::Watching => 112,
            Self::Active => 144,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_power_and_voltage_cannot_establish_charging() {
        let cable = Supply::new(true, Some(4200));
        assert_eq!(cable.charging, None);
        assert_eq!(cable.with_charging(Some(false)).charging, Some(false));
        assert_eq!(cable.with_charging(Some(true)).charging, Some(true));
        assert_eq!(cable.with_charging(Some(true)).with_charging(None), cable);
        let pack = Supply::new(false, Some(3500));
        assert_eq!(pack.with_charging(Some(true)).charging, None);
    }

    #[test]
    fn games_keep_their_cadence_and_the_panel_goes_dark_even_on_usb() {
        let mut monitor = Monitor::default();
        monitor.sample(Some(Supply::new(true, Some(3260))));
        for (ms, expected) in [
            (0, Some(1)),
            (10_000, Some(2)),
            (30_000, Some(4)),
            (120_000, None),
        ] {
            assert_eq!(
                Display::choose(ms, false, monitor.reserve()).scans(),
                expected
            );
            assert_eq!(Display::choose(ms, true, false), Display::Active);
        }
        assert_eq!(Display::Active.brightness(true, false), 88);
    }

    #[test]
    fn reserve_ignores_a_single_dip_and_keeps_wake_available() {
        let mut monitor = Monitor::default();
        let sample = |mv| Some(Supply::new(false, Some(mv)));
        monitor.sample(sample(3460));
        monitor.sample(sample(3580));
        monitor.sample(sample(3420));
        assert!(!monitor.reserve());
        monitor.sample(sample(3490));
        assert!(monitor.reserve());
        assert_eq!(Display::choose(30_000, false, true), Display::Off);
        assert_eq!(Display::choose(0, false, true), Display::Active);
        monitor.sample(None);
        monitor.sample(sample(3610));
        assert!(monitor.reserve());
        monitor.sample(sample(3700));
        assert!(!monitor.reserve());
        assert_eq!(Supply::new(false, Some(0)).battery_mv, None);
    }
}
