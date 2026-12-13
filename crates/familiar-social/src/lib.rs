#![no_std]
#![forbid(unsafe_code)]

//! Local-first social protocol for Familiar.
//!
//! [Mutual verification](verification) protects watch visits. The older
//! [16-byte protocol](nearby) and [v1 packets](Packet) remain available
//! for host compatibility tests.

#[cfg(test)]
extern crate std;

use familiar_core::{LifeStage, Mood, Pet, Temperament};

pub mod cheer;
pub mod nearby;
pub mod verification;

/// Fixed size of a version 1 [`Packet`].
pub const PACKET_SIZE: usize = 32;
/// Protocol magic bytes.
pub const MAGIC: [u8; 2] = [0x46, 0x50];
/// Version of the full signature and gift protocol.
pub const VERSION: u8 = 1;

/// Packet kind codes.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketKind {
    Signature = 0,
    Offer = 1,
    Accept = 2,
    Result = 3,
    Gift = 4,
}

/// Deterministic playdate outcome.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaydateOutcome {
    Sniff = 0,
    Chase = 1,
    Groom = 2,
    Gift = 3,
}

/// State of a local playdate session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaydateState {
    Idle,
    Offered,
    Accepted,
    Completed,
}

/// A pet's public social signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetSignature {
    pub seed: u32,
    pub stage: LifeStage,
    pub temperament: Temperament,
    pub mood: Mood,
    pub health: u8,
    pub bond: u16,
}

impl PetSignature {
    /// Builds a signature from the local pet state.
    pub fn from_pet(pet: &Pet) -> Self {
        Self {
            seed: pet.seed,
            stage: pet.stage,
            temperament: pet.temperament,
            mood: pet.mood,
            health: pet.health,
            bond: pet.bond,
        }
    }
}

/// A playdate invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaydateOffer {
    pub session_id: u32,
    pub sender: PetSignature,
    pub timestamp_minutes: u32,
}

/// A playdate acceptance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaydateAccept {
    pub session_id: u32,
    pub sender: PetSignature,
    pub timestamp_minutes: u32,
}

/// A deterministic playdate result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaydateResult {
    pub session_id: u32,
    pub outcome: PlaydateOutcome,
    pub joy_delta: u8,
    pub bond_delta: u8,
    pub gift_id: u8,
    pub item_id: u16,
    pub timestamp_minutes: u32,
}

/// A gift exchanged after a playdate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gift {
    pub sender_seed: u32,
    pub gift_id: u8,
    pub item_id: u16,
    pub timestamp_minutes: u32,
}

/// One wire packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packet {
    Signature(PetSignature),
    Offer(PlaydateOffer),
    Accept(PlaydateAccept),
    Result(PlaydateResult),
    Gift(Gift),
}

/// Encode failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    BufferTooSmall,
}

/// Decode failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    TooShort,
    BadMagic,
    BadVersion,
    BadChecksum,
    UnknownKind,
    InvalidValue,
}

impl Packet {
    /// Encodes this packet into a 32-byte buffer.
    pub fn encode(&self, out: &mut [u8]) -> Result<(), EncodeError> {
        if out.len() < PACKET_SIZE {
            return Err(EncodeError::BufferTooSmall);
        }

        let mut buffer = [0u8; PACKET_SIZE];
        buffer[0] = MAGIC[0];
        buffer[1] = MAGIC[1];
        buffer[2] = VERSION;

        match self {
            Self::Signature(signature) => {
                buffer[3] = PacketKind::Signature as u8;
                encode_signature(&mut buffer, *signature);
            }
            Self::Offer(offer) => {
                buffer[3] = PacketKind::Offer as u8;
                buffer[4..8].copy_from_slice(&offer.session_id.to_le_bytes());
                encode_signature(&mut buffer, offer.sender);
                buffer[24..28].copy_from_slice(&offer.timestamp_minutes.to_le_bytes());
            }
            Self::Accept(accept) => {
                buffer[3] = PacketKind::Accept as u8;
                buffer[4..8].copy_from_slice(&accept.session_id.to_le_bytes());
                encode_signature(&mut buffer, accept.sender);
                buffer[24..28].copy_from_slice(&accept.timestamp_minutes.to_le_bytes());
            }
            Self::Result(result) => {
                buffer[3] = PacketKind::Result as u8;
                buffer[4..8].copy_from_slice(&result.session_id.to_le_bytes());
                buffer[18] = result.outcome as u8;
                buffer[19] = result.joy_delta;
                buffer[20] = result.bond_delta;
                buffer[21] = result.gift_id;
                buffer[22..24].copy_from_slice(&result.item_id.to_le_bytes());
                buffer[24..28].copy_from_slice(&result.timestamp_minutes.to_le_bytes());
            }
            Self::Gift(gift) => {
                buffer[3] = PacketKind::Gift as u8;
                buffer[8..12].copy_from_slice(&gift.sender_seed.to_le_bytes());
                buffer[21] = gift.gift_id;
                buffer[22..24].copy_from_slice(&gift.item_id.to_le_bytes());
                buffer[24..28].copy_from_slice(&gift.timestamp_minutes.to_le_bytes());
            }
        }

        buffer[31] = crc8(&buffer[..31]);
        out[..PACKET_SIZE].copy_from_slice(&buffer);
        Ok(())
    }

    /// Decodes a fixed-size packet.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        if bytes.len() < PACKET_SIZE {
            return Err(DecodeError::TooShort);
        }
        if bytes[0] != MAGIC[0] || bytes[1] != MAGIC[1] {
            return Err(DecodeError::BadMagic);
        }
        if bytes[2] != VERSION {
            return Err(DecodeError::BadVersion);
        }
        if bytes[31] != crc8(&bytes[..31]) {
            return Err(DecodeError::BadChecksum);
        }

        let session_id = read_u32(bytes, 4);
        let timestamp_minutes = read_u32(bytes, 24);
        match bytes[3] {
            kind if kind == PacketKind::Signature as u8 => {
                Ok(Self::Signature(decode_signature(bytes)?))
            }
            kind if kind == PacketKind::Offer as u8 => Ok(Self::Offer(PlaydateOffer {
                session_id,
                sender: decode_signature(bytes)?,
                timestamp_minutes,
            })),
            kind if kind == PacketKind::Accept as u8 => Ok(Self::Accept(PlaydateAccept {
                session_id,
                sender: decode_signature(bytes)?,
                timestamp_minutes,
            })),
            kind if kind == PacketKind::Result as u8 => Ok(Self::Result(PlaydateResult {
                session_id,
                outcome: decode_outcome(bytes[18])?,
                joy_delta: bytes[19],
                bond_delta: bytes[20],
                gift_id: bytes[21],
                item_id: read_u16(bytes, 22),
                timestamp_minutes,
            })),
            kind if kind == PacketKind::Gift as u8 => Ok(Self::Gift(Gift {
                sender_seed: read_u32(bytes, 8),
                gift_id: bytes[21],
                item_id: read_u16(bytes, 22),
                timestamp_minutes,
            })),
            _ => Err(DecodeError::UnknownKind),
        }
    }
}

/// A local playdate session driven by offer, accept, and result packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaydateSession {
    pub session_id: u32,
    pub offer: PetSignature,
    pub accept: Option<PetSignature>,
    pub timestamp_minutes: u32,
    pub state: PlaydateState,
}

impl PlaydateSession {
    /// Starts an offered session.
    pub const fn new(session_id: u32, offer: PetSignature, timestamp_minutes: u32) -> Self {
        Self {
            session_id,
            offer,
            accept: None,
            timestamp_minutes,
            state: PlaydateState::Offered,
        }
    }

    /// Accepts an offer and produces the accept packet.
    pub fn accept(&mut self, accept: PetSignature) -> Result<Packet, PlaydateError> {
        if self.state != PlaydateState::Offered {
            return Err(PlaydateError::NotOffered);
        }
        self.accept = Some(accept);
        self.state = PlaydateState::Accepted;
        Ok(Packet::Accept(PlaydateAccept {
            session_id: self.session_id,
            sender: accept,
            timestamp_minutes: self.timestamp_minutes,
        }))
    }

    /// Completes the session with a deterministic outcome packet.
    pub fn finish(&mut self) -> Result<Packet, PlaydateError> {
        if self.state != PlaydateState::Accepted {
            return Err(PlaydateError::NotAccepted);
        }
        let accept = self.accept.ok_or(PlaydateError::NotAccepted)?;
        let outcome = outcome_for(self.offer, accept);
        let (joy_delta, bond_delta) = joy_bond_for(outcome);
        let gift_id = gift_id_for(self.offer.seed, accept.seed, self.session_id);
        self.state = PlaydateState::Completed;
        Ok(Packet::Result(PlaydateResult {
            session_id: self.session_id,
            outcome,
            joy_delta,
            bond_delta,
            gift_id,
            item_id: item_id_for(gift_id),
            timestamp_minutes: self.timestamp_minutes,
        }))
    }
}

/// Playdate state transition failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaydateError {
    NotOffered,
    NotAccepted,
}

/// Deterministic outcome from the two temperaments.
pub const fn outcome_for(offer: PetSignature, accept: PetSignature) -> PlaydateOutcome {
    outcome_for_temperaments(offer.temperament, accept.temperament)
}

const fn outcome_for_temperaments(offer: Temperament, accept: Temperament) -> PlaydateOutcome {
    match (offer, accept) {
        (Temperament::Playful, Temperament::Playful) => PlaydateOutcome::Chase,
        (Temperament::Affectionate, Temperament::Affectionate) => PlaydateOutcome::Groom,
        (Temperament::Shy, Temperament::Shy) => PlaydateOutcome::Sniff,
        _ => PlaydateOutcome::Gift,
    }
}

/// Joy and bond deltas for an outcome.
pub const fn joy_bond_for(outcome: PlaydateOutcome) -> (u8, u8) {
    match outcome {
        PlaydateOutcome::Sniff => (4, 1),
        PlaydateOutcome::Chase => (8, 2),
        PlaydateOutcome::Groom => (6, 3),
        PlaydateOutcome::Gift => (5, 2),
    }
}

/// Deterministic gift identifier from seeds and session.
pub const fn gift_id_for(offer_seed: u32, accept_seed: u32, session_id: u32) -> u8 {
    ((offer_seed ^ accept_seed ^ session_id) & 0x07) as u8
}

/// Stable item identifier for a gift.
pub const fn item_id_for(gift_id: u8) -> u16 {
    gift_id as u16 + 1
}

fn encode_signature(buffer: &mut [u8], signature: PetSignature) {
    buffer[8..12].copy_from_slice(&signature.seed.to_le_bytes());
    buffer[12] = stage_code(signature.stage);
    buffer[13] = temperament_code(signature.temperament);
    buffer[14] = mood_code(signature.mood);
    buffer[15] = signature.health;
    buffer[16..18].copy_from_slice(&signature.bond.to_le_bytes());
}

fn decode_signature(bytes: &[u8]) -> Result<PetSignature, DecodeError> {
    Ok(PetSignature {
        seed: read_u32(bytes, 8),
        stage: decode_stage(bytes[12])?,
        temperament: decode_temperament(bytes[13])?,
        mood: decode_mood(bytes[14])?,
        health: bytes[15],
        bond: read_u16(bytes, 16),
    })
}

const fn stage_code(stage: LifeStage) -> u8 {
    match stage {
        LifeStage::Egg => 0,
        LifeStage::Baby => 1,
        LifeStage::Child => 2,
        LifeStage::Teen => 3,
        LifeStage::Adult => 4,
    }
}

const fn decode_stage(code: u8) -> Result<LifeStage, DecodeError> {
    match code {
        0 => Ok(LifeStage::Egg),
        1 => Ok(LifeStage::Baby),
        2 => Ok(LifeStage::Child),
        3 => Ok(LifeStage::Teen),
        4 => Ok(LifeStage::Adult),
        _ => Err(DecodeError::InvalidValue),
    }
}

const fn temperament_code(temperament: Temperament) -> u8 {
    match temperament {
        Temperament::Shy => 0,
        Temperament::Affectionate => 1,
        Temperament::Playful => 2,
    }
}

const fn decode_temperament(code: u8) -> Result<Temperament, DecodeError> {
    match code {
        0 => Ok(Temperament::Shy),
        1 => Ok(Temperament::Affectionate),
        2 => Ok(Temperament::Playful),
        _ => Err(DecodeError::InvalidValue),
    }
}

const fn mood_code(mood: Mood) -> u8 {
    match mood {
        Mood::Happy => 0,
        Mood::Content => 1,
        Mood::Hungry => 2,
        Mood::Sleepy => 3,
        Mood::Dirty => 4,
        Mood::Sick => 5,
        Mood::Sad => 6,
    }
}

const fn decode_mood(code: u8) -> Result<Mood, DecodeError> {
    match code {
        0 => Ok(Mood::Happy),
        1 => Ok(Mood::Content),
        2 => Ok(Mood::Hungry),
        3 => Ok(Mood::Sleepy),
        4 => Ok(Mood::Dirty),
        5 => Ok(Mood::Sick),
        6 => Ok(Mood::Sad),
        _ => Err(DecodeError::InvalidValue),
    }
}

const fn decode_outcome(code: u8) -> Result<PlaydateOutcome, DecodeError> {
    match code {
        0 => Ok(PlaydateOutcome::Sniff),
        1 => Ok(PlaydateOutcome::Chase),
        2 => Ok(PlaydateOutcome::Groom),
        3 => Ok(PlaydateOutcome::Gift),
        _ => Err(DecodeError::InvalidValue),
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn crc8(bytes: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &byte in bytes {
        crc ^= byte;
        for _ in 0..8 {
            if crc & 0x80 != 0 {
                crc = (crc << 1) ^ 0x07;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use std::vec;

    use familiar_core::{LifeStage, Mood, Pet, Temperament};

    use super::*;

    fn signature(seed: u32, temperament: Temperament) -> PetSignature {
        PetSignature {
            seed,
            stage: LifeStage::Baby,
            temperament,
            mood: Mood::Happy,
            health: 90,
            bond: 12,
        }
    }

    fn roundtrip(packet: Packet) -> Packet {
        let mut bytes = [0u8; PACKET_SIZE];
        packet.encode(&mut bytes).unwrap();
        Packet::decode(&bytes).unwrap()
    }

    #[test]
    fn packet_size_and_magic_are_fixed() {
        assert_eq!(PACKET_SIZE, 32);
        assert_eq!(MAGIC, [0x46, 0x50]);
    }

    #[test]
    fn signature_packet_roundtrips() {
        let packet = Packet::Signature(signature(7, Temperament::Affectionate));
        assert_eq!(roundtrip(packet), packet);
    }

    #[test]
    fn offer_and_accept_packets_roundtrip() {
        let offer = Packet::Offer(PlaydateOffer {
            session_id: 0x0102_0304,
            sender: signature(7, Temperament::Shy),
            timestamp_minutes: 42,
        });
        assert_eq!(roundtrip(offer), offer);

        let accept = Packet::Accept(PlaydateAccept {
            session_id: 0x0102_0304,
            sender: signature(9, Temperament::Playful),
            timestamp_minutes: 43,
        });
        assert_eq!(roundtrip(accept), accept);
    }

    #[test]
    fn result_and_gift_packets_roundtrip() {
        let result = Packet::Result(PlaydateResult {
            session_id: 0x0102_0304,
            outcome: PlaydateOutcome::Chase,
            joy_delta: 8,
            bond_delta: 2,
            gift_id: 3,
            item_id: 4,
            timestamp_minutes: 44,
        });
        assert_eq!(roundtrip(result), result);

        let gift = Packet::Gift(Gift {
            sender_seed: 7,
            gift_id: 3,
            item_id: 4,
            timestamp_minutes: 45,
        });
        assert_eq!(roundtrip(gift), gift);
    }

    #[test]
    fn checksum_rejects_mutated_payload() {
        let packet = Packet::Signature(signature(7, Temperament::Shy));
        let mut bytes = [0u8; PACKET_SIZE];
        packet.encode(&mut bytes).unwrap();
        bytes[12] = 0xFF;
        assert_eq!(Packet::decode(&bytes), Err(DecodeError::BadChecksum));
    }

    #[test]
    fn malformed_headers_are_rejected() {
        let packet = Packet::Signature(signature(7, Temperament::Shy));
        let mut bytes = [0u8; PACKET_SIZE];
        packet.encode(&mut bytes).unwrap();

        bytes[0] = 0x00;
        assert_eq!(Packet::decode(&bytes), Err(DecodeError::BadMagic));

        let mut bytes = [0u8; PACKET_SIZE];
        packet.encode(&mut bytes).unwrap();
        bytes[2] = 2;
        assert_eq!(Packet::decode(&bytes), Err(DecodeError::BadVersion));

        let mut bytes = [0u8; PACKET_SIZE];
        packet.encode(&mut bytes).unwrap();
        bytes[3] = 9;
        bytes[31] = crc8(&bytes[..31]);
        assert_eq!(Packet::decode(&bytes), Err(DecodeError::UnknownKind));

        assert_eq!(Packet::decode(&bytes[..8]), Err(DecodeError::TooShort));
    }

    #[test]
    fn invalid_wire_values_are_rejected() {
        let packet = Packet::Signature(signature(7, Temperament::Shy));
        let mut bytes = [0u8; PACKET_SIZE];
        packet.encode(&mut bytes).unwrap();
        bytes[12] = 9;
        bytes[31] = crc8(&bytes[..31]);
        assert_eq!(Packet::decode(&bytes), Err(DecodeError::InvalidValue));
    }

    #[test]
    fn playdate_state_machine_completes_deterministically() {
        let offer = signature(7, Temperament::Shy);
        let accept = signature(9, Temperament::Shy);
        let mut session = PlaydateSession::new(0x0102_0304, offer, 42);
        assert_eq!(session.state, PlaydateState::Offered);
        assert!(session.accept(accept).is_ok());
        assert_eq!(session.state, PlaydateState::Accepted);
        let packet = session.finish().unwrap();
        assert_eq!(session.state, PlaydateState::Completed);
        assert_eq!(
            Packet::decode(&{
                let mut bytes = [0u8; PACKET_SIZE];
                packet.encode(&mut bytes).unwrap();
                bytes
            }),
            Ok(packet)
        );
        match packet {
            Packet::Result(result) => {
                assert_eq!(result.outcome, PlaydateOutcome::Sniff);
                assert_eq!(result.joy_delta, 4);
                assert_eq!(result.bond_delta, 1);
                assert_eq!(result.item_id, item_id_for(result.gift_id));
            }
            _ => panic!("expected result packet"),
        }
    }

    #[test]
    fn playdate_rejects_out_of_order_transitions() {
        let mut session = PlaydateSession::new(1, signature(7, Temperament::Shy), 0);
        assert_eq!(session.finish(), Err(PlaydateError::NotAccepted));
        session.accept(signature(9, Temperament::Shy)).unwrap();
        assert_eq!(
            session.accept(signature(9, Temperament::Shy)),
            Err(PlaydateError::NotOffered)
        );
    }

    #[test]
    fn outcome_is_deterministic_and_seeded_gift_is_stable() {
        let offer = signature(7, Temperament::Playful);
        let accept = signature(9, Temperament::Playful);
        assert_eq!(outcome_for(offer, accept), PlaydateOutcome::Chase);
        assert_eq!(outcome_for(offer, accept), outcome_for(offer, accept));
        assert_eq!(gift_id_for(7, 9, 42), gift_id_for(7, 9, 42));
    }

    #[test]
    fn signature_from_pet_carries_seed_and_stage() {
        let mut pet = Pet::new(7);
        pet.hatch();
        let signature = PetSignature::from_pet(&pet);
        assert_eq!(signature.seed, 7);
        assert_eq!(signature.stage, LifeStage::Baby);
        assert_eq!(signature.temperament, Temperament::Affectionate);
        assert_eq!(signature.mood, pet.mood);
    }

    #[test]
    fn encode_rejects_short_buffer() {
        let mut bytes = vec![0; PACKET_SIZE - 1];
        assert_eq!(
            Packet::Signature(signature(7, Temperament::Shy)).encode(&mut bytes),
            Err(EncodeError::BufferTooSmall)
        );
    }
}
