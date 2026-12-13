//! Time-based poses for a pet. Keep the feet on the ground while the head,
//! paws, ears and tail follow their own pivots.

use familiar_core::{
    ADULT_TICKS, BABY_TICKS, CHILD_TICKS, CareAction, LifeStage, NEED_MAX, Pet, Species,
    Temperament,
};
use familiar_render::Vec3;
use familiar_rig::{Joint, Pivots};

use crate::Session;

const GREETING_MS: u64 = 1200;
const TOUCH_TAKEOVER: f32 = 0.9;

#[derive(Default)]
pub(super) struct Motion {
    gaze: [f32; 3],
    sleep: f32,
    fatigue: f32,
    contact_ms: u64,
    jump_start: Option<u64>,
    greeting_start: Option<u64>,
    previous: Expression,
}

impl Motion {
    pub fn start(pet: &Pet) -> Self {
        Self {
            sleep: if pet.asleep { 1.0 } else { 0.0 },
            fatigue: fatigue(pet),
            ..Self::default()
        }
    }

    pub fn advance(&mut self, from: u64, to: u64, touch: Option<(u16, u16)>, pet: &Pet) {
        // Accumulate time inside the pet, with a softer release at the
        // edges so a moving finger can slip outside the silhouette.
        let inside = touch.is_some_and(|(x, y)| x.abs_diff(116) <= 56 && y.abs_diff(109) <= 42);
        self.contact_ms = if !pet.alive || pet.asleep {
            0
        } else if inside {
            self.contact_ms.saturating_add(to - from)
        } else {
            self.contact_ms
                .saturating_sub((to - from).saturating_mul(3))
                .min(500)
        };
        let dt = (to - from).min(2000) as f32;
        let target = match touch {
            Some((x, y)) if !pet.asleep => [
                ((x as f32 - 116.0) / 355.0).clamp(-0.30, 0.30),
                ((116.0 - y as f32) / 850.0).clamp(-0.11, 0.11),
                1.0,
            ],
            _ => [0.0; 3],
        };
        // Approximate exp(-dt/tau). A quick glance at touch-down, then
        // a gentler return to the idle pose after the finger lifts.
        let t = dt / if touch.is_some() { 82.0 } else { 195.0 };
        let follow = 1.0 - 1.0 / (1.0 + t + t * t * (0.5 + t / 6.0));
        for (value, aim) in self.gaze.iter_mut().zip(target) {
            *value += (aim - *value) * follow;
        }
        self.sleep =
            (self.sleep + if pet.asleep { dt / 530.0 } else { -dt / 410.0 }).clamp(0.0, 1.0);
        self.fatigue += (fatigue(pet) - self.fatigue) * (dt / (620.0 + dt));
        if self.greeting_start.is_some_and(|start| {
            to.saturating_sub(start) >= GREETING_MS
                || self.gaze[2] >= TOUCH_TAKEOVER
                || pet.asleep
                || !pet.alive
        }) {
            self.greeting_start = None;
        }
    }

    /// Notice the owner without starting a care reaction or a jump.
    pub fn greet(&mut self, now: u64) {
        if self.sleep == 0.0 && self.greeting_start.is_none() {
            self.greeting_start = Some(now);
        }
    }

    pub fn respond(&mut self, now: u64, action: CareAction, previous: Option<(CareAction, u64)>) {
        // A second action can interrupt a gesture. Fade from the pose that
        // was on screen, even when the previous blend was still in progress.
        self.previous = self.expression(now, previous);
        self.contact_ms = 0;
        self.greeting_start = None;
        // A rapid second press cannot teleport an airborne pet to the ground.
        if action == CareAction::Play && self.jump_start.is_none_or(|start| now - start >= 820) {
            self.jump_start = Some(now);
        }
    }

    pub fn cuddle_ms(&self) -> u64 {
        self.contact_ms.saturating_sub(140)
    }

    fn expression(&self, now: u64, feedback: Option<(CareAction, u64)>) -> Expression {
        let Some((action, elapsed)) = feedback else {
            let held = self.cuddle_ms();
            if held > 0 {
                let lean = ease(held.min(380) as f32 / 380.0);
                return Expression {
                    focus: lean,
                    roll: lean * (0.055 * wave(held, 1010) - 0.52 * self.gaze[0]),
                    nod: lean * (0.072 + 0.021 * wave(held, 610)),
                    squint: 0.95 * lean,
                    wag: 0.21 * lean * wave(held, 390),
                    paw: 0.075 * lean,
                    knead: 0.105 * lean * wave(held, 790),
                    perk: 0.5 * lean,
                    ..Expression::default()
                };
            }
            return self
                .greeting_start
                .map_or_else(Expression::default, |start| {
                    Expression::greeting(now.saturating_sub(start), self.gaze[2])
                });
        };
        let mut next = Expression {
            // Give care gestures the foreground until they settle.
            focus: ease(((1000 - elapsed) as f32 / 250.0).min(1.0)),
            ..Expression::default()
        };
        let strength = pulse(elapsed, 0, 1000);
        match action {
            CareAction::Feed => {
                let bite = pulse(elapsed, 0, 390) + pulse(elapsed, 380, 460);
                next.nod = -0.13 * bite;
                next.mouth = 0.65 * bite;
                next.paw = 0.12 * strength;
            }
            CareAction::Pet => {
                next.roll = 0.13 * strength;
                next.nod = 0.085 * strength;
                next.squint = 0.94 * pulse(elapsed, 0, 830);
                next.wag = 0.17 * wave(elapsed, 420) * strength;
            }
            CareAction::Clean => {
                next.roll = 0.11 * wave(elapsed, 310) * strength;
                next.squint = 0.88 * strength;
            }
            _ => {}
        }

        if elapsed < 145 {
            let weight = 1.0 - ease(elapsed as f32 / 145.0);
            let blend = |old, new| new + (old - new) * weight;
            let prev = &self.previous;
            next.focus = blend(prev.focus, next.focus);
            next.roll = blend(prev.roll, next.roll);
            next.nod = blend(prev.nod, next.nod);
            next.squint = blend(prev.squint, next.squint);
            next.wag = blend(prev.wag, next.wag);
            next.mouth = blend(prev.mouth, next.mouth);
            next.paw = blend(prev.paw, next.paw);
            next.knead = blend(prev.knead, next.knead);
            next.perk = blend(prev.perk, next.perk);
            next.wave_arm = blend(prev.wave_arm, next.wave_arm);
        }
        next
    }
}

#[derive(Default)]
struct Expression {
    focus: f32,
    roll: f32,
    nod: f32,
    squint: f32,
    wag: f32,
    paw: f32,
    knead: f32,
    mouth: f32,
    perk: f32,
    wave_arm: f32,
}

impl Expression {
    fn speak(&mut self, gesture: familiar_mind::Gesture, ms: u64, level: f32, following: f32) {
        use familiar_mind::Gesture;
        let free = 1. - following;
        let accent = pulse(ms, 0, 1200) * free;
        self.mouth = self.mouth.max(1.25 * level);
        self.nod += 0.035 * level * free;
        match gesture {
            Gesture::Wave => {
                let greet = Self::greeting(ms, following);
                self.wave_arm = self.wave_arm.min(greet.wave_arm);
                self.perk = self.perk.max(greet.perk);
            }
            Gesture::Bounce => {
                let lift = accent * (0.5 + 0.5 * wave(ms + 100, 420));
                self.paw += 0.11 * lift;
                self.nod += 0.07 * lift;
                self.wag += 0.14 * accent * wave(ms, 370);
            }
            Gesture::Nuzzle => {
                self.roll += 0.07 * accent;
                self.squint = self.squint.max(0.92 * pulse(ms, 270, 690) * free);
            }
            Gesture::Nod => self.nod -= 0.095 * accent * wave(ms, 570),
        }
    }

    fn dance(&mut self, elapsed: u64, gaps: [u8; 3]) {
        for start in [0, 1400] {
            let mut at = start;
            for i in 0..=3 {
                let accent = pulse(elapsed, at, 270);
                self.paw = self.paw.max(0.17 * accent);
                self.roll += if i % 2 == 0 {
                    0.11 * accent
                } else {
                    -0.11 * accent
                };
                self.wag += 0.095 * accent;
                self.mouth = self.mouth.max(0.8 * accent);
                let Some(&gap) = gaps.get(i).filter(|n| **n != 0) else {
                    break;
                };
                at += u64::from(gap) * 10;
            }
        }
    }

    fn greeting(ms: u64, following: f32) -> Self {
        // Ears lead the glance. The paw follows a beat later, waves twice
        // from the shoulder, then comes down before the gaze wanders off.
        // The eyes can turn toward a finger faster than the paw can settle.
        let tracking = (following / TOUCH_TAKEOVER).min(1.0);
        let free = 1.0 - ease(tracking * tracking);
        let rise = |t: u64, duration: u64| ease(t.min(duration) as f32 / duration as f32);
        let perk = free * rise(ms, 220) * rise(GREETING_MS.saturating_sub(ms), 370);
        let lift = free * rise(ms.saturating_sub(130), 270) * rise(1090u64.saturating_sub(ms), 280);
        Self {
            focus: perk,
            perk,
            roll: -0.065 * perk,
            nod: 0.09 * perk,
            squint: free * 0.92 * pulse(ms, 180, 650),
            wag: 0.19 * perk * wave(ms, 405),
            wave_arm: -lift * (1.43 + 0.35 * wave(ms, 320)),
            ..Self::default()
        }
    }
}

fn fatigue(pet: &Pet) -> f32 {
    1.0 - f32::from(pet.needs.energy) / f32::from(NEED_MAX)
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn wave(ms: u64, period: u64) -> f32 {
    let phase = (ms % period) as f32 / period as f32;
    2.0 * ease(1.0 - (2.0 * phase - 1.0).abs()) - 1.0
}

// Smooth attack and release, with a peak at the midpoint.
fn pulse(ms: u64, start: u64, duration: u64) -> f32 {
    let t = (ms.saturating_sub(start).min(duration)) as f32 / duration as f32;
    ease(1.0 - (2.0 * t - 1.0).abs())
}

// A child looks around quickly. Longer sweeps and quieter breathing settle
// in as the pet matures. Blend the waves at a birthday so their clocks can
// run independently without snapping to a different phase.
fn rhythms(ms: u64, session: &Session) -> [f32; 3] {
    let sample = |stage| {
        let (turn, wag, breath) = match stage {
            LifeStage::Egg | LifeStage::Baby => (5700, 1730, 2770),
            LifeStage::Child => (4600, 1350, 2520),
            LifeStage::Teen => (6750, 1980, 3100),
            LifeStage::Adult => (8400, 2520, 3470),
        };
        [wave(ms, turn), wave(ms + 250, wag), wave(ms, breath)]
    };
    let mut rhythm = sample(session.pet.stage);
    if session.tick_ms < 2000 {
        let previous = match session.pet.age_ticks {
            BABY_TICKS => LifeStage::Baby,
            CHILD_TICKS => LifeStage::Child,
            ADULT_TICKS => LifeStage::Teen,
            _ => return rhythm,
        };
        let t = ease(session.tick_ms as f32 / 2000.0);
        for (value, from) in rhythm.iter_mut().zip(sample(previous)) {
            *value = from + (*value - from) * t;
        }
    }
    rhythm
}

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq))]
struct Rotation {
    sin: f32,
    cos: f32,
}

impl Rotation {
    // Small-angle approximation evaluated once per pose.
    fn new(a: f32) -> Self {
        let square = a * a;
        Self {
            sin: a * (1.0 - square / 6.0),
            cos: 1.0 - square * (0.5 - square / 24.0),
        }
    }

    // The waving arm turns through a right angle. Compose two small turns
    // so the same polynomial keeps the length of the forearm intact.
    fn shoulder(angle: f32) -> Self {
        let half = Self::new(0.5 * angle);
        let (cos, sin) = half.apply(half.cos, half.sin);
        Self { sin, cos }
    }

    #[inline]
    fn apply(self, a: f32, b: f32) -> (f32, f32) {
        (a * self.cos - b * self.sin, a * self.sin + b * self.cos)
    }
}

#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct Pose {
    gait: Option<(Rotation, f32)>,
    yaw: Rotation,
    pitch: Rotation,
    tilt: Rotation,
    ears: [Rotation; 2],
    tail: Rotation,
    eye: f32,
    glint: f32,
    lid_curve: f32,
    rest: f32,
    squash: f32,
    breath: f32,
    pub hop: f32,
    paws: [f32; 2],
    shoulder: Rotation,
    mouth: f32,
}

impl Pose {
    pub fn sample(session: &Session) -> Self {
        let motion = &session.motion;
        let alive = session.pet.alive;
        let ms = if alive { session.now_ms } else { 0 };
        let rest = if alive { ease(motion.sleep) } else { 1.0 };
        let awake = 1.0 - rest;
        let [look_x, look_y, following] = motion.gaze;
        let mut expression = motion.expression(ms, session.feedback());
        if let Some(reply) = session.reply() {
            let elapsed = ms - reply.start;
            let level = reply.voice.map_or(0., |voice| voice.openness(elapsed));
            expression.speak(reply.thought.gesture(), elapsed, level, following);
        }
        if let Some(elapsed) = session.dance() {
            expression.dance(elapsed, session.rhythm());
        }
        let [turn, swish, breath] = rhythms(ms, session);
        let vigor = 1.0 - 0.45 * motion.fatigue;
        let mut yaw = look_x + 0.135 * turn * (1.0 - following) * (1.0 - expression.perk);
        let mut roll = 0.045 * wave(ms + 1600, 7100) + expression.roll;
        let mut nod = 0.016 * wave(ms + 350, 3700) + expression.nod - 0.05 * motion.fatigue;
        let eyes = awake * (1.0 - 0.94 * pulse(ms % 3940, 3000, 210)) * (1.0 - expression.squint);
        let closed = ease(((0.56 - eyes) / 0.42).clamp(0.0, 1.0));
        let mut wag = 0.08 + 0.23 * swish * vigor + expression.wag - 0.12 * motion.fatigue;
        let mut paws = [expression.paw; 2];
        if session.species() == Species::Kitten {
            // Alternate pressure between paws and shift weight onto the lower one.
            paws[0] += expression.knead;
            paws[1] -= expression.knead;
            roll -= 0.34 * expression.knead;
        }
        // React to the little ear flick, leaving room for a finger or a care
        // gesture to take over. Only the idle movement depends on energy.
        let ear_time = ms % 6100;
        let idle = vigor * (1.0 - following) * (1.0 - expression.focus);
        match session.pet.temperament {
            Temperament::Shy => {
                let duck = idle * pulse(ear_time, 1500, 2070);
                yaw -= 0.125 * duck;
                nod -= 0.075 * duck;
                wag -= 0.12 * duck;
            }
            Temperament::Affectionate => {
                let lean = idle * pulse(ear_time, 1320, 2320);
                roll += 0.078 * lean;
                nod += 0.04 * lean;
                paws[0] += 0.09 * lean;
            }
            Temperament::Playful => {
                let left = idle * pulse(ear_time, 1400, 720);
                let right = idle * pulse(ear_time, 1990, 720);
                paws[0] += 0.15 * left;
                paws[1] += 0.15 * right;
                roll += 0.05 * (left - right);
                wag += 0.12 * (left + right);
            }
        }
        if session.play.home() && alive && !session.pet.asleep {
            let flight = crate::garden::flight(ms);
            let focus = flight.interest * idle;
            yaw += (flight.x - 80.) * 0.0035 * focus;
            nod += 0.091 * focus;
            roll += (flight.x - 80.) * 0.0011 * focus;
            wag += 0.12 * focus * wave(ms, 530);
            let right = ease(((flight.x - 31.) / 98.).clamp(0., 1.));
            paws[0] += 0.11 * focus * (1. - right);
            paws[1] += 0.11 * focus * right;
        }
        let jump = motion
            .jump_start
            .filter(|_| alive)
            .map_or(1000, |start| ms - start);
        let flight = jump.saturating_sub(165).min(440) as f32 / 440.0;
        let hop = 4.0 * flight * (1.0 - flight);
        let squash = 0.074 * pulse(jump, 0, 165) + 0.061 * pulse(jump, 605, 205);
        let twitch = 1.0 - expression.perk;
        let spread = 0.11 * hop - 0.19 * expression.perk;
        Self {
            gait: None,
            yaw: Rotation::new(awake * yaw - 0.07 * rest),
            pitch: Rotation::new(awake * (look_y + nod) - rest * 0.07),
            tilt: Rotation::new(awake * roll + 0.065 * rest),
            ears: [
                Rotation::new(awake * (0.18 * twitch * pulse(ear_time, 1440, 310) + spread)),
                Rotation::new(awake * (-0.13 * twitch * pulse(ear_time, 1700, 260) - spread)),
            ],
            tail: Rotation::new(
                awake * (wag + 0.17 * wave(jump.min(810), 810) * hop) - 0.27 * rest,
            ),
            // Preserve a dark lid about two logical pixels thick. The arc
            // relaxes downwards for sleep and rises for a happy squint.
            eye: eyes.max(0.14),
            glint: 1.0 - closed,
            lid_curve: 2.8 * closed * (2.0 * rest - 1.0),
            rest,
            squash,
            breath: 0.038 * breath * awake + 0.026 * wave(ms, 4320) * rest,
            hop,
            paws: paws.map(|lift| awake * lift),
            shoulder: Rotation::shoulder(awake * expression.wave_arm),
            mouth: 1.0 + awake * expression.mouth,
        }
    }

    /// Bank into a lane change and reach for the catch with both paws.
    pub fn chase(&mut self, distance: i32, leap: f32, flinch: f32) {
        let turn = (distance as f32 / 62.0).clamp(-1.0, 1.0);
        self.yaw = Rotation::new(0.28 * turn);
        self.tilt = Rotation::new(-0.17 * turn);
        self.pitch = Rotation::new(0.09 + leap * 0.05 - flinch * 0.17);
        self.hop = leap;
        self.paws = [0.13 * leap; 2];
        self.squash = 0.1 * flinch;
        if flinch > 0.4 || leap > 0.78 {
            self.eye = 0.14;
            self.glint = 0.0;
            self.lid_curve = if flinch > 0.4 { 2.8 } else { -2.8 };
        }
    }

    /// Turn the whole rig toward the path, keeping the trailing tail visible.
    /// Footfalls follow ground distance, independent of presentation rate.
    pub fn run(&mut self, distance: u32, lift: i32, stumble: f32) {
        let phase = u64::from(distance);
        let flight = (lift as f32 / 23.).clamp(0., 1.);
        let stride = wave(phase, 58) * (1. - flight);
        self.gait = Some((Rotation::shoulder(-0.97), stride));
        self.yaw = Rotation::new(0.17);
        self.pitch = Rotation::new(0.08 * flight - 0.19 * stumble);
        self.tilt = Rotation::new(0.05 * stride);
        self.tail = Rotation::new(0.22 * wave(phase, 69) - 0.15 * flight);
        self.hop = 0.46 * flight;
        self.paws = [0.10 * stride, -0.10 * stride];
        self.breath = 0.055 * wave(phase, 29) * (1. - flight);
        self.squash = 0.1 * stumble;
        if stumble > 0.45 {
            self.eye = 0.14;
            self.glint = 0.;
            self.lid_curve = 2.8;
        }
    }

    /// Follow a snack independently of the home-screen gaze.
    pub fn taste(&mut self, point: Option<(u16, u16)>, chew: Option<(u64, bool)>) {
        if let Some((x, y)) = point {
            self.yaw = Rotation::new(((x as f32 - 116.) / 200.).clamp(-0.33, 0.33));
            self.pitch = Rotation::new(((104. - y as f32) / 450.).clamp(-0.12, 0.12));
            self.mouth = 2.3;
            self.paws = [0.12; 2];
        }
        if let Some((ms, favorite)) = chew {
            let bite = pulse(ms, 0, 360) + pulse(ms, 315, 380);
            self.mouth = 1. + 0.96 * bite;
            self.pitch = Rotation::new(-0.12 * bite);
            self.paws = [0.17 * bite; 2];
            if favorite {
                self.hop = pulse(ms, 400, 640);
                self.tail = Rotation::new(0.32 * wave(ms, 310));
                if (300..960).contains(&ms) {
                    self.eye = 0.14;
                    self.glint = 0.;
                    self.lid_curve = -2.8;
                }
            }
        }
    }

    #[inline]
    pub fn transform(
        &self,
        [mut x, mut y, mut z]: [f32; 3],
        joint: Joint,
        glint: bool,
        pivots: &Pivots,
    ) -> Vec3 {
        use Joint::*;

        let pivot = pivots[joint];
        match joint {
            Mouth => y = pivot[1] + (y - pivot[1]) * self.mouth,
            LeftEye | RightEye => {
                // Draw the highlight into the eye as the lid closes. At full
                // closure its triangles collapse to one point inside the lid.
                if glint {
                    x = pivot[0] + (x - pivot[0]) * self.glint;
                    y = pivot[1] + (y - pivot[1]) * self.glint;
                    z = pivot[2] + (z - pivot[2]) * self.glint;
                }
                let dx = x - pivot[0];
                y = pivot[1] + (y - pivot[1]) * self.eye + self.lid_curve * (dx * dx - 0.003);
            }
            LeftEar | RightEar => {
                let ear = self.ears[usize::from(joint == RightEar)];
                let (dx, dy) = ear.apply(x - pivot[0], y - pivot[1]);
                x = pivot[0] + dx;
                y = pivot[1] + dy * (1.0 - 0.42 * self.rest);
            }
            LeftArm | RightArm => {
                if joint == LeftArm && self.shoulder.sin != 0.0 {
                    let shoulder = pivot[1] + 0.16;
                    let (dx, dy) = self.shoulder.apply(x - pivot[0], y - shoulder);
                    x = pivot[0] + dx;
                    y = shoulder + dy;
                }
                x += x * self.hop * 0.14;
                y += self.paws[usize::from(joint == RightArm)] + self.hop * 0.25;
            }
            Tail => {
                let (dx, dy) = self.tail.apply(x - pivot[0], y - pivot[1]);
                x = pivot[0] + dx;
                y = pivot[1] + dy;
            }
            Head | Body | LeftFoot | RightFoot => {}
        }
        if joint.follows_head() {
            let [_, cy, _] = pivots[Head];
            (x, z) = self.yaw.apply(x, -z);
            (y, z) = self.pitch.apply(y - cy, z);
            (x, y) = self.tilt.apply(x, y);
            y += cy + self.breath - 0.24 * self.rest - 1.65 * self.squash;
        } else {
            // Model +Z faces the viewer. Camera depth increases away from it.
            z = -z;
            if matches!(joint, Body | LeftArm | RightArm) {
                y += (y + 1.0) * (self.breath - 0.13 * self.rest - self.squash);
                x *= 1.0 + self.squash;
            }
        }
        if let Some((turn, stride)) = self.gait {
            // The near arm swings opposite the near foot. Lift the heel
            // on the return stroke and tuck both feet on takeoff.
            let swing = if matches!(joint, RightFoot | RightArm) {
                -stride
            } else {
                stride
            };
            match joint {
                LeftFoot | RightFoot => {
                    z += 0.30 * swing - 0.32 * self.hop;
                    y += 0.15 * swing.max(0.) + 0.13 * self.hop;
                }
                LeftArm | RightArm => z -= 0.25 * swing,
                _ => {}
            }
            (x, z) = turn.apply(x, z);
        }
        Vec3::new(x, y - 0.13 + self.hop * 0.245, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greeting_perks_up_waves_twice_and_rejoins_the_running_idle_pose() {
        let mut fox = Session::new(1);
        let mut idle = Session::new(1);
        fox.motion.greet(0);
        assert_eq!(Pose::sample(&fox), Pose::sample(&idle));
        fox.update(220, false, false, None);
        let alert = Pose::sample(&fox);
        assert!(alert.pitch.sin > 0.07 && alert.ears[0].sin < -0.15 && alert.ears[1].sin > 0.15);
        for (ms, raised) in [(480, true), (640, false), (800, true)] {
            fox.update(ms, false, false, None);
            let pose = Pose::sample(&fox);
            assert_eq!(pose.shoulder.cos < 0.0, raised);
            assert_eq!(pose.hop, 0.0);
            if ms == 480 {
                assert_eq!(pose.glint, 0.0);
                assert!(pose.lid_curve < 0.0);
            }
        }
        fox.update(GREETING_MS, false, false, None);
        idle.update(GREETING_MS, false, false, None);
        assert_eq!(Pose::sample(&fox), Pose::sample(&idle));
        assert_eq!(fox.pet(), idle.pet());
    }

    #[test]
    fn feeding_and_touch_take_over_a_wave_without_cutting_to_a_new_pose() {
        let mut fox = Session::new(2);
        fox.motion.greet(0);
        fox.update(400, true, false, None);
        fox.update(480, true, false, None);
        let waving = Pose::sample(&fox);
        assert_eq!(fox.update(480, false, false, None), Some(CareAction::Feed));
        assert_eq!(Pose::sample(&fox), waving);
        fox.update(680, false, false, None);
        let eating = Pose::sample(&fox);
        assert_eq!(eating.shoulder.sin, 0.0);
        assert!(eating.mouth > 1.5);

        let mut fox = Session::new(2);
        fox.motion.greet(0);
        let touch = Some((210, 116));
        fox.update(480, false, false, touch);
        assert_eq!(Pose::sample(&fox), waving);
        fox.update(560, false, false, touch);
        let turning = Pose::sample(&fox);
        assert!(turning.yaw.sin > 0.1 && turning.shoulder.sin < 0.0);
        fox.update(800, false, false, touch);
        assert_eq!(Pose::sample(&fox).shoulder.sin, 0.0);
    }

    #[test]
    fn a_greeting_cannot_disturb_sleep_or_bring_back_a_dead_fox() {
        let mut pet = *Session::new(1).pet();
        pet.apply(CareAction::Rest);
        let mut fox = Session::resume(pet, 0);
        fox.motion.greet(0);
        assert!(fox.motion.greeting_start.is_none());
        pet.advance(1000);
        assert!(!pet.alive);
        let mut fox = Session::resume(pet, 0);
        let still = Pose::sample(&fox);
        fox.motion.greet(0);
        fox.update(480, false, false, None);
        assert_eq!(Pose::sample(&fox), still);
    }

    #[test]
    fn an_ear_flick_leads_to_a_duck_a_lean_or_alternating_paws() {
        let sample = |seed, ms| {
            let mut session = Session::new(seed);
            session.update(ms, false, false, None);
            Pose::sample(&session)
        };
        let shy = sample(0, 2350);
        let affectionate = sample(1, 2350);
        let playful = sample(2, 2350);
        assert!(shy.pitch.sin < affectionate.pitch.sin - 0.09);
        assert!(shy.yaw.sin < playful.yaw.sin - 0.1);
        assert!(affectionate.tilt.sin > shy.tilt.sin + 0.06);
        assert!(affectionate.paws[0] > 0.07 && affectionate.paws[1] == 0.0);
        assert_eq!(sample(2, 1760).paws, [0.15, 0.0]);
        assert_eq!(playful.paws, [0.0, 0.15]);
    }

    #[test]
    fn fatigue_softens_idle_motion_and_feeding_takes_over_smoothly() {
        let mut pet = *Session::new(2).pet();
        pet.needs.energy = 0;
        let mut session = Session::resume(pet, 0);
        session.update(1670, true, false, None);
        session.update(1760, true, false, None);
        let before = Pose::sample(&session);
        assert!((0.07..0.09).contains(&before.paws[0]));
        assert_eq!(
            session.update(1760, false, false, None),
            Some(CareAction::Feed)
        );
        assert_eq!(Pose::sample(&session).paws, before.paws);
        session.update(2260, false, false, None);
        assert_eq!(Pose::sample(&session).paws, [0.12; 2]);
        pet.asleep = true;
        let mut sleeping = Session::resume(pet, 0);
        sleeping.update(1760, false, false, None);
        assert_eq!(Pose::sample(&sleeping).paws, [0.0; 2]);
    }

    #[test]
    fn growing_up_changes_the_rhythm_without_resetting_the_pose() {
        for (age, stage) in [
            (BABY_TICKS, LifeStage::Baby),
            (CHILD_TICKS, LifeStage::Child),
            (ADULT_TICKS, LifeStage::Teen),
        ] {
            let mut pet = *Session::new(0).pet();
            pet.age_ticks = age - 1;
            pet.stage = stage;
            let mut session = Session::resume(pet, crate::TICK_MS as u32 - 1250);
            session.update(1249, false, false, None);
            let before = Pose::sample(&session);
            session.update(1250, false, false, None);
            let after = Pose::sample(&session);
            assert_ne!(session.pet.stage, stage);
            assert!((before.yaw.sin - after.yaw.sin).abs() < 0.001);
            assert!((before.tail.sin - after.tail.sin).abs() < 0.002);
            assert!((before.breath - after.breath).abs() < 0.001);
            session.update(3250, false, false, None);
            let mature = rhythms(3250, &session);
            session.pet.stage = stage;
            assert_ne!(mature, rhythms(3250, &session));
        }
    }

    #[test]
    fn a_second_swipe_preserves_the_jump_and_landing() {
        let mut session = Session::new(7);
        session.update(0, false, false, Some((116, 150)));
        session.update(60, false, false, Some((116, 90)));
        session.update(80, false, false, None);
        session.update(380, false, false, Some((116, 150)));
        session.update(440, false, false, Some((116, 90)));
        session.update(465, false, false, None);
        assert_eq!(session.pet().bond, 4);
        assert_eq!(Pose::sample(&session).hop, 1.0);
        session.update(685, false, false, None);
        assert_eq!(Pose::sample(&session).hop, 0.0);
        session.update(785, false, false, None);
        assert!(Pose::sample(&session).squash > 0.05);
    }

    #[test]
    fn touch_release_and_changes_in_care_blend_from_the_current_pose() {
        let mut session = Session::new(7);
        session.update(0, false, false, Some((167, 116)));
        session.update(150, false, false, Some((167, 116)));
        let before = Pose::sample(&session);
        session.update(150, false, false, None);
        let after = Pose::sample(&session);
        assert!(before.yaw.sin > 0.05);
        assert_eq!(before.yaw.sin, after.yaw.sin);
        session.update(570, true, false, None);
        let before = Pose::sample(&session);
        session.update(570, false, false, None);
        let after = Pose::sample(&session);
        assert!(before.eye < 0.15);
        assert_eq!(after.eye, before.eye);
        assert_eq!(after.tilt.sin, before.tilt.sin);
    }

    #[test]
    fn a_cuddled_kitten_kneads_then_blends_back_into_the_pet_reaction() {
        let mut kitten = Session::new(1);
        kitten.pet.species = Species::Kitten;
        let touch = Some((116, 116));
        kitten.update(0, false, false, touch);
        kitten.update(535, false, false, touch);
        let [left, right] = Pose::sample(&kitten).paws;
        assert!(left > right + 0.2);
        kitten.update(930, false, false, touch);
        let held = Pose::sample(&kitten);
        assert!(held.paws[1] > held.paws[0] + 0.2);
        assert_eq!(
            kitten.update(930, false, false, None),
            Some(CareAction::Pet)
        );
        assert_eq!(Pose::sample(&kitten), held);
        kitten.update(1100, false, false, None);
        let [left, right] = Pose::sample(&kitten).paws;
        assert_eq!(left, right);
    }

    #[test]
    fn a_long_scratch_relaxes_the_fox_before_release_and_grants_one_action() {
        let mut session = Session::new(7);
        for ms in (0..=1600).step_by(40) {
            let x = if ms < 700 { 85 } else { 145 };
            assert_eq!(session.update(ms, false, false, Some((x, 101))), None);
            assert_eq!(session.pet.bond, 0);
            if ms >= 600 {
                let pose = Pose::sample(&session);
                assert_eq!(pose.glint, 0.0);
                assert!(pose.lid_curve < 0.0);
                assert!(pose.paws[0] > 0.06);
            }
        }
        let before = Pose::sample(&session);
        assert_eq!(
            session.update(1600, false, false, None),
            Some(CareAction::Pet)
        );
        assert_eq!(Pose::sample(&session), before);
        session.update(2300, false, false, None);
        assert_eq!(session.pet.bond, 3);
        assert_eq!(session.pet.progress.stars, 3);
    }

    #[test]
    fn resting_and_waking_do_not_snap_the_eyes_shut_or_open() {
        let mut session = Session::new(7);
        session.update(0, false, true, None);
        session.update(600, false, true, None);
        assert_eq!(Pose::sample(&session).eye, 1.0);
        session.update(865, false, false, None);
        assert!((Pose::sample(&session).eye - 0.5).abs() < 0.01);
        session.update(1200, false, true, None);
        session.update(1800, false, true, None);
        assert_eq!(Pose::sample(&session).glint, 0.0);
        session.update(2210, false, false, None);
        assert_eq!(Pose::sample(&session).eye, 1.0);
    }
}
