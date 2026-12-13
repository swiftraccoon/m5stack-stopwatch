//! Home scenery behind the pet, which stays clear of the controls and
//! foreground visitors. Movement depends only on the watch's sample time.

use crate::{Session, animation::wave, landscape, palette::measured_shade};
use familiar_render::{Framebuffer, Rgb565};

const fn shade(r: u8, g: u8, b: u8) -> Rgb565 {
    measured_shade(Rgb565::from_rgb(r, g, b))
}

pub(crate) fn draw(fb: &mut Framebuffer<'_>, session: &Session) {
    // A slow breeze and a few softly blinking stars. Keep the scene still
    // while dim, without requesting extra scans for ambient movement.
    let ms = if session.dimmed() { 0 } else { session.now_ms };
    if session.night() {
        landscape::moonrise(fb);
        twinkle(fb, ms);
    }
    grass(fb, ms);
    if let Some(age) = session.fireflies() {
        swarm(fb, age);
    }
}

fn grass(fb: &mut Framebuffer<'_>, ms: u64) {
    const LEAF: Rgb565 = shade(49, 160, 145);
    const STEM: Rgb565 = shade(29, 89, 101);
    const MOSS: Rgb565 = shade(21, 42, 64);
    for (x, y, height) in [(23, 139, 6), (34, 136, 5), (122, 136, 5), (135, 139, 8)] {
        let wind = wave(ms + x as u64 * 7, 3200);
        let offset = (wind * 2.8) as i32;
        fb.row_mut(y as usize)[x as usize - 4..=x as usize + 4].fill(MOSS.0);
        for i in 0..height {
            let dx = i * offset / (height - 1);
            let color = if i + 2 >= height { LEAF } else { STEM };
            fb.set((x + dx) as usize, (y - i) as usize, color);
            if i + 1 < height {
                fb.set((x + dx + 1) as usize, (y - i) as usize, STEM);
            }
            if i < 4 {
                fb.set((x - i) as usize, (y - i) as usize, STEM);
                fb.set((x + i + 1) as usize, (y - i) as usize, STEM);
                if i < 3 {
                    fb.set((x - i - 1) as usize, (y - i) as usize, LEAF);
                    fb.set((x + i + 2) as usize, (y - i) as usize, LEAF);
                }
            }
        }
    }
}

fn twinkle(fb: &mut Framebuffer<'_>, ms: u64) {
    const LIGHT: [Rgb565; 4] = [
        shade(88, 84, 154),
        shade(138, 139, 211),
        shade(169, 202, 255),
        shade(248, 239, 222),
    ];
    for (x, y, delay) in [(54, 17, 0), (133, 43, 930), (18, 66, 1870), (77, 27, 2430)] {
        let pulse = (ms + delay) % 3300;
        let level = 3usize.saturating_sub(pulse.abs_diff(1650) as usize / 230);
        fb.set(x, y, LIGHT[level]);
        if level >= 2 {
            for (dx, dy) in [(0, 1), (1, 0), (2, 1), (1, 2)] {
                fb.set(x + dx - 1, y + dy - 1, LIGHT[level - 2]);
            }
        }
    }
}

// A puff scatters lights from the flowers. They circle in loose pairs,
// then slowly float back down. Keep them behind the pet and the visitor.
fn swarm(fb: &mut Framebuffer<'_>, age: u64) {
    for (i, (x, y)) in [
        (21., 72.),
        (135., 56.),
        (30., 99.),
        (132., 88.),
        (55., 20.),
        (80., 24.),
        (30., 45.),
        (130., 112.),
        (29., 116.),
        (130., 35.),
    ]
    .into_iter()
    .enumerate()
    {
        let delay = i as u64 * 96;
        let Some(elapsed) = age.checked_sub(delay) else {
            continue;
        };
        let remaining = 10_000 - age;
        let t = (elapsed.min(remaining) as f32 / 1600.).min(1.);
        let lift = t * (2. - t);
        let home = if x < 80. { 28. } else { 130. };
        let drift = 8. * wave(age + delay, 2300 + delay);
        let flutter = 6. * wave(age + 700, 1450 + delay);
        let xx = home + lift * (x - home + drift);
        let yy = 128. + lift * (y - 128. + flutter);
        let pulse = wave(age + 3 * delay, 1600);
        let light = ((3. + 1.9 * pulse) * (lift * 3.).min(1.)) as usize;
        glow(fb, xx as usize, yy as usize, light, (elapsed / 90) % 2 == 0);
    }
}

fn glow(fb: &mut Framebuffer<'_>, x: usize, y: usize, light: usize, rising: bool) {
    const GOLD: [Rgb565; 5] = [
        shade(46, 51, 60),
        shade(89, 91, 63),
        shade(198, 162, 69),
        shade(255, 222, 79),
        shade(255, 255, 190),
    ];
    for dy in 0..=8 {
        for dx in 0..=8 {
            let ring = match (dx as i32 - 4).pow(2) + (dy as i32 - 4).pow(2) {
                0 => 0,
                1 => 1,
                2..=4 => 2,
                5..=10 => 3,
                11..=17 => 4,
                _ => continue,
            };
            if ring <= light {
                fb.set(x + dx - 4, y + dy - 4, GOLD[light - ring]);
            }
        }
    }
    if light >= 3 {
        const WING: Rgb565 = shade(151, 209, 201);
        let top = if rising { y - 3 } else { y - 2 };
        for x in [x - 1, x + 1] {
            fb.set(x, y - 2, WING);
        }
        fb.set(x - 2, top, WING);
        fb.set(x + 2, top, WING);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Screen;
    use familiar_drivers::display::Window;
    use familiar_render::{RENDER_HEIGHT, RENDER_WIDTH};

    #[test]
    fn moonrise_and_dawn_update_the_retained_view_without_touching_the_hud() {
        let mut session = Session::new(7);
        let mut screen = Screen::BLANK;
        let mut panel = [0; RENDER_WIDTH * RENDER_HEIGHT];
        let mut day = panel;
        for (step, minute) in [None, Some(21 * 60), Some(7 * 60), Some(23 * 60), None]
            .into_iter()
            .enumerate()
        {
            session.observe_watch(None, minute);
            for window in screen.render(&session) {
                assert_eq!(window == Window::FULL, step == 0);
                window
                    .write_rgb565(
                        |x, y| {
                            if step != 0 {
                                assert!((72..394).contains(&x) && (72..394).contains(&y));
                            }
                            let value = screen.pixel(x, y);
                            panel[usize::from(y / 2) * RENDER_WIDTH + usize::from(x / 2)] = value;
                            value
                        },
                        |_, _| Ok::<_, ()>(()),
                    )
                    .unwrap();
            }
            if step == 0 {
                day = panel;
            }
            assert_eq!(panel == day, step % 2 == 0);
            assert!(screen.render(&session).next().is_none());
        }
    }
}
