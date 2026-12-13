use super::*;
use ed25519_dalek::SigningKey;
use zeroize::Zeroizing;

fn lab(n: u8, build: u8) -> Identity {
    Identity::development([build; 32], &Zeroizing::new([n; 32])).unwrap()
}

fn certified(n: u8, build: u8, authority: u8) -> Identity {
    let issuer = SigningKey::from_bytes(&[authority; 32]);
    Identity::production(
        issuer.verifying_key().as_bytes(),
        [build; 32],
        &Zeroizing::new([n; 32]),
        identity::issue(&issuer, n, build),
    )
    .unwrap()
}

fn watch(id: Identity, nonce: u8, gift: Gift) -> Exchange {
    Exchange::new(
        0,
        id,
        Transport::EspNow,
        [nonce; 16],
        Species::Fox,
        Temperament::Shy,
        Some(gift),
    )
    .unwrap()
}

fn pair(a: Identity, b: Identity) -> (Exchange, Exchange) {
    (watch(a, 11, Gift::Berry), watch(b, 12, Gift::Firefly))
}

fn send(watch: &mut Exchange, at: u64) -> Frame {
    assert_eq!(watch.poll(at), Step::Send);
    *watch.frame()
}

fn round(a: &mut Exchange, b: &mut Exchange, at: u64, phase: u8) {
    let (left, right) = (send(a, at), send(b, at));
    assert_eq!((left[3], right[3]), (phase, phase));
    a.receive(at + 1, [2; 6], &right);
    b.receive(at + 1, [1; 6], &left);
}

#[test]
fn issuer_and_local_credential_are_checked_before_discovery() {
    let root = SigningKey::from_bytes(&[9; 32]);
    let issuer = root.verifying_key();
    let id = identity::issue(&root, 1, 3);
    let load = |n, build, cert| {
        Identity::production(
            issuer.as_bytes(),
            [build; 32],
            &Zeroizing::new([n; 32]),
            cert,
        )
    };
    assert!(load(1, 3, id).is_some());
    assert!(load(2, 3, id).is_none());
    assert!(load(1, 4, id).is_none());
    assert!(load(9, 3, identity::issue(&root, 9, 3)).is_none());
    for index in [0, 1, 2, 4, 8, 40, 72, 135] {
        let mut changed = id;
        changed[index] ^= 1;
        assert!(load(1, 3, changed).is_none());
    }
    assert!(Identity::development([0; 32], &Zeroizing::new([1; 32])).is_none());
    assert!(Identity::development([1; 32], &Zeroizing::new([0; 32])).is_none());
    assert!(issuer_key("").is_none());
    assert!(issuer_key(&"00".repeat(32)).is_none());
    assert!(issuer_key(&"é".repeat(32)).is_none());
    assert!(
        issuer_key("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a").is_some()
    );
}

#[test]
fn enrollment_and_the_signed_application_refer_to_one_device_and_release() {
    use ed25519_dalek::Signer;
    let issuer = SigningKey::from_bytes(&[9; 32]);
    let device = SigningKey::from_bytes(&[1; 32]);
    let root = issuer.verifying_key().to_bytes();
    let request = EnrollmentRequest::new(root, device.verifying_key().to_bytes(), [3; 32]).unwrap();
    let cert = request
        .certificate(issuer.sign(request.message()).to_bytes())
        .unwrap();
    assert_eq!(cert, identity::issue(&issuer, 1, 3));
    assert!(
        request
            .certificate(device.sign(request.message()).to_bytes())
            .is_none()
    );
    let me = certified(2, 3, 9);
    for index in [1, 2, 4] {
        let mut altered = cert;
        altered[index] ^= 1;
        let mut claim = request.message().to_vec();
        let start = claim.len() - 72;
        claim[start + index] ^= 1;
        altered[72..].copy_from_slice(&issuer.sign(&claim).to_bytes());
        assert!(me.peer(&altered).is_none());
    }
}

#[test]
fn both_parties_compare_the_build_and_wait_for_their_own_signed_receipt() {
    for (left, right, expected) in [
        (certified(1, 3, 9), certified(2, 3, 9), Match::Identical),
        (certified(1, 3, 9), certified(2, 4, 9), Match::Compatible),
        (lab(1, 3), lab(2, 3), Match::Development),
    ] {
        let (mut a, mut b) = pair(left, right);
        round(&mut a, &mut b, 0, HELLO);
        round(&mut a, &mut b, 200, PROOF);
        round(&mut a, &mut b, 400, RECEIPT);
        for (watch, gift) in [(&mut a, Gift::Firefly), (&mut b, Gift::Berry)] {
            assert_eq!(watch.poll(420), Step::Wait);
            let Step::Met(visit) = watch.poll(1100) else {
                panic!("missing receipt")
            };
            assert_eq!(visit.matched(), expected);
            assert_eq!(visit.details().2, Some(gift));
            assert_eq!(watch.poll(1200), Step::Wait);
        }
    }
}

#[test]
fn different_lab_builds_unapproved_issuers_and_reused_key_never_match() {
    for (left, right) in [
        (lab(1, 3), lab(2, 4)),
        (lab(1, 3), certified(2, 3, 9)),
        (certified(1, 3, 9), certified(2, 3, 8)),
        (certified(1, 3, 9), certified(1, 4, 9)),
    ] {
        let (mut a, mut b) = pair(left, right);
        round(&mut a, &mut b, 0, HELLO);
        for side in [&mut a, &mut b] {
            assert_eq!(side.poll(50), Step::Rejected);
            assert_eq!(side.poll(150), Step::Wait);
        }
    }
}

#[test]
fn a_signed_reply_can_cross_the_first_announcement_and_survive_duplicate_sends() {
    let (mut a, mut b) = pair(lab(1, 3), lab(2, 3));
    send(&mut a, 0);
    a.receive(10, [2; 6], &send(&mut b, 0));
    let proof = send(&mut a, 200);
    assert_eq!(proof, send(&mut a, 400));
    b.receive(410, [1; 6], &proof);
    b.receive(415, [1; 6], &proof);
    let reply = send(&mut b, 420);
    assert_eq!(reply[3], PROOF);
    a.receive(430, [2; 6], &reply);
    b.receive(460, [1; 6], &send(&mut a, 450));
    a.receive(480, [2; 6], &send(&mut b, 470));
    assert!(matches!(a.poll(1200), Step::Met(_)));
    assert!(matches!(b.poll(1200), Step::Met(_)));
}

#[test]
fn missing_or_late_receipts_never_finish_and_the_deadline_stays_fixed() {
    let (mut a, mut b) = pair(lab(1, 3), lab(2, 3));
    round(&mut a, &mut b, 0, HELLO);
    round(&mut a, &mut b, 200, PROOF);
    let receipt = send(&mut b, 400);
    send(&mut a, 400);
    a.receive(500, [3; 6], &receipt);
    assert_eq!(a.poll(1200), Step::Send);
    a.receive(SEARCH_MS - 1, [2; 6], &receipt);
    for side in [&mut a, &mut b] {
        assert_eq!(side.poll(SEARCH_MS), Step::Expired);
        assert_eq!(side.poll(SEARCH_MS + 1), Step::Wait);
    }
}

#[test]
fn old_frames_and_other_transports_do_not_claim_a_session() {
    let (mut a, mut b) = pair(lab(1, 3), lab(2, 3));
    round(&mut a, &mut b, 0, HELLO);
    let proof = send(&mut b, 200);
    let mut fresh = watch(lab(1, 3), 13, Gift::Berry);
    let mine = send(&mut fresh, 0);
    let mut wrong = mine;
    wrong[4] = Transport::Bluetooth as u8;
    wrong[8] = 8;
    for data in [&proof[..], &mine, &wrong, &proof[..16], &proof[..239]] {
        fresh.receive(300, [2; 6], data);
    }
    assert_eq!(send(&mut fresh, 500), mine);
    let mut retargeted = proof;
    retargeted[160..176].copy_from_slice(&mine[8..24]);
    fresh.receive(600, [2; 6], &retargeted);
    assert_eq!(fresh.poll(610), Step::Rejected);
}

#[test]
fn the_offer_and_the_phase_are_part_of_the_proof() {
    for index in [7, 176, 239] {
        let (mut a, mut b) = pair(lab(1, 3), lab(2, 3));
        let mine = send(&mut a, 0);
        send(&mut b, 0);
        b.receive(10, [1; 6], &mine);
        let mut proof = send(&mut b, 200);
        proof[index] ^= 1;
        a.receive(210, [2; 6], &proof);
        assert_eq!(a.poll(220), Step::Rejected);
    }

    let (mut a, mut b) = pair(lab(1, 3), lab(2, 3));
    round(&mut a, &mut b, 0, HELLO);
    let mut wrong = send(&mut b, 200);
    send(&mut a, 200);
    wrong[3] = RECEIPT;
    a.receive(210, [2; 6], &wrong);
    assert_eq!(a.poll(220), Step::Rejected);
}
