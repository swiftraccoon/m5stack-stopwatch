//! Local rules for one phone visit. Only a deliberate browser tap can cheer.

mod join;
pub use join::{Passphrase, ssid};

#[cfg(any(feature = "lan", test))]
pub mod network;

/// The watch shuts down its access point after two minutes of hosting.
pub const ROUND_MS: u64 = 120_000;
/// Keep a pet's reaction visible before accepting the next cheer.
pub const RECOVERY_MS: u64 = 1500;

/// Per-visit score and fixed deadline. Times are monotonic milliseconds.
pub struct Game {
    deadline: u64,
    next: u64,
    cheers: u16,
}

impl Game {
    /// Start timing when the player requests the access point.
    pub fn new(now: u64) -> Self {
        Self {
            deadline: now.saturating_add(ROUND_MS),
            next: now,
            cheers: 0,
        }
    }

    /// A tap at the deadline is already too late.
    pub fn expired(&self, now: u64) -> bool {
        now >= self.deadline
    }

    /// Whole seconds remaining for the browser countdown, rounded up.
    pub fn seconds(&self, now: u64) -> u64 {
        self.deadline.saturating_sub(now).div_ceil(1000)
    }

    /// Count one tap and tell the watch to play a reaction if ready.
    pub fn cheer(&mut self, now: u64) -> bool {
        if self.expired(now) || now < self.next {
            return false;
        }
        self.next = now.saturating_add(RECOVERY_MS);
        self.cheers += 1;
        true
    }

    /// Number of accepted cheers in this visit.
    pub fn cheers(&self) -> u16 {
        self.cheers
    }
}

/// Only these HTTP requests have handlers on the watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Page,
    State,
    Cheer,
    Unknown,
}

impl Request {
    /// The browser sends no body. Wait for the complete header before
    /// acting, even when the request line and final newline arrive separately.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let end = bytes.windows(4).position(|w| w == b"\r\n\r\n")?;
        if bytes.len() != end + 4 {
            return Some(Self::Unknown);
        }
        let Ok(header) = core::str::from_utf8(&bytes[..end]) else {
            return Some(Self::Unknown);
        };
        let mut lines = header.split("\r\n");
        let method = lines.next()?;
        let mut host = false;
        let mut tap = false;
        for line in lines {
            let Some((key, value)) = line.split_once(':') else {
                return Some(Self::Unknown);
            };
            let value = value.trim();
            if key.eq_ignore_ascii_case("Host") {
                if host || !matches!(value, "192.168.4.1" | "192.168.4.1:80") {
                    return Some(Self::Unknown);
                }
                host = true;
            } else if key.eq_ignore_ascii_case("X-Familiar") {
                if tap || value != "cheer" {
                    return Some(Self::Unknown);
                }
                tap = true;
            } else if key.eq_ignore_ascii_case("Transfer-Encoding")
                || key.eq_ignore_ascii_case("Content-Length") && value != "0"
                || key.eq_ignore_ascii_case("Origin") && value != "http://192.168.4.1"
            {
                return Some(Self::Unknown);
            }
        }
        Some(match method {
            "GET / HTTP/1.1" if host => Self::Page,
            "GET /state HTTP/1.1" if host => Self::State,
            "POST /cheer HTTP/1.1" if host && tap => Self::Cheer,
            _ => Self::Unknown,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;

    #[test]
    fn taps_cannot_extend_a_visit() {
        let start = 9_000;
        let mut game = Game::new(start);
        assert_eq!(game.seconds(start), 120);
        assert!(game.cheer(start));
        assert!(!game.cheer(start + RECOVERY_MS - 1));
        assert!(game.cheer(start + RECOVERY_MS));
        assert_eq!(game.seconds(start + ROUND_MS - 1), 1);
        assert_eq!(game.seconds(start + ROUND_MS), 0);
        assert!(!game.cheer(start + ROUND_MS));
        assert_eq!(game.cheers(), 2);
    }

    #[test]
    fn wait_for_a_complete_bodyless_tap() {
        let tap = b"POST /cheer HTTP/1.1\r\nHost: 192.168.4.1:80\r\nOrigin: http://192.168.4.1\r\nContent-Length: 0\r\nx-familiar: cheer\r\n\r\n";
        for end in 0..tap.len() {
            assert_eq!(Request::parse(&tap[..end]), None);
        }
        assert_eq!(Request::parse(tap), Some(Request::Cheer));
    }

    #[test]
    fn only_the_local_game_can_cheer() {
        for headers in [
            "",
            "X-Familiar: cheer\r\nOrigin: http://example.org\r\n",
            "X-Familiar: cheer\r\nHost: 192.168.4.1\r\n",
            "X-Familiar: cheer\r\nContent-Length: 1\r\n",
            "X-Familiar: cheer\r\nTransfer-Encoding: chunked\r\n",
        ] {
            let request = format!("POST /cheer HTTP/1.1\r\nHost: 192.168.4.1\r\n{headers}\r\n");
            assert_eq!(Request::parse(request.as_bytes()), Some(Request::Unknown));
        }
        for method in ["GET /cheer", "POST /other", "OPTIONS /cheer"] {
            let request =
                format!("{method} HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Familiar: cheer\r\n\r\n");
            assert_eq!(Request::parse(request.as_bytes()), Some(Request::Unknown));
        }
    }
}
