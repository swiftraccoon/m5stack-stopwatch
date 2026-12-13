//! Faceted accessories share the pet's pose, camera and depth buffer.

use familiar_render::{Camera, Framebuffer, RasterVertex, Rgb565, rasterize_front_face};

use crate::animation::{Pose, wave};
use familiar_rig::{Joint, Pivots};

pub(super) const NAMES: [&str; 8] = [
    "PLAIN",
    "BANDANA",
    "BLOSSOM",
    "CROWN",
    "SPROUT",
    "MOON HAT",
    "AVIATOR",
    "CELESTIAL",
];

pub(super) fn draw(
    fb: &mut Framebuffer<'_>,
    depth: &mut [u16],
    pose: &Pose,
    pivots: &Pivots,
    camera: Camera,
    outfit: u8,
    ms: u64,
) {
    let mut model = Model {
        fb,
        depth,
        pose,
        pivots,
        camera,
        joint: Joint::Head,
    };
    match outfit {
        1 => model.scarf(false),
        2 => model.blossom(),
        3 => model.crown(),
        4 => model.sprout(ms),
        5 => model.moon_hat(),
        6 => model.goggles(),
        7 => {
            model.halo(ms);
            model.scarf(true);
        }
        _ => {}
    }
}

type Point = [f32; 3];

const GOLD: u32 = 0xffc334;
const LIGHT: u32 = 0xfff9bc;
const AMBER: u32 = 0xef8425;
const MINT: u32 = 0x91ffe2;
const OCTAGON: [[f32; 2]; 8] = [
    [-0.41, 1.0],
    [-1.0, 0.41],
    [-1.0, -0.41],
    [-0.41, -1.0],
    [0.41, -1.0],
    [1.0, -0.41],
    [1.0, 0.41],
    [0.41, 1.0],
];

struct Model<'a, 'fb> {
    fb: &'a mut Framebuffer<'fb>,
    depth: &'a mut [u16],
    pose: &'a Pose,
    pivots: &'a Pivots,
    camera: Camera,
    joint: Joint,
}

impl Model<'_, '_> {
    // Coordinates are in hundredths of a model unit, with +Y up and +Z
    // towards the viewer. Outlines wind counterclockwise in the XY plane.
    fn project(&self, point: Point) -> RasterVertex {
        let world = self
            .pose
            .transform(point.map(|a| a * 0.01), self.joint, false, self.pivots);
        self.camera
            .project_raster(world, self.fb.width(), self.fb.height())
            .expect("accessories stay inside the projection range")
    }

    fn face(&mut self, points: [RasterVertex; 3], color: u32) {
        let [_, r, g, b] = color.to_be_bytes();
        rasterize_front_face(self.fb, self.depth, points, Rgb565::from_rgb(r, g, b));
    }

    fn panel<const N: usize>(&mut self, color: u32, points: [Point; N]) {
        let p = points.map(|point| self.project(point));
        for i in 2..N {
            self.face([p[0], p[i - 1], p[i]], color);
        }
    }

    fn facets<const N: usize>(&mut self, peak: Point, rim: [Point; N], colors: [u32; N]) {
        let peak = self.project(peak);
        let p = rim.map(|point| self.project(point));
        for i in 0..N {
            self.face([peak, p[i], p[(i + 1) % N]], colors[i]);
        }
    }

    fn gem(&mut self, [x, y, z]: Point, r: f32, colors: [u32; 4]) {
        self.facets(
            [x - 0.16 * r, y + 0.2 * r, z + 0.32 * r],
            [[x, y + r, z], [x - r, y, z], [x, y - r, z], [x + r, y, z]],
            colors,
        );
    }

    fn star(&mut self, [x, y, z]: Point, size: f32) {
        let outline = [
            [0., 1.],
            [-0.29, 0.36],
            [-1., 0.31],
            [-0.46, -0.17],
            [-0.62, -0.86],
            [0., -0.52],
            [0.62, -0.86],
            [0.46, -0.17],
            [1., 0.31],
            [0.29, 0.36],
        ];
        self.facets(
            [x, y, z + 0.28 * size],
            outline.map(|[u, v]| [x + u * size, y + v * size, z]),
            [
                LIGHT, LIGHT, GOLD, GOLD, AMBER, GOLD, AMBER, GOLD, LIGHT, GOLD,
            ],
        );
    }

    fn scarf(&mut self, celestial: bool) {
        self.joint = Joint::Body;
        let [edge, light, mid, dark, shade] = if celestial {
            [GOLD, 0xceacff, 0x8856fa, 0x5840b6, 0x361879]
        } else {
            [MINT, 0x20f9eb, 0x04c9c3, 0x00929d, 0x0b5c80]
        };
        // Folded ends on one side of the knot.
        self.panel(
            dark,
            [
                [-56., -26., 37.],
                [-91., -36., 24.],
                [-76., -47., 38.],
                [-55., -38., 42.],
            ],
        );
        self.panel(
            light,
            [[-53., -35., 43.], [-79., -43., 39.], [-77., -61., 29.]],
        );
        self.facets(
            [0., -47., 64.],
            [
                [0., -28., 60.],
                [-56., -21., 39.],
                [-48., -41., 45.],
                [0., -77., 54.],
                [48., -41., 45.],
                [56., -21., 39.],
            ],
            [light, mid, mid, dark, shade, mid],
        );
        self.panel(
            light,
            [
                [-54., -20., 41.],
                [-53., -30., 47.],
                [0., -40., 66.],
                [0., -30., 64.],
            ],
        );
        self.panel(
            mid,
            [
                [0., -30., 64.],
                [0., -40., 66.],
                [53., -30., 47.],
                [54., -20., 41.],
            ],
        );
        self.panel(edge, [[-41., -43., 49.], [0., -74., 57.], [0., -69., 59.]]);
        self.panel(edge, [[0., -69., 59.], [0., -74., 57.], [41., -43., 49.]]);
        self.gem([-56., -32., 48.], 10., [edge, mid, shade, light]);
        self.star([0., -51., 69.], 14.);
    }

    fn blossom(&mut self) {
        // A pair of leaves behind five notched petals, pinned at the ear root.
        self.facets(
            [-74., 77., 51.],
            [
                [-89., 86., 40.],
                [-85., 74., 43.],
                [-64., 65., 49.],
                [-72., 82., 46.],
            ],
            [MINT, 0x0cac91, 0x047679, 0x41da9a],
        );
        self.facets(
            [-45., 93., 48.],
            [
                [-33., 105., 41.],
                [-46., 101., 43.],
                [-56., 82., 46.],
                [-40., 85., 44.],
            ],
            [MINT, 0x41da9a, 0x047679, 0x0cac91],
        );
        for [dx, dy] in [
            [0., 1.],
            [-0.951, 0.309],
            [-0.588, -0.809],
            [0.588, -0.809],
            [0.951, 0.309],
        ] {
            let p = |u: f32, v: f32, z: f32| [-59. + dx * v + dy * u, 78. + dy * v - dx * u, z];
            self.facets(
                p(0., 15., 60.),
                [
                    p(0., 23., 55.),
                    p(-5., 27., 55.),
                    p(-12., 20., 54.),
                    p(-11., 12., 53.),
                    p(0., 0., 58.),
                    p(11., 12., 53.),
                    p(12., 20., 54.),
                    p(5., 27., 55.),
                ],
                [
                    0xffe5fb, 0xffbfdc, 0xff94bf, 0xff539b, 0xda3579, 0xf858a1, 0xff94bf, 0xffbfdc,
                ],
            );
        }
        self.facets(
            [-60., 80., 65.],
            OCTAGON.map(|[u, v]| [-59. + 7. * u, 78. + 7. * v, 61.]),
            [LIGHT, GOLD, GOLD, AMBER, AMBER, GOLD, GOLD, LIGHT],
        );
    }

    fn crown(&mut self) {
        // The setting wraps around the forehead. Each point has a ridge
        // with a sunlit left side and an amber right side.
        let left = [-34., 77., 50.];
        let right = [34., 77., 50.];
        let base = [0., 72., 62.];
        let l = [-20., 94., 47.];
        let r = [20., 94., 47.];
        let top = [0., 117., 36.];
        self.panel(AMBER, [[-44., 111., 30.], left, l]);
        self.panel(0xffdf4c, [left, base, l]);
        self.panel(LIGHT, [l, base, top]);
        self.panel(GOLD, [top, base, r]);
        self.panel(AMBER, [r, base, right]);
        self.panel(0xffdf4c, [r, right, [44., 111., 30.]]);
        self.panel(0xec7c23, [left, [-33., 72., 53.], [0., 67., 65.], base]);
        self.panel(0xa8412e, [base, [0., 67., 65.], [33., 72., 53.], right]);
        for x in [-1., 1.] {
            self.gem([43. * x, 111., 32.], 5., [LIGHT, GOLD, AMBER, GOLD]);
            self.gem(
                [24. * x, 84., 57.],
                6.,
                [0xffd6fa, 0xf03568, 0xb92564, 0xff679b],
            );
        }
        self.gem([0., 117., 38.], 5., [LIGHT, GOLD, AMBER, GOLD]);
        self.gem([0., 88., 62.], 13., [0xffd24e, AMBER, 0xc35519, LIGHT]);
        self.gem([0., 88., 66.], 9., [0xe4faf0, 0x31dabf, 0x0071af, 0x0ab5da]);
    }

    fn sprout(&mut self, ms: u64) {
        let sway = 4. * wave(ms, 2630);
        let end = [sway, 110., 14.];
        self.panel(
            0x0eb989,
            [
                [-4., 88., 38.],
                [3., 89., 38.],
                [sway + 3., 112., 15.],
                [sway - 3., 112., 15.],
            ],
        );
        self.facets(
            [sway - 23., 120., 26.],
            [
                [sway - 47., 126., 1.],
                [sway - 38., 114., 13.],
                [sway - 19., 105., 17.],
                end,
                [sway - 12., 126., 8.],
                [sway - 27., 129., 0.],
            ],
            [0x2ed48c, 0x0ca478, 0x087865, 0x76ef86, 0xbafa84, 0xdcffba],
        );
        self.facets(
            [sway + 21., 115., 24.],
            [
                end,
                [sway + 17., 103., 18.],
                [sway + 33., 109., 11.],
                [sway + 44., 122., 2.],
                [sway + 23., 125., 6.],
                [sway + 10., 121., 9.],
            ],
            [0x057965, 0x0fb486, 0x2ed49d, 0xdcffba, MINT, 0x5be49f],
        );
        let dew = [0xfffef8, MINT, 0x00b0ba, 0xb5fcf3];
        self.gem([sway - 26., 118., 28.], 4., dew);
        self.gem([sway + 15., 116., 28.], 3., dew);
    }
    fn moon_hat(&mut self) {
        // The soft tip lags behind the brim as the fox springs up.
        let dip = self.pose.hop * 9.;
        let tip = [22., 136. - dip, 7.];
        let fold = [0., 116. - dip * 0.5, 34.];
        let brim = [0., 82., 59.];
        self.panel(
            0x8561ec,
            [[-10., 132. - dip, 9.], [-30., 111., 35.], fold, tip],
        );
        self.panel(0x6741c5, [[-30., 111., 35.], [-46., 80., 43.], brim, fold]);
        self.panel(0x422491, [fold, brim, [43., 81., 41.], [20., 111., 28.]]);
        self.panel(
            0x5331a5,
            [tip, fold, [20., 111., 28.], [41., 120. - dip, 18.]],
        );
        self.panel(
            0xc881ff,
            [[-30., 111., 35.], [-46., 81., 45.], [-37., 84., 46.]],
        );
        // Gold ribbon and the deep underside of the brim.
        self.panel(
            0xffcb4a,
            [
                [-40., 92., 47.],
                [-47., 80., 47.],
                [0., 77., 61.],
                [0., 88., 57.],
            ],
        );
        self.panel(
            AMBER,
            [
                [0., 88., 57.],
                [0., 77., 61.],
                [45., 81., 45.],
                [38., 94., 45.],
            ],
        );
        self.facets(
            [0., 75., 71.],
            [
                [0., 80., 66.],
                [-70., 87., 41.],
                [-57., 73., 54.],
                [0., 66., 65.],
                [56., 72., 52.],
                [70., 87., 41.],
            ],
            [0xa981f5, 0x744ae7, 0x4a2498, 0x36176b, 0x5832af, 0x8259ed],
        );
        // Two arcs form the open crescent. The violet cone shows through.
        let moon = [
            [[3., 116., 42.], [3., 116., 42.]],
            [[-9., 117., 42.], [-5., 113., 45.]],
            [[-17., 110., 47.], [-8., 106., 49.]],
            [[-16., 99., 52.], [-4., 100., 52.]],
            [[-7., 94., 55.], [3., 98., 53.]],
            [[2., 95., 54.], [7., 99., 53.]],
            [[8., 101., 51.], [8., 101., 51.]],
        ];
        for [[a, b], [c, d]] in moon.array_windows() {
            self.panel(LIGHT, [*a, *c, *d, *b]);
        }
        self.star([16., 110., 47.], 5.);
        self.star([-27., 96., 50.], 4.);
        self.star([39., 116. - dip, 24.], 10.);
    }

    fn goggles(&mut self) {
        // Leather strap and bridge. The lenses wrap around the forehead
        // and keep their lower edges above the animated eyelids.
        self.panel(
            0x582134,
            [
                [-77., 70., 34.],
                [-79., 57., 34.],
                [-34., 65., 60.],
                [-34., 79., 60.],
            ],
        );
        self.panel(
            0x582134,
            [
                [34., 79., 60.],
                [34., 65., 60.],
                [79., 57., 34.],
                [77., 70., 34.],
            ],
        );
        self.panel(
            0xd46f31,
            [
                [-8., 76., 73.],
                [-8., 68., 73.],
                [8., 68., 73.],
                [8., 76., 73.],
            ],
        );
        self.panel(
            LIGHT,
            [
                [-7., 76., 74.],
                [-7., 74., 74.],
                [7., 74., 74.],
                [7., 76., 74.],
            ],
        );
        for x in [-24., 24.] {
            let p = |dx: f32, dy: f32, depth: f32| {
                let u = x + dx;
                [u, 72. + dy, depth - 0.28 * u.abs()]
            };
            let rim = |r: f32, z| OCTAGON.map(|[u, v]| p(u * r, v * r * 0.87, z));
            self.panel(0x4e2430, rim(21., 74.));
            self.facets(
                p(0., 0., 78.),
                rim(19., 76.),
                [LIGHT, GOLD, AMBER, AMBER, GOLD, GOLD, LIGHT, LIGHT],
            );
            self.facets(
                p(0., 1., 83.),
                rim(15., 79.),
                [
                    0x248dcb, 0x1761a4, 0x164483, 0x182e67, 0x134879, 0x1761a4, 0x23aeda, 0x5defff,
                ],
            );
            self.panel(
                0xd1fcf4,
                [
                    p(0., 11., 84.),
                    p(-12., 2., 84.),
                    p(-12., -4., 84.),
                    p(5., 10., 84.),
                ],
            );
            self.panel(
                0x61f7ff,
                [
                    p(10., 6., 84.),
                    p(-3., -5., 84.),
                    p(0., -6., 84.),
                    p(10., 2., 84.),
                ],
            );
            self.gem([x * 2.18, 68., 55.], 5., [LIGHT, GOLD, AMBER, GOLD]);
        }
    }

    fn sparkle(&mut self, [x, y, z]: Point, size: f32) {
        let rim = [
            [0., 1.25],
            [-0.22, 0.22],
            [-1., 0.],
            [-0.22, -0.22],
            [0., -1.25],
            [0.22, -0.22],
            [1., 0.],
            [0.22, 0.22],
        ];
        self.facets(
            [x, y, z + 1.],
            rim.map(|[u, v]| [x + size * u, y + size * v, z]),
            [LIGHT, 0xfffffa, GOLD, LIGHT, GOLD, 0xffe083, LIGHT, LIGHT],
        );
    }

    fn halo(&mut self, ms: u64) {
        // A pitched ring suspended between the ears. The back arc passes
        // behind the ears and the front carries a small constellation.
        let ring = [
            [1., 0.],
            [0.866, 0.5],
            [0.5, 0.866],
            [0., 1.],
            [-0.5, 0.866],
            [-0.866, 0.5],
            [-1., 0.],
            [-0.866, -0.5],
            [-0.5, -0.866],
            [0., -1.],
            [0.5, -0.866],
            [0.866, -0.5],
        ];
        let y = 121. + 2. * wave(ms, 2130) - 12. * self.pose.hop;
        let tilt = 23. - 6. * self.pose.hop;
        let edge = ring.map(|[u, v]| {
            [
                self.project([65. * u, y + tilt * v, -39. * v]),
                self.project([59. * u, y + (tilt - 6.) * v, -39. * v]),
            ]
        });
        for (i, [outer, inner]) in edge.iter().copied().enumerate() {
            let [next_outer, next_inner] = edge[(i + 1) % edge.len()];
            self.face([outer, next_outer, next_inner], GOLD);
            self.face([outer, next_inner, inner], LIGHT);
        }
        let front = y - tilt + 2.;
        self.star([0., front, 46.], 14.);
        self.gem(
            [0., front, 51.],
            5.,
            [0xe4faf0, 0x4bd3f9, 0x655bff, 0xacacff],
        );
        for (x, phase) in [(-1., 0), (1., 910)] {
            let glow = wave(ms + phase, 1820);
            self.sparkle([32. * x, front + 4., 40.], 7. + 2. * glow);
            self.sparkle([86. * x, 89., 30.], 7. - 3. * glow);
            self.sparkle([93. * x, 73., 15.], 4. + 2. * glow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, scene};
    use familiar_core::CareAction;
    use familiar_render::Vec3;

    #[test]
    fn accessories_fit_both_views_and_leave_the_expression_clear() {
        for species in familiar_core::Species::ALL {
            let mut session = Session::new(7);
            session.pet.species = species;
            check_poses(session);
        }
    }

    fn check_poses(mut session: Session) {
        session.pet.progress.stars = 1023;
        check_fit(&mut session);
        session.motion.greet(0);
        session.now_ms = 550;
        check_fit(&mut session);
        for (i, contact) in [(0, 232), (232, 0), (0, 0), (232, 232)]
            .into_iter()
            .enumerate()
        {
            let start = 1000 + i as u64 * 1000;
            session.motion.respond(start, CareAction::Play, None);
            session.now_ms = start + 385;
            session.reaction = Some((CareAction::Play, start));
            session
                .motion
                .advance(start, session.now_ms, Some(contact), &session.pet);
            check_fit(&mut session);
        }
        session.now_ms = 6000;
        session.reaction = Some((CareAction::Pet, 5500));
        check_fit(&mut session);
        session.pet.asleep = true;
        session.motion.advance(6000, 7100, None, &session.pet);
        session.now_ms = 7100;
        check_fit(&mut session);
    }

    fn check_fit(session: &mut Session) {
        // A wider canvas catches anything that would be silently clipped.
        const PAD: usize = 8;
        const CAPACITY: usize = (161 + PAD * 2).pow(2);
        let mut plain = [0u16; CAPACITY];
        let mut eyes = [0u16; CAPACITY];
        let mut pixels = [0u16; CAPACITY];
        let mut depth = [u16::MAX; CAPACITY];
        for (size, focal) in [(161, 264.), (64, 92.)] {
            let side = size + PAD * 2;
            let camera = Camera::new(Vec3::new(0., 0., -5.), focal);
            depth.fill(u16::MAX);
            eyes.fill(0);
            scene::eye_mask(
                &mut Framebuffer::new(side, side, &mut eyes).unwrap(),
                &mut depth[..side * side],
                session,
                camera,
            );
            let mut fb = Framebuffer::new(side, side, &mut pixels).unwrap();
            for (i, name) in NAMES.iter().enumerate() {
                session.pet.progress.outfit = i as u8;
                depth.fill(u16::MAX);
                fb.fill(Rgb565(0));
                scene::model(
                    &mut fb,
                    &mut depth[..side * side],
                    session,
                    Pose::sample(session),
                    camera,
                );
                if i == 0 {
                    plain[..side * side].copy_from_slice(fb.pixels());
                    continue;
                }
                let mut visible = 0;
                for (k, (&before, &after)) in plain.iter().zip(fb.pixels().iter()).enumerate() {
                    if before == after {
                        continue;
                    }
                    visible += 1;
                    let (x, y) = (k % side, k / side);
                    let inset = if size == 161 {
                        scene::corner_inset(y.saturating_sub(PAD))
                    } else {
                        0
                    };
                    assert!(
                        (PAD + inset..PAD + size - inset).contains(&x)
                            && (PAD..PAD + size).contains(&y),
                        "{name} cropped at {} ms in {size}px view",
                        session.now_ms
                    );
                    assert_eq!(
                        eyes[k],
                        0,
                        "{name} covered a {:?} eye at {} ms in {size}px view",
                        session.species(),
                        session.now_ms
                    );
                }
                assert!(
                    visible > size * size / 250,
                    "{name} disappeared at {} ms",
                    session.now_ms
                );
            }
        }
    }
}
