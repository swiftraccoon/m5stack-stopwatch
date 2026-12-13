//! Watch controls and a single unclaimed find from a quiet stretch.
//! Supply changes never award anything. Only a tap can collect the find.

use familiar_core::Species;
use familiar_power::{Display, Monitor, Supply};
use familiar_social::{PlaydateOutcome, nearby::SEARCH_MS};

use crate::Session;
use familiar_mind::Context;

mod links;
mod phone;
#[cfg(test)]
mod tests;
mod view;
use familiar_social::nearby::Gift;
use links::Connections;
pub use links::Link;

pub(super) use view::{draw, prompt, show_find};

const GROW_MS: u64 = 5 * 60_000;
const COOLDOWN_MS: u64 = 30 * 60_000;
const REVIEW_MS: u64 = 15_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Find {
    Blossom,
    Berry,
    Firefly,
    Moth,
}

impl Find {
    fn context(self) -> Context {
        match self {
            Self::Berry => Context::Berry,
            Self::Blossom => Context::Bloom,
            Self::Moth => Context::Moth,
            Self::Firefly => Context::Firefly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Visit {
    outcome: PlaydateOutcome,
    species: Species,
    gift: Option<Find>,
    verification: familiar_social::verification::Match,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Settings,
    Talk,
    Beat,
    Invite,
    Listening(u64),
    Activities,
    Links,
    Gift(Link),
    Searching(u64, Link, Option<Gift>),
    Hosting(u64),
    Review(u64, Visit),
    Together(Visit, u8),
    Notice(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Blow,
    Beat,
    Teach,
    Repeat,
    Topic(u16),
    Listen,
    Audio,
    Haptics,
    Nearby,
    Activities,
    Row(u16),
    Rest,
    JoinMethod,
    Accept,
    Back,
}

impl Button {
    fn at(page: Page, (x, y): (u16, u16)) -> Self {
        match (page, x, y) {
            (Page::Review(..), 60..=172, 142..=167) => Self::Accept,
            (Page::Hosting(_), 53..=109, 170..=196) => Self::JoinMethod,
            (Page::Talk, 54..=178, 54..=81) => Self::Topic(0),
            (Page::Talk, 54..=178, 84..=149) => Self::Topic(1 + (y - 84) / 22),
            (Page::Talk, 54..=114, 151..=172) => Self::Audio,
            (Page::Talk, 118..=178, 151..=172) => Self::Beat,
            (Page::Beat, 54..=178, 108..=135) => Self::Teach,
            (Page::Beat, 54..=178, 136..=165) => Self::Repeat,
            (Page::Settings, 60..=172, 84..=107) => Self::Audio,
            (Page::Settings, 60..=172, 108..=131) => Self::Haptics,
            (Page::Settings, 52..=113, 132..=157) => Self::Blow,
            (Page::Settings, 119..=180, 132..=157) => Self::Nearby,
            (Page::Settings, 54..=178, 158..=173) => Self::Activities,
            (Page::Activities | Page::Links | Page::Gift(_), 54..=178, 61..=167) => {
                Self::Row((y - 61) / 27)
            }
            (Page::Settings, 54..=128, 174..=196) => Self::Rest,
            (Page::Invite, 66..=166, 114..=146) => Self::Listen,
            _ => Self::Back,
        }
    }
}

#[derive(Default)]
pub(super) struct Nest {
    power: Monitor,
    pub(super) page: Page,
    fireflies: Option<u64>,
    pub(super) resting: bool,
    celebration: Option<(Find, u64)>,
    links: Connections,
    ambient: bool,
    next_visit: u64,
    minute: Option<u16>,
    dark_since: Option<u64>,
    away_since: Option<u64>,
    last_sample: Option<u64>,
    moth: bool,
    ready: Option<Find>,
    next_grow: u64,
    pub(super) open: bool,
    pub(super) held: bool,
    pressed: Option<Button>,
    audio: bool,
    haptics: bool,
}

impl Nest {
    pub(super) fn reset_pet(mut self) -> Self {
        self.ready = None;
        self.links.keepsake = None;
        self.close();
        self.fireflies = None;
        self.celebration = None;
        self.resting = false;
        self.dark_since = None;
        self.away_since = None;
        self.moth = false;
        self
    }
    pub(super) fn close(&mut self) {
        self.open = false;
        self.page = Page::Settings;
        self.links.phone = None;
        self.pressed = None;
        self.held = false;
    }

    pub(super) fn available(&self) -> bool {
        self.ready.is_some()
    }

    fn night(&self) -> bool {
        self.minute.is_some_and(|m| !(7 * 60..21 * 60).contains(&m))
    }

    fn find(&self) -> Find {
        if self.night() {
            Find::Firefly
        } else if self.power.latest.is_some_and(|s| !s.external) {
            Find::Berry
        } else {
            Find::Blossom
        }
    }

    pub(super) fn cancel(&mut self) {
        self.pressed = None;
    }
}

impl Session {
    /// Update the watch from a fresh PMIC reading and validated local clock.
    /// Missing telemetry never implies a low battery or midnight.
    pub fn observe_watch(&mut self, supply: Option<Supply>, minute_of_day: Option<u16>) {
        // Track consecutive healthy readings, never plug transitions. Two
        // missed 30 s polls are enough to break an otherwise stale streak.
        let nest = &mut self.nest;
        let mobile =
            supply.is_some_and(|s| !s.external && s.battery_mv.is_some_and(|mv| mv >= 3650));
        if !mobile || nest.last_sample.is_none_or(|at| self.now_ms - at > 60_000) {
            nest.away_since = None;
        }
        if mobile {
            nest.away_since.get_or_insert(self.now_ms);
        }
        nest.last_sample = Some(self.now_ms);
        nest.power.sample(supply);
        if nest.power.reserve() && matches!(nest.page, Page::Review(..)) {
            nest.page = Page::Notice("POWER SAVE");
            nest.cancel();
        }
        nest.minute = minute_of_day.filter(|&m| m < 24 * 60);
    }

    /// Time shown by the watch, when the local calendar is trustworthy.
    pub fn local_minute(&self) -> Option<u16> {
        self.nest.minute
    }

    /// Show a dark clock only on an unattended portrait.
    pub fn ambient(&self) -> bool {
        self.nest.ambient
            && !self.nest.open
            && !self.companion_active()
            && self.play.home()
            && self.pet.alive
            && self.display().0 == Display::Dim
    }

    /// Reserve pauses optional sensors and radio work.
    pub fn power_saving(&self) -> bool {
        self.nest.power.reserve()
    }

    /// Current display cadence and raw panel brightness.
    pub fn display(&self) -> (Display, u8) {
        if self.nest.resting {
            return (Display::Off, 0);
        }
        let reserve = self.nest.power.reserve();
        let idle = self.now_ms - self.last_activity;
        let state = if self.link() == Some(Link::Phone) && idle >= 10_000 {
            Display::Dim
        } else {
            Display::choose(idle, !self.play.home(), reserve)
        };
        (state, state.brightness(self.nest.night(), reserve))
    }

    /// Confirm an actual panel transition. No timer runs during a failed blank.
    pub fn screen_off(&mut self, off: bool) {
        let nest = &mut self.nest;
        if off {
            nest.dark_since.get_or_insert(self.now_ms);
        } else if let Some(since) = nest.dark_since.take()
            && self.pet.alive
            && nest.ready.is_none()
            && self.now_ms.saturating_sub(since.max(nest.next_grow)) >= GROW_MS
        {
            let away = nest
                .away_since
                .is_some_and(|start| self.now_ms - start >= GROW_MS)
                && nest
                    .last_sample
                    .is_some_and(|at| self.now_ms - at <= 30_000);
            nest.ready = Some(if away { Find::Moth } else { nest.find() });
        }
    }

    /// Permit RTC timer wakes after three uninterrupted minutes in the dark.
    pub fn extended_rest(&self) -> bool {
        self.nest
            .dark_since
            .is_some_and(|t| self.now_ms - t >= 180_000)
            && self.display().0 == Display::Off
            && !self.companion_active()
    }

    /// Audio and vibration are opt-in per boot. Suppress both in reserve mode.
    pub fn feedback_enabled(&self) -> (bool, bool) {
        if self.nest.power.reserve() {
            (false, false)
        } else {
            (self.nest.audio, self.nest.haptics)
        }
    }

    /// Night scenery requires a valid local clock.
    pub fn night(&self) -> bool {
        self.nest.night()
    }

    /// Milliseconds since the fireflies arrived.
    pub fn fireflies(&self) -> Option<u64> {
        self.nest
            .fireflies
            .map(|start| self.now_ms - start)
            .filter(|age| *age < 10_000)
    }

    pub(super) fn can_play(&self) -> bool {
        self.nest.open && self.pet.alive && !self.pet.asleep && !self.nest.power.reserve()
    }

    pub(super) fn open_talk(&mut self) {
        if !self.pet.asleep {
            self.nest.open = true;
            self.nest.page = Page::Talk;
        }
        self.controls.consume();
    }

    /// Accept one short local amplitude reading after explicit confirmation.
    pub fn listening(&self) -> bool {
        self.can_play()
            && matches!(self.nest.page, Page::Listening(start) if self.now_ms - start < 900)
    }

    /// A puff invites a swarm. Keep neither the peak nor the samples.
    pub fn hear(&mut self, peak: u8) {
        if !self.listening() {
            return;
        }
        if peak >= 4 {
            self.nest.fireflies = Some(self.now_ms);
            self.experience(Context::Firefly);
            self.motion.greet(self.now_ms);
            self.nest.close();
            self.controls.consume();
        } else {
            self.nest.page = Page::Notice("TOO QUIET");
        }
    }

    /// Request power only during an active search.
    pub fn searching_nearby(&self) -> bool {
        self.can_play()
            && matches!(self.nest.page, Page::Searching(start, link, _)
                if self.nest.links.enabled(link) && self.now_ms - start < SEARCH_MS)
    }

    fn accept_visit(&mut self) {
        let Page::Review(_, visit) = self.nest.page else {
            return;
        };
        let before = self.pet.progress.stars;
        if self.now_ms >= self.nest.next_visit {
            self.nest.next_visit = self.now_ms.saturating_add(COOLDOWN_MS);
            self.grant(false, 3);
        }
        let earned = (self.pet.progress.stars - before) as u8;
        self.nest.page = Page::Together(visit, earned);
        self.experience(Context::Friend);
        if let Some(find) = visit.gift {
            self.nest.links.keepsake = Some(find);
            self.nest.celebration = Some((find, self.now_ms));
            self.experience(find.context());
        }
        self.last_activity = self.now_ms;
        self.motion.greet(self.now_ms);
    }

    /// Stop requesting radio power if discovery fails.
    pub fn nearby_failed(&mut self) {
        if self.link().is_some() {
            self.nest.links.phone = None;
            self.nest.page = Page::Notice("RADIO BUSY");
        }
    }

    pub(super) fn collect_find(&mut self) -> bool {
        if self.pet.asleep {
            return false;
        }
        let Some(find) = self.nest.ready.take() else {
            return false;
        };
        self.experience(find.context());
        self.nest.moth = find == Find::Moth;
        self.nest.celebration = Some((find, self.now_ms));
        if find == Find::Firefly {
            self.nest.fireflies = Some(self.now_ms);
        }
        self.nest.next_grow = self.now_ms.saturating_add(COOLDOWN_MS - GROW_MS);
        let before = self.pet.progress.stars;
        let unlock = self.grant(false, 3);
        let earned = (self.pet.progress.stars - before) as u8;
        self.play.reward = (earned > 0).then_some((self.now_ms, unlock, earned));
        self.motion.greet(self.now_ms);
        true
    }

    pub(super) fn nest_input(&mut self, a: bool, b: bool, touch: Option<(u16, u16)>) {
        let can_play = self.can_play();
        if self.trick_input(a || b || touch.is_some()) {
            return;
        }
        let nest = &mut self.nest;
        match nest.page {
            Page::Hosting(start) if !can_play || self.now_ms - start >= links::PHONE_MS => {
                nest.links.phone = None;
                nest.page = Page::Notice("WI-FI OFF");
                nest.cancel();
                self.last_activity = self.now_ms;
            }
            Page::Searching(start, _, _) if !can_play || self.now_ms - start >= SEARCH_MS => {
                nest.page = Page::Notice("NO FRIEND YET");
                nest.cancel();
            }
            Page::Review(start, _) if !can_play || self.now_ms - start >= REVIEW_MS => {
                nest.page = Page::Notice("VISIT ENDED");
                nest.cancel();
            }
            Page::Listening(start) if !can_play || self.now_ms - start >= 900 => {
                nest.page = Page::Notice("TRY AGAIN");
                nest.cancel();
            }
            _ => {}
        }
        if !matches!(nest.page, Page::Hosting(_)) && self.now_ms - self.last_activity >= 20_000 {
            nest.close();
            self.controls.consume();
            return;
        }
        let target = match (a, b, touch) {
            (false, false, Some(point)) => Some(Button::at(nest.page, point)),
            (true, false, None) | (false, true, None) => Some(Button::Back),
            _ => None,
        };
        if a || b || touch.is_some() {
            if !nest.held {
                nest.pressed = target;
            } else if target != nest.pressed {
                nest.cancel();
            }
            nest.held = true;
            return;
        }
        nest.held = false;
        match nest.pressed.take() {
            Some(Button::Topic(row)) => {
                let event = if row == 0 {
                    Context::Hello
                } else if let Some((event, _)) = self.memory(usize::from(row - 1)) {
                    event
                } else {
                    return;
                };
                self.nest.close();
                self.controls.consume();
                self.say(event, row != 0);
            }
            Some(Button::Beat) if can_play => self.show_claps(),
            Some(Button::Teach) if can_play => self.start_claps(true),
            Some(Button::Repeat) if can_play => self.start_claps(false),
            Some(Button::Beat | Button::Repeat | Button::Teach) => {}
            Some(Button::JoinMethod) => {
                if let Some(phone) = &mut nest.links.phone {
                    phone.toggle();
                }
            }
            Some(Button::Audio) => nest.audio = !nest.audio,
            Some(Button::Haptics) => nest.haptics = !nest.haptics,
            Some(Button::Blow) if can_play => nest.page = Page::Invite,
            Some(Button::Listen) if can_play => nest.page = Page::Listening(self.now_ms),
            Some(Button::Nearby) if can_play && nest.links.available() => nest.page = Page::Links,
            Some(Button::Accept) => self.accept_visit(),
            Some(Button::Blow | Button::Listen | Button::Nearby) => {}
            Some(Button::Rest) => {
                nest.close();
                nest.resting = true;
                self.controls.consume();
            }
            Some(Button::Activities) => nest.page = Page::Activities,
            Some(Button::Row(row)) => self.choose_row(row),
            Some(Button::Back) if nest.page == Page::Beat => nest.page = Page::Talk,
            Some(Button::Back) if nest.page == Page::Talk => {
                nest.close();
                self.controls.consume();
            }
            Some(Button::Back) if nest.page != Page::Settings => {
                nest.links.phone = None;
                nest.page = Page::Settings;
            }
            Some(Button::Back) => {
                nest.close();
                self.controls.consume();
            }
            None => {}
        }
    }
}
