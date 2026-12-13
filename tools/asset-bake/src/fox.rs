//! Ember fox. +Y points up, +Z points toward the viewer.

use familiar_assets::{Bone, Mesh, MeshBuilder};
use familiar_rig::Joint::{self, *};

const COAT: u16 = 0xfb86;
const HONEY: u16 = 0xfc69;
const CREAM: u16 = 0xff55;
const INK: u16 = 0x20e6;
const ROSE: u16 = 0xfaca;

pub(super) fn build() -> (Mesh, Vec<Bone>) {
    let mut builder = MeshBuilder::new();
    let mut oval = |joint: Joint, center, axes, color, rings, segments| {
        builder
            .push_ellipsoid(center, axes, color, joint as u8, rings, segments)
            .expect("valid ellipsoid");
    };

    oval(Body, [0.0, -0.35, -0.06], [0.68, 0.61, 0.56], COAT, 6, 12);
    oval(Body, [0.0, -0.42, 0.29], [0.42, 0.43, 0.25], CREAM, 4, 10);
    oval(Head, [0.0, 0.24, 0.0], [0.95, 0.74, 0.76], HONEY, 8, 16);
    for (foot, arm, eye, sign) in [
        (LeftFoot, LeftArm, LeftEye, -1.0),
        (RightFoot, RightArm, RightEye, 1.0),
    ] {
        oval(
            foot,
            [0.39 * sign, -0.84, 0.22],
            [0.26, 0.17, 0.32],
            INK,
            4,
            6,
        );
        oval(
            arm,
            [0.64 * sign, -0.40, 0.18],
            [0.18, 0.27, 0.19],
            COAT,
            4,
            6,
        );
        oval(
            Head,
            [0.23 * sign, 0.07, 0.63],
            [0.34, 0.23, 0.17],
            CREAM,
            5,
            10,
        );
        oval(
            Head,
            [0.55 * sign, 0.15, 0.59],
            [0.12, 0.055, 0.065],
            ROSE,
            3,
            8,
        );
        oval(
            eye,
            [0.355 * sign, 0.32, 0.69],
            [0.118, 0.152, 0.080],
            INK,
            5,
            10,
        );
        oval(
            eye,
            [0.355 * sign - 0.027, 0.369, 0.758],
            [0.037, 0.042, 0.026],
            0xffff,
            3,
            6,
        );
    }
    oval(Head, [0.0, 0.145, 0.808], [0.10, 0.063, 0.068], INK, 4, 6);
    oval(Mouth, [0.0, 0.018, 0.788], [0.055, 0.045, 0.035], INK, 3, 8);
    oval(Tail, [0.69, -0.56, -0.37], [0.51, 0.27, 0.31], HONEY, 4, 8);
    oval(Tail, [1.01, -0.35, -0.37], [0.22, 0.26, 0.24], CREAM, 4, 8);

    for (ear, sign) in [(LeftEar, -1.0_f32), (RightEar, 1.0)] {
        let bone = ear as u8;
        // The shaded back and the three front facets meet at the ear tip.
        let cheek = |x: f32, y, z| [sign * x, y, z];
        let [a, b, c, d] = [
            cheek(0.22, 0.67, 0.28),
            cheek(0.86, 0.44, 0.20),
            cheek(0.84, 1.23, 0.14),
            cheek(0.60, 0.50, -0.34),
        ];
        for (color, points) in [
            (COAT, [a, b, c]),
            (HONEY, [a, c, d]),
            (COAT, [b, d, c]),
            (COAT, [a, d, b]),
            (
                ROSE,
                [
                    cheek(0.41, 0.72, 0.30),
                    cheek(0.76, 0.58, 0.26),
                    cheek(0.775, 1.066, 0.21),
                ],
            ),
        ] {
            let [a, b, c] = points.map(|position| {
                builder
                    .push_vertex(familiar_assets::Vertex {
                        position,
                        color,
                        bone,
                    })
                    .unwrap()
            });
            let (b, c) = if sign < 0.0 { (c, b) } else { (b, c) };
            builder.push_triangle(a, b, c, bone).unwrap();
        }
    }

    (builder.build(), pet_bones())
}

fn pet_bones() -> Vec<Bone> {
    Joint::ALL
        .map(|joint| {
            let (center, radius) = match joint {
                Body => ([0.0, 0.0, 0.0], 1.05),
                Mouth => ([0.0, 0.018, 0.788], 0.07),
                LeftEye => ([-0.355, 0.32, 0.69], 0.16),
                RightEye => ([0.355, 0.32, 0.69], 0.16),
                LeftEar => ([-0.6, 0.55, 0.0], 0.75),
                RightEar => ([0.6, 0.55, 0.0], 0.75),
                LeftFoot => ([-0.39, -0.84, 0.22], 0.33),
                RightFoot => ([0.39, -0.84, 0.22], 0.33),
                LeftArm => ([-0.64, -0.40, 0.18], 0.28),
                RightArm => ([0.64, -0.40, 0.18], 0.28),
                Tail => ([0.49, -0.57, -0.37], 0.85),
                Head => ([0.0, 0.24, 0.0], 1.0),
            };
            Bone { center, radius }
        })
        .to_vec()
}
