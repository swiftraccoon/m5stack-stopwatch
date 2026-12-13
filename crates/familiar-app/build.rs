//! Turn the checked-in pets into flash-resident arrays on the host. Bake flat
//! lighting once so the target needs neither a heap nor a normalizer.
#![forbid(unsafe_code)]

#[path = "src/voice/bank.rs"]
mod bank;
#[path = "src/palette.rs"]
mod palette;
#[path = "src/voice/validate.rs"]
mod voice;

use std::env;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;

use familiar_render::{Rgb565, Vec3};
use familiar_rig::{Joint, MAX_FACES, MAX_VERTICES, Species, asset_file};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=src/voice/bank.rs");
    println!("cargo:rerun-if-changed=src/voice/validate.rs");
    println!("cargo:rerun-if-changed=../../assets/voices.bin");
    voice::validate(&fs::read("../../assets/voices.bin")?).map_err(|reason| {
        io::Error::new(io::ErrorKind::InvalidData, format!("voices.bin: {reason}"))
    })?;
    println!("cargo:rerun-if-changed=src/palette.rs");
    println!("cargo:rerun-if-changed=../../assets/co5300.bin");
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("pet.rs");
    let mut out = BufWriter::new(File::create(path)?);
    writeln!(out, "static MODELS: [PetModel; Species::ALL.len()] = [")?;
    let mut largest = 0;
    for (index, species) in Species::ALL.into_iter().enumerate() {
        assert_eq!(
            index, species as usize,
            "pet models use checkpoint ID order"
        );
        let path = PathBuf::from("../../assets").join(asset_file(species));
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        let asset = familiar_assets::parse_asset(&bytes)
            .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        largest = largest.max(asset.mesh().vertex_count());
        write_model(&mut out, &asset)?;
    }
    writeln!(out, "];")?;
    writeln!(out, "const PROJECTION_CAPACITY: usize = {largest};")?;
    out.flush()?;
    bake_meter()
}

fn write_model(out: &mut impl Write, asset: &familiar_assets::MeshAsset) -> io::Result<()> {
    let mesh = asset.mesh();
    assert_eq!(asset.bones().len(), Joint::ALL.len(), "unsupported pet rig");
    assert!(!mesh.faces().is_empty() && mesh.face_count() <= MAX_FACES);
    assert!(
        mesh.vertex_count() <= MAX_VERTICES,
        "projection scratch space exceeded"
    );
    writeln!(out, "PetModel {{ vertices: &[")?;
    for v in mesh.vertices() {
        assert!(
            v.position.iter().all(|axis| axis.abs() <= 1.5),
            "pet outside camera bounds"
        );
        // Keep the white catchlights identifiable after face shading.
        let joint = Joint::ALL[usize::from(v.bone)];
        let glint = joint.is_eye() && v.color == 0xffff;
        writeln!(out, "({:?}, Joint::ALL[{}], {glint}),", v.position, v.bone)?;
    }
    let pivots: Vec<_> = asset.bones().iter().map(|bone| bone.center).collect();
    writeln!(out, "], pivots: Pivots({pivots:?}), faces: &[")?;
    for face in mesh.faces() {
        let [a, b, c] = face.indices.map(|index| {
            let v = mesh.vertices()[index as usize];
            assert_eq!(face.bone, v.bone, "rig requires rigid faces");
            let [x, y, z] = v.position;
            Vec3::new(x, y, z)
        });
        let normal = (b - a).cross(c - a);
        let length = normal.dot(normal).sqrt();
        assert!(length > 0.0, "degenerate pet triangle");
        let light = normal.dot(Vec3::new(-0.42, 0.65, 0.63)) / length;
        let intensity = 0.78 + 0.25 * light;
        let color = Rgb565(mesh.vertices()[face.indices[0] as usize].color);
        let (r, g, b) = color.to_rgb();
        let tint = |channel| (channel as f32 * intensity) as u8;
        let shaded = Rgb565::from_rgb(tint(r), tint(g), tint(b));
        writeln!(
            out,
            "({:?}, {}),",
            face.indices,
            palette::measured_shade(shaded).0
        )?;
    }
    writeln!(out, "] }},")
}

// Group identical progress thresholds together so a change from 100 to
// 95 redraws just the last five bins. Mirror this quadrant on the watch.
fn bake_meter() -> io::Result<()> {
    let mut bins: [Vec<(u8, u8)>; 100] = std::array::from_fn(|_| Vec::new());
    for y in 5usize..=110 {
        for x in 5usize..=110 {
            if (106 * 106..111 * 111).contains(&(x * x + y * y)) {
                let progress = 100 * (y - 5) / (x + y - 9);
                bins[progress].push((x as u8, y as u8));
            }
        }
    }
    let mut pixels = Vec::new();
    let mut offsets = [0u16; 101];
    for (index, bin) in bins.iter().enumerate() {
        pixels.extend_from_slice(bin);
        offsets[index + 1] = u16::try_from(pixels.len()).expect("meter fits in flash table");
    }
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("meter.rs");
    let mut out = BufWriter::new(File::create(path)?);
    writeln!(
        out,
        "static ARC: [(u8, u8); {}] = {pixels:?};",
        pixels.len()
    )?;
    writeln!(out, "static OFFSETS: [u16; 101] = {offsets:?};")?;
    out.flush()
}
