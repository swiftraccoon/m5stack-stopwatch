//! Choose a renderer for each mode and identify the changed parts of the frame.

use familiar_core::{CareAction, Species};
use familiar_drivers::display::{PANEL_HEIGHT, PANEL_WIDTH, Window};
use familiar_render::{
    Camera, Framebuffer, RENDER_HEIGHT, RENDER_WIDTH, RasterVertex, Rgb565, Vec3,
    rasterize_front_face,
};
use familiar_rig::{Joint, Pivots};

use crate::{
    Session, ambient,
    animation::Pose,
    arcade::{self, Spans},
    garden, hud, outdoors,
    play::Mode,
};

struct PetModel {
    vertices: &'static [([f32; 3], Joint, bool)],
    pivots: Pivots,
    faces: &'static [([u16; 3], u16)],
}

include!(concat!(env!("OUT_DIR"), "/pet.rs"));

const SIZE: usize = 161;
pub(super) const BAND: usize = 8;
pub(super) const BANDS: usize = RENDER_HEIGHT.div_ceil(BAND);
const _: () =
    assert!(RENDER_WIDTH * 2 == PANEL_WIDTH as usize && RENDER_HEIGHT * 2 == PANEL_HEIGHT as usize);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Backdrop {
    Sky,
    Trail(u8),
    Garden,
}

// An explicit zero discriminant keeps the entire blank screen in BSS.
// Otherwise a nonzero Option niche adds over 200 KiB to the flash image.
#[repr(u8)]
#[derive(PartialEq, Eq)]
enum Status {
    Blank,
    Drawn(hud::Snapshot, hud::Shift),
    Ambient(ambient::Snapshot),
    Arcade(Backdrop, Spans),
}

/// Static storage for the last composed frame and the next frame.
/// Place this in a static cell on the watch to avoid a large stack frame.
pub struct Screen<D = [u16; DEPTH_PIXELS], C = [u16; FRAME_PIXELS]> {
    pixels: C,
    viewport: [u16; RENDER_WIDTH * RENDER_HEIGHT],
    depth: D,
    status: Status,
    save_warning: bool,
}

/// Number of RGB565 entries in the retained logical image.
pub const FRAME_PIXELS: usize = RENDER_WIDTH * RENDER_HEIGHT;

/// Scratch storage for the pet depth buffer and miniature scenes.
pub const DEPTH_PIXELS: usize = SIZE * SIZE;

fn full_frame(pixels: &mut [u16; FRAME_PIXELS]) -> Framebuffer<'_> {
    Framebuffer::new(RENDER_WIDTH, RENDER_HEIGHT, pixels)
        .expect("FRAME_PIXELS covers the full render surface")
}

impl Screen {
    /// Blank storage. The first render repaints the whole panel.
    pub const BLANK: Self = Self::with_depth([0; DEPTH_PIXELS]);
}

impl<D: AsMut<[u16]>> Screen<D> {
    /// Use a separate scratch buffer with at least [`DEPTH_PIXELS`] elements.
    pub const fn with_depth(depth: D) -> Self {
        Self::with_buffers(depth, [0; FRAME_PIXELS])
    }
}

impl<D: AsMut<[u16]>, C: core::borrow::BorrowMut<[u16; FRAME_PIXELS]>> Screen<D, C> {
    /// Keep the drawing surface on chip while supplying retained image and
    /// miniature scratch storage from the board's external memory.
    pub const fn with_buffers(depth: D, pixels: C) -> Self {
        Self {
            pixels,
            viewport: [0; RENDER_WIDTH * RENDER_HEIGHT],
            depth,
            status: Status::Blank,
            save_warning: false,
        }
    }

    /// Sample an absolute panel coordinate using nearest-neighbor doubling.
    /// Out-of-range coordinates return black.
    pub fn pixel(&self, x: u16, y: u16) -> u16 {
        if x >= PANEL_WIDTH || y >= PANEL_HEIGHT {
            return 0;
        }
        self.pixels.borrow()[usize::from(y / 2) * RENDER_WIDTH + usize::from(x / 2)]
    }

    /// Pack a changed window directly from the retained image for DMA.
    pub fn stream(&self, window: Window) -> familiar_drivers::display::Doubled<'_> {
        window.doubled(self.pixels.borrow())
    }

    /// Show a persistent warning while the running pet cannot be saved.
    /// This belongs to the device and never becomes part of the saved pet.
    pub fn set_save_warning(&mut self, visible: bool) {
        self.save_warning = visible;
    }

    /// Request a complete repaint after a failed display transfer.
    pub fn invalidate(&mut self) {
        self.status = Status::Blank;
    }

    /// Render one frame and return all windows that need transferring.
    /// Consume them before rendering again or call [`Self::invalidate`].
    pub fn render(&mut self, session: &Session) -> impl Iterator<Item = Window> + use<D, C> {
        if session.ambient() {
            let next = ambient::Snapshot::new(session, self.save_warning);
            let windows = if self.status == Status::Ambient(next) {
                [None; BANDS]
            } else {
                let mut fb = full_frame(&mut self.viewport);
                next.draw(&mut fb);
                let full = self.status == Status::Blank;
                self.status = Status::Ambient(next);
                self.compose::<RENDER_WIDTH>(full, None, hud::Shift::default())
            };
            return [None; hud::WINDOWS].into_iter().chain(windows).flatten();
        }
        if let Some((backdrop, spans)) = self.draw_game(session) {
            // A renderer may skip every menu frame between two courses.
            // Only reuse object bounds when the background also matches.
            let (full, bounds) = match self.status {
                Status::Arcade(old, previous) if old == backdrop => {
                    (false, Some(previous.union(spans)))
                }
                Status::Arcade(..) => (false, None),
                Status::Blank | Status::Drawn(..) | Status::Ambient(_) => (true, None),
            };
            self.status = Status::Arcade(backdrop, spans);
            let windows = self.compose::<RENDER_WIDTH>(full, bounds, hud::Shift::default());
            return [None; hud::WINDOWS].into_iter().chain(windows).flatten();
        }
        let status = hud::Snapshot::new(session, self.save_warning);
        let shift = if session.play.home() {
            hud::Shift::home(session.now_ms)
        } else {
            hud::Shift::default()
        };
        let moved = matches!(
            self.status, Status::Drawn(previous, old)
                if old != shift && previous.closet == status.closet
        );
        let previous = match self.status {
            Status::Drawn(old, _) if !moved && old.closet == status.closet => Some(old),
            _ => None,
        };
        let full = previous.is_none();
        let mut controls = [None; hud::WINDOWS];
        if previous != Some(status) {
            let mut fb = full_frame(self.pixels.borrow_mut());
            controls = hud::draw(&mut fb, status, previous, shift);
            self.status = Status::Drawn(status, shift);
        }
        // Home fits twice in the game surface. Reuse its second half for
        // depth so the full-size pet and its z-buffer stay in internal RAM.
        let (pixels, spare) = self.viewport.split_at_mut(DEPTH_PIXELS);
        let mut viewport = Framebuffer::new(SIZE, SIZE, pixels)
            .expect("the viewport split reserves SIZE squared pixels");
        viewport.fill(hud::NIGHT);
        if session.companion_active() {
            crate::companionship::draw(&mut viewport, spare, session);
        } else if session.nest.open {
            crate::nest::draw(&mut viewport, spare, session);
        } else if session.showing_details() {
            crate::details::draw(&mut viewport, session);
        } else {
            let depth = &mut spare[..DEPTH_PIXELS];
            depth.fill(u16::MAX);
            draw_pet(&mut viewport, depth, session);
            if session.play.home() && session.pet.alive && !session.pet.asleep {
                crate::nest::show_find(&mut viewport, session);
                crate::calendar::draw(&mut viewport, session);
                crate::mind::bubble(&mut viewport, session);
                crate::tricks::dance_lights(&mut viewport, session);
            }
            hud::prompt(&mut viewport, session);
        }

        let mut windows = self.compose::<SIZE>(full, None, shift);
        if full {
            controls.fill(None);
        }
        if moved {
            windows = ring_windows();
        }
        controls.into_iter().chain(windows).flatten()
    }

    // Home and wardrobe share the smaller pet viewport. Each full-screen
    // renderer identifies its backdrop and the pixels that can move over it.
    fn draw_game(&mut self, session: &Session) -> Option<(Backdrop, Spans)> {
        let mut fb = full_frame(&mut self.viewport);
        let scratch = self.depth.as_mut();
        let warning = self.save_warning;
        let frame = match &session.play.mode {
            Mode::Home | Mode::Closet(_) => return None,
            Mode::Starcatch(round) => {
                let spans = arcade::draw_round(&mut fb, scratch, session, round);
                (Backdrop::Sky, spans)
            }
            Mode::StarcatchResults(result) => {
                let spans = arcade::draw_results(&mut fb, session, result, warning);
                (Backdrop::Sky, spans)
            }
            Mode::Outing(page) => {
                let (region, spans) = outdoors::draw(&mut fb, scratch, session, page, warning);
                (Backdrop::Trail(region), spans)
            }
            Mode::Friends(page) => {
                let spans = garden::draw(&mut fb, scratch, session, page, warning);
                (Backdrop::Garden, spans)
            }
        };
        Some(frame)
    }

    // Compare only the requested square and send a tight span per band.
    fn compose<const SIDE: usize>(
        &mut self,
        full: bool,
        spans: Option<Spans>,
        shift: hud::Shift,
    ) -> [Option<Window>; BANDS] {
        let origin = (RENDER_WIDTH - SIDE) / 2;
        let (x0, y0) = shift.at(origin, origin);
        let mut windows = [None; BANDS];
        for (band, slot) in windows.iter_mut().take(SIDE.div_ceil(BAND)).enumerate() {
            let first = band * BAND;
            let end = (first + BAND).min(SIDE);
            let (mut left, mut right) = (SIDE, 0);
            let (from, to) = spans.as_ref().map_or((0, SIDE), |s| s.range(band));
            if from >= to {
                continue;
            }
            for y in first..end {
                // Clip the four corners around the stationary action icons.
                let inset = if SIDE == SIZE { corner_inset(y) } else { 0 };
                let offset = (y + y0) * RENDER_WIDTH + x0;
                let dest = &mut self.pixels.borrow_mut()[offset..offset + SIDE];
                let src = &self.viewport[y * SIDE..(y + 1) * SIDE];
                let start = from.max(inset);
                let end = to.min(SIDE - inset);
                if start >= end {
                    continue;
                }
                let row = &mut dest[start..end];
                for (i, (pixel, &color)) in row.iter_mut().zip(&src[start..end]).enumerate() {
                    if *pixel != color {
                        *pixel = color;
                        left = left.min(start + i);
                        right = right.max(start + i);
                    }
                }
            }
            if !full && left <= right {
                let x = |n| ((x0 + n) * 2) as u16;
                let y = |n| ((y0 + n) * 2) as u16;
                *slot = Some(
                    Window::new(x(left), y(first), x(right) + 1, y(end) - 1)
                        .expect("whole render pixels are aligned within the panel"),
                );
            }
        }
        if full {
            windows[0] = Some(Window::FULL);
        }
        windows
    }
}

// Moving the ring changes both edges of every arc. Cover the old and new
// locations in complete bands, excluding the unused corners of the panel.
fn ring_windows() -> [Option<Window>; BANDS] {
    const RADIUS: usize = 113; // 111-pixel HUD plus one diagonal step.
    core::array::from_fn(|band| {
        let first = band * BAND;
        let last = (first + BAND).min(RENDER_HEIGHT) - 1;
        let dy = 116usize.clamp(first, last).abs_diff(116);
        let half = (RADIUS * RADIUS).checked_sub(dy * dy)?.isqrt();
        Some(
            Window::new(
                (2 * (116 - half)) as u16,
                (2 * first) as u16,
                (2 * (116 + half) + 1) as u16,
                (2 * last + 1) as u16,
            )
            .expect("ring bands stay inside the panel"),
        )
    })
}

pub(super) fn corner_inset(y: usize) -> usize {
    if y.abs_diff(SIZE / 2) > 34 { 17 } else { 0 }
}

fn draw_pet(fb: &mut Framebuffer<'_>, depth: &mut [u16], session: &Session) {
    let pose = Pose::sample(session);
    let camera = Camera::new(Vec3::new(0.0, 0.0, -5.0), 264.0);

    if session.play.home() && session.pet.alive {
        garden::meadow(fb, session);
    }

    // Feet anchor the breathing pose. The moving shadow stays on the floor.
    for y in 133..=145 {
        for x in 22..=138 {
            let dx = x as i32 - 80;
            let dy = y as i32 - 139;
            if dx * dx + dy * dy * 81 < 3200 - (pose.hop * 1200.0) as i32 {
                fb.set(x, y, Rgb565::from_rgb(38, 36, 68));
            }
        }
    }

    if session.play.home() && session.pet.alive {
        garden::flowers(fb, session);
    }
    model(fb, depth, session, pose, camera);
    if session.play.home() && session.pet.alive && !session.pet.asleep {
        garden::visitor(fb, session);
    }
    if let Some((action, ms)) = session.feedback() {
        accents(fb, action, ms, session.outfit());
    } else if session.pet.alive && !session.pet.asleep && session.play.home() {
        let held = session.motion.cuddle_ms();
        for (x, delay) in [(22, 180), (131, 530)] {
            if held > delay {
                let t = ((held - delay) % 750) as usize;
                if t < 630 {
                    hud::heart(fb, x, 54 - t / 14, hud::COLORS[3]);
                }
            }
        }
    }
    if let Some((start, _, earned)) = session.play.reward
        && session.pet.alive
        && !session.pet.asleep
    {
        let age = session.now_ms - start;
        for (i, x) in [30, 135, 50]
            .into_iter()
            .take(usize::from(earned))
            .enumerate()
        {
            if let Some(t @ 0..800) = age.checked_sub(i as u64 * 125) {
                let inset = (t as usize / 52).min(14);
                hud::sparkle(
                    fb,
                    if i == 1 { x - inset } else { x + inset },
                    137 - t as usize / 9,
                );
            }
        }
    }
}

// The inactive home depth buffer has space for two planes up to 113×113.
// Blit the projected model over its surroundings, with black as the key.
pub(super) fn miniature<const SIDE: usize, const MIRROR: bool>(
    fb: &mut Framebuffer<'_>,
    scratch: &mut [u16],
    session: &Session,
    pose: Pose,
    (cx, cy): (usize, usize),
    focal: f32,
) {
    const {
        assert!(SIDE > 0 && 2 * SIDE * SIDE <= SIZE * SIZE);
    }
    let (pixels, depth) = scratch.split_at_mut(SIDE * SIDE);
    let mut mini = Framebuffer::new(SIDE, SIDE, pixels)
        .expect("the miniature split reserves SIDE squared pixels");
    mini.fill(Rgb565(0));
    let depth = &mut depth[..SIDE * SIDE];
    depth.fill(u16::MAX);
    let camera = Camera::new(Vec3::new(0., 0., -5.), focal);
    model(&mut mini, depth, session, pose, camera);
    let left = cx - SIDE / 2;
    for (y, row) in pixels.as_chunks::<SIDE>().0.iter().enumerate() {
        let dest = &mut fb.row_mut(cy + y - SIDE / 2)[left..left + SIDE];
        for (x, dest) in dest.iter_mut().enumerate() {
            let pixel = row[if MIRROR { SIDE - 1 - x } else { x }];
            if pixel != 0 {
                *dest = pixel;
            }
        }
    }
}

pub(super) fn model(
    fb: &mut Framebuffer<'_>,
    depth: &mut [u16],
    session: &Session,
    pose: Pose,
    camera: Camera,
) {
    let pet = &MODELS[session.species() as usize];
    pet.draw(fb, depth, &pose, camera, |_, color| Rgb565(color));
    if session.outfit() != 0 {
        crate::wardrobe::draw(
            fb,
            depth,
            &pose,
            &pet.pivots,
            camera,
            session.outfit(),
            if session.pet.alive { session.now_ms } else { 0 },
        );
    }
}

impl PetModel {
    fn draw(
        &self,
        fb: &mut Framebuffer<'_>,
        depth: &mut [u16],
        pose: &Pose,
        camera: Camera,
        shade: impl Fn(u16, u16) -> Rgb565,
    ) {
        // One scratch buffer fits the largest model, regardless of roster size.
        let mut projected = [RasterVertex::default(); PROJECTION_CAPACITY];
        for (point, &(vertex, joint, glint)) in projected.iter_mut().zip(self.vertices) {
            let position = pose.transform(vertex, joint, glint, &self.pivots);
            *point = camera
                .project_raster(position, fb.width(), fb.height())
                .expect("baked vertices stay in front of camera");
        }
        // At opt-level s, array::map builds a temporary and calls a
        // helper on every face. Load the three cached vertices directly.
        let vertex = |i: u16| projected[usize::from(i)];
        for &([a, b, c], color) in self.faces {
            rasterize_front_face(
                fb,
                depth,
                [vertex(a), vertex(b), vertex(c)],
                shade(a, color),
            );
        }
    }
}

// Use the actual visible eye surfaces. Coat and accessory colors are arbitrary.
#[cfg(test)]
pub(super) fn eye_mask(
    fb: &mut Framebuffer<'_>,
    depth: &mut [u16],
    session: &Session,
    camera: Camera,
) {
    let pet = &MODELS[session.species() as usize];
    pet.draw(fb, depth, &Pose::sample(session), camera, |index, _| {
        let (_, joint, glint) = pet.vertices[usize::from(index)];
        Rgb565(u16::from(joint.is_eye()) + u16::from(glint))
    });
}

// Keep reaction effects inside the animated viewport, away from the controls.
fn accents(fb: &mut Framebuffer<'_>, action: CareAction, ms: u64, outfit: u8) {
    match action {
        CareAction::Pet => {
            // A small heart rises between the ears and fades into the sky.
            let y = 24 - (ms / 53) as usize;
            let pink = Rgb565::from_rgb(255, 111, 144);
            let strength = ms.min(1000 - ms).min(180) as u16;
            let mix = |a: u16, b: u16| ((a * (180 - strength) + b * strength) / 180) as u8;
            let (r, g, b) = pink.to_rgb();
            let (nr, ng, nb) = hud::NIGHT.to_rgb();
            let color = Rgb565::from_rgb(
                mix(nr.into(), r.into()),
                mix(ng.into(), g.into()),
                mix(nb.into(), b.into()),
            );
            hud::heart(
                fb,
                if matches!(outfit, 3..=5 | 7) { 130 } else { 77 },
                y,
                color,
            );
        }
        CareAction::Clean => {
            for (x, y, peak) in [(23, 76, 240), (133, 53, 470), (32, 46, 730)] {
                let radius = 5usize.saturating_sub((ms.abs_diff(peak) / 45) as usize);
                for i in 0..radius {
                    let color = Rgb565::from_rgb(130, 245, 255);
                    fb.set(x - i, y, color);
                    fb.set(x + i, y, color);
                    fb.set(x, y - i, color);
                    fb.set(x, y + i, color);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Apply the actual DMA bytes to a persistent logical panel. A missed
    // window leaves the previous image behind, including at the ring edges.
    fn transfer(screen: &Screen, window: Window, panel: &mut [u16; FRAME_PIXELS]) {
        use familiar_drivers::display::{OFFSET_X, OFFSET_Y};

        let [hi, lo, ..] = window.column_params();
        let x = usize::from((u16::from_be_bytes([hi, lo]) - OFFSET_X) / 2);
        let [hi, lo, ..] = window.row_params();
        let mut y = usize::from((u16::from_be_bytes([hi, lo]) - OFFSET_Y) / 2);
        let mut stream = screen.stream(window);
        let mut buffer = [0; PANEL_WIDTH as usize * 4];
        let pair = &mut buffer[..usize::from(window.width()) * 4];
        while let Some((_, bytes)) = stream.pack(pair) {
            let (top, bottom) = pair.split_at(bytes / 2);
            assert_eq!(top, bottom);
            for (i, &[hi, lo, h, l]) in top.as_chunks::<4>().0.iter().enumerate() {
                assert_eq!([hi, lo], [h, l]);
                panel[y * RENDER_WIDTH + x + i] = u16::from_be_bytes([hi, lo]);
            }
            y += 1;
        }
    }

    #[test]
    fn each_pixel_shift_preserves_the_entire_portrait_and_incremental_controls() {
        let mut session = Session::new(7);
        let mut screen = Screen::BLANK;
        let mut panel = screen.pixels;
        let mut centered = Screen::BLANK;
        for phase in 0..=9 {
            for elapsed in [0, 100, 220, 1500, 29_999] {
                let ms = phase * 30_000 + elapsed;
                session.update(ms, elapsed == 100, false, None);
                if elapsed == 100 {
                    session.pet.needs.fullness = 20;
                    session.pet.bond += 1;
                    session.pet.progress.stars += 1;
                }
                screen.set_save_warning(elapsed == 220);
                for window in screen.render(&session) {
                    assert_eq!(window == Window::FULL, ms == 0);
                    transfer(&screen, window, &mut panel);
                }
                assert!(screen.render(&session).next().is_none());
                assert!(panel == screen.pixels, "stale pixels at {ms} ms");

                // Rebuild the same frame at its original coordinates.
                let mut fb = full_frame(&mut centered.pixels);
                let snapshot = hud::Snapshot::new(&session, screen.save_warning);
                hud::draw(&mut fb, snapshot, None, hud::Shift::default());
                centered.viewport[..DEPTH_PIXELS].copy_from_slice(&screen.viewport[..DEPTH_PIXELS]);
                centered.compose::<SIZE>(true, None, hud::Shift::default());
                let shift = hud::Shift::home(ms);
                for y in 1..RENDER_HEIGHT - 1 {
                    for x in 1..RENDER_WIDTH - 1 {
                        let (px, py) = shift.at(x, y);
                        assert_eq!(
                            panel[py * RENDER_WIDTH + px],
                            centered.pixels[y * RENDER_WIDTH + x],
                            "misaligned ({x},{y}) at {ms} ms",
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn ambient_is_opt_in_skips_idle_frames_and_restores_the_portrait_on_touch() {
        let mut session = Session::new(7);
        session.update(30_000, false, false, None);
        assert!(!session.ambient());
        for (i, point) in [
            (116, 205),
            (116, 185),
            (116, 166),
            (116, 155),
            (116, 180),
            (152, 185),
        ]
        .into_iter()
        .enumerate()
        {
            let ms = 30_100 + 200 * i as u64;
            session.update(ms, false, false, Some(point));
            session.update(ms + 80, false, false, None);
        }
        let mut screen = Screen::BLANK;
        let mut panel = screen.pixels;
        let mut reference = Screen::BLANK;
        for (ms, minute, changed) in [
            (61_099, None, true),
            (61_100, None, true),
            (61_200, None, false),
            (61_300, Some(1439), true),
            (61_400, Some(0), true),
            (74_999, Some(0), false),
            (75_000, Some(0), true),
            (75_100, Some(0), true),
            (75_200, Some(0), true),
        ] {
            let touch = (ms == 75_200).then_some((116, 116));
            session.update(ms, false, false, touch);
            session.observe_watch(None, minute);
            let dim = (61_100..75_200).contains(&ms);
            assert_eq!(session.ambient(), dim);
            let warning = ms == 75_100;
            screen.set_save_warning(warning);
            reference.set_save_warning(warning);
            let mut sent = false;
            for window in screen.render(&session) {
                transfer(&screen, window, &mut panel);
                sent = true;
            }
            assert_eq!(sent, changed, "at {ms} ms");
            reference.invalidate();
            assert!(reference.render(&session).eq([Window::FULL]));
            assert!(panel == reference.pixels, "stale pixels at {ms} ms");
            if dim {
                let lit = panel.iter().filter(|&&p| p != 0).count();
                assert!((1..FRAME_PIXELS / 20).contains(&lit));
            }
        }
    }

    #[test]
    fn failed_saves_show_a_warning_until_recovery() {
        let session = Session::new(7);
        let mut screen = Screen::BLANK;
        assert!(screen.render(&session).eq([Window::FULL]));
        let original = screen.pixels;
        for warning in [true, false] {
            screen.set_save_warning(warning);
            let mut windows = screen.render(&session);
            assert_ne!(windows.next().unwrap(), Window::FULL);
            assert!(windows.next().is_none());
            assert_eq!(screen.pixels != original, warning);
            assert!(screen.render(&session).next().is_none());
        }
    }

    #[test]
    fn hud_changes_replay_exactly_without_a_full_repaint() {
        let mut session = Session::new(42);
        let mut screen = Screen::BLANK;
        let mut reference = Screen::BLANK;
        let mut replay = screen.pixels;
        for (ms, a, b, point) in [
            (0, false, false, None),
            (700, false, false, Some((116, 145))),
            (760, false, false, Some((116, 80))),
            (780, false, false, None),
            (1820, false, false, None),
            (2010, true, false, None),
            (2650, true, false, None),
            (3000, false, false, None),
            (3400, false, false, Some((193, 66))),
            (3490, false, false, None),
            (4500, false, false, None),
            (4800, false, false, Some((116, 116))),
            (4890, false, false, None),
            (6000, false, false, None),
            (6060, false, false, Some((116, 206))),
            (6100, false, false, None),
            (6700, false, false, None),
            (12100, false, false, None),
            (14_400_000, false, false, None),
            (14_401_000, true, false, None),
            (14_401_100, false, false, None),
        ] {
            session.update(ms, a, b, point);
            for window in screen.render(&session) {
                assert_eq!(window == Window::FULL, ms == 0);
                transfer(&screen, window, &mut replay);
            }
            reference.invalidate();
            assert!(reference.render(&session).eq([Window::FULL]));
            assert!(replay == reference.pixels, "mismatch at {ms} ms");
        }
    }

    #[test]
    fn arcade_windows_reconstruct_the_round_and_wardrobe_on_a_retained_panel() {
        let mut session = Session::new(7);
        let mut screen = Screen::BLANK;
        let mut reference = Screen::BLANK;
        let mut panel = screen.pixels;
        for ms in (0..23_200).step_by(100) {
            let touch = match ms {
                20_900 => Some((116, 128)),
                21_400 => Some((210, 116)),
                21_800 => Some((25, 116)),
                22_000 => Some((116, 116)),
                _ => session
                    .next_lane()
                    .map(|lane| (56 + 60 * u16::from(lane), 145)),
            };
            session.update(ms, false, ms == 100, touch);
            for window in screen.render(&session) {
                if ms > 200 && session.playing() {
                    assert_ne!(window, Window::FULL);
                }
                transfer(&screen, window, &mut panel);
            }
            reference.invalidate();
            assert!(reference.render(&session).eq([Window::FULL]));
            assert!(panel == reference.pixels, "stale pixels at {ms} ms");
            assert!(screen.render(&session).next().is_none());
        }
        assert_eq!(session.pet.progress.best, 124);
        assert_eq!(session.pet.progress.outfit, 2);
        assert!(session.play.home());
    }

    #[test]
    fn trail_updates_preserve_the_background_even_when_menu_frames_are_skipped() {
        let mut session = Session::new(7);
        let mut screen = Screen::BLANK;
        session.pet.progress.medals = [3; 3];
        session.pet.progress.outfit = 7;
        session.start_starcatch(false);
        assert!(screen.render(&session).eq([Window::FULL]));
        let mut panel = screen.pixels;
        for region in [0, 1, 2, 0] {
            session.open_outing(
                crate::outing::Page::Run(crate::trail::Trail::new(region, 701)),
                false,
            );
            let start = session.now_ms;
            for delta in (0..4800).step_by(47) {
                let jump = session.trail_jump().unwrap();
                session.update(start + delta, jump, false, None);
                for window in screen.render(&session) {
                    if delta > 0 {
                        assert_ne!(window, Window::FULL);
                    }
                    transfer(&screen, window, &mut panel);
                }
                assert!(panel == screen.viewport, "region {region} at {delta} ms");
                assert!(screen.render(&session).next().is_none());
            }
        }
    }

    #[test]
    fn sparse_friend_frames_reconstruct_every_mushroom_guess_and_reveal() {
        let mut screen = Screen::BLANK;
        let mut session = Session::new(7);
        session.pet.progress.medals = [3; 3];
        session.pet.progress.outfit = 7;
        session.start_starcatch(false);
        screen.render(&session).count();
        session.album(5, false);
        session.update(50, false, true, None);
        let mut panel = screen.pixels;
        let mut round = 0;
        for i in 0..600 {
            let touch = session.hideout().map(|slot| {
                round += 1;
                let choice = (slot + round % 2) % 3;
                (54 + 62 * u16::from(choice), 143)
            });
            session.update(75 + 51 * i, false, false, touch);
            screen.set_save_warning(i % 19 == 9);
            for window in screen.render(&session) {
                assert_ne!(window, Window::FULL);
                transfer(&screen, window, &mut panel);
            }
            assert!(panel == screen.viewport, "stale game pixels at frame {i}");
            if !session.seeking() {
                break;
            }
        }
        assert_eq!(session.found(), Some(1));
    }

    #[test]
    fn sparse_frames_cover_collisions_and_disappearing_effects() {
        let mut session = Session::new(12);
        session.pet.progress.stars = 360;
        session.pet.progress.outfit = 7;
        session.pet.progress.wish = 5;
        session.start_starcatch(false);
        let mut screen = Screen::BLANK;
        let mut hit_thorn = false;
        for ms in (0..20_200).step_by(83) {
            let touch = match &session.play.mode {
                Mode::Starcatch(round) => round
                    .items()
                    .find(|item| item.kind == crate::starcatch::Kind::Thorn && item.y > 95)
                    .or_else(|| round.items().next())
                    .map(|item| (item.x as u16, 150)),
                _ => None,
            };
            session.update(ms, false, false, touch);
            if let Mode::Starcatch(round) = &session.play.mode {
                hit_thorn |= round
                    .hit()
                    .is_some_and(|(hit, _)| hit.kind == crate::starcatch::Kind::Thorn);
            }
            screen.render(&session).count();
            assert!(
                screen.pixels == screen.viewport,
                "missed a change at {ms} ms"
            );
        }
        assert!(hit_thorn);
        assert!(session.results());
    }

    #[test]
    fn sleeping_eyes_keep_a_dark_lid_without_highlights_through_each_breath() {
        let camera = Camera::new(Vec3::new(0.0, 0.0, -5.0), 264.0);
        let mut mask = [0u16; SIZE * SIZE];
        let mut depth = [u16::MAX; SIZE * SIZE];
        let mut screen = Screen::BLANK;
        for species in Species::ALL {
            let pivots = &MODELS[species as usize].pivots;
            let mut session = Session::new(1);
            session.pet.species = species;
            session.pet.asleep = true;
            let mut session = Session::resume(session.pet, 0);
            for ms in (0..4320).step_by(90) {
                session.update(ms, false, false, None);
                screen.render(&session).count();
                mask.fill(0);
                depth.fill(u16::MAX);
                eye_mask(
                    &mut Framebuffer::new(SIZE, SIZE, &mut mask).unwrap(),
                    &mut depth,
                    &session,
                    camera,
                );
                let pose = Pose::sample(&session);
                for joint in [Joint::LeftEye, Joint::RightEye] {
                    let center = pose.transform(pivots[joint], joint, false, pivots);
                    let p = camera.project(center, SIZE, SIZE).unwrap();
                    let mut ink = 0;
                    for y in p.y as usize - 4..=p.y as usize + 4 {
                        for x in p.x as usize - 8..=p.x as usize + 8 {
                            let i = y * SIZE + x;
                            assert_ne!(mask[i], 2, "{species:?} glint at {ms} ms");
                            let (r, g, b) = Rgb565(screen.viewport[i]).to_rgb();
                            ink += usize::from(mask[i] == 1 && r.max(g).max(b) < 75);
                        }
                    }
                    assert!(
                        ink >= 20,
                        "{species:?} lid nearly vanished at {ms} ms ({ink} pixels)"
                    );
                }
            }
        }
    }

    #[test]
    fn motion_keeps_the_silhouette_clear_of_icons_and_viewport_edges() {
        use familiar_core::LifeStage::{Adult, Baby, Child, Teen};

        for stage in [Baby, Child, Teen, Adult] {
            for seed in 0..3 {
                let mut session = Session::new(seed);
                session.pet.stage = stage;
                for species in Species::ALL {
                    let mut session = Session::resume(session.pet, 0);
                    session.pet.species = species;
                    check_silhouette(&mut session);
                }
            }
        }
    }

    fn check_silhouette(session: &mut Session) {
        let camera = Camera::new(Vec3::new(0.0, 0.0, -5.0), 264.0);
        for ms in (0..21_000).step_by(17) {
            let contact = match ms {
                3000..3050 | 7600..7670 => Some((116, 145)),
                3050..3110 | 7670..7750 => Some((116, 80)),
                1500..2000 => Some((0, 116)),
                2000..2500 => Some((232, 116)),
                3500..4100 => Some((116, 0)),
                6100..6700 => Some((116, 232)),
                _ => None,
            };
            let b = matches!(ms, 9900..10700 | 13200..14000);
            session.update(ms, false, b, contact);
            if ms == 17_000 {
                session.motion.greet(ms);
            }
            let pose = Pose::sample(session);
            let pet = &MODELS[session.species() as usize];
            for &(point, joint, glint) in pet.vertices {
                let vertex = pose.transform(point, joint, glint, &pet.pivots);
                let p = camera.project(vertex, SIZE, SIZE).unwrap();
                let inset = corner_inset(p.y as usize) as f32;
                let bound = SIZE as f32;
                assert!(
                    (inset..bound - inset).contains(&p.x) && (0.0..bound).contains(&p.y),
                    "{:?} {:?} {:?} joint {joint:?} at {ms} ms reached ({}, {})",
                    session.pet.stage,
                    session.pet.species,
                    session.pet.temperament,
                    p.x,
                    p.y
                );
            }
        }
    }

    #[test]
    fn frame_replay_covers_every_change_and_skips_repeated_frames() {
        let mut session = Session::new(0);
        let mut screen = Screen::BLANK;
        assert!(screen.render(&session).eq([Window::FULL]));
        assert!(screen.render(&session).next().is_none());
        let previous = screen.pixels;
        session.update(1010, false, false, None);
        let mut covered = [false; RENDER_WIDTH * RENDER_HEIGHT];
        let mut sent = 0;
        for window in screen.render(&session) {
            assert_ne!(window, Window::FULL);
            window
                .write_rgb565(
                    |x, y| {
                        covered[usize::from(y / 2) * RENDER_WIDTH + usize::from(x / 2)] = true;
                        sent += 1;
                        screen.pixel(x, y)
                    },
                    |_, _| Ok::<_, ()>(()),
                )
                .unwrap();
        }
        assert!(sent > 0 && sent < RENDER_WIDTH * RENDER_HEIGHT * 2);
        for (i, pixel) in screen.pixels.iter().enumerate() {
            assert!(covered[i] || *pixel == previous[i]);
        }
        assert_ne!(screen.pixel(232, 232), hud::NIGHT.0);
        screen.invalidate();
        assert!(screen.render(&session).eq([Window::FULL]));
    }
}
