//! Exercise both sides in RAM with fresh lab keys and no RF transmissions.
use super::{Gift, Pet, Step, Transport, development_exchange};
use esp_hal::time::Instant;

pub(super) fn paired(pet: &Pet) {
    let started = Instant::now();
    let ok = simulate(pet).is_some();
    crate::println!(
        "Mutual proof {ok}, two watches in {} ms",
        started.elapsed().as_millis()
    );
}

fn simulate(pet: &Pet) -> Option<()> {
    let mut a = development_exchange(0, pet, Some(Gift::Bloom), Transport::EspNow)?;
    let mut b = development_exchange(0, pet, Some(Gift::Berry), Transport::EspNow)?;
    for at in [0, 200, 400] {
        if a.poll(at) != Step::Send || b.poll(at) != Step::Send {
            return None;
        }
        let previous = *a.frame();
        a.receive(at + 1, [2; 6], b.frame());
        b.receive(at + 1, [1; 6], &previous);
    }
    let (Step::Met(left), Step::Met(right)) = (a.poll(1100), b.poll(1100)) else {
        return None;
    };
    (left.details().2 == Some(Gift::Berry) && right.details().2 == Some(Gift::Bloom)).then_some(())
}
