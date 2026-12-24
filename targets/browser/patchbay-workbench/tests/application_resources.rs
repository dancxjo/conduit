//! Exhaustive non-browser proof across admission, staging and real HTTP delivery.
use conduit_browser_patchbay_workbench::{demonstration_snapshot, PatchbayHtmlServer};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;

fn get(address: SocketAddr, path: &str) -> (String, Vec<u8>) {
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    write!(stream, "GET /{path} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    let split = bytes
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .unwrap();
    (
        String::from_utf8(bytes[..split].to_vec()).unwrap(),
        bytes[split + 4..].to_vec(),
    )
}

#[test]
fn every_admitted_resource_has_exact_staged_and_http_bytes_and_media_type() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let temp = std::env::temp_dir().join(format!("patchbay-registry-{}", std::process::id()));
    std::fs::create_dir(&temp).unwrap();
    let runtime = b"\0asm\x01\0\0\0";
    std::fs::write(temp.join("runtime.wasm"), runtime).unwrap();
    let destination = temp.join("product");
    let status = std::process::Command::new("sh")
        .arg(root.join("targets/browser/tools/stage-patchbay-workbench.sh"))
        .arg(temp.join("runtime.wasm"))
        .arg(env!("CARGO_BIN_EXE_patchbay-static-assets"))
        .arg(&destination)
        .current_dir(&root)
        .status()
        .unwrap();
    assert!(status.success());
    let template: Value = serde_json::from_slice(include_bytes!(
        "../assets/patchbay.application.template.json"
    ))
    .unwrap();
    let resources = template["resources"].as_array().unwrap();
    let server = PatchbayHtmlServer::bind_ephemeral(&demonstration_snapshot().unwrap()).unwrap();
    let address = server.local_addr().unwrap();
    let count = resources.len() + 2;
    let worker = std::thread::spawn(move || server.serve_count(count));
    let (headers, manifest) = get(address, "patchbay.application.json");
    assert!(headers.starts_with("HTTP/1.1 200 OK"));
    assert_eq!(
        manifest,
        std::fs::read(destination.join("patchbay.application.json")).unwrap()
    );
    for entry in resources {
        let path = entry["path"].as_str().unwrap();
        let (headers, bytes) = get(address, path);
        assert!(headers.starts_with("HTTP/1.1 200 OK"), "{path}: {headers}");
        let media = match entry["kind"].as_str().unwrap() {
            "module" | "classic-script" => "text/javascript; charset=utf-8",
            "style" => "text/css; charset=utf-8",
            "wasm" => "application/wasm",
            other => panic!("unknown kind: {other}"),
        };
        assert!(
            headers.contains(&format!("Content-Type: {media}\r\n")),
            "{path}: {headers}"
        );
        assert_eq!(
            bytes,
            std::fs::read(destination.join(path)).unwrap(),
            "{path}"
        );
        let expected = match entry["source"].as_str().unwrap() {
            "generated:theme" => conduit_browser_patchbay_workbench::application_look_css(),
            "supplied:runtime" => runtime.to_vec(),
            source => std::fs::read(root.join(source)).unwrap(),
        };
        assert_eq!(bytes, expected, "{path}");
        assert!(
            !bytes.is_empty() && bytes.len() <= entry["maximum_bytes"].as_u64().unwrap() as usize
        );
    }
    assert!(get(address, "assets/unadmitted.mjs")
        .0
        .starts_with("HTTP/1.1 404"));
    worker.join().unwrap().unwrap();
    std::fs::remove_dir_all(temp).unwrap();
}

#[test]
fn invalid_dynamic_bytes_refuse_before_staging_resources() {
    let destination =
        std::env::temp_dir().join(format!("patchbay-registry-invalid-{}", std::process::id()));
    let template: Value = serde_json::from_slice(include_bytes!(
        "../assets/patchbay.application.template.json"
    ))
    .unwrap();
    let maximum_runtime_bytes = template["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|resource| resource["source"] == "supplied:runtime")
        .and_then(|resource| resource["maximum_bytes"].as_u64())
        .unwrap() as usize;
    for runtime in [Vec::new(), vec![0; maximum_runtime_bytes + 1]] {
        assert!(
            conduit_browser_patchbay_workbench::application_resources::stage(
                &destination,
                &runtime
            )
            .is_err()
        );
        assert!(!destination.exists());
    }
}

#[test]
fn shared_resource_storage_accepts_exact_bound_and_refuses_one_more_byte() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let template_bytes = include_bytes!("../assets/patchbay.application.template.json");
    let template: Value = serde_json::from_slice(template_bytes).unwrap();
    let workspace: Value = serde_json::from_slice(include_bytes!(
        "../../workspace/workspace.application.template.json"
    ))
    .unwrap();
    let resources = template["resources"].as_array().unwrap();
    let declaration = resources
        .iter()
        .find(|entry| entry["role"] == "browser-resource-storage")
        .unwrap();
    let shared = workspace["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["role"] == "browser-resource-storage")
        .unwrap();
    let maximum = declaration["maximum_bytes"].as_u64().unwrap() as usize;
    assert_eq!(maximum, 10_240);
    assert_eq!(declaration["maximum_bytes"], shared["maximum_bytes"]);
    assert_eq!(declaration["dependencies"], shared["dependencies"]);
    assert_eq!(declaration["kind"], shared["kind"]);
    let storage_path = declaration["path"].as_str().unwrap();
    let mut sources = std::collections::BTreeMap::new();
    for entry in resources {
        let path = entry["path"].as_str().unwrap();
        let bytes = match entry["source"].as_str().unwrap() {
            "generated:theme" => conduit_browser_patchbay_workbench::application_look_css(),
            "supplied:runtime" => b"\0asm\x01\0\0\0".to_vec(),
            source => std::fs::read(root.join(source)).unwrap(),
        };
        sources.insert(path, bytes);
    }
    let seal = |sources: &std::collections::BTreeMap<&str, Vec<u8>>| {
        conduit_browser_host::application_package::build_manifest(template_bytes, |path| {
            sources.get(path).map(Vec::as_slice)
        })
    };
    assert!(seal(&sources).is_ok());
    let mut at_limit = sources[storage_path].clone();
    assert!(at_limit.len() < maximum);
    at_limit.resize(maximum, b' ');
    sources.insert(storage_path, at_limit);
    assert!(seal(&sources).is_ok());
    sources.get_mut(storage_path).unwrap().push(b' ');
    assert_eq!(
        seal(&sources).unwrap_err(),
        "browser application resource browser-resource-storage exceeds its admitted bound"
    );
}
