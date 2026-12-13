//! Render every supported sentence with the pinned tiny-voca host tools.
//! See docs/voice.md for the downloads and build commands.

#[path = "../../familiar-app/src/voice/bank.rs"]
mod bank;
#[path = "../../familiar-app/src/voice/validate.rs"]
mod voice;

use bank::{LINE, RECORD};
use std::{
    collections::BTreeSet,
    env, fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
};

const ENTRY: usize = 96;
const HEADER: usize = 16;

fn main() {
    let mut args = env::args_os().skip(1);
    let path = args.next().expect("path to tiny-voca-esp32s3");
    let root = Path::new(&path).canonicalize().unwrap();
    let destination = args.next().expect("output file");
    let out = root.join("out");
    unpack(&out);
    let mut cli = Command::new(out.join("dizione_cli"))
        .arg(out.join("phonemizer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("build dizione_cli first");
    let mut reader = BufReader::new(cli.stdout.take().unwrap());
    let mut lines = BTreeSet::new();
    familiar_mind::visit_sentences(|text| {
        lines.insert(text.to_owned());
    });
    assert!(!lines.is_empty());
    let mut bank = vec![0u8; bank::HEADER + RECORD * lines.len()];
    bank[..4].copy_from_slice(bank::MAGIC);
    bank[4..8].copy_from_slice(
        &u32::try_from(lines.len())
            .expect("voice index fits u32")
            .to_le_bytes(),
    );
    let noise = noise();
    for (i, line) in lines.iter().enumerate() {
        let start = bank::HEADER + i * RECORD;
        assert!(line.len() < LINE);
        bank[start..start + line.len()].copy_from_slice(line.as_bytes());
        writeln!(cli.stdin.as_mut().unwrap(), "{}", line.to_ascii_lowercase()).unwrap();
        let mut phones = String::new();
        reader.read_line(&mut phones).unwrap();
        let (ids, stress) = phones
            .trim_end()
            .split_once('\t')
            .expect("dizione response");
        print!("{line}");
        for voice in 0..2 {
            vector(&out, ids, stress, voice, &noise);
            let result = Command::new(root.join("engine/host/tvhost"))
                .args(["tvoca.bin", "phrase.bin", "line.wav", "--quiet"])
                .current_dir(&out)
                .output()
                .unwrap();
            assert!(result.status.success(), "{line} {result:?}");
            let audio = encode(&fs::read(out.join("line.wav")).unwrap());
            print!(" {} ms", audio.len() / 8);
            let offset = start + LINE + voice as usize * 8;
            let position = u32::try_from(bank.len()).expect("voice offset fits u32");
            bank[offset..offset + 4].copy_from_slice(&position.to_le_bytes());
            bank[offset + 4..offset + 8].copy_from_slice(&(audio.len() as u32).to_le_bytes());
            bank.extend(audio);
        }
        println!();
    }
    drop(cli.stdin.take());
    assert!(cli.wait().unwrap().success());
    fs::remove_file(out.join("phrase.bin")).unwrap();
    voice::validate(&bank).expect("invalid baked voice bank");
    println!("{} lines, {} bytes", lines.len(), bank.len());
    fs::write(destination, bank).unwrap();
}

fn u32_at(data: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize
}

// Extract only the known dizione files. Never use paths from the archive.
fn unpack(out: &Path) {
    let dir = out.join("phonemizer");
    fs::create_dir_all(&dir).unwrap();
    let packed = fs::read(out.join("phonemizer.bin")).unwrap();
    assert_eq!(&packed[..4], b"TVQ1");
    for file in [
        "lexicon.tsv",
        "align.json",
        "g2p.json",
        "g2p.npz",
        "homographs.json",
    ] {
        let entry = packed[HEADER..][..ENTRY * u32_at(&packed, 8)]
            .chunks_exact(ENTRY)
            .find(|e| e.starts_with(file.as_bytes()) && e[file.len()] == 0)
            .unwrap();
        let start = u32_at(entry, 88);
        fs::write(dir.join(file), &packed[start..][..u32_at(entry, 92)]).unwrap();
    }
}

// Unit variance, repeatable excitation for the unvoiced parts of speech.
fn noise() -> Vec<u8> {
    let mut seed = 13_u32;
    (0..24_000 * 5)
        .flat_map(|_| {
            let mut value = -6.0f32;
            for _ in 0..12 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                value += (seed >> 8) as f32 / 16_777_216.;
            }
            value.to_le_bytes()
        })
        .collect()
}

fn vector(out: &Path, ids: &str, stress: &str, voice: i32, noise: &[u8]) {
    let numbers = |s: &str| {
        s.split(',')
            .flat_map(|n| n.parse::<i32>().unwrap().to_le_bytes())
            .collect::<Vec<_>>()
    };
    let ids = numbers(ids);
    let stress = numbers(stress);
    assert_eq!(ids.len(), stress.len());
    let mut data = vec![0; HEADER + 4 * ENTRY];
    data[..12].copy_from_slice(b"TVQ1\x01\0\0\0\x04\0\0\0");
    // tvhost takes a pointer to noise. Reserve the full duration predictor
    // bound (400 frames per token, 256 samples per frame) as a sparse tail.
    let max_noise = ids.len() * 400 * 256;
    let voice = voice.to_le_bytes();
    for (i, (name, bytes)) in [
        ("ids", ids.as_slice()),
        ("stress", &stress),
        ("voice", &voice),
        ("noise", noise),
    ]
    .into_iter()
    .enumerate()
    {
        let base = HEADER + i * ENTRY;
        let start = data.len().next_multiple_of(16);
        data.resize(start, 0);
        data[base..base + name.len()].copy_from_slice(name.as_bytes());
        let size = if name == "noise" {
            max_noise.max(bytes.len())
        } else {
            bytes.len()
        };
        let dtype = if name == "noise" { 0 } else { 2 };
        for (j, n) in [dtype, 1, size / 4, 1, 1, 1, start, size]
            .into_iter()
            .enumerate()
        {
            let pos = base + 64 + 4 * j;
            data[pos..pos + 4].copy_from_slice(&(n as u32).to_le_bytes());
        }
        data.extend_from_slice(bytes);
        if name == "noise" {
            let mut file = fs::File::create(out.join("phrase.bin")).unwrap();
            file.write_all(&data).unwrap();
            file.set_len((start + size) as u64).unwrap();
        }
    }
}

// Low-pass before decimating 24 kHz to 8 kHz. Leave the breath before an
// initial consonant, fade both edges, and compand quiet sounds into eight bits.
fn encode(wav: &[u8]) -> Vec<u8> {
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(u32_at(wav, 24), 24_000);
    let samples = wav[44..]
        .chunks_exact(2)
        .map(|v| f32::from(i16::from_le_bytes([v[0], v[1]])))
        .collect::<Vec<_>>();
    let mut kernel = [0.; 49];
    for (i, k) in kernel.iter_mut().enumerate() {
        let x = std::f32::consts::PI * (i as f32 - 24.);
        *k = if x == 0. {
            0.27
        } else {
            (x * 0.27).sin() / x * (0.54 + 0.46 * (x / 24.).cos())
        };
    }
    let audio = samples
        .windows(kernel.len())
        .step_by(3)
        .map(|s| s.iter().zip(kernel).map(|(v, w)| v * w).sum::<f32>())
        .collect::<Vec<_>>();
    let peak = audio.iter().copied().map(f32::abs).fold(0., f32::max);
    assert!(peak > 500.);
    let voiced = |v: &f32| v.abs() > peak * 0.008;
    let start = audio.iter().position(voiced).unwrap().saturating_sub(320);
    let end = (audio.iter().rposition(voiced).unwrap() + 480).min(audio.len());
    let clip = &audio[start..end];
    assert!(bank::SAMPLES.contains(&clip.len()));
    clip.iter()
        .enumerate()
        .map(|(i, v)| {
            let fade = i.min(clip.len() - 1 - i).min(100) as f32 / 100.;
            let q = ((v.abs() * fade / peak).sqrt() * 127.).round() as i8;
            if *v < 0. { (-q) as u8 } else { q as u8 }
        })
        .collect()
}
