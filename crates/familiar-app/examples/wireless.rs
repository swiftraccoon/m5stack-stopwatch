//! Preview gift exchange and phone play with fictional connection details.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Link, Screen, Session};
use familiar_social::nearby::Gift;
#[path = "common/pair.rs"]
mod pair;

fn tap(pet: &mut Session, t: u64, x: u16, y: u16) {
    pet.update(t, false, false, Some((x, y)));
    pet.update(t + 100, false, false, None);
    pet.update(t + 190, false, false, None);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut screen = Screen::BLANK;
    let mut pixels = Vec::new();
    let mut capture = |name: &str, pet: &Session| -> Result<(), Box<dyn std::error::Error>> {
        common::render(&mut screen, pet, &mut pixels);
        let mut writer = common::encoder(name)?.write_header()?;
        writer.write_image_data(&pixels)?;
        writer.finish()?;
        Ok(())
    };
    let mut pet = Session::new(7);
    pet.enable_links(true, true);
    tap(&mut pet, 200, 116, 205);
    tap(&mut pet, 500, 116, 185);
    tap(&mut pet, 800, 149, 145);
    tap(&mut pet, 1100, 116, 128);
    capture("choose-gift.png", &pet)?;
    tap(&mut pet, 1400, 116, 101);
    assert_eq!(pet.link(), Some(Link::Bluetooth));
    assert_eq!(pet.offering(), Some(Gift::Berry));
    pet.verified_visit(pair::visit(&pet));
    assert_eq!(pet.link(), None);
    assert_eq!(pet.pet().progress.stars, 0);
    capture("accept-gift.png", &pet)?;
    tap(&mut pet, 1600, 116, 154);
    assert_eq!(pet.pet().progress.stars, 3);
    capture("visitor.png", &pet)?;
    tap(&mut pet, 1800, 116, 180);
    tap(&mut pet, 2100, 149, 145);
    tap(&mut pet, 2400, 116, 155);
    pet.phone_ready(
        42,
        familiar_social::cheer::Passphrase::from_random(core::array::from_fn(|n| (n * 7) as u8)),
    );
    capture("phone.png", &pet)?;
    tap(&mut pet, 2600, 80, 181);
    capture("phone-key.png", &pet)?;
    pet.cheer();
    pet.update(2800, false, false, None);
    capture("cheer.png", &pet)?;
    tap(&mut pet, 3100, 116, 180);
    pet.enable_phone_only();
    tap(&mut pet, 3400, 149, 145);
    capture("phone-only.png", &pet)?;
    tap(&mut pet, 3700, 116, 155);
    assert_eq!(pet.link(), Some(Link::Phone));
    Ok(())
}
