//! Status ring and touch targets. The home image moves by up to one
//! logical pixel while the larger input targets keep their coordinates.

use familiar_core::{CareAction, LifeStage, Mood, Needs, Pet, Species};
use familiar_drivers::display::Window;
use familiar_render::{Framebuffer, Rgb565};

use crate::{
    Session,
    input::ACTIONS,
    play::{self, Selection, Wish},
    wardrobe::NAMES,
};

pub(super) const GOLD: Rgb565 = Rgb565::from_rgb(255, 218, 76);

pub(super) const NIGHT: Rgb565 = Rgb565(0);
pub(super) const LABEL: Rgb565 = Rgb565::from_rgb(255, 244, 221);
pub(super) const TRACK: Rgb565 = Rgb565::from_rgb(44, 42, 71);
pub(super) const COLORS: [Rgb565; 4] = [
    Rgb565::from_rgb(255, 184, 79),
    Rgb565::from_rgb(171, 151, 255),
    Rgb565::from_rgb(73, 225, 221),
    Rgb565::from_rgb(255, 111, 144),
];

// Apple, moon, drop and a bouncing ball.
const ICONS: [[u8; 8]; 4] = [
    [0x06, 0x18, 0x66, 0xff, 0xbf, 0xff, 0x7e, 0x66],
    [0x1c, 0x38, 0x70, 0x70, 0x71, 0x7f, 0x3e, 0x1c],
    [0x18, 0x18, 0x3c, 0x3c, 0x7e, 0x5e, 0x7e, 0x3c],
    [0x3c, 0x76, 0xf7, 0x8f, 0x79, 0xef, 0x6e, 0x3c],
];

// One window for each label, icon and meter. Record only pixels that
// changed on the meters so a small drop in energy costs a short transfer.
pub(super) const WINDOWS: usize = 10;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Shift(i8, i8);

impl Shift {
    pub fn home(ms: u64) -> Self {
        // Step around the center in 30 s intervals. Each move is at most
        // two physical pixels per axis, including across the cycle edge.
        const PATH: [Shift; 9] = [
            Shift(0, 0),
            Shift(1, 0),
            Shift(1, 1),
            Shift(0, 1),
            Shift(-1, 1),
            Shift(-1, 0),
            Shift(-1, -1),
            Shift(0, -1),
            Shift(1, -1),
        ];
        PATH[(ms / 30_000 % PATH.len() as u64) as usize]
    }

    pub fn at(self, x: usize, y: usize) -> (usize, usize) {
        (
            x.saturating_add_signed(self.0.into()),
            y.saturating_add_signed(self.1.into()),
        )
    }

    // Both shortcuts and the tiny edge stars have a black margin. Move
    // them only when rebuilding the ring, before drawing its labels.
    fn move_shortcuts(self, fb: &mut Framebuffer<'_>) {
        let delta = self.1 as isize * fb.width() as isize + self.0 as isize;
        let pixels = fb.pixels_mut();
        if delta > 0 {
            let end = pixels.len() - delta as usize;
            pixels.copy_within(..end, delta as usize);
        } else if delta < 0 {
            pixels.copy_within(delta.unsigned_abs().., 0);
        }
    }
}

fn rectangle(x0: usize, y0: usize, x1: usize, y1: usize) -> Window {
    Window::new(
        (2 * x0) as u16,
        (2 * y0) as u16,
        (2 * x1 + 1) as u16,
        (2 * y1 + 1) as u16,
    )
    .expect("HUD is within the display")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Snapshot {
    pet: Pet,
    pub(super) closet: Option<Selection>,
    feedback: Option<CareAction>,
    arriving: bool,
    save_warning: bool,
}

impl Snapshot {
    pub(super) fn new(session: &Session, save_warning: bool) -> Self {
        Self {
            pet: session.pet,
            closet: session.wardrobe_selection(),
            arriving: session.play.visit.arriving(session.now_ms),
            feedback: session.feedback().map(|(action, _)| action),
            save_warning,
        }
    }

    fn hint(self) -> Option<&'static str> {
        if !self.pet.alive {
            Some("HOLD A+B 3S")
        } else if self.save_warning {
            Some("NOT SAVED")
        } else if self.pet.asleep {
            None
        } else if self.arriving {
            Some("NEW FRIEND")
        } else {
            Some("FRIENDS")
        }
    }
}

pub(super) fn draw(
    fb: &mut Framebuffer<'_>,
    current: Snapshot,
    previous: Option<Snapshot>,
    shift: Shift,
) -> [Option<Window>; WINDOWS] {
    let mut dirty = [None; WINDOWS];
    let pet = &current.pet;
    let feedback = current.feedback;
    if previous.is_none() {
        fb.fill(NIGHT);
        stars(fb);
    }
    if let Some(selection) = current.closet {
        if previous.is_none() {
            closet(fb, selection, pet.progress.stars);
        }
        return dirty;
    }
    if previous.is_none() {
        crate::treats::shortcuts(fb);
        shift.move_shortcuts(fb);
    }
    let title = label(pet, feedback);
    if previous.is_none_or(|old| {
        label(&old.pet, old.feedback) != title
            || old.pet.progress.stars != pet.progress.stars
            || old.pet.seed != pet.seed
    }) {
        let (cx, top) = shift.at(116, 21);
        for y in top..top + 14 {
            fb.row_mut(y)[cx - 44..=cx + 44].fill(NIGHT.0);
        }
        if let Some(title) = title {
            text(fb, title, cx, top, 2, LABEL);
        } else {
            let name = play::name(pet.seed);
            let total = pet.progress.stars;
            let width = digits(total) * 3;
            text(fb, name, cx - 8 - width, top, 2, LABEL);
            let star = cx + 6 * name.len() - width;
            sparkle(fb, star, top + 7);
            number(fb, total, star + 8 + width, top + 4, 1, GOLD);
        }
        dirty[0] = Some(rectangle(cx - 44, top, cx + 44, top + 13));
    }
    if previous.is_none_or(|old| old.pet.needs != pet.needs) {
        meters(
            fb,
            previous.map(|old| old.pet.needs),
            pet.needs,
            &mut dirty[1..5],
            shift,
        );
    }
    for (i, (action, cx, cy)) in ACTIONS.into_iter().enumerate() {
        let active = |asleep, a| a == Some(action) || (action == CareAction::Rest && asleep);
        let lit = active(pet.asleep, feedback);
        if previous.is_none_or(|old| active(old.pet.asleep, old.feedback) != lit) {
            let (x, y) = shift.at(usize::from(cx), usize::from(cy));
            icon(fb, i, x, y, lit);
            dirty[5 + i] = Some(rectangle(x - 13, y - 13, x + 13, y + 13));
        }
    }
    let hint = current.hint();
    let hint_changed =
        previous.is_none_or(|old| old.hint() != hint || old.save_warning != current.save_warning);
    if hint_changed
        || previous.is_some_and(|old| old.pet.stage != pet.stage || old.pet.bond != pet.bond)
    {
        let (cx, base) = shift.at(116, 200);
        let top = if hint.is_some() || hint_changed {
            base
        } else {
            base + 2
        };
        for y in top..=base + 8 {
            fb.row_mut(y)[cx - 38..=cx + 46].fill(NIGHT.0);
        }
        if !pet.alive && current.save_warning {
            text(fb, "NOT SAVED", cx, base, 1, COLORS[3]);
        } else {
            score(fb, pet, cx, if hint.is_some() { base } else { base + 2 });
        }
        // Only clear the narrower hint line inside the bottom meter arcs.
        // Ordinary bond updates still transfer just the score.
        let bottom = if hint_changed {
            for y in base + 10..=base + 16 {
                fb.row_mut(y)[cx - 32..=cx + 32].fill(NIGHT.0);
            }
            if let Some(hint) = hint {
                text(fb, hint, cx, base + 10, 1, COLORS[0]);
            }
            base + 16
        } else {
            base + 8
        };
        dirty[9] = Some(rectangle(cx - 38, top, cx + 46, bottom));
    }
    dirty
}

include!(concat!(env!("OUT_DIR"), "/meter.rs"));

fn meters(
    fb: &mut Framebuffer<'_>,
    previous: Option<Needs>,
    needs: Needs,
    dirty: &mut [Option<Window>],
    shift: Shift,
) {
    let levels = |n: Needs| [n.fullness, n.energy, n.hygiene, n.joy];
    let previous = previous.map(levels);
    let offset = |level: u8| usize::from(OFFSETS[usize::from(level)]);
    for (i, value) in levels(needs).into_iter().enumerate() {
        let (from, to) = if let Some(old) = previous {
            (offset(old[i].min(value)), offset(old[i].max(value)))
        } else {
            (0, ARC.len())
        };
        if from == to {
            continue;
        }
        let threshold = offset(value);
        let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
        for (index, &(dx, dy)) in ARC[from..to].iter().enumerate() {
            let mirror = |delta: u8, positive| {
                let delta = usize::from(delta);
                if positive { 116 + delta } else { 116 - delta }
            };
            let (x, y) = shift.at(mirror(dx, i & 1 != 0), mirror(dy, i >= 2));
            fb.set(
                x,
                y,
                if from + index < threshold {
                    COLORS[i]
                } else {
                    TRACK
                },
            );
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        dirty[i] = Some(rectangle(left, top, right, bottom));
    }
}

fn icon(fb: &mut Framebuffer<'_>, i: usize, cx: usize, cy: usize, active: bool) {
    for y in cy - 13..=cy + 13 {
        for x in cx - 13..=cx + 13 {
            let r2 = x.abs_diff(cx).pow(2) + y.abs_diff(cy).pow(2);
            if r2 <= 13 * 13 {
                fb.set(x, y, if active { COLORS[i] } else { TRACK });
            }
        }
    }
    for (y, bits) in ICONS[i].into_iter().enumerate() {
        for x in 0..8 {
            if bits & (0x80 >> x) != 0 {
                block(
                    fb,
                    cx - 7 + x * 2,
                    cy - 7 + y * 2,
                    2,
                    if active { NIGHT } else { COLORS[i] },
                );
            }
        }
    }
}

fn label(pet: &Pet, feedback: Option<CareAction>) -> Option<&'static str> {
    Some(if !pet.alive {
        "GOODBYE"
    } else if pet.asleep {
        "ASLEEP"
    } else if let Some(action) = feedback {
        match action {
            CareAction::Feed => "YUM",
            CareAction::Clean => "FRESH",
            CareAction::Play => "WHEE",
            CareAction::Pet => "PURR",
            CareAction::Rest => "REST",
        }
    } else {
        match pet.mood {
            Mood::Happy | Mood::Content => return None,
            Mood::Hungry => "HUNGRY",
            Mood::Dirty => "DIRTY",
            Mood::Sad => "SAD",
            Mood::Sick => "SICK",
            Mood::Sleepy => "SLEEPY",
        }
    })
}

fn score(fb: &mut Framebuffer<'_>, pet: &Pet, cx: usize, y: usize) {
    let stage = match pet.stage {
        LifeStage::Egg => "EGG",
        LifeStage::Baby => "BABY",
        LifeStage::Child => "CHILD",
        LifeStage::Teen => "TEEN",
        LifeStage::Adult => "ADULT",
    };
    text(fb, stage, cx - 22, y, 1, LABEL);
    heart(fb, cx + 2, y + 1, COLORS[3]);
    number(fb, pet.bond, cx + 15 + 3 * digits(pet.bond), y, 1, LABEL);
}

fn digits(value: u16) -> usize {
    value.checked_ilog10().unwrap_or(0) as usize + 1
}

pub(super) fn number(
    fb: &mut Framebuffer<'_>,
    mut value: u16,
    cx: usize,
    y: usize,
    scale: usize,
    color: Rgb565,
) {
    let mut digits = [0; 5];
    let mut count = 0;
    loop {
        count += 1;
        digits[5 - count] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    let label = core::str::from_utf8(&digits[5 - count..]).expect("decimal digits are ASCII");
    text(fb, label, cx, y, scale, color);
}

pub(super) fn heart(fb: &mut Framebuffer<'_>, left: usize, top: usize, color: Rgb565) {
    for (y, bits) in [0x66, 0xff, 0xff, 0x7e, 0x3c, 0x18].into_iter().enumerate() {
        for x in 0..8 {
            if bits & (1 << x) != 0 {
                fb.set(left + x, top + y, color);
            }
        }
    }
}

pub(super) fn sparkle(fb: &mut Framebuffer<'_>, x: usize, y: usize) {
    for (dy, radius) in [0, 0, 1, 2, 4, 2, 1, 0, 0].into_iter().enumerate() {
        for dx in x - radius..=x + radius {
            fb.set(dx, y + dy - 4, GOLD);
        }
    }
    fb.set(x, y, LABEL);
}

pub(super) fn pill(
    fb: &mut Framebuffer<'_>,
    cx: usize,
    cy: usize,
    width: usize,
    radius: usize,
    color: Rgb565,
) {
    let side = width / 2 - radius;
    for y in cy - radius..=cy + radius {
        let reach = side + (radius * radius - y.abs_diff(cy).pow(2)).isqrt();
        fb.row_mut(y)[cx - reach..=cx + reach].fill(color.0);
    }
}

fn closet(fb: &mut Framebuffer<'_>, selection: Selection, stars: u16) {
    let outfits = matches!(selection, Selection::Outfit(_));
    for (title, x, width, active) in [("OUTFITS", 97, 50, outfits), ("PETS", 142, 34, !outfits)] {
        pill(fb, x, 13, width, 5, if active { GOLD } else { TRACK });
        text(fb, title, x, 10, 1, if active { NIGHT } else { LABEL });
    }
    let (name, current, count) = match selection {
        Selection::Outfit(id) => (NAMES[usize::from(id)], usize::from(id), NAMES.len()),
        Selection::Pet(species) => {
            let name = match species {
                Species::Fox => "FOX",
                Species::Kitten => "KITTEN",
            };
            (name, species as usize, Species::ALL.len())
        }
    };
    text(fb, name, 116, 22, 2, LABEL);
    for (x, left) in [(21, true), (211, false)] {
        pill(fb, x, 116, 24, 12, TRACK);
        for dy in 0..=5 {
            let col = if left { x + dy - 2 } else { x + 2 - dy };
            block(fb, col, 115 + dy, 2, LABEL);
            block(fb, col, 115 - dy, 2, LABEL);
        }
    }
    for i in 0..count {
        let x = 116 + i * 10 - (count - 1) * 5;
        let y = 208 - x.abs_diff(116).pow(2) / 200;
        if i == current {
            sparkle(fb, x, y);
        } else {
            let locked = outfits && Selection::Outfit(i as u8).stars_needed(stars) > 0;
            block(fb, x - 1, y - 1, 3, if locked { COLORS[1] } else { GOLD });
        }
    }
    text(fb, "BACK", 116, 214, 1, LABEL);
}

fn wardrobe_prompt(fb: &mut Framebuffer<'_>, selection: Selection, pet: &Pet) {
    let need = selection.stars_needed(pet.progress.stars);
    if need > 0 {
        pill(fb, 80, 153, 86, 7, TRACK);
        text(fb, "NEED", 64, 150, 1, LABEL);
        sparkle(fb, 84, 153);
        number(fb, need, 99, 150, 1, GOLD);
        return;
    }
    let prompt = match selection {
        Selection::Pet(species) if species == pet.species => "CURRENT PET",
        Selection::Pet(_) => "TAP TO CHOOSE",
        Selection::Outfit(id) if id == pet.progress.outfit => "WEARING",
        Selection::Outfit(_) => "TAP TO WEAR",
    };
    pill(fb, 80, 153, 90, 7, COLORS[2]);
    text(fb, prompt, 80, 150, 1, NIGHT);
}

pub(super) fn prompt(fb: &mut Framebuffer<'_>, session: &Session) {
    let pet = &session.pet;
    let progress = pet.progress;
    if let Some(selection) = session.wardrobe_selection() {
        wardrobe_prompt(fb, selection, pet);
    } else if pet.alive && !pet.asleep {
        if let Some((start, prize, earned)) = session.play.reward
            && session.now_ms - start < 1450
        {
            pill(fb, 80, 153, 85, 7, GOLD);
            text(
                fb,
                if prize.is_some() {
                    "NEW LOOK"
                } else {
                    ["WISH MET", "+1 STAR", "+2 STARS", "+3 STARS"][usize::from(earned)]
                },
                80,
                150,
                1,
                NIGHT,
            );
        } else {
            if session.nest.available() {
                crate::nest::prompt(fb, session);
                return;
            }
            if crate::calendar::prompt(fb, session) {
                return;
            }
            if let Some(event) = session.invitation() {
                use familiar_mind::Context;
                let label = match event {
                    Context::Walk => "WALK AGAIN",
                    Context::Balance => "BALANCE AGAIN",
                    Context::Rock => "ROCK AGAIN",
                    _ => "PLAY STARCATCH",
                };
                pill(fb, 80, 153, 106, 7, GOLD);
                text(fb, label, 80, 150, 1, NIGHT);
                return;
            }
            let wish = Wish::current(pet);
            if session.now_ms < session.play.hint_until {
                pill(fb, 80, 153, 104, 7, TRACK);
                text(fb, wish.hint(), 80, 150, 1, COLORS[2]);
                return;
            }
            let prompt = wish.prompt();
            let bonus = (familiar_core::Progress::MAX_STARS - progress.stars).min(3);
            if bonus == 0 {
                pill(fb, 80, 153, 3 * prompt.len() * 2 + 20, 7, TRACK);
                text(fb, prompt, 80, 150, 1, LABEL);
                return;
            }
            let half = 3 * prompt.len();
            pill(fb, 80, 153, 2 * half + 42, 7, TRACK);
            text(fb, prompt, 66, 150, 1, LABEL);
            text(
                fb,
                ["+1", "+2", "+3"][usize::from(bonus - 1)],
                77 + half,
                150,
                1,
                GOLD,
            );
            sparkle(fb, 92 + half, 153);
        }
    }
}

fn stars(fb: &mut Framebuffer<'_>) {
    for (x, y) in [
        (27, 107),
        (48, 45),
        (184, 187),
        (207, 122),
        (48, 187),
        (185, 46),
    ] {
        for d in 0..5 {
            fb.set(x + d - 2, y, Rgb565(0x7b98));
            fb.set(x, y + d - 2, Rgb565(0x7b98));
        }
        fb.set(x, y, LABEL);
    }
}

pub(super) fn block(fb: &mut Framebuffer<'_>, x: usize, y: usize, scale: usize, color: Rgb565) {
    for dy in 0..scale {
        for dx in 0..scale {
            fb.set(x + dx, y + dy, color);
        }
    }
}

pub(super) fn text(
    fb: &mut Framebuffer<'_>,
    s: &str,
    cx: usize,
    y: usize,
    scale: usize,
    color: Rgb565,
) {
    let mut x = cx - (6 * s.len() - 1) * scale / 2;
    for ch in s.bytes() {
        let glyph = match ch {
            b'0'..=b'9' => FONT[usize::from(ch - b'0')],
            b'A'..=b'Z' => FONT[usize::from(ch - b'A') + 10],
            b'-' => [8, 8, 8, 8, 8],
            b'!' => [0, 0, 95, 0, 0],
            b'?' => [2, 1, 81, 9, 6],
            b'\'' => [0, 0, 3, 0, 0],
            b'.' => [0, 0, 64, 0, 0],
            b'+' => [8, 8, 62, 8, 8],
            _ => [0; 5],
        };
        for bits in glyph {
            for row in 0..7 {
                if bits & (1 << row) != 0 {
                    block(fb, x, y + row * scale, scale, color);
                }
            }
            x += scale;
        }
        x += scale;
    }
}

/// Draw directly in panel coordinates if the normal renderer cannot start.
/// Keep this path independent of the framebuffer and external RAM.
pub fn recovery_pixel(x: u16, y: u16) -> u16 {
    let (x, y) = (usize::from(x), usize::from(y));
    for (line, top, color) in [
        ("PAUSED", 157, GOLD),
        ("PRESS BLUE", 221, LABEL),
        ("TO RETRY", 263, COLORS[2]),
    ] {
        let left = (466 - (6 * line.len() - 1) * 5) / 2;
        if x >= left && (top..top + 35).contains(&y) {
            let col = (x - left) / 5;
            if col % 6 < 5
                && let Some(&ch @ b'A'..=b'Z') = line.as_bytes().get(col / 6)
                && FONT[usize::from(ch - b'A') + 10][col % 6] & (1 << ((y - top) / 5)) != 0
            {
                return color.0;
            }
        }
    }
    0
}

// Five columns per glyph, least significant bit at the top. 0–9, A–Z.
const FONT: [[u8; 5]; 36] = [
    [62, 65, 65, 65, 62],
    [0, 66, 127, 64, 0],
    [98, 81, 73, 73, 70],
    [34, 65, 73, 73, 54],
    [24, 20, 18, 127, 16],
    [39, 69, 69, 69, 57],
    [62, 73, 73, 73, 50],
    [1, 1, 113, 9, 7],
    [54, 73, 73, 73, 54],
    [38, 73, 73, 73, 62],
    [126, 9, 9, 9, 126],
    [127, 73, 73, 73, 54],
    [62, 65, 65, 65, 34],
    [127, 65, 65, 65, 62],
    [127, 73, 73, 73, 65],
    [127, 9, 9, 9, 1],
    [62, 65, 73, 73, 58],
    [127, 8, 8, 8, 127],
    [0, 65, 127, 65, 0],
    [32, 64, 65, 63, 1],
    [127, 8, 20, 34, 65],
    [127, 64, 64, 64, 64],
    [127, 2, 12, 2, 127],
    [127, 4, 8, 16, 127],
    [62, 65, 65, 65, 62],
    [127, 9, 9, 9, 6],
    [62, 65, 81, 33, 94],
    [127, 9, 25, 41, 70],
    [38, 73, 73, 73, 50],
    [1, 1, 127, 1, 1],
    [63, 64, 64, 64, 63],
    [31, 32, 64, 32, 31],
    [127, 32, 24, 32, 127],
    [99, 20, 8, 20, 99],
    [3, 4, 120, 4, 3],
    [97, 81, 73, 69, 67],
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TICK_MS;
    use familiar_render::{RENDER_HEIGHT, RENDER_WIDTH};

    #[test]
    fn partial_meter_updates_match_the_ring_at_every_level() {
        let mut pixels = [NIGHT.0; RENDER_WIDTH * RENDER_HEIGHT];
        let mut fb = Framebuffer::new(RENDER_WIDTH, RENDER_HEIGHT, &mut pixels).unwrap();
        let mut previous = None;
        for fill in (0..=100).chain((0..100).rev()) {
            let needs = Needs::new(fill, 100 - fill, fill, 100 - fill);
            meters(&mut fb, previous, needs, &mut [None; 4], Shift::default());
            previous = Some(needs);
            for dy in 5..=110usize {
                for dx in 5..=110usize {
                    let progress = 100 * (dy - 5) / (dx + dy - 9);
                    let ring = (106 * 106..111 * 111).contains(&(dx * dx + dy * dy));
                    for (i, (x, y)) in [
                        (116 - dx, 116 - dy),
                        (116 + dx, 116 - dy),
                        (116 - dx, 116 + dy),
                        (116 + dx, 116 + dy),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let level = if i % 2 == 0 { fill } else { 100 - fill };
                        let expected = if !ring {
                            NIGHT
                        } else if progress < usize::from(level) {
                            COLORS[i]
                        } else {
                            TRACK
                        };
                        assert_eq!(fb.get(x, y), Some(expected), "level {level} at {x}, {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_hatch_prompt_and_a_failed_final_save_remain_visible_together() {
        let mut session = Session::new(8);
        session.update(1000 * TICK_MS, false, false, None);
        let mut pixels = [0; RENDER_WIDTH * RENDER_HEIGHT];
        let mut fb = Framebuffer::new(RENDER_WIDTH, RENDER_HEIGHT, &mut pixels).unwrap();
        let mut previous = None;
        for warning in [false, true, false] {
            let snapshot = Snapshot::new(&session, warning);
            draw(&mut fb, snapshot, previous, Shift::default());
            previous = Some(snapshot);
            // First stroke of "NOT SAVED" and the plus sign of the hint.
            assert_eq!(fb.get(90, 200) == Some(COLORS[3]), warning);
            assert_eq!(fb.get(122, 213), Some(COLORS[0]));
        }
    }

    #[test]
    fn hatch_hint_repaints_both_ways_even_with_the_same_stage_and_bond() {
        let mut session = Session::new(7);
        session.pet.needs.fullness = 0;
        session.pet.health = 1;
        session.pet.refresh_mood();
        let mut pixels = [0; RENDER_WIDTH * RENDER_HEIGHT];
        let mut panel = pixels;
        let mut reference = pixels;
        let mut fb = Framebuffer::new(RENDER_WIDTH, RENDER_HEIGHT, &mut pixels).unwrap();
        draw(
            &mut fb,
            Snapshot::new(&session, false),
            None,
            Shift::default(),
        );
        panel.copy_from_slice(fb.pixels());

        for (ms, alive) in [(TICK_MS, false), (TICK_MS + 3000, true)] {
            let before = Snapshot::new(&session, false);
            session.update(ms, true, true, None);
            assert_eq!(session.pet.alive, alive);
            assert_eq!(session.pet.stage, before.pet.stage);
            assert_eq!(session.pet.bond, before.pet.bond);
            for window in draw(
                &mut fb,
                Snapshot::new(&session, false),
                Some(before),
                Shift::default(),
            )
            .into_iter()
            .flatten()
            {
                assert_ne!(window, Window::FULL);
                window
                    .write_rgb565(
                        |x, y| {
                            let index = usize::from(y / 2) * RENDER_WIDTH + usize::from(x / 2);
                            panel[index] = fb.pixels()[index];
                            panel[index]
                        },
                        |_, _| Ok::<_, ()>(()),
                    )
                    .unwrap();
            }
            let mut full = Framebuffer::new(RENDER_WIDTH, RENDER_HEIGHT, &mut reference).unwrap();
            draw(
                &mut full,
                Snapshot::new(&session, false),
                None,
                Shift::default(),
            );
            assert!(panel == reference);
            // The H in HOLD lies outside the narrower FRIENDS label.
            assert_eq!(fb.get(84, 213), Some(if alive { NIGHT } else { COLORS[0] }));
        }
    }
}
