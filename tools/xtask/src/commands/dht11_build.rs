//! Build and package one explicitly selected RP2040 DHT diagnostic profile.
use super::execute;
use std::{error::Error, path::Path, process::Command};
pub(super) fn build(root: &Path, manifest: &Path, mode: &str) -> Result<(), Box<dyn Error>> {
    let target = manifest.parent().unwrap().join("target");
    let features = match mode {
        "build-source" => "source-evaluation",
        "build-pio" => "pio-capture",
        "build-kernel" => "kernel-evaluation",
        "build-appliance" => "appliance-evaluation",
        "build-display" => "display-wire",
        "build-http" => "http-ap",
        _ => "",
    };
    execute(
        Command::new("cargo")
            .current_dir(root)
            .args([
                "build",
                "--locked",
                "--release",
                "--target",
                "thumbv6m-none-eabi",
                "--features",
                features,
                "--manifest-path",
            ])
            .arg(manifest)
            .env("CARGO_TARGET_DIR", &target),
    )?;
    let elf = target.join("thumbv6m-none-eabi/release/conduit-pico-dht11-probe");
    let uf2 = elf.with_extension("uf2");
    execute(Command::new("elf2uf2-rs").arg(&elf).arg(&uf2))?;
    println!("Diagnostic UF2: {}", uf2.display());
    Ok(())
}
