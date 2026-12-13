//! Open WATCH → ACTIVITIES and play all three activities using synthetic motion.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Display, Screen, Session};

fn tap(pet: &mut Session, now: u64, y: u16) {
    pet.update(now, false, false, Some((116, y)));
    pet.update(now + 80, false, false, None);
}

fn tilt(y: i16) -> [i16; 3] {
    [0, y, (1_000_000 - i32::from(y).pow(2)).isqrt() as i16]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut screen = Screen::BLANK;
    let mut pixels = Vec::new();
    for (name, row, preview, end, earned) in [
        ("walk", 74, 4800, 14_000, 5),
        ("rock", 101, 3000, 6000, 3),
        ("balance", 128, 1760, 6000, 4),
    ] {
        let mut pet = Session::new(7);
        tap(&mut pet, 100, 205);
        tap(&mut pet, 300, 185);
        tap(&mut pet, 500, 166);
        tap(&mut pet, 700, row);
        assert!(pet.companion_active());
        let mut y = 0i16;
        for ms in (0..=end).step_by(40) {
            pet.update(800 + ms, false, false, None);
            let mg = match name {
                "walk" => {
                    let lift = ((ms % 520) as i16 - 260).abs() - 130;
                    [0, 0, 1000 + lift]
                }
                "rock" => {
                    let t = ms.saturating_sub(400) % 1440;
                    let swing = ((t as i16 + 360) % 1440 - 720).abs() - 360;
                    tilt(swing * 2 / 3)
                }
                _ => {
                    let goal = match ms {
                        0..400 => 0,
                        400..1540 => -245,
                        1540..3000 => 220,
                        3000..4400 => -140,
                        _ => 0,
                    };
                    let turn = (goal - y).clamp(-38, 38);
                    y += turn;
                    if pet.wants_turn_assist() {
                        pet.turn(turn * 3 / 2);
                    }
                    tilt(y)
                }
            };
            assert!(!pet.sample_acceleration(mg));
            if ms == preview || ms == end {
                assert_ne!(pet.display().0, Display::Off);
                common::render(&mut screen, &pet, &mut pixels);
                let suffix = if ms == end { "-result" } else { "" };
                let file = format!("{name}{suffix}.png");
                let mut writer = common::encoder(&file)?.write_header()?;
                writer.write_image_data(&pixels)?;
                writer.finish()?;
                println!("target/preview/{file}");
            }
        }
        assert_eq!(pet.pet().progress.stars, earned, "{name} reward");
        assert_eq!(pet.pet().asleep, name == "rock");
    }
    Ok(())
}
