#[path = "appliance_image.rs"]
mod appliance_image;
#[path = "kernel_image.rs"]
mod kernel_image;
fn main() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(
        out.join("memory.x"),
        format!(
            "EXTERN(BOOT2_FIRMWARE)\n{}",
            conduit_rp2040_flash_layout::LINKER_MEMORY_X
        ),
    )
    .unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg=-Tlink.x");
    println!("cargo:rustc-link-arg=--nmagic");
    println!("cargo:rerun-if-changed=../../deployment/browser/flash-layout.mjs");
    prepare_source(&out);
    if std::env::var_os("CARGO_FEATURE_APPLIANCE_EVALUATION").is_some() {
        appliance_image::prepare(&out);
    } else if std::env::var_os("CARGO_FEATURE_KERNEL_EVALUATION").is_some() {
        kernel_image::prepare(&out);
    }
}

fn prepare_source(out: &std::path::Path) {
    use conduit_core::ConfigurationValue;
    use conduit_plot::{
        check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
        PortableExpressionProgram, ProfileCatalog, StartupCatalog,
    };
    use sha2::{Digest, Sha256};
    let path = "../../../../plots/device-protocols/dht11.conduit";
    println!("cargo:rerun-if-changed={path}");
    let source = std::fs::read(path).unwrap();
    let digest = format!("{:x}", Sha256::digest(&source));
    println!("cargo:rustc-env=CONDUIT_DHT11_SOURCE_SHA256={digest}");
    // Bind lifecycle requests to this diagnostic's source inputs and feature.
    let mut build_hash = Sha256::new();
    build_hash.update(&source);
    for file in [
        "Cargo.toml",
        "Cargo.lock",
        "build.rs",
        "../../deployment/browser/flash-layout.mjs",
        "../../flash-layout/Cargo.toml",
        "../../flash-layout/build.rs",
        "../../flash-layout/build/definition.rs",
        "../../flash-layout/src/lib.rs",
        "src/main.rs",
        "src/display_probe.rs",
        "src/http_ap.rs",
        "../../../../bodies/environment/http/src/lib.rs",
        "../../../../bodies/environment/http/src/mask.rs",
        "../../../../bodies/environment/http/src/publication.rs",
        "../../../../bodies/environment/http/src/exchange.rs",
        "../../../../bodies/environment/http/src/show_mailbox.rs",
        "../../../../semantics/face/src/show_custody.rs",
        "src/http_radio.rs",
        "../../tm1637/src/lib.rs",
        "../../../../mechanisms/io/tm1637/src/lib.rs",
        "src/source.rs",
        "src/probe_heap.rs",
        "src/usb_link.rs",
        "src/kernel_probe.rs",
        "src/kernel_preparation.rs",
        "../../../../semantics/catalog/src/prepared_canonical_selector.rs",
        "src/kernel_execution.rs",
        "src/kernel_back.rs",
        "src/kernel_authority.rs",
        "src/kernel_authority_policy.rs",
        "src/kernel_report.rs",
        "src/kernel_manifest.rs",
        "../../../../bodies/environment/profiles/sampling.conduit",
        "../../../../semantics/time/src/tick_back.rs",
        "../../../../semantics/time/src/tick_trigger.rs",
        "../../../../semantics/environment-face/src/lib.rs",
        "../../../../semantics/environment-face/src/prepared.rs",
        "../../../../semantics/environment-face/src/result.rs",
        "../../../../semantics/face/src/identity.rs",
        "../../../../semantics/face/src/face.rs",
        "../../../../semantics/face/src/semantics.rs",
        "../../../../architecture/core/src/value_constraint/identity.rs",
        "../../../../plots/seven-segment-mask/types.conduit",
        "../../../../plots/seven-segment-mask/src/format.rs",
        "../../../../plots/seven-segment-mask/src/projection.rs",
        "src/kernel_fault.rs",
        "kernel_image.rs",
        "../../../../architecture/core/src/lib.rs",
        "../../../../architecture/core/src/plan_fingerprint.rs",
        "../../../../architecture/core/src/plan_fingerprint/fragment.rs",
        "../../../../architecture/plot/src/expression_program.rs",
        "../../../../architecture/plot/src/expression_program_decode.rs",
        "../../../../architecture/plot/src/expression_definition.rs",
        "../../../../semantics/catalog/src/pure_expression.rs",
        "../../../../plots/device-protocols/dht11-read.conduit",
        "../../../../plots/device-protocols/dht11-observe.conduit",
        "../../../../mechanisms/devices/dht11/Cargo.toml",
        "../../../../mechanisms/devices/dht11/build.rs",
        "../../../../mechanisms/devices/dht11/build_source.rs",
        "../../../../mechanisms/devices/dht11/src/lib.rs",
        "../../../../mechanisms/devices/dht11/src/back.rs",
        "../../../../mechanisms/devices/dht11/src/packed.rs",
        "../../../../mechanisms/devices/dht11/src/source_frame.rs",
        "../../../../bodies/environment/runtime/tests/support/plan.rs",
        "../../pulse-capture/src/lib.rs",
        "../../../../mechanisms/io/pulse-capture/src/lib.rs",
    ] {
        println!("cargo:rerun-if-changed={file}");
        build_hash.update(std::fs::read(file).unwrap());
    }
    if std::env::var_os("CARGO_FEATURE_APPLIANCE_EVALUATION").is_some() {
        for file in [
            "appliance_image.rs",
            "src/appliance_probe.rs",
            "src/appliance_native.rs",
            "../../../../bodies/environment/runtime/Cargo.toml",
            "../../../../bodies/environment/runtime/src/appliance.rs",
            "../../../../bodies/environment/runtime/src/appliance/make_material.rs",
            "../../../../bodies/environment/runtime/src/appliance/software_make.rs",
            "../../../../bodies/environment/runtime/src/appliance/software.rs",
            "../../../../bodies/environment/runtime/src/appliance/preparation.rs",
            "../../../../bodies/environment/runtime/src/appliance/value_storage.rs",
            "../../../../bodies/environment/runtime/src/construction.rs",
            "../../../../bodies/environment/runtime/src/construction_value_extents.rs",
            "../../../../bodies/environment/profiles/appliance.conduit",
            "../../../../architecture/core/src/capability_offer.rs",
            "../../../../architecture/core/src/capability_offer/builder.rs",
            "../../../../semantics/catalog/src/lib.rs",
            "../../../../semantics/catalog/src/portable_operation.rs",
            "../../../../semantics/catalog/src/ready_backs.rs",
            "../../../../semantics/catalog/src/ready_backs/selection.rs",
            "../../../../architecture/core/src/plan_fingerprint/fragment/placement.rs",
            "../../../../bodies/environment/runtime/src/appliance/make_consuming.rs",
            "../../../../bodies/environment/runtime/src/appliance/preparation_layout.rs",
            "../../../../bodies/environment/runtime/src/appliance/software_stream.rs",
        ] {
            println!("cargo:rerun-if-changed={file}");
            build_hash.update(std::fs::read(file).unwrap());
        }
    }
    build_hash.update(std::env::var("CARGO_FEATURE_APPLIANCE_EVALUATION").unwrap_or_default());
    build_hash.update(std::env::var("CARGO_FEATURE_HTTP_AP").unwrap_or_default());
    build_hash.update(std::env::var("CARGO_FEATURE_DISPLAY_WIRE").unwrap_or_default());
    build_hash.update(std::env::var("CARGO_FEATURE_SOURCE_EVALUATION").unwrap_or_default());
    build_hash.update(std::env::var("CARGO_FEATURE_PIO_CAPTURE").unwrap_or_default());
    build_hash.update(std::env::var("CARGO_FEATURE_KERNEL_EVALUATION").unwrap_or_default());
    let mut capture_source = String::new();
    for file in ["pulse-types.conduit", "dht11-capture.conduit"] {
        let path = format!("../../../../plots/device-protocols/{file}");
        println!("cargo:rerun-if-changed={path}");
        let text = std::fs::read_to_string(path).unwrap();
        capture_source.push_str(&text);
        capture_source.push('\n');
        build_hash.update(text.as_bytes());
    }
    println!(
        "cargo:rustc-env=CONDUIT_DHT11_CAPTURE_SOURCE_SHA256={:x}",
        Sha256::digest(capture_source.as_bytes())
    );
    let syntax = parse_syntax_document(&capture_source);
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let checked_capture = check_syntax_document(&syntax, &StartupCatalog::new()).unwrap();
    let expanded_capture = expand_canonical_plot_for_authoring(
        &checked_capture,
        "dht11-capture-request",
        &ProfileCatalog::new(),
    )
    .unwrap()
    .expanded;
    assert_eq!(expanded_capture.gears.len(), 1);
    let ConfigurationValue::Text(encoded) = &expanded_capture.gears[0].configuration[0].value
    else {
        panic!("capture Source");
    };
    std::fs::write(
        out.join("capture.program"),
        PortableExpressionProgram::from_canonical_hex(encoded)
            .unwrap()
            .canonical_bytes()
            .unwrap(),
    )
    .unwrap();
    println!(
        "cargo:rustc-env=CONDUIT_DHT11_BUILD_ID={:x}",
        build_hash.finalize()
    );
    let syntax = parse_syntax_document(std::str::from_utf8(&source).unwrap());
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let checked = check_syntax_document(&syntax, &StartupCatalog::new()).unwrap();
    let expanded =
        expand_canonical_plot_for_authoring(&checked, "dht11-decode", &ProfileCatalog::new())
            .unwrap()
            .expanded;
    assert_eq!(expanded.gears.len(), 1);
    let ConfigurationValue::Text(encoded) = &expanded.gears[0].configuration[0].value else {
        panic!("Source expression");
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    std::fs::write(
        out.join("dht11.program"),
        program.canonical_bytes().unwrap(),
    )
    .unwrap();
    let forms = conduit_plot::rust_binding::generate_rust_bindings_with_forms(
        &[],
        &checked.type_forms,
        &Default::default(),
    )
    .unwrap();
    std::fs::write(out.join("forms.rs"), forms.source).unwrap();
}
