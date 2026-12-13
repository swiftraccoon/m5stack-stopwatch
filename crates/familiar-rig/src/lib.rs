#![no_std]
#![forbid(unsafe_code)]

//! The skeleton shared by the host mesh tools and the watch's animation code.
//! The baker writes a one-byte joint ID. The app build resolves that ID once,
//! so the watch animates named joints without loading the asset parser.

use core::ops::Index;

pub use familiar_core::Species;

/// File shared by the baker and the app build for each playable species.
pub const fn asset_file(species: Species) -> &'static str {
    match species {
        Species::Fox => "familiar.fpet",
        Species::Kitten => "kitten.fpet",
    }
}

/// Bone IDs in the FAMMESH1 pet rig. Left is negative X in the front view.
/// Keep these discriminants stable across models and existing asset files.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum Joint {
    Body = 0,
    Mouth = 1,
    LeftEye = 2,
    RightEye = 3,
    LeftEar = 4,
    RightEar = 5,
    LeftFoot = 6,
    RightFoot = 7,
    LeftArm = 8,
    RightArm = 9,
    Tail = 10,
    Head = 11,
}

impl Joint {
    /// Asset order for looking up IDs and building pivot tables.
    pub const ALL: [Self; 12] = [
        Self::Body,
        Self::Mouth,
        Self::LeftEye,
        Self::RightEye,
        Self::LeftEar,
        Self::RightEar,
        Self::LeftFoot,
        Self::RightFoot,
        Self::LeftArm,
        Self::RightArm,
        Self::Tail,
        Self::Head,
    ];

    /// The two eyes, including their white catchlights.
    pub const fn is_eye(self) -> bool {
        matches!(self, Self::LeftEye | Self::RightEye)
    }

    /// Whether a point moves with the head after its own local animation.
    pub const fn follows_head(self) -> bool {
        match self {
            Self::Mouth
            | Self::LeftEye
            | Self::RightEye
            | Self::LeftEar
            | Self::RightEar
            | Self::Head => true,
            Self::Body
            | Self::LeftFoot
            | Self::RightFoot
            | Self::LeftArm
            | Self::RightArm
            | Self::Tail => false,
        }
    }
}

/// Model-space joint centers for one pet mesh, in [`Joint::ALL`] order.
pub struct Pivots(pub [[f32; 3]; Joint::ALL.len()]);

impl Index<Joint> for Pivots {
    type Output = [f32; 3];

    fn index(&self, joint: Joint) -> &Self::Output {
        &self.0[joint as usize]
    }
}

/// Maximum number of projected vertices on the watch stack.
pub const MAX_VERTICES: usize = 800;
/// Maximum triangle count per pet, excluding accessories.
pub const MAX_FACES: usize = 1200;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_asset_id_selects_its_own_pivot() {
        let pivots = Pivots(core::array::from_fn(|i| [i as f32; 3]));
        for (id, joint) in Joint::ALL.into_iter().enumerate() {
            assert_eq!(joint as usize, id);
            assert_eq!(pivots[joint], [id as f32; 3]);
        }
    }
}
