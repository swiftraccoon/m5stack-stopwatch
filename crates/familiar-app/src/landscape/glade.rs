//! A moonlit clearing. The two big trees frame the playable part of
//! the circle. Keep high contrast away from the three moving caps.

use super::{Canvas, PIXELS, Run, Scatter};

static ART: Canvas = clearing();
pub(super) static GLADE: [Run; ART.count()] = ART.pack();

const fn clearing() -> Canvas {
    let mut p = Canvas([0; PIXELS]);
    let mut rng = Scatter(738);
    p.wash(0, 112, 0x1f164c, 0x35bbab);
    // Pinprick stars and a band of pale mist between the trunks.
    let mut i = 0;
    while i < 108 {
        let x = 8 + rng.next(217);
        let y = 16 + rng.next(77);
        if i % 8 == 0 {
            p.glint(x, y, 0xc1fcff);
        } else {
            p.span(y, x, x, 0x74cdda);
        }
        i += 1;
    }
    let mut x = -10;
    while x < 250 {
        let w = 3 + rng.next(6);
        let bend = (116 - x) / 6;
        let mut y: i32 = 0;
        while y < 116 {
            let left = x + bend * y * y / 13456;
            p.span(y, left, left + w + y / 38, 0x275679);
            p.span(y, left + 1, left + 2, 0x32668a);
            y += 1;
        }
        p.line(x, 76, -12, -22, 0x275679);
        p.line(x + 4, 83, 14, -21, 0x275679);
        x += 11 + rng.next(20);
    }
    // Hills behind the hedge, a narrow stripe of light on the turf.
    p.ridge(
        &[
            (0, 68),
            (36, 84),
            (92, 102),
            (144, 97),
            (195, 77),
            (233, 58),
        ],
        124,
        0x20647a,
    );
    p.wash(113, 182, 0x236666, 0x172046);
    p.wash(183, 232, 0x172046, 0x100c25);
    x = -5;
    while x < 244 {
        let y = 112 - (x - 116).abs() / 9 - rng.next(8);
        p.oval(x, y, 12, 10, 0x228775);
        p.oval(x, y + 4, 13, 9, 0x154a60);
        p.oval(x + 3, y + 10, 11, 6, 0x103755);
        p.line(x + 2, y + 10, -4, -7, 0x287f79);
        x += rng.next(6) + 4;
    }
    i = 0;
    while i < 175 {
        let x = rng.next(232);
        let y = 116 + rng.next(61);
        p.span(
            y,
            x,
            x + rng.next(7),
            if i % 5 == 0 { 0x3c8d84 } else { 0x21445c },
        );
        i += 1;
    }
    tree(&mut p, 0, 1, &mut rng);
    tree(&mut p, 232, -1, &mut rng);
    // Deep foreground plants frame the action and leave room for text.
    i = 0;
    while i < 66 {
        let side = if i % 2 == 0 { 1 } else { -1 };
        let x = 116 + side * (44 + rng.next(80));
        let y = 227 - (x - 116).abs() * 2 / 3 + rng.next(22);
        p.oval(x, y, 13, 12, 0x0a1935);
        let dx = rng.next(16) - 8;
        p.line(x, y, dx, -13, 0x14727a);
        p.line(x + 1, y, dx, -13, 0x154d59);
        p.line(x - 2, y, 3, -9, 0x20676a);
        if i % 3 == 1 {
            p.glint(x + dx, y - 13, 0xf780ae);
            p.span(y - 13, x + dx, x + dx, 0xffffb0);
        }
        i += 1;
    }
    // Tiny suspended lamps along the leading branches.
    lamp(&mut p, 33, 70);
    lamp(&mut p, 46, 82);
    lamp(&mut p, 183, 72);
    lamp(&mut p, 198, 63);
    p
}

const fn tree(p: &mut Canvas, base: i32, side: i32, rng: &mut Scatter) {
    let mut y: i32 = 0;
    while y < 138 {
        let d = (y - 97).abs();
        let x = 16 + d * d / 125 + if y > 116 { (y - 116) * 2 } else { 0 };
        let edge = base + side * x;
        let (a, b) = if side == 1 { (0, edge) } else { (edge, 232) };
        p.span(y, a, b, 0x121536);
        let k = edge - side * 3;
        p.span(y, k - 2, k + 2, 0x382756);
        p.span(y, edge, edge, 0x805485);
        p.span(y, k - 9, k - 8, 0x291e47);
        y += 1;
    }
    let mut i = 0;
    while i < 92 {
        let x = rng.next(120);
        let y = 30 - x / 5 + rng.next(17);
        let cx = base + side * x;
        let w = 8 + rng.next(14);
        p.oval(cx, y, w, 11, 0x3b948c);
        p.oval(cx, y - 3, w + 1, 11, 0x124766);
        p.oval(cx, y - 9, w + 3, 12, 0x142650);
        if i % 6 == 1 {
            let mut j = 0;
            let length = 4 + rng.next(9);
            while j < length {
                let u = cx + if j % 2 == 0 { 1 } else { -1 };
                p.line(u, y + 10 + j * 3, 0, 2, 0x287074);
                p.line(u, y + 10 + j * 3, u - cx, 1, 0x3a9d8a);
                j += 1;
            }
        }
        i += 1;
    }
    i = 0;
    while i < 84 {
        let x = rng.next(108);
        let y = 123 - x / 12 + rng.next(18);
        let cx = base + side * x;
        p.line(cx, y, 1 + rng.next(3), -5, 0x238774);
        if i % 4 == 0 {
            p.glint(cx + 1, y - 5, 0xf697bb);
            p.span(y - 5, cx + 1, cx + 1, 0xfff2b0);
        }
        i += 1;
    }
}

const fn lamp(p: &mut Canvas, x: i32, y: i32) {
    p.line(x, y - 8, 0, -29, 0x151635);
    p.oval(x, y, 7, 9, 0x695077);
    p.oval(x, y, 5, 7, 0xc36764);
    p.oval(x, y, 4, 6, 0xffad4f);
    p.oval(x, y, 2, 5, 0xffea88);
    p.span(y - 7, x - 3, x + 3, 0x1c193a);
    p.span(y - 6, x - 4, x + 4, 0x462444);
    p.span(y + 6, x - 4, x + 4, 0x462444);
    p.span(y + 7, x - 2, x + 2, 0x1c193a);
    p.line(x, y + 8, 0, 3, 0xf6ae58);
}

#[cfg(test)]
mod tests {
    use super::*;
    use familiar_render::Framebuffer;

    #[test]
    fn packed_glade_reconstructs_the_complete_clearing() {
        let mut pixels = [0; PIXELS];
        let mut fb = Framebuffer::new(233, 233, &mut pixels).unwrap();
        super::super::garden(&mut fb);
        assert!(fb.pixels() == ART.0);
        assert!(!fb.pixels().contains(&0));
    }
}
