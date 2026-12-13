//! Sizing estimates for a hypothetical duty cycle. The watch uses
//! [`crate::Display`] and [`crate::Monitor`] for its actual control loop.
//! Constant loads and a linear voltage scale cannot predict remaining
//! charge under load or determine when to stop charging.
/// Battery voltage when empty.
pub const BATTERY_EMPTY_MV: u16 = 3200;
/// Battery voltage when full.
pub const BATTERY_FULL_MV: u16 = 4200;
/// Voltage below which the pet sleeps to protect the cell.
pub const LOW_BATTERY_MV: u16 = 3300;
/// Active-mode budget estimate.
pub const ACTIVE_BUDGET_UW: u32 = 180_000;
/// Idle-mode budget estimate.
pub const IDLE_BUDGET_UW: u32 = 80_000;
/// Sleep-mode budget estimate.
pub const SLEEP_BUDGET_UW: u32 = 40;
/// Nominal battery energy in milliwatt-hours: 450 mAh at 3.7 V.
pub const BATTERY_MWH: u32 = 1665;

/// Operating mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMode {
    Active,
    Idle,
    Sleep,
}

/// Why the manager entered sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepReason {
    None,
    UserIdle,
    LowBattery,
}

/// Inputs used to choose a mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerInputs {
    pub battery_mv: u16,
    pub plugged: bool,
    pub user_active: bool,
    pub last_update_minutes: u32,
}

/// A chosen mode and its budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerDecision {
    pub mode: PowerMode,
    pub reason: SleepReason,
    pub update_interval_minutes: u16,
    pub brightness_percent: u8,
    pub estimated_uw: u32,
}

/// Current power state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerManager {
    pub mode: PowerMode,
    pub reason: SleepReason,
    pub battery_mv: u16,
    pub plugged: bool,
}

impl Default for PowerManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerManager {
    pub const fn new() -> Self {
        Self {
            mode: PowerMode::Active,
            reason: SleepReason::None,
            battery_mv: BATTERY_FULL_MV,
            plugged: false,
        }
    }

    /// Chooses a mode from inputs without mutating state.
    pub const fn decide(&self, inputs: PowerInputs) -> PowerDecision {
        if !inputs.plugged && inputs.battery_mv <= LOW_BATTERY_MV {
            return PowerDecision {
                mode: PowerMode::Sleep,
                reason: SleepReason::LowBattery,
                update_interval_minutes: 15,
                brightness_percent: 0,
                estimated_uw: SLEEP_BUDGET_UW,
            };
        }
        if !inputs.user_active {
            if inputs.last_update_minutes >= 5 {
                return PowerDecision {
                    mode: PowerMode::Sleep,
                    reason: SleepReason::UserIdle,
                    update_interval_minutes: 5,
                    brightness_percent: 0,
                    estimated_uw: SLEEP_BUDGET_UW,
                };
            }
            if inputs.last_update_minutes >= 2 {
                return PowerDecision {
                    mode: PowerMode::Idle,
                    reason: SleepReason::None,
                    update_interval_minutes: 2,
                    brightness_percent: 25,
                    estimated_uw: IDLE_BUDGET_UW,
                };
            }
        }
        PowerDecision {
            mode: PowerMode::Active,
            reason: SleepReason::None,
            update_interval_minutes: 1,
            brightness_percent: 100,
            estimated_uw: ACTIVE_BUDGET_UW,
        }
    }

    /// Applies a decision to the manager.
    pub fn apply(&mut self, decision: PowerDecision) -> Result<(), PowerError> {
        if decision.brightness_percent > 100 {
            return Err(PowerError::InvalidBrightness);
        }
        if decision.update_interval_minutes == 0 {
            return Err(PowerError::InvalidInterval);
        }
        self.mode = decision.mode;
        self.reason = decision.reason;
        Ok(())
    }
}

/// Power policy validation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerError {
    InvalidBrightness,
    InvalidInterval,
}

/// Linear battery percentage between empty and full, clamped to 0–100.
pub fn battery_percent(mv: u16) -> u8 {
    let clamped = mv.clamp(BATTERY_EMPTY_MV, BATTERY_FULL_MV);
    let span = u32::from(BATTERY_FULL_MV - BATTERY_EMPTY_MV);
    ((u32::from(clamped - BATTERY_EMPTY_MV) * 100) / span) as u8
}

/// Nominal runtime in hours for a constant load in milliwatts.
pub fn runtime_hours(load_mw: u32) -> f32 {
    BATTERY_MWH as f32 / load_mw as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_percent_clamps_and_interpolates() {
        assert_eq!(battery_percent(3100), 0);
        assert_eq!(battery_percent(BATTERY_EMPTY_MV), 0);
        assert_eq!(battery_percent(3700), 50);
        assert_eq!(battery_percent(BATTERY_FULL_MV), 100);
        assert_eq!(battery_percent(4300), 100);
    }

    #[test]
    fn external_power_does_not_force_a_lit_screen() {
        let manager = PowerManager::new();
        let decision = manager.decide(PowerInputs {
            battery_mv: BATTERY_EMPTY_MV,
            plugged: true,
            user_active: false,
            last_update_minutes: 30,
        });
        assert_eq!(decision.mode, PowerMode::Sleep);
        assert_eq!(decision.reason, SleepReason::UserIdle);
        assert_eq!(decision.brightness_percent, 0);
    }

    #[test]
    fn low_battery_sleeps_even_when_user_is_active() {
        let manager = PowerManager::new();
        let decision = manager.decide(PowerInputs {
            battery_mv: LOW_BATTERY_MV,
            plugged: false,
            user_active: true,
            last_update_minutes: 0,
        });
        assert_eq!(decision.mode, PowerMode::Sleep);
        assert_eq!(decision.reason, SleepReason::LowBattery);
        assert_eq!(decision.update_interval_minutes, 15);
        assert_eq!(decision.brightness_percent, 0);
        assert_eq!(decision.estimated_uw, SLEEP_BUDGET_UW);
    }

    #[test]
    fn idle_and_sleep_thresholds() {
        let manager = PowerManager::new();
        let idle = manager.decide(PowerInputs {
            battery_mv: 3700,
            plugged: false,
            user_active: false,
            last_update_minutes: 2,
        });
        assert_eq!(idle.mode, PowerMode::Idle);
        assert_eq!(idle.update_interval_minutes, 2);
        assert_eq!(idle.brightness_percent, 25);
        assert_eq!(idle.estimated_uw, IDLE_BUDGET_UW);

        let sleep = manager.decide(PowerInputs {
            battery_mv: 3700,
            plugged: false,
            user_active: false,
            last_update_minutes: 5,
        });
        assert_eq!(sleep.mode, PowerMode::Sleep);
        assert_eq!(sleep.reason, SleepReason::UserIdle);
        assert_eq!(sleep.update_interval_minutes, 5);
    }

    #[test]
    fn active_user_stays_active() {
        let manager = PowerManager::new();
        let decision = manager.decide(PowerInputs {
            battery_mv: 3700,
            plugged: false,
            user_active: true,
            last_update_minutes: 10,
        });
        assert_eq!(decision.mode, PowerMode::Active);
        assert_eq!(decision.update_interval_minutes, 1);
        assert_eq!(decision.brightness_percent, 100);
    }

    #[test]
    fn apply_updates_mode_and_reason() {
        let mut manager = PowerManager::new();
        let decision = manager.decide(PowerInputs {
            battery_mv: LOW_BATTERY_MV,
            plugged: false,
            user_active: false,
            last_update_minutes: 10,
        });
        manager.apply(decision).unwrap();
        assert_eq!(manager.mode, PowerMode::Sleep);
        assert_eq!(manager.reason, SleepReason::LowBattery);
        assert_eq!(manager.battery_mv, BATTERY_FULL_MV);
    }

    #[test]
    fn runtime_hours_matches_nominal_energy() {
        assert!((runtime_hours(140) - 11.892_857).abs() < 0.001);
        assert!((runtime_hours(100) - 16.65).abs() < 0.001);
    }

    #[test]
    fn apply_rejects_invalid_brightness_and_interval() {
        let mut manager = PowerManager::new();
        assert_eq!(
            manager.apply(PowerDecision {
                mode: PowerMode::Active,
                reason: SleepReason::None,
                update_interval_minutes: 1,
                brightness_percent: 101,
                estimated_uw: ACTIVE_BUDGET_UW,
            }),
            Err(PowerError::InvalidBrightness)
        );
        assert_eq!(
            manager.apply(PowerDecision {
                mode: PowerMode::Idle,
                reason: SleepReason::None,
                update_interval_minutes: 0,
                brightness_percent: 25,
                estimated_uw: IDLE_BUDGET_UW,
            }),
            Err(PowerError::InvalidInterval)
        );
    }
}
