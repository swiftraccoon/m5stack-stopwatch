//! One ESP-NOW session. Dropping the search also cancels its pending send.

use core::task::Poll;

use familiar_social::verification::{Exchange, Step};

// Shorter than the protocol's 110 ms minimum retry interval.
const SEND_TIMEOUT_MS: u64 = 100;

pub(super) trait Radio {
    type Error;

    fn send_status(&mut self) -> Poll<Result<(), Self::Error>>;
    fn broadcast(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
    fn receive_one(&mut self, now: u64, exchange: &mut Exchange) -> bool;
}

#[derive(Debug)]
pub(super) enum Error<E> {
    Send(E),
    Timeout,
}

pub(super) struct Search<R> {
    radio: R,
    exchange: Exchange,
    send_deadline: u64,
}

impl<R: Radio> Search<R> {
    pub(super) fn new(radio: R, exchange: Exchange) -> Self {
        Self {
            radio,
            exchange,
            send_deadline: 0,
        }
    }

    /// Poll once per update. On any error the caller must drop this session.
    pub(super) fn poll(&mut self, now: u64) -> Result<Step, Error<R::Error>> {
        // Only one callback can be outstanding. Return to the main loop while
        // it is pending so input, power reserve and the search deadline win.
        match self.radio.send_status() {
            Poll::Pending if now < self.send_deadline => return Ok(Step::Wait),
            Poll::Pending => return Err(Error::Timeout),
            Poll::Ready(result) => result.map_err(Error::Send)?,
        }
        for _ in 0..4 {
            if !self.radio.receive_one(now, &mut self.exchange) {
                break;
            }
        }
        let action = self.exchange.poll(now);
        if action == Step::Send {
            self.radio
                .broadcast(self.exchange.frame())
                .map_err(Error::Send)?;
            self.send_deadline = now.saturating_add(SEND_TIMEOUT_MS);
        }
        Ok(action)
    }
}
