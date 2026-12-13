#![forbid(unsafe_code)]

//! Bake all playable pets into an asset directory, or the fox to a single file.

mod fox;
mod kitten;

use std::{env, fs, io, path::Path};

use familiar_assets::{Bone, Mesh, encode_asset, parse_asset};
use familiar_rig::{Joint, MAX_FACES, MAX_VERTICES, Species, asset_file};

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let directory = match args.as_slice() {
        [] => Path::new("assets"),
        [flag, dir] if flag == "--all" => Path::new(dir),
        [path] if !path.to_string_lossy().starts_with('-') => {
            return write_pet(Species::Fox, Path::new(path));
        }
        _ => {
            eprintln!("usage: asset-bake [--all DIRECTORY | FOX_FILE]");
            std::process::exit(2);
        }
    };
    for species in Species::ALL {
        write_pet(species, &directory.join(asset_file(species)))?;
    }
    Ok(())
}

fn build(species: Species) -> (Mesh, Vec<Bone>) {
    match species {
        Species::Fox => fox::build(),
        Species::Kitten => kitten::build(),
    }
}

fn write_pet(species: Species, path: &Path) -> io::Result<()> {
    let (mesh, bones) = build(species);
    assert_eq!(bones.len(), Joint::ALL.len());
    assert!(mesh.vertex_count() <= MAX_VERTICES && mesh.face_count() <= MAX_FACES);
    let bytes = encode_asset(&mesh, &bones).expect("encode mesh asset");
    let parsed = parse_asset(&bytes).expect("parse baked asset");
    assert_eq!(parsed.mesh(), &mesh);
    assert_eq!(parsed.bones(), bones);

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, &bytes)?;
    println!(
        "{} ({} bytes, {} vertices, {} faces, {} joints)",
        path.display(),
        bytes.len(),
        mesh.vertex_count(),
        mesh.face_count(),
        bones.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_uses_the_complete_rig_within_the_watch_budget() {
        for species in Species::ALL {
            let (mesh, bones) = build(species);
            assert_eq!(bones.len(), Joint::ALL.len());
            assert!(mesh.vertex_count() <= MAX_VERTICES && mesh.face_count() <= MAX_FACES);
            let mut present = [false; Joint::ALL.len()];
            for face in mesh.faces() {
                present[usize::from(face.bone)] = true;
                for index in face.indices {
                    assert_eq!(mesh.vertices()[usize::from(index)].bone, face.bone);
                }
            }
            for joint in Joint::ALL {
                assert!(present[joint as usize], "{species:?} is missing {joint:?}");
            }
        }
    }

    #[test]
    fn checked_in_assets_match_the_baker() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        for species in Species::ALL {
            let (mesh, bones) = build(species);
            let bytes = encode_asset(&mesh, &bones).unwrap();
            assert_eq!(&bytes[..8], familiar_assets::ASSET_MAGIC);
            assert_eq!(
                bytes.len(),
                13 + mesh.vertex_count() * 15 + mesh.face_count() * 7 + bones.len() * 16
            );
            let path = assets.join(asset_file(species));
            assert!(
                fs::read(&path).is_ok_and(|file| file == bytes),
                "rebake {}",
                path.display()
            );
        }
    }
}
