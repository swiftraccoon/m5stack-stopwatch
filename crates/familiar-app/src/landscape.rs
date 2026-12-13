//! Static game scenery. Bake each painting into runs of like-colored pixels so
//! restoring a frame costs one forward pass with no intermediate image in RAM.

use familiar_render::{Framebuffer, RENDER_HEIGHT, RENDER_WIDTH, Rgb565};

mod glade;
mod moonrise;
mod sky;

pub(super) fn twilight(fb: &mut Framebuffer<'_>) {
    paint(fb, &sky::TWILIGHT);
}

pub(super) fn garden(fb: &mut Framebuffer<'_>) {
    paint(fb, &glade::GLADE);
}

pub(super) fn moonrise(fb: &mut Framebuffer<'_>) {
    paint(fb, &moonrise::NIGHT_SKY);
}

pub(super) const NAMES: [&str; 3] = ["GROVE", "SHORE", "AURORA"];

pub(super) fn draw(fb: &mut Framebuffer<'_>, region: u8) {
    let runs: &[Run] = match region {
        1 => &SHORE,
        2 => &AURORA,
        _ => &GROVE,
    };
    paint(fb, runs);
}

fn paint(fb: &mut Framebuffer<'_>, runs: &[Run]) {
    let pixels = fb.pixels_mut();
    let mut start = 0;
    for &(end, color) in runs {
        let end = usize::from(end);
        pixels[start..end].fill(color);
        start = end;
    }
}

type Run = (u16, u16);
const PIXELS: usize = RENDER_WIDTH * RENDER_HEIGHT;
const _: () = assert!(RENDER_WIDTH == 233 && RENDER_HEIGHT == 233 && PIXELS <= u16::MAX as usize);

struct Canvas<const LEN: usize = PIXELS>([u16; LEN]);

static WOODS: Canvas = grove();
static BEACH: Canvas = shore();
static WINTER: Canvas = aurora();
static GROVE: [Run; WOODS.count()] = WOODS.pack();
static SHORE: [Run; BEACH.count()] = BEACH.pack();
static AURORA: [Run; WINTER.count()] = WINTER.pack();

impl<const LEN: usize> Canvas<LEN> {
    const fn count(&self) -> usize {
        let mut n = 1;
        let mut i = 1;
        while i < LEN {
            if self.0[i] != self.0[i - 1] {
                n += 1;
            }
            i += 1;
        }
        n
    }

    const fn pack<const N: usize>(&self) -> [Run; N] {
        let mut runs = [(0, 0); N];
        let mut n = 0;
        let mut i = 1;
        while i <= LEN {
            if i == LEN || self.0[i] != self.0[i - 1] {
                runs[n] = (i as u16, self.0[i - 1]);
                n += 1;
            }
            i += 1;
        }
        runs
    }
}

impl Canvas {
    // Inclusive horizontal spans. Placing the outer trees beyond the bezel
    // lets their branches and roots enter the circular crop naturally.
    const fn span(&mut self, y: i32, x0: i32, x1: i32, color: u32) {
        if y < 0 || y >= 233 {
            return;
        }
        let mut x = if x0 < 0 { 0 } else { x0 };
        let right = if x1 > 232 { 232 } else { x1 };
        let c = ink(color);
        while x <= right {
            self.0[(y * 233 + x) as usize] = c;
            x += 1;
        }
    }

    const fn line(&mut self, x: i32, y: i32, dx: i32, dy: i32, color: u32) {
        let n = if dx.abs() > dy.abs() {
            dx.abs()
        } else {
            dy.abs()
        };
        let mut i = 0;
        while i <= n && n > 0 {
            let px = x + dx * i / n;
            self.span(y + dy * i / n, px, px, color);
            i += 1;
        }
    }

    const fn wash(&mut self, y0: i32, y1: i32, a: u32, b: u32) {
        let mut y = y0;
        while y <= y1 {
            self.span(y, 0, 232, blend(a, b, (y - y0) * 256 / (y1 - y0)));
            y += 1;
        }
    }

    const fn oval(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let mut d = 0;
        let mut r = w;
        while d <= h {
            while r * r * h * h + d * d * w * w > w * w * h * h + w * h * h / 2 {
                r -= 1;
            }
            self.span(y + d, x - r, x + r, c);
            if d > 0 {
                self.span(y - d, x - r, x + r, c);
            }
            d += 1;
        }
    }

    const fn cloud(&mut self, x: i32, y: i32, w: i32, color: u32, lit: u32) {
        self.oval(x, y - 1, w, 1, color);
        self.oval(x - w / 4, y - 3, w * 2 / 5, w / 6, color);
        self.oval(x + w / 4, y - 2, w / 3, w / 9, color);
        self.span(y, x - w - 4, x + w * 2 / 3, lit);
        self.span(y + 2, x - w / 3, x + w / 5, lit);
        self.span(y + 2, x + w, x + w + 4, color);
    }

    const fn ridge(&mut self, outline: &[(i32, i32)], bottom: i32, c: u32) {
        let mut i = 1;
        while i < outline.len() {
            let (x0, y0) = outline[i - 1];
            let (x1, y1) = outline[i];
            let mut x = x0;
            while x < x1 {
                let mut y = y0 + (y1 - y0) * (x - x0) / (x1 - x0);
                while y <= bottom {
                    self.0[(y * 233 + x) as usize] = ink(c);
                    y += 1;
                }
                x += 1;
            }
            i += 1;
        }
    }

    const fn glint(&mut self, x: i32, y: i32, color: u32) {
        self.span(y, x - 1, x + 1, color);
        self.span(y - 1, x, x, color);
        self.span(y + 1, x, x, color);
    }
}

const fn ink(c: u32) -> u16 {
    let [_, r, g, b] = c.to_be_bytes();
    crate::palette::measured_shade(Rgb565::from_rgb(r, g, b)).0
}

const fn blend(a: u32, b: u32, weight: i32) -> u32 {
    let k = weight as u32;
    let rb = (a & 0xff00ff) * (256 - k) + (b & 0xff00ff) * k;
    let g = (a & 0xff00) * (256 - k) + (b & 0xff00) * k;
    ((rb >> 8) & 0xff00ff) | ((g >> 8) & 0xff00)
}

// A repeatable scattering of leaves, pebbles, stars and glints.
struct Scatter(u32);

impl Scatter {
    const fn bits(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0
    }

    const fn next(&mut self, width: i32) -> i32 {
        ((self.bits() >> 16) as i32 * width) >> 16
    }
}

const fn path(p: &mut Canvas, top: [u32; 4], cliff: [u32; 3]) {
    p.wash(164, 171, top[0], top[1]);
    p.wash(172, 193, cliff[0], cliff[1]);
    p.wash(194, 232, cliff[1], cliff[2]);
    let mut rng = Scatter(82);
    let mut x = -6;
    while x < 233 {
        let w = 3 + rng.next(12);
        let drop = rng.next(5);
        p.oval(x, 173, w, drop + 3, cliff[2]);
        p.oval(x, 171, w, drop + 3, top[3]);
        p.oval(x, 170, w, drop + 2, top[2]);
        p.span(169, x - w, x + w, top[1]);
        p.span(170, x - w + 1, x + 1, top[1]);
        p.span(165, x - w, x + w - 2, top[0]);
        p.span(167 + rng.next(2), x, x + w / 2, top[0]);
        p.oval(x + rng.next(8), 181 + rng.next(8), 1 + w / 4, 1, cliff[0]);
        x += w;
    }
}

const fn grove() -> Canvas {
    let mut p = Canvas([0; PIXELS]);
    p.wash(0, 90, 0x4abfd7, 0xf8ffbe);
    p.wash(91, 163, 0xf8ffbe, 0x9fe189);
    p.cloud(97, 60, 15, 0xedffee, 0xfffede);
    p.cloud(174, 73, 27, 0xfffddd, 0xfff4a5);
    p.cloud(48, 70, 34, 0xf5ffda, 0xfff9b8);
    p.ridge(
        &[
            (0, 83),
            (46, 70),
            (58, 83),
            (68, 79),
            (94, 99),
            (122, 78),
            (135, 60),
            (139, 59),
            (153, 79),
            (161, 75),
            (184, 95),
            (233, 78),
        ],
        132,
        0xa9e3ac,
    );
    p.ridge(
        &[
            (103, 95),
            (126, 73),
            (136, 60),
            (137, 74),
            (141, 77),
            (145, 88),
            (157, 79),
            (162, 75),
            (154, 95),
        ],
        109,
        0x83d6ac,
    );
    p.ridge(
        &[
            (0, 75),
            (55, 100),
            (77, 84),
            (81, 84),
            (111, 109),
            (137, 94),
            (153, 100),
            (191, 77),
            (233, 81),
        ],
        136,
        0x61c19c,
    );
    p.ridge(
        &[(39, 104), (63, 95), (79, 84), (71, 99), (77, 96), (67, 108)],
        130,
        0x45b69b,
    );

    p.span(85, 100, 122, 0xf1ffbe);
    p.span(87, 109, 131, 0xd4f5b5);
    p.span(90, 146, 158, 0xddfac4);

    // Foothills open into a clearing between the trees.
    let mut rng = Scatter(643);
    let mut x = 0;
    while x < 233 {
        let y = 128 - (x - 115i32).abs() / 6 + rng.next(5);
        p.oval(x, y, 10, 17 + rng.next(13), 0x50b48c);
        p.oval(x, y + 5, 13, 11 + rng.next(6), 0x3eaa87);
        x += 6;
    }
    p.ridge(
        &[(0, 117), (84, 124), (154, 121), (233, 109)],
        153,
        0x369b7e,
    );
    let mut u = 24;
    while u < 215 {
        let height = 7 + rng.next(10);
        let mut t = 0;
        let y = 126 - (u - 120i32).abs() / 11;
        while t < height {
            p.span(y + t - height, u - t / 4, u + t / 4, 0x2f9e79);
            t += 1;
        }
        u += 4 + rng.next(6);
    }
    p.ridge(
        &[(0, 140), (66, 128), (126, 135), (197, 119), (233, 114)],
        161,
        0x86cf75,
    );
    p.ridge(
        &[(0, 139), (60, 137), (116, 144), (176, 134), (233, 133)],
        163,
        0x46af70,
    );

    // Narrow gaps in the canopy project slanted shafts of warm light.
    let mut y = 38;
    while y < 158 {
        let edge = 135 - y / 2;
        let mut x = edge - 20;
        while x < edge + 53 {
            let d = x - edge;
            let light = if d > 19 && d < 20 + y / 5 {
                42
            } else if d > 5 && d < 10 {
                37
            } else if d < 0 && d > -y / 9 {
                65
            } else {
                0
            };
            if light > 0 {
                let j = (233 * y + x) as usize;
                let (r, g, b) = Rgb565(p.0[j]).to_rgb();
                p.0[j] = ink(blend(u32::from_be_bytes([0, r, g, b]), 0xffffb7, light));
            }
            x += 1;
        }
        y += 1;
    }

    oak(&mut p, 0, 1, 0, &mut rng);
    oak(&mut p, 232, -1, 14, &mut rng);
    let mut x = 0;
    while x < 253 {
        let y = 165 - (x - 104i32).abs() / 9;
        leaves(
            &mut p,
            x,
            y,
            8 + rng.next(9),
            [0x116154, 0x15835b, 0x59b558],
            &mut rng,
        );
        x += 12 + rng.next(8);
    }
    let mut i = 0;
    while i < 46 {
        let x = rng.next(233);
        let y = 161 - rng.next(7);
        p.line(x, 164, -2, -3 - rng.next(4), 0x93df54);
        if i % 3 == 0 || x > 170 {
            p.line(x, 164, 0, y - 164, 0x65b740);
            let c = if i % 2 == 0 { 0xff82a3 } else { 0xffed83 };
            p.glint(x, y - 1, c);
            p.span(y, x - 1, x + 1, c);
            p.span(y - 1, x, x, 0xfffee1);
        }
        i += 1;
    }
    i = 0;
    while i < 25 {
        let x = rng.next(186) + 24;
        let y = 59 + rng.next(83);
        p.line(x, y, 1, -rng.next(2), 0xfffc97);
        i += 1;
    }
    path(
        &mut p,
        [0xecff7b, 0x91da3d, 0x42af48, 0x248052],
        [0x60404e, 0x231830, 0x120e24],
    );
    p
}

const fn oak(p: &mut Canvas, origin: i32, sign: i32, drop: i32, rng: &mut Scatter) {
    let mut y = 44;
    while y < 160 {
        let bend = (y - 104) * (y - 104) / 380;
        let x = origin + sign * (19 + bend - drop / 2);
        let w = 10 + bend / 2;
        p.span(y, x - w, x + w, 0x39454c);
        let lit = x + sign * w;
        p.span(y, lit - 3, lit + 3, 0x735251);
        p.span(y, lit - 1 + sign * 2, lit + 1 + sign * 2, 0xaf7655);
        if y > 96 && y < 138 {
            let knot = x - sign * ((y - 125) * (y - 125) / 80);
            p.span(y, knot - 1, knot + 1, 0x273750);
        }
        if y < 104 && y > 64 {
            let branch = x + sign * (100 - y);
            p.span(y, branch - 4, branch + 4, 0x58484c);
        }
        y += 1;
    }
    let mut i = 0;
    while i < 4 {
        let x = origin + sign * (37 + i * 9);
        let y = 61 + drop + rng.next(16) - i * 5;
        p.line(x, y, 0, 23, 0x397849);
        let mut k = 0;
        while k < 5 {
            p.oval(x + k % 2 * 3 - 1, y + k * 5 + 3, 2, 3, 0x93d54c);
            k += 1;
        }
        i += 1;
    }
    let mut x = 4;
    while x < 91 {
        let y = 80 + drop - x * x / 116;
        leaves(
            p,
            origin + x * sign,
            y,
            14 + rng.next(9),
            [0x126359, 0x20865e, 0x98d841],
            rng,
        );
        x += 18;
    }
    x = 10;
    while x < 147 {
        let y = 47 + drop - x * x / 200;
        leaves(
            p,
            origin + x * sign,
            y,
            18 + rng.next(10),
            [0x16925c, 0x57bd46, 0xd2ef5a],
            rng,
        );
        x += 22;
    }
}

const fn leaves(p: &mut Canvas, x: i32, y: i32, w: i32, colors: [u32; 3], rng: &mut Scatter) {
    p.oval(x, y, w, w * 2 / 3, colors[0]);
    let mut dx = -w;
    while dx < w {
        let h = y - (w - dx.abs()) / 3;
        let r = w / 3 + rng.next(5);
        p.oval(x + dx, h, r, r - 2, colors[1]);
        p.oval(x + dx - 1, h - r + 3, r / 2, 2, colors[2]);
        dx += r;
    }
    let mut i = 0;
    while i < 8 {
        let u = x + rng.next(w * 2) - w;
        let v = y + rng.next(w) - w * 2 / 3;
        p.span(v, u - 1, u + 1, colors[1 + i % 2]);
        i += 1;
    }
}

const fn shore() -> Canvas {
    let mut p = Canvas([0; PIXELS]);
    p.wash(0, 61, 0x806ec5, 0xfc91a9);
    p.wash(62, 109, 0xff93a3, 0xffdf87);
    // Layers of haze warm the sun, with thin horizontal breaks at its foot.
    p.oval(144, 89, 34, 34, 0xffb487);
    p.oval(144, 89, 28, 28, 0xffc777);
    p.oval(144, 89, 23, 23, 0xffe07d);
    p.oval(144, 89, 20, 20, 0xffffbc);
    p.cloud(48, 66, 49, 0xdd759b, 0xffbe94);
    p.cloud(109, 52, 21, 0xffb8ad, 0xffdab1);
    p.cloud(194, 72, 41, 0xf48893, 0xffd692);
    p.cloud(206, 53, 23, 0xff9fa4, 0xffdfbb);
    p.cloud(103, 92, 24, 0xffc79b, 0xfff3af);
    p.span(94, 117, 134, 0xffec8c);
    p.span(102, 152, 171, 0xffd277);
    p.span(105, 125, 180, 0xffd17e);

    // Small V-shaped gulls flying into the sun.
    let mut i = 0;
    while i < 3 {
        let (x, y, w) = [(104, 77, 5), (95, 81, 3), (112, 71, 3)][i];
        p.line(x - w, y - 2, w, 2, 0x87547a);
        p.line(x, y, w, -2, 0x87547a);
        p.span(y - 2, x - w - 1, x - w + 1, 0x87547a);
        p.span(y - 2, x + w - 1, x + w + 1, 0x87547a);
        i += 1;
    }
    p.ridge(
        &[
            (0, 76),
            (51, 87),
            (67, 96),
            (79, 94),
            (93, 102),
            (104, 102),
            (120, 109),
            (171, 109),
            (192, 98),
            (201, 100),
            (233, 91),
        ],
        109,
        0xd07c95,
    );
    p.wash(110, 127, 0xf48d9c, 0xa77eb8);
    p.wash(128, 155, 0x9a83bc, 0x31b8c5);
    let mut rng = Scatter(24);
    let mut y = 110;
    while y < 156 {
        let w = (y - 110) / 4;
        let mut i = 0;
        while i < 11 {
            let x = rng.next(233);
            let tint = if y < 126 {
                0xffb6ac
            } else if y < 144 {
                0xd7a3c9
            } else {
                0x84e5d8
            };
            p.span(y, x, x + rng.next(7 + w), tint);
            i += 1;
        }
        let center = 144 + rng.next(11) - 5;
        let r = 21 - (y - 110) / 3 + rng.next(12);
        if y < 142 {
            p.span(
                y,
                center - r,
                center + r,
                if y < 126 { 0xffb868 } else { 0xfa9b9b },
            );
        }
        if y < 130 || y % 2 == 0 {
            let x = center - r + rng.next(r);
            let color = if y < 131 { 0xfff698 } else { 0xffca95 };
            p.span(y, x, x + rng.next(r) + r / 3, color);
            p.span(y, center + r, center + r + rng.next(6), color);
        }
        y += 1;
    }
    p.span(110, 37, 204, 0xffeca4);
    p.glint(148, 132, 0xfffdcc);
    p.glint(124, 122, 0xffffd4);
    p.glint(156, 116, 0xffffd4);
    p.glint(141, 144, 0xffecae);

    p.ridge(
        &[
            (0, 96),
            (43, 97),
            (58, 106),
            (67, 105),
            (80, 113),
            (95, 116),
        ],
        116,
        0x8f5d91,
    );
    p.ridge(
        &[(160, 122), (178, 117), (196, 115), (210, 110), (233, 98)],
        122,
        0x675591,
    );
    palm(&mut p, 193, 118, -1, 42, [0x675591, 0xac6292, 0xbc6786]);
    palm(&mut p, 201, 117, 1, 29, [0x675591, 0x9b588c, 0xb76083]);
    p.span(124, 174, 205, 0x8c689a);
    p.span(126, 182, 199, 0x8c689a);
    p.span(118, 34, 87, 0xb76c97);
    p.span(120, 30, 62, 0xaa6b98);

    // Shore break. Offset the next lip of foam from the one behind it.
    let mut x = 0;
    while x < 233 {
        let wave = ((x + 12) % 64 - 32i32).abs() / 7;
        let y0 = 151 + wave;
        let mut y = y0;
        while y <= 163 {
            let c = match y - y0 {
                0 => 0xbbf9d6,
                1..=3 => 0x56ddce,
                4..=6 => 0x3b9fc1,
                7..=8 => 0xffefd7,
                _ => 0xffab8b,
            };
            p.0[(y * 233 + x) as usize] = ink(c);
            y += 1;
        }
        x += 1;
    }
    palm(&mut p, 21, 164, 1, 103, [0x452e5c, 0x2d6672, 0xbb5266]);

    i = 0;
    while i < 4 {
        let x = [2, 15, 219, 234][i];
        leaves(
            &mut p,
            x,
            160,
            9 + rng.next(7),
            [0x35325e, 0x32616d, 0x539f8a],
            &mut rng,
        );
        i += 1;
    }
    path(
        &mut p,
        [0xffeea8, 0xffc484, 0xf69762, 0xc65c57],
        [0x9d4e69, 0x301a40, 0x170e30],
    );
    // Flat flecks of coral in the sand.
    i = 0;
    while i < 41 {
        let x = rng.next(233);
        let y = 168 + rng.next(6);
        p.span(
            y,
            x,
            x + rng.next(4),
            if i % 2 == 0 { 0xde7556 } else { 0xffd380 },
        );
        i += 1;
    }
    p
}

const fn palm(p: &mut Canvas, root: i32, y: i32, sign: i32, h: i32, colors: [u32; 3]) {
    let top = root + sign * h / 4;
    let mut i = 0;
    while i < h {
        let x = root + sign * i * i / h / 4;
        let r = (2 * h - i) / 31;
        p.span(y - i, x - r, x + r, colors[0]);
        let lit = x + sign * r;
        if i % 8 != 0 {
            p.span(y - i, lit - r / 3, lit + r / 3, colors[2]);
        }
        i += 1;
    }
    // Arched, split fronds. Keep the upper edge in sunlight.
    let mut k = 0;
    while k < 7 {
        let (dx, dy, arch) = [
            (-36, 2, 11),
            (-16, -19, 8),
            (23, -14, 9),
            (45, 5, 13),
            (-26, 24, 18),
            (29, 25, 17),
            (6, 34, 6),
        ][k];
        let mut t = 0;
        while t <= h {
            let x = top + sign * dx * t / 100;
            let curve = dy * t - 4 * arch * t * (h - t) / h;
            let yy = y - h + curve / 100;
            let mut w = 2 + (h - t) / 9;
            if t % 15 < 6 && t > 25 {
                w /= 2;
            }
            let r = if h > 60 || t * 3 < h { 1 } else { 0 };
            p.span(yy, x - r, x + r, colors[1]);
            let mut d = 1;
            while d <= w {
                let xx = x - sign * d / 2;
                p.span(
                    yy + d,
                    xx - r,
                    xx + r,
                    if d < 3 && h > 50 {
                        colors[1]
                    } else {
                        colors[0]
                    },
                );
                d += 1;
            }
            t += 1;
        }
        k += 1;
    }
}

const fn aurora() -> Canvas {
    let mut p = Canvas([0; PIXELS]);
    p.wash(0, 75, 0x17174e, 0x5a3d99);
    p.wash(76, 119, 0x6041a4, 0xff97cb);
    p.wash(120, 163, 0x7caafa, 0xc794eb);

    // Two overlapping curtains of light. A lower, narrow luminous edge
    // follows the slower bend of the veil above it.
    let mut rng = Scatter(42);
    let mut x = 0;
    let mut ripple = 0;
    while x < 233 {
        let fold = ((x + 35) % 176 - 88i32).abs();
        let y = 76 - (fold * fold * (264 - 2 * fold)) / 19_000;
        if x % 3 == 0 {
            ripple = rng.next(5);
        }
        let height = 32 + ripple;
        let mut t = 0;
        while t < height {
            let c = match t * 9 / height {
                0 => 0x3a3990,
                1 => 0x35529e,
                2 => 0x286fad,
                3 => 0x198db4,
                4 => 0x1aa8be,
                5 => 0x16c6c1,
                6 => 0x37eed6,
                7 => 0x9bffe1,
                _ => 0x57b4d0,
            };
            p.0[((y + t - height) * 233 + x) as usize] = ink(c);
            t += 1;
        }
        let k = x - 72;
        if x < 168 {
            let y2 = 89 - k * k / 132;
            let mut d = 0;
            while d < 12 && y2 - d as i32 > y {
                let c = [0x585bbb, 0x4d82ca, 0x3b99d2, 0x75f3f3, 0x9ceafc, 0x8491d9][d / 2];
                p.0[(y2 as usize - d) * 233 + x as usize] = ink(c);
                d += 1;
            }
        }
        x += 1;
    }
    let mut i = 0;
    while i < 92 {
        let x = rng.next(233);
        let y = 8 + rng.next(96);
        if i % 11 == 0 {
            p.glint(x, y, 0xe4fcff);
        } else {
            p.span(y, x, x, if i % 2 == 0 { 0x98f2ff } else { 0xffdcff });
        }
        i += 1;
    }
    p.oval(170, 74, 18, 18, 0x8b67c9);
    p.oval(170, 74, 15, 15, 0xc0a3f6);
    p.oval(170, 74, 13, 13, 0xfff9d3);
    p.oval(175, 71, 11, 11, 0x8b67c9);
    p.glint(174, 69, 0xfffff4);

    // Alpenglow on the snow line above a frozen blue tarn.
    p.ridge(
        &[
            (0, 114),
            (23, 106),
            (35, 96),
            (45, 104),
            (53, 101),
            (74, 116),
            (94, 100),
            (103, 103),
            (116, 90),
            (141, 112),
            (155, 103),
            (163, 107),
            (186, 91),
            (203, 106),
            (233, 96),
        ],
        126,
        0x764ba3,
    );
    p.ridge(
        &[(93, 112), (116, 90), (118, 96), (123, 99), (135, 111)],
        116,
        0xb085db,
    );
    p.ridge(
        &[
            (0, 100),
            (39, 107),
            (52, 89),
            (61, 95),
            (67, 92),
            (86, 111),
            (104, 113),
            (123, 102),
            (142, 117),
            (164, 111),
            (183, 85),
            (196, 100),
            (202, 99),
            (233, 116),
        ],
        128,
        0x494293,
    );
    p.ridge(
        &[(35, 112), (52, 89), (49, 101), (53, 100), (52, 108)],
        115,
        0x7e6fd4,
    );
    p.ridge(
        &[(157, 119), (183, 85), (180, 103), (187, 100), (180, 115)],
        119,
        0x7e6fd4,
    );
    p.ridge(
        &[(109, 114), (123, 102), (119, 111), (123, 109), (119, 117)],
        118,
        0x7e6fd4,
    );
    p.ridge(&[(173, 99), (183, 85), (195, 99)], 99, 0xe6dfff);
    p.ridge(
        &[(178, 100), (181, 95), (183, 97), (185, 93), (196, 100)],
        100,
        0x494293,
    );
    p.ridge(&[(44, 99), (52, 89), (63, 98)], 98, 0xe6dfff);
    p.ridge(
        &[(45, 99), (50, 98), (52, 95), (55, 97), (57, 96), (62, 98)],
        99,
        0x5e57b6,
    );
    p.ridge(
        &[
            (0, 110),
            (51, 116),
            (91, 127),
            (119, 118),
            (147, 126),
            (233, 111),
        ],
        131,
        0x3a347c,
    );

    x = 0;
    while x < 231 {
        let y = 115 - (x - 110i32).abs() / 7 + rng.next(10);
        let mut h = 0;
        while y + h < 133 {
            let w = h / 3;
            p.span(y + h, x - w, x + w, 0x292359);
            h += 1;
        }
        x += 3 + rng.next(5);
    }
    p.span(133, 0, 232, 0xffd9fa);
    i = 0;
    while i < 65 {
        let x = rng.next(233);
        let y = 135 + rng.next(19);
        let color = if (x - 170).abs() < 20 {
            0xffd9fa
        } else {
            0x95dcf8
        };
        p.span(y, x, x + rng.next(15), color);
        i += 1;
    }
    fir(&mut p, 48, 147, 55);
    fir(&mut p, 17, 163, 113);
    fir(&mut p, 199, 145, 62);
    fir(&mut p, 225, 158, 105);
    p.oval(45, 161, 65, 18, 0x6665c7);
    p.oval(42, 159, 61, 17, 0x9b91ef);
    p.oval(205, 157, 79, 10, 0x7060ce);
    p.oval(202, 155, 74, 9, 0xafb9ff);
    fir(&mut p, 33, 157, 41);
    fir(&mut p, 218, 165, 51);
    p.oval(96, 166, 98, 9, 0x96cdff);
    path(
        &mut p,
        [0xf5faff, 0xc5e8ff, 0x77cefb, 0x499be7],
        [0x574cb7, 0x21194a, 0x0e102a],
    );
    i = 0;
    while i < 13 {
        let x = rng.next(233);
        let len = 3 + rng.next(7);
        let mut d = 0;
        while d < len {
            let w = (len - d) / 3;
            p.span(174 + d, x - w, x + w, 0x52aeef);
            p.span(174 + d, x - w, x, 0x98e8ff);
            d += 1;
        }
        i += 1;
    }
    p
}

const fn fir(p: &mut Canvas, x: i32, y: i32, h: i32) {
    p.line(x, y, 0, -h, 0x191946);
    let mut k = 0;
    while k < 6 {
        let peak = y - h + k * h / 9;
        let height = h * (19 + k * 4) / 100;
        let mut d = 0;
        while d <= height {
            let w = 2 * d / 3;
            let row = peak + d;
            p.span(row, x - w, x + w, 0x282569);
            if d * 3 < height * 2 {
                p.span(row, x - w, x + w, 0x867ada);
                p.span(row, x - w, x, 0xc4ddff);
            } else {
                p.span(row, x - w, x - w / 2, 0x5a54bd);
                if d != height {
                    p.span(row, x - w - 1, x - w + 1, 0xc4ddff);
                }
            }
            d += 1;
        }
        k += 1;
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_change_restores_every_pixel_of_the_painting() {
        let mut pixels = [0; PIXELS];
        let mut fb = Framebuffer::new(RENDER_WIDTH, RENDER_HEIGHT, &mut pixels).unwrap();
        for (region, canvas) in [&WOODS, &BEACH, &WINTER].iter().enumerate() {
            draw(&mut fb, region as u8);
            assert!(
                fb.pixels() == canvas.0,
                "wrong backdrop for {}",
                NAMES[region]
            );
        }
    }
}
