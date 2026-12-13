//! The session requests one transport at a time. Only a released menu
//! selection can start a link, and no radio events count outside that page.

use familiar_core::Species;
use familiar_social::{
    PlaydateOutcome,
    nearby::Gift,
    verification::{Match, Transport, VerifiedVisit},
};

use super::{Find, Page, Session, Visit};

pub(super) use familiar_social::cheer::ROUND_MS as PHONE_MS;

/// Physical transport requested by the player, if available on this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Playdate,
    Bluetooth,
    Phone,
}

#[derive(Default)]
pub(super) struct Connections {
    certified: bool,
    esp_now: bool,
    bluetooth: bool,
    wifi: bool,
    pub phone: Option<super::phone::Join>,
    pub keepsake: Option<Find>,
    pub cheered: Option<u64>,
}

impl Connections {
    pub(super) fn available(&self) -> bool {
        self.esp_now || self.bluetooth || self.wifi
    }

    pub(super) fn enabled(&self, link: Link) -> bool {
        match link {
            Link::Playdate => self.esp_now,
            Link::Bluetooth => self.bluetooth,
            Link::Phone => self.wifi,
        }
    }
}

impl Session {
    /// Enable ESP-NOW playdates and gift swaps.
    pub fn enable_nearby(&mut self) {
        self.nest.links.esp_now = true;
    }

    /// Enable ESP-NOW plus the selected Bluetooth and phone activities.
    pub fn enable_links(&mut self, bluetooth: bool, wifi: bool) {
        self.enable_nearby();
        self.nest.links.bluetooth = bluetooth;
        self.nest.links.wifi = wifi;
    }

    /// Require an issuer-certified pair for every watch reward.
    pub fn enable_certified_visits(&mut self) {
        self.enable_phone_only();
        self.nest.links.certified = true;
        self.enable_nearby();
    }

    /// Offer only Wi-Fi Cheer. Discard any unfinished watch-to-watch visit.
    pub fn enable_phone_only(&mut self) {
        let nest = &mut self.nest;
        nest.links.esp_now = false;
        nest.links.bluetooth = false;
        nest.links.wifi = true;
        if matches!(
            nest.page,
            Page::Gift(_) | Page::Searching(..) | Page::Review(..)
        ) {
            nest.page = Page::Links;
            nest.cancel();
        }
    }

    pub(super) fn choose_row(&mut self, row: u16) {
        let can_play = self.can_play();
        let now = self.now_ms;
        let nest = &mut self.nest;
        match nest.page {
            Page::Activities if row == 3 => nest.ambient = !nest.ambient,
            Page::Activities if can_play => {
                nest.close();
                self.controls.consume();
                match row {
                    0 => self.start_walk(),
                    1 => self.start_rock(),
                    2 => self.start_balance(),
                    _ => {}
                }
            }
            Page::Links if can_play => {
                nest.page = match row {
                    0 if nest.links.esp_now => Page::Searching(now, Link::Playdate, None),
                    1 if nest.links.esp_now => Page::Gift(Link::Playdate),
                    2 if nest.links.bluetooth => Page::Gift(Link::Bluetooth),
                    3 if nest.links.wifi => {
                        nest.links.cheered = None;
                        Page::Hosting(now)
                    }
                    _ => return,
                };
            }
            Page::Gift(link) if can_play && nest.links.enabled(link) => {
                let Some(&gift) = [Gift::Bloom, Gift::Berry, Gift::Firefly].get(usize::from(row))
                else {
                    return;
                };
                nest.page = Page::Searching(now, link, Some(gift));
            }
            _ => {}
        }
    }

    /// Poll this even when leaving the menu, so a cancellation frees the radio.
    pub fn link(&self) -> Option<Link> {
        match self.nest.page {
            Page::Searching(_, link, _) if self.searching_nearby() => Some(link),
            Page::Hosting(start)
                if self.nest.links.wifi && self.can_play() && self.now_ms - start < PHONE_MS =>
            {
                Some(Link::Phone)
            }
            _ => None,
        }
    }

    /// A copy of the selected flower, fruit or firefly for this search.
    pub fn offering(&self) -> Option<Gift> {
        match self.nest.page {
            Page::Searching(_, _, offer) if self.searching_nearby() => offer,
            _ => None,
        }
    }

    /// A verified exchange can open the review screen exactly once. Only a
    /// fresh tap on ACCEPT can grant stars, a keepsake or memories.
    pub fn verified_visit(&mut self, visit: VerifiedVisit) {
        let link = match visit.transport() {
            Transport::EspNow => Link::Playdate,
            Transport::Bluetooth => Link::Bluetooth,
        };
        if self.link() != Some(link) || visit.offered() != self.offering() {
            return;
        }
        let matched = visit.matched();
        if self.nest.links.certified != matches!(matched, Match::Identical | Match::Compatible) {
            self.verification_failed();
            return;
        }
        let (outcome, species, gift) = visit.details();
        self.review_visit(outcome, species, gift, matched);
    }

    /// Stop the search without creating a visit or awarding a gift.
    pub fn verification_failed(&mut self) {
        if self.searching_nearby() {
            self.nest.cancel();
            self.nest.page = Page::Notice("CHECK FAILED");
        }
    }

    fn review_visit(
        &mut self,
        outcome: PlaydateOutcome,
        species: Species,
        gift: Option<Gift>,
        verification: Match,
    ) {
        if !self.searching_nearby() || self.offering().is_some() != gift.is_some() {
            return;
        }
        let received = gift.map(|gift| match gift {
            Gift::Bloom => Find::Blossom,
            Gift::Berry => Find::Berry,
            Gift::Firefly => Find::Firefly,
        });
        let visit = Visit {
            outcome,
            species,
            gift: received,
            verification,
        };
        // Keep `held` set until release. A contact that began during discovery
        // cannot press a button that has just appeared under the finger.
        self.nest.cancel();
        self.nest.page = Page::Review(self.now_ms, visit);
        self.last_activity = self.now_ms;
    }

    #[cfg(test)]
    pub(super) fn meet(&mut self, outcome: PlaydateOutcome, species: Species) {
        self.exchange(outcome, species, None);
    }

    #[cfg(test)]
    pub(super) fn exchange(
        &mut self,
        outcome: PlaydateOutcome,
        species: Species,
        gift: Option<Gift>,
    ) {
        assert!(!self.nest.links.certified);
        self.review_visit(outcome, species, gift, Match::Development);
    }

    /// Display the temporary join details only while hosting.
    pub fn phone_ready(&mut self, suffix: u16, code: familiar_social::cheer::Passphrase) {
        if self.link() == Some(Link::Phone) {
            self.nest.links.phone = Some(super::phone::Join::new(suffix, code));
        }
    }

    /// A browser cheer lights the watch and animates the pet. It cannot
    /// change care, grant stars, or extend the access point deadline.
    pub fn cheer(&mut self) {
        if self.link() == Some(Link::Phone)
            && self.nest.links.phone.is_some()
            && self
                .nest
                .links
                .cheered
                .is_none_or(|t| self.now_ms - t >= familiar_social::cheer::RECOVERY_MS)
        {
            self.nest.links.cheered = Some(self.now_ms);
            self.experience(familiar_mind::Context::Hello);
            self.last_activity = self.now_ms;
            self.motion.greet(self.now_ms);
        }
    }
}
