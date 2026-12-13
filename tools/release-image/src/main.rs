//! Prepare a raw ESP32-S3 production app from `espflash save-image`.
//!
//! `release-image APP.bin NEW_DIRECTORY` creates two files in a fresh directory.
//! Submit `app-unsigned.bin` to the external Secure Boot v2 signer. Its SHA-256
//! covers the complete signing input, including padding and the image digest.
//! Use `save-plaintext.bin` only for initial provisioning of the encrypted
//! save partition. Reinstalling it erases the pet.
//!
//! Peer enrollment packages an externally signed claim for the encrypted
//! peers partition. Device authorization, release signing and flash encryption
//! belong to the provisioning process.
#![forbid(unsafe_code)]

#[path = "../../../crates/familiar-app/src/save/encrypted/factory.rs"]
mod factory;
mod image;
mod manifest;
mod peer;

use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use sha2::{Digest, Sha256};

const SAVE_SIZE: usize = 0x10000;
const USAGE: &str = "Usage: release-image APP.bin NEW_DIRECTORY
       release-image manifest UNSIGNED_APP SIGNED_APP TABLE_BIN SIGNED_BOOTLOADER SDKCONFIG NEW_MANIFEST
       release-image peer-request UNSIGNED_APP DEVICE_PUBLIC_KEY NEW_REQUEST
       release-image peer-certificate UNSIGNED_APP DEVICE_PUBLIC_KEY DETACHED_SIGNATURE NEW_PARTITION";

fn main() -> ExitCode {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        [cmd, app, signed, table, bootloader, config, output] if cmd == "manifest" => {
            manifest::write(
                app.as_ref(),
                signed.as_ref(),
                table.as_ref(),
                bootloader.as_ref(),
                config.as_ref(),
                output.as_ref(),
            )
        }
        [cmd, app, key, output] if cmd == "peer-request" => {
            peer::request(app.as_ref(), key.as_ref(), output.as_ref())
        }
        [cmd, app, key, signature, output] if cmd == "peer-certificate" => peer::certificate(
            app.as_ref(),
            key.as_ref(),
            signature.as_ref(),
            output.as_ref(),
        ),
        [app, directory]
            if app != "manifest" && app != "peer-request" && app != "peer-certificate" =>
        {
            prepare(Path::new(app), Path::new(directory))
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("release-image: {error}");
            ExitCode::FAILURE
        }
    }
}

fn prepare(input: &Path, directory: &Path) -> Result<(), Box<dyn Error>> {
    let mut app = Vec::new();
    File::open(input)?
        .take(image::MAX_APP_SIZE as u64 + 1)
        .read_to_end(&mut app)?;
    image::pad_for_signing(&mut app)?;
    image::installed_policy(&app)?;

    fs::create_dir(directory)
        .map_err(|error| format!("cannot create {} ({error})", directory.display()))?;
    let mut blank = vec![0xff; SAVE_SIZE];
    let guard = factory::SECTOR_INDEX * 4096;
    blank[guard..guard + factory::MARKER.len()].copy_from_slice(&factory::MARKER);
    write_new(&directory.join("save-plaintext.bin"), &blank)?;
    let unsigned = directory.join("app-unsigned.bin");
    write_new(&unsigned, &app)?;
    print_digest(&unsigned, &app)?;
    Ok(())
}

fn print_digest(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut output = io::stdout().lock();
    for byte in Sha256::digest(bytes) {
        write!(output, "{byte:02x}")?;
    }
    writeln!(output, "  {}", path.display())
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
