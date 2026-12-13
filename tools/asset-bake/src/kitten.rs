//! A lilac tabby. The muzzle, stripes and whiskers follow the head while
//! the ears can flick independently. The whole striped tail curls as it sways.

use familiar_assets::{Bone, Mesh, MeshBuilder, Vertex};
use familiar_rig::Joint::{
    self, Body, Head, LeftArm, LeftEar, LeftEye, LeftFoot, Mouth, RightArm, RightEar, RightEye,
    RightFoot, Tail,
};

const LILAC: u16 = 0xb51f;
const PERIWINKLE: u16 = 0x8bbd;
const STRIPE: u16 = 0x518f;
const CREAM: u16 = 0xff77;
const ROSE: u16 = 0xfbd3;
const NOSE: u16 = 0xd9f0;
const INK: u16 = 0x20c6;
const GLINT: u16 = 0xffff;

pub(super) fn build() -> (Mesh, Vec<Bone>) {
    let mut mesh = MeshBuilder::new();
    rounded_features(&mut mesh);
    forehead_stripes(&mut mesh);
    for (side, ear) in [(-1., LeftEar), (1., RightEar)] {
        smile_and_whiskers(&mut mesh, side);
        lined_ear(&mut mesh, ear, side);
    }
    curled_tail(&mut mesh);
    (mesh.build(), Joint::ALL.map(pivot).to_vec())
}

fn rounded_features(mesh: &mut MeshBuilder) {
    let mut oval = |joint: Joint, center, axes, color, rings, segments| {
        mesh.push_ellipsoid(center, axes, color, joint as u8, rings, segments)
            .expect("valid kitten ellipsoid");
    };
    oval(
        Body,
        [0., -0.35, -0.06],
        [0.62, 0.60, 0.56],
        PERIWINKLE,
        5,
        10,
    );
    oval(Body, [0., -0.45, 0.31], [0.39, 0.42, 0.23], CREAM, 4, 8);
    oval(Head, pivot(Head).center, [0.94, 0.72, 0.76], LILAC, 8, 16);
    for (side, foot, arm, eye) in [
        (-1., LeftFoot, LeftArm, LeftEye),
        (1., RightFoot, RightArm, RightEye),
    ] {
        oval(foot, pivot(foot).center, [0.25, 0.17, 0.31], CREAM, 4, 8);
        oval(arm, pivot(arm).center, [0.18, 0.27, 0.19], LILAC, 4, 6);
        oval(
            Head,
            [0.155 * side, 0.067, 0.67],
            [0.242, 0.165, 0.155],
            CREAM,
            4,
            10,
        );
        oval(
            Head,
            [0.535 * side, 0.145, 0.59],
            [0.116, 0.060, 0.057],
            ROSE,
            3,
            6,
        );
        let [x, y, z] = pivot(eye).center;
        oval(eye, [x, y, z], [0.126, 0.159, 0.086], INK, 5, 10);
        oval(
            eye,
            [x - 0.031, y + 0.05, z + 0.071],
            [0.042, 0.045, 0.03],
            GLINT,
            3,
            6,
        );
    }
    oval(Head, [0., 0.146, 0.812], [0.092, 0.063, 0.059], NOSE, 3, 8);
    oval(Mouth, [0., 0.008, 0.804], [0.048, 0.036, 0.039], INK, 3, 6);
}

fn forehead_stripes(mesh: &mut MeshBuilder) {
    // Crest stripes have a fold along the forehead to stay on the curved face.
    patch(
        mesh,
        Head,
        1.,
        STRIPE,
        [
            [0., 0.973, 0.],
            [-0.095, 0.902, 0.301],
            [0.095, 0.902, 0.301],
            [-0.079, 0.746, 0.551],
            [0.079, 0.746, 0.551],
            [0., 0.535, 0.704],
        ],
        &[[0, 1, 2], [1, 3, 4], [1, 4, 2], [3, 5, 4]],
    );

    for side in [-1., 1.] {
        patch(
            mesh,
            Head,
            side,
            STRIPE,
            [
                [0.22, 0.885, 0.269],
                [0.35, 0.849, 0.233],
                [0.166, 0.75, 0.546],
                [0.308, 0.74, 0.504],
                [0.21, 0.617, 0.645],
            ],
            &[[0, 2, 3], [0, 3, 1], [2, 4, 3]],
        );
    }
}

fn smile_and_whiskers(mesh: &mut MeshBuilder, side: f32) {
    // The lips meet under the nose and open around the dark mouth.
    patch(
        mesh,
        Mouth,
        side,
        INK,
        [
            [0., 0.072, 0.839],
            [0., 0.030, 0.839],
            [0.046, 0.001, 0.835],
            [0.046, 0.039, 0.835],
            [0.097, 0.015, 0.832],
            [0.090, 0.049, 0.832],
            [0.126, 0.075, 0.832],
        ],
        &[[0, 1, 2], [2, 3, 0], [2, 4, 5], [2, 5, 3], [4, 6, 5]],
    );
    // Two tapered whiskers extend beyond the cheeks.
    patch(
        mesh,
        Head,
        side,
        CREAM,
        [
            [0.53, 0.071, 0.636],
            [0.53, 0.014, 0.636],
            [1.043, 0.091, 0.408],
            [1.043, 0.118, 0.408],
            [0.53, -0.035, 0.636],
            [0.53, -0.083, 0.636],
            [0.976, -0.218, 0.408],
            [0.976, -0.191, 0.408],
        ],
        &[[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]],
    );
}

fn lined_ear(mesh: &mut MeshBuilder, ear: Joint, side: f32) {
    // Rounded tips, a broad base and a pink lining set inside the rim.
    patch(
        mesh,
        ear,
        side,
        PERIWINKLE,
        [
            [0.265, 0.67, 0.29],
            [0.806, 0.428, 0.23],
            [0.758, 1.025, 0.15],
            [0.677, 1.117, 0.174],
            [0.599, 1.081, 0.196],
            [0.56, 0.55, -0.34],
        ],
        &[
            [0, 1, 2],
            [0, 2, 3],
            [0, 3, 4],
            [0, 5, 1],
            [1, 5, 2],
            [2, 5, 3],
            [3, 5, 4],
            [4, 5, 0],
        ],
    );
    patch(
        mesh,
        ear,
        side,
        ROSE,
        [
            [0.40, 0.706, 0.305],
            [0.717, 0.550, 0.261],
            [0.687, 0.972, 0.198],
            [0.642, 1.003, 0.215],
        ],
        &[[0, 1, 2], [0, 2, 3]],
    );
}

// Coordinate tables describe the right side. Reflection reverses the winding.
fn patch<const N: usize>(
    mesh: &mut MeshBuilder,
    joint: Joint,
    side: f32,
    color: u16,
    points: [[f32; 3]; N],
    faces: &[[usize; 3]],
) {
    let bone = joint as u8;
    let indices = points.map(|[x, y, z]| {
        mesh.push_vertex(Vertex {
            position: [side * x, y, z],
            color,
            bone,
        })
        .expect("kitten patch fits in the mesh")
    });
    for &[a, b, c] in faces {
        let (b, c) = if side < 0. { (c, b) } else { (b, c) };
        mesh.push_triangle(indices[a], indices[b], indices[c], bone)
            .expect("patch indices refer to its own vertices");
    }
}

fn curled_tail(mesh: &mut MeshBuilder) {
    // Cross sections follow a hook from the rump up behind the cheek.
    // Each ring's color carries to the next ring via the first vertex.
    let bone = Tail as u8;
    let mut previous: Option<[u16; 6]> = None;
    for (x, y, nx, ny, color) in [
        (0.34, -0.545, 0.052, 0.148, PERIWINKLE),
        (0.64, -0.666, 0.025, 0.149, STRIPE),
        (0.82, -0.657, -0.044, 0.136, LILAC),
        (0.966, -0.576, -0.099, 0.097, LILAC),
        (1.045, -0.438, -0.130, 0.042, STRIPE),
        (1.067, -0.305, -0.134, -0.019, LILAC),
        (1.018, -0.17, -0.104, -0.081, CREAM),
        (0.912, -0.089, -0.042, -0.111, CREAM),
        (0.819, -0.073, 0.008, -0.071, CREAM),
    ] {
        let ring = [
            (1., 0.),
            (0.5, 0.866),
            (-0.5, 0.866),
            (-1., 0.),
            (-0.5, -0.866),
            (0.5, -0.866),
        ]
        .map(|(u, v)| {
            let position = [x + nx * u, y + ny * u, -0.375 + 0.13 * v];
            mesh.push_vertex(Vertex {
                position,
                color,
                bone,
            })
            .expect("tail fits in the mesh")
        });
        if let Some(last) = previous {
            for i in 0..ring.len() {
                let j = (i + 1) % ring.len();
                mesh.push_triangle(last[i], last[j], ring[i], bone)
                    .expect("adjacent tail rings");
                mesh.push_triangle(last[j], ring[j], ring[i], bone)
                    .expect("adjacent tail rings");
            }
        }
        previous = Some(ring);
    }
    let ring = previous.expect("tail has a tip");
    for i in 2..ring.len() {
        mesh.push_triangle(ring[0], ring[i - 1], ring[i], bone)
            .expect("tail cap");
    }
}

fn pivot(joint: Joint) -> Bone {
    let (center, radius) = match joint {
        Body => ([0., 0., 0.], 1.05),
        Mouth => ([0., 0.067, 0.839], 0.14),
        LeftEye => ([-0.355, 0.32, 0.69], 0.16),
        RightEye => ([0.355, 0.32, 0.69], 0.16),
        LeftEar => ([-0.6, 0.55, 0.], 0.75),
        RightEar => ([0.6, 0.55, 0.], 0.75),
        LeftFoot => ([-0.37, -0.84, 0.22], 0.33),
        RightFoot => ([0.37, -0.84, 0.22], 0.33),
        LeftArm => ([-0.60, -0.42, 0.18], 0.28),
        RightArm => ([0.60, -0.42, 0.18], 0.28),
        Tail => ([0.49, -0.57, -0.37], 0.85),
        Head => ([0., 0.24, 0.], 1.16),
    };
    Bone { center, radius }
}
