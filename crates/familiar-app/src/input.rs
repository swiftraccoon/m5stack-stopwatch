//! Translate a home gesture into a single command when it commits.

use familiar_core::CareAction;

pub(crate) const ACTIONS: [(CareAction, u16, u16); 4] = [
    (CareAction::Feed, 39, 66),
    (CareAction::Rest, 193, 66),
    (CareAction::Clean, 39, 166),
    (CareAction::Play, 193, 166),
];

const DEBOUNCE_MS: u64 = 25;
const HOLD_MS: u64 = 600;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Keys {
    A,
    B,
    Both,
}

#[derive(Default)]
enum Gesture {
    #[default]
    Idle,
    Press(Keys, u64),
    Touch(Option<CareAction>),
    Jump,
    Label(Label),
    Panel(Label),
    Visitor(u16, u16),
    Consumed,
}

#[derive(Default)]
pub(crate) struct Controls {
    gesture: Gesture,
    released_at: Option<u64>,
    details_until: u64,
    start_y: Option<u16>,
}

/// A jump awards play immediately. Starting a game defers care until it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Care(CareAction),
    StartStarcatch,
    Select(Label),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Label {
    Trails,
    Picnic,
    Closet,
    Prompt,
    Details,
    Nest,
    Talk,
    Friends,
}

fn label_at(point: (u16, u16)) -> Option<Label> {
    match point {
        (5..=44, 94..=138) => Some(Label::Picnic),
        (188..=227, 94..=138) => Some(Label::Trails),
        (60..=172, 8..=39) => Some(Label::Closet),
        (64..=168, 182..=196) => Some(Label::Prompt),
        (90..=142, 210..=223) => Some(Label::Friends),
        (68..=164, 197..=223) => Some(Label::Details),
        _ => None,
    }
}

impl Controls {
    pub fn showing_details(&self, now_ms: u64) -> bool {
        now_ms < self.details_until
    }

    pub fn show_details(&mut self, now_ms: u64) {
        self.details_until = now_ms.saturating_add(6000);
    }

    fn close_details(&mut self) {
        self.details_until = 0;
    }

    /// Do not interpret a held menu control as an action on the home screen.
    pub fn consume(&mut self) {
        self.gesture = Gesture::Consumed;
        self.released_at = None;
        self.close_details();
    }

    /// Drop an unconfirmed tap while preserving a button press or held key.
    pub(crate) fn cancel_touch(&mut self) {
        if matches!(
            self.gesture,
            Gesture::Touch(_)
                | Gesture::Panel(_)
                | Gesture::Label(_)
                | Gesture::Visitor(..)
                | Gesture::Jump
        ) {
            self.gesture = Gesture::Idle;
        }
    }

    /// The first input owns the gesture until all inputs have been released
    /// for one debounce interval. Coordinates use the 233 × 233 render grid.
    pub(crate) fn update(
        &mut self,
        now_ms: u64,
        a: bool,
        b: bool,
        touch: Option<(u16, u16)>,
        visitor: bool,
    ) -> Option<Command> {
        use Command::{Care, Select, StartStarcatch};

        let keys = match (a, b) {
            (true, true) => Some(Keys::Both),
            (true, false) => Some(Keys::A),
            (false, true) => Some(Keys::B),
            _ => None,
        };
        if let Some(released) = self.released_at
            && now_ms.saturating_sub(released) >= DEBOUNCE_MS
        {
            self.gesture = Gesture::Idle;
        }
        if keys.is_none() && touch.is_none() {
            self.released_at.get_or_insert(now_ms);
        } else {
            self.released_at = None;
        }

        match self.gesture {
            Gesture::Idle => {
                self.gesture = match (keys, touch) {
                    (Some(key), _) => {
                        self.close_details();
                        Gesture::Press(key, now_ms)
                    }
                    // Consume the entire dismissing tap, even if the view
                    // would have timed out before the finger lifts.
                    (None, Some((x @ 54..=178, 174..=196))) if self.showing_details(now_ms) => {
                        self.close_details();
                        Gesture::Panel(if x < 120 { Label::Nest } else { Label::Talk })
                    }
                    (None, Some(_)) if self.showing_details(now_ms) => {
                        self.close_details();
                        Gesture::Consumed
                    }
                    (None, Some(point)) => {
                        if let Some(label) = label_at(point) {
                            self.gesture = Gesture::Label(label);
                            return None;
                        }
                        let action = hit_test(point);
                        if visitor && action.is_none() {
                            self.gesture = Gesture::Visitor(point.0, point.1);
                            return None;
                        }
                        self.start_y = (action == Some(CareAction::Pet)).then_some(point.1);
                        Gesture::Touch(action)
                    }
                    _ => Gesture::Idle,
                };
            }
            Gesture::Press(pressed, since) => {
                let duration = now_ms.saturating_sub(since);
                if keys == Some(Keys::Both) && pressed != Keys::Both {
                    // Count the hold from the arrival of the second key.
                    self.gesture = Gesture::Press(Keys::Both, now_ms);
                } else if duration >= HOLD_MS {
                    self.gesture = Gesture::Consumed;
                    return Some(Care(match pressed {
                        Keys::A => CareAction::Clean,
                        Keys::B | Keys::Both => CareAction::Rest,
                    }));
                } else if keys != Some(pressed) {
                    if keys.is_none() && duration < DEBOUNCE_MS {
                        self.gesture = Gesture::Idle;
                        return None;
                    }
                    self.gesture = Gesture::Consumed;
                    return match (pressed, keys) {
                        (Keys::A, None) => Some(Care(CareAction::Feed)),
                        (Keys::B, None) => Some(StartStarcatch),
                        _ => None,
                    };
                }
            }
            // Keep the original hit point even as the guest flies away.
            Gesture::Visitor(x, y) => match touch {
                None => {
                    self.gesture = Gesture::Consumed;
                    return Some(Select(Label::Friends));
                }
                Some((px, py)) if x.abs_diff(px) > 16 || y.abs_diff(py) > 16 => {
                    self.gesture = Gesture::Consumed;
                }
                _ => {}
            },
            Gesture::Panel(label) => match touch {
                None => {
                    self.gesture = Gesture::Consumed;
                    return Some(Select(label));
                }
                Some((54..=119, 174..=196)) if label == Label::Nest => {}
                Some((120..=178, 174..=196)) if label == Label::Talk => {}
                _ => self.gesture = Gesture::Consumed,
            },
            Gesture::Label(label) => match touch {
                None => {
                    self.gesture = Gesture::Consumed;
                    return Some(Select(label));
                }
                Some(point) if label_at(point) != Some(label) => self.gesture = Gesture::Consumed,
                _ => {}
            },
            Gesture::Jump => {
                if touch.is_none() {
                    self.gesture = Gesture::Consumed;
                    return Some(Care(CareAction::Play));
                }
            }
            Gesture::Touch(action) => {
                let Some(point) = touch else {
                    self.gesture = Gesture::Consumed;
                    return action.map(|action| match action {
                        CareAction::Play => StartStarcatch,
                        _ => Care(action),
                    });
                };
                // A stroke across the pet takes priority over icons. An icon
                // tap must stay inside the same target throughout the touch.
                let hit = hit_test(point);
                if self
                    .start_y
                    .is_some_and(|y| y.saturating_sub(point.1) >= 42)
                {
                    self.gesture = Gesture::Jump;
                } else if hit == Some(CareAction::Pet) {
                    self.gesture = Gesture::Touch(hit);
                } else if action != Some(CareAction::Pet) && hit != action {
                    self.gesture = Gesture::Touch(None);
                }
            }
            Gesture::Consumed => {}
        }
        None
    }
}

fn hit_test((x, y): (u16, u16)) -> Option<CareAction> {
    let inside = |cx, cy, radius| {
        let dx = x.abs_diff(cx);
        let dy = y.abs_diff(cy);
        dx <= radius && dy <= radius && dx * dx + dy * dy <= radius * radius
    };
    if inside(116, 116, 65) {
        return Some(CareAction::Pet);
    }
    ACTIONS
        .into_iter()
        .find(|&(_, x, y)| inside(x, y, 18))
        .map(|(action, _, _)| action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Command::{Care, StartStarcatch};

    #[test]
    fn key_bounce_is_ignored_and_short_presses_fire_on_release() {
        for (a, b, action) in [
            (true, false, Care(CareAction::Feed)),
            (false, true, StartStarcatch),
        ] {
            let mut controls = Controls::default();
            assert_eq!(controls.update(0, a, b, None, false), None);
            assert_eq!(controls.update(5, false, false, None, false), None);
            assert_eq!(controls.update(10, a, b, None, false), None);
            assert_eq!(
                controls.update(100, false, false, None, false),
                Some(action)
            );
            assert_eq!(controls.update(110, a, b, None, false), None);
            assert_eq!(controls.update(115, false, false, None, false), None);
            assert_eq!(controls.update(200, a, b, None, false), None);
            assert_eq!(
                controls.update(300, false, false, None, false),
                Some(action)
            );
        }
    }

    #[test]
    fn hold_fires_once_without_a_short_press_on_release() {
        for (a, b, action) in [
            (true, false, Care(CareAction::Clean)),
            (false, true, Care(CareAction::Rest)),
        ] {
            let mut controls = Controls::default();
            assert_eq!(controls.update(0, a, b, None, false), None);
            assert_eq!(controls.update(HOLD_MS - 1, a, b, None, false), None);
            assert_eq!(controls.update(HOLD_MS, a, b, None, false), Some(action));
            assert_eq!(controls.update(1500, a, b, None, false), None);
            assert_eq!(controls.update(1600, false, false, None, false), None);
        }
    }

    #[test]
    fn chord_requires_both_keys_held_and_suppresses_single_actions() {
        for (duration, expected) in [(100, None), (HOLD_MS, Some(Care(CareAction::Rest)))] {
            let mut controls = Controls::default();
            assert_eq!(controls.update(0, true, false, None, false), None);
            assert_eq!(controls.update(500, true, true, None, false), None);
            assert_eq!(
                controls.update(500 + duration, true, true, None, false),
                expected
            );
            assert_eq!(
                controls.update(510 + duration, false, true, None, false),
                None
            );
            assert_eq!(controls.update(2000, false, false, None, false), None);
        }
    }

    #[test]
    fn icon_taps_use_circular_targets_and_cancel_on_drag() {
        for (action, x, y) in ACTIONS {
            assert_eq!(hit_test((x + 18, y)), Some(action));
            assert_eq!(hit_test((x + 18, y + 1)), None);
            let mut controls = Controls::default();
            assert_eq!(controls.update(0, false, false, Some((x, y)), false), None);
            let command = if action == CareAction::Play {
                StartStarcatch
            } else {
                Care(action)
            };
            assert_eq!(
                controls.update(50, false, false, None, false),
                Some(command)
            );
            assert_eq!(
                controls.update(100, false, false, Some((x, y)), false),
                None
            );
            assert_eq!(
                controls.update(150, false, false, Some((0, 0)), false),
                None
            );
            assert_eq!(controls.update(200, false, false, None, false), None);
        }
        assert_eq!(hit_test((u16::MAX, u16::MAX)), None);
    }

    #[test]
    fn a_stroke_over_the_pet_and_an_overlapping_key_count_as_one_action() {
        let mut controls = Controls::default();
        assert_eq!(
            controls.update(0, false, false, Some((39, 66)), false),
            None
        );
        assert_eq!(
            controls.update(50, false, false, Some((116, 116)), false),
            None
        );
        assert_eq!(
            controls.update(100, true, false, Some((193, 166)), false),
            None
        );
        assert_eq!(
            controls.update(150, true, false, None, false),
            Some(Care(CareAction::Pet))
        );
        assert_eq!(controls.update(800, true, false, None, false), None);
        assert_eq!(controls.update(850, false, false, None, false), None);
    }
}
