//! Parse and execute the dependency-light Host release entrance.
use super::host_release;
use std::path::PathBuf;

struct ParsedRelease {
    output: PathBuf,
    platform: host_release::ReleasePlatform,
    source_identity: Option<String>,
    options: host_release::ReleaseOptions,
}
fn parse_options(options: &[String]) -> Result<ParsedRelease, String> {
    let mut values = options.iter();
    let mut output = None;
    let mut platform = None;
    let mut source_identity = None;
    let mut json = false;
    let mut quiet = false;
    let mut native_display = false;
    let mut aarch64_sdk = None;
    let mut aarch64_sdk_sha256 = None;
    let mut aarch64_native_apt_lists = None;
    while let Some(argument) = values.next() {
        match argument.as_str() {
            "--locked" => {}
            "--json" => json = true,
            "--quiet" => quiet = true,
            "--native-display" => native_display = true,
            "--output" => {
                output = Some(PathBuf::from(values.next().ok_or("missing --output path")?));
            }
            "--platform" => {
                platform = Some(match values.next().map(String::as_str) {
                    Some("browser") => host_release::ReleasePlatform::Browser,
                    Some("linux") => host_release::ReleasePlatform::Linux,
                    Some("linux-x86-64") => host_release::ReleasePlatform::LinuxX86_64,
                    Some("linux-aarch64") => host_release::ReleasePlatform::LinuxAarch64,
                    Some("linux-armv6") => host_release::ReleasePlatform::LinuxArmv6,
                    Some("windows") => host_release::ReleasePlatform::Windows,
                    Some("macos") => host_release::ReleasePlatform::Macos,
                    Some(other) => return Err(format!("unsupported release platform: {other}")),
                    None => return Err("missing --platform value".into()),
                });
            }
            "--aarch64-sdk" => {
                let path = PathBuf::from(values.next().ok_or("missing --aarch64-sdk path")?);
                if aarch64_sdk.replace(path).is_some() {
                    return Err("duplicate --aarch64-sdk".into());
                }
            }
            "--aarch64-sdk-sha256" => {
                let pin = values
                    .next()
                    .cloned()
                    .ok_or("missing --aarch64-sdk-sha256 value")?;
                if aarch64_sdk_sha256.replace(pin).is_some() {
                    return Err("duplicate --aarch64-sdk-sha256".into());
                }
            }
            "--aarch64-native-apt-lists" => {
                let path = PathBuf::from(
                    values
                        .next()
                        .ok_or("missing --aarch64-native-apt-lists path")?,
                );
                if aarch64_native_apt_lists.replace(path).is_some() {
                    return Err("duplicate --aarch64-native-apt-lists".into());
                }
            }
            "--source-identity" => {
                source_identity = Some(
                    values
                        .next()
                        .cloned()
                        .ok_or("missing --source-identity value")?,
                );
            }
            other => return Err(format!("unsupported host release argument: {other}")),
        }
    }
    let output = output.ok_or("host release requires --output")?;
    let platform = platform.ok_or("host release requires --platform")?;
    Ok(ParsedRelease {
        output,
        platform,
        source_identity,
        options: host_release::ReleaseOptions {
            json,
            quiet,
            native_display,
            aarch64_sdk,
            aarch64_sdk_sha256,
            aarch64_native_apt_lists,
            retained_linux_executable: None,
        },
    })
}
pub(super) fn run_host_release(options: &[String]) -> Result<(), String> {
    let parsed = parse_options(options)?;
    host_release::validate_options(parsed.platform, parsed.options.native_display)?;
    let source_identity = match parsed.source_identity {
        Some(identity) => identity,
        None => command_identity("git", &["rev-parse", "HEAD"])?,
    };
    host_release::run(
        &parsed.output,
        parsed.platform,
        &source_identity,
        &parsed.options,
    )
    .map_err(|error| error.to_string())
}

fn command_identity(program: &str, arguments: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new(program)
        .args(arguments)
        .output()
        .map_err(|error| format!("cannot execute {program}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cannot derive exact identity from {program}: {}",
            output.status
        ));
    }
    let identity = String::from_utf8(output.stdout)
        .map_err(|error| format!("{program} identity is not UTF-8: {error}"))?
        .trim()
        .to_owned();
    if identity.is_empty() {
        return Err(format!("{program} returned an empty identity"));
    }
    Ok(identity)
}

#[cfg(test)]
#[test]
fn armv6_release_platform_is_accepted_before_required_output_validation() {
    let options = ["--platform".to_owned(), "linux-armv6".to_owned()];
    assert_eq!(
        run_host_release(&options).unwrap_err(),
        "host release requires --output"
    );
}

#[cfg(test)]
#[test]
fn aarch64_release_platform_is_accepted_before_required_output_validation() {
    let options = ["--platform".to_owned(), "linux-aarch64".to_owned()];
    assert_eq!(
        run_host_release(&options).unwrap_err(),
        "host release requires --output"
    );
}

#[cfg(test)]
#[test]
fn native_release_selection_is_parsed_without_building_or_resolving_source() {
    let values = [
        "--platform",
        "linux-x86-64",
        "--native-display",
        "--output",
        "target/fixture",
        "--source-identity",
        "fixture",
    ]
    .map(str::to_owned);
    let parsed = parse_options(&values).unwrap();
    assert_eq!(parsed.platform, host_release::ReleasePlatform::LinuxX86_64);
    assert!(parsed.options.native_display);
    assert_eq!(parsed.source_identity.as_deref(), Some("fixture"));
    let defaults = parse_options(&[
        "--platform".into(),
        "linux".into(),
        "--output".into(),
        "target/fixture".into(),
    ])
    .unwrap();
    assert!(!defaults.options.native_display);
}

#[cfg(test)]
#[test]
fn dispatcher_preserves_native_and_pinned_cross_release_selection() {
    let common = [
        "--platform",
        "linux-aarch64",
        "--native-display",
        "--source-identity",
        "fixture",
        "--output",
        "target/fixture",
        "--locked",
    ]
    .map(str::to_owned);
    let mut native = common.to_vec();
    native.extend(["--aarch64-native-apt-lists", "/private/signed-noble"].map(str::to_owned));
    let parsed = parse_options(&native).unwrap();
    assert_eq!(parsed.platform, host_release::ReleasePlatform::LinuxAarch64);
    assert!(parsed.options.native_display);
    assert_eq!(
        parsed.options.aarch64_native_apt_lists,
        Some(PathBuf::from("/private/signed-noble"))
    );
    assert!(parsed.options.aarch64_sdk.is_none());
    assert!(parsed.options.aarch64_sdk_sha256.is_none());

    let mut cross = common.to_vec();
    cross.extend(
        [
            "--aarch64-sdk",
            "/private/reviewed-sdk",
            "--aarch64-sdk-sha256",
            "sha256:fixture",
        ]
        .map(str::to_owned),
    );
    let parsed = parse_options(&cross).unwrap();
    assert_eq!(
        parsed.options.aarch64_sdk,
        Some(PathBuf::from("/private/reviewed-sdk"))
    );
    assert_eq!(
        parsed.options.aarch64_sdk_sha256.as_deref(),
        Some("sha256:fixture")
    );
    assert!(parsed.options.aarch64_native_apt_lists.is_none());
}

#[cfg(test)]
#[test]
fn legacy_release_defaults_and_non_arm_refusal_use_shared_release_validation() {
    for platform in [
        "browser",
        "windows",
        "linux",
        "linux-x86-64",
        "linux-armv6",
        "macos",
    ] {
        let values = [
            "--platform",
            platform,
            "--output",
            "target/fixture",
            "--source-identity",
            "fixture",
        ]
        .map(str::to_owned);
        let parsed = parse_options(&values).unwrap();
        assert!(parsed.options.aarch64_sdk.is_none());
        assert!(parsed.options.aarch64_sdk_sha256.is_none());
        assert!(parsed.options.aarch64_native_apt_lists.is_none());
        if matches!(platform, "browser" | "windows") {
            for option in [
                "--aarch64-sdk",
                "--aarch64-sdk-sha256",
                "--aarch64-native-apt-lists",
            ] {
                let mut invalid = values.to_vec();
                invalid.extend([option, "fixture"].map(str::to_owned));
                assert_eq!(
                    run_host_release(&invalid).unwrap_err(),
                    "AArch64 SDK or native apt index selection requires --platform linux-aarch64"
                );
            }
        }
    }
}

#[cfg(test)]
#[test]
fn arm_release_custody_flags_require_single_explicit_values() {
    let base = ["--platform", "linux-aarch64", "--output", "target/fixture"].map(str::to_owned);
    for (option, missing) in [
        ("--aarch64-sdk", "missing --aarch64-sdk path"),
        ("--aarch64-sdk-sha256", "missing --aarch64-sdk-sha256 value"),
        (
            "--aarch64-native-apt-lists",
            "missing --aarch64-native-apt-lists path",
        ),
    ] {
        let mut absent = base.to_vec();
        absent.push(option.into());
        assert_eq!(parse_options(&absent).err().unwrap(), missing);
        let mut duplicate = base.to_vec();
        duplicate.extend([option, "first", option, "second"].map(str::to_owned));
        assert_eq!(
            parse_options(&duplicate).err().unwrap(),
            format!("duplicate {option}")
        );
    }
}
