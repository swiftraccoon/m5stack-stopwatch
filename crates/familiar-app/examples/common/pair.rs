//! The previews pass through the same protocol as a pair of test watches.
use familiar_app::{Link, Session, Species};
use familiar_social::{
    nearby::Gift,
    verification::{Exchange, Identity, Step, Transport, VerifiedVisit},
};
use zeroize::Zeroizing;

pub fn visit(pet: &Session) -> VerifiedVisit {
    let mode = if pet.link() == Some(Link::Bluetooth) {
        Transport::Bluetooth
    } else {
        Transport::EspNow
    };
    let watch = |n, species, gift| {
        Exchange::new(
            0,
            Identity::development([1; 32], &Zeroizing::new([n; 32])).unwrap(),
            mode,
            [n; 16],
            species,
            pet.pet().temperament,
            gift,
        )
        .unwrap()
    };
    let mut a = watch(2, pet.pet().species, pet.offering());
    let mut b = watch(3, Species::Kitten, pet.offering().map(|_| Gift::Bloom));
    for now in [0, 250, 500] {
        assert_eq!(a.poll(now), Step::Send);
        assert_eq!(b.poll(now), Step::Send);
        let outgoing = *a.frame();
        a.receive(now + 1, [3; 6], b.frame());
        b.receive(now + 1, [2; 6], &outgoing);
    }
    let Step::Met(visit) = a.poll(3000) else {
        panic!("missing peer receipt")
    };
    visit
}
