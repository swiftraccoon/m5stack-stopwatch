//! Exercise the watch menu with simulated readings and a nearby kitten.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session, Supply};
#[path = "common/pair.rs"]
mod pair;

fn tap(pet: &mut Session, ms: u64, x: u16, y: u16) {
    pet.update(ms, false, false, Some((x, y)));
    pet.update(ms + 90, false, false, None);
    pet.update(ms + 180, false, false, None);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut screen = Screen::BLANK;
    let mut pixels = Vec::new();
    let mut capture = |name: &str, pet: &Session| -> Result<(), Box<dyn std::error::Error>> {
        common::render(&mut screen, pet, &mut pixels);
        let mut writer = common::encoder(name)?.write_header()?;
        writer.write_image_data(&pixels)?;
        writer.finish()?;
        println!("target/preview/{name}");
        Ok(())
    };
    let mut pet = Session::new(7);
    pet.enable_links(true, true);
    pet.observe_watch(
        Some(Supply::new(true, Some(3940)).with_charging(Some(true))),
        Some(21 * 60 + 17),
    );
    tap(&mut pet, 200, 116, 205);
    capture("watch-details.png", &pet)?;
    tap(&mut pet, 500, 116, 185);
    tap(&mut pet, 800, 116, 96);
    assert_eq!(pet.feedback_enabled(), (true, false));
    capture("nest.png", &pet)?;
    tap(&mut pet, 1100, 149, 145);
    capture("links.png", &pet)?;
    tap(&mut pet, 1300, 116, 74);
    assert!(pet.searching_nearby());
    capture("nearby.png", &pet)?;
    pet.verified_visit(pair::visit(&pet));
    capture("accept-visit.png", &pet)?;
    tap(&mut pet, 1500, 116, 154);
    capture("playdate.png", &pet)?;
    tap(&mut pet, 1700, 116, 180);
    tap(&mut pet, 1950, 83, 145);
    capture("invite.png", &pet)?;
    tap(&mut pet, 2200, 116, 130);
    assert!(pet.listening());
    pet.hear(28);
    pet.update(4500, false, false, None);
    capture("nest-swarm.png", &pet)?;
    pet.update(130_000, false, false, None);
    pet.screen_off(true);
    pet.update(435_000, false, false, None);
    pet.screen_off(false);
    capture("firefly.png", &pet)?;
    tap(&mut pet, 435_100, 116, 189);
    assert_eq!(pet.pet().progress.stars, 6);
    pet.update(2_000_000, false, false, None);
    pet.screen_off(true);
    for n in 0..=10 {
        pet.update(2_000_000 + n * 30_000, false, false, None);
        pet.observe_watch(Some(Supply::new(false, Some(3850))), Some(10 * 60));
    }
    pet.screen_off(false);
    capture("moon-moth.png", &pet)?;
    tap(&mut pet, 2_300_100, 116, 189);
    assert_eq!(pet.pet().progress.stars, 9);
    pet.update(2_302_000, false, false, None);
    capture("moth-flight.png", &pet)?;
    Ok(())
}
