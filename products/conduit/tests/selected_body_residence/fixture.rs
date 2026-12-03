//! Synthetic release/admission metadata around the actual built executable.
//! No accepted release, membership secret, producer or physical acquisition.
use conduit_core::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub const JSON: &str = r#"{"neutral":[1,2],"stored":true}"#;
pub struct Fixture {
    pub root: PathBuf,
    pub state: PathBuf,
    pub source: PathBuf,
    pub host: PathBuf,
    pub reference: BoundedResourceRef,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}
fn digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}
impl Fixture {
    pub fn new(publish: bool) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "conduit-selected-residence-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let bundle = root.join("bundle");
        fs::create_dir(&bundle).unwrap();
        let binary = env!("CARGO_BIN_EXE_conduit");
        let bytes = fs::read(binary).unwrap();
        let filename = "conduit-linux-x86_64";
        fs::copy(binary, bundle.join(filename)).unwrap();
        let sha = digest(&bytes);
        let bundle_sha = digest(
            format!("conduit.release/host-bundle-content@1\0{filename}\0{sha}\n").as_bytes(),
        );
        let manifest = bundle.join("release.json");
        fs::write(&manifest,serde_json::to_vec(&json!({
   "schema":"conduit.release/host-bundle@1","target_id":"std/x86_64/computer","make_package_id":"hosted-native@1",
   "output":"native-bundle","builder_adapter":"cpu-fixture/build@1","deployment_adapter":"cpu-fixture/install@1",
   "source_identity":"cpu-fixture/actual-built-executable","bundle_sha256":bundle_sha,
   "files":[{"path":filename,"bytes":bytes.len(),"sha256":sha,"media_type":"application/vnd.conduit.host+executable"}]})).unwrap()).unwrap();
        let state = root.join("owner");
        let mut command = Command::new(binary);
        command
            .args(["host", "service", "install"])
            .arg(manifest)
            .arg("--state-dir")
            .arg(&state)
            .arg("--no-start");
        success(run(command, b""));
        fs::create_dir(root.join("snapshots")).unwrap();
        fs::create_dir(root.join("body-state")).unwrap();
        let reference = BoundedResourceRef {
            identity: ResourceSemanticIdentity::from_digest([73; 32]),
            content_profile: conduit_web::JSON_TEXT_INFO_ID.into(),
            access_class: conduit_std_offers::JSON_SNAPSHOT_ACCESS_CLASS.into(),
            extent: ResourceExtent {
                bytes: JSON.len() as u64,
                items: Some(1),
            },
            lifetime: ResourceLifetime {
                version: ResourceVersionIdentity::from_digest([19; 32]),
                expires_at: None,
            },
        };
        let source = root.join("workset.conduit");
        let host = root.join("selected.host.conduit");
        fs::write(&source, source_text(publish, &reference)).unwrap();
        fs::write(&host, host_text(&root, publish, &reference)).unwrap();
        Self {
            root,
            state,
            source,
            host,
            reference,
        }
    }
    pub fn configure(&self) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_conduit"));
        c.args(["host", "service", "configure"])
            .arg(&self.host)
            .arg("--residence-source")
            .arg(&self.source)
            .arg("--state-dir")
            .arg(&self.state);
        run(c, b"")
    }
    pub fn owner(&self, commands: &[Value]) -> Output {
        self.owner_source(&self.source, commands)
    }
    pub fn owner_source(&self, source: &Path, commands: &[Value]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_conduit"));
        c.args(["body", "own"])
            .arg(source)
            .arg("--state-dir")
            .arg(&self.state)
            .args(["--name", "neutral-residence"]);
        let mut input = Vec::new();
        for command in commands {
            serde_json::to_writer(&mut input, command).unwrap();
            input.push(b'\n');
        }
        run(c, &input)
    }
    pub fn stored_files(&self) -> Vec<PathBuf> {
        fs::read_dir(self.root.join("snapshots"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect()
    }
}
pub fn success(output: Output) -> Vec<Value> {
    assert!(
        output.status.success(),
        "stderr: {}\nstdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("installed durable host ")
                && *line != "retained checked Host configuration for the next Boot"
                && *line != "retained reviewed readonly residence workset for the next Boot"
        })
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("unexpected CLI output {line:?}: {error}"))
        })
        .collect()
}
pub fn run(mut command: Command, input: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let read = |mut pipe: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).unwrap();
            bytes
        })
    };
    let out = read(Box::new(stdout));
    let err = read(Box::new(stderr));
    let written = child.stdin.take().unwrap().write_all(input);
    let until = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= until {
            child.kill().unwrap();
            let status = child.wait().unwrap();
            panic!(
                "owned CLI fixture exceeded120s: {status}; stderr {}",
                String::from_utf8_lossy(&err.join().unwrap())
            );
        }
        thread::sleep(Duration::from_millis(20));
    };
    let output = Output {
        status,
        stdout: out.join().unwrap(),
        stderr: err.join().unwrap(),
    };
    assert!(
        written.is_ok() || !output.status.success(),
        "CLI input failed: {written:?}"
    );
    output
}
fn hex(reference: &BoundedResourceRef) -> String {
    reference
        .encode()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub fn source_text(publish: bool, reference: &BoundedResourceRef) -> String {
    if !publish {
        return "plot neutral-residence (\n current: $ResourceRef? >>\n) {\n seed: keep ResourceRef? <= 1KiB for life\n seed >> current\n}\n".into();
    }
    format!("plot present-reference (\n >> reference: ResourceRef\n selected: ResourceRef? >>\n) {{\n reference >> (some(.)) >> selected\n}}\nplot neutral-residence (\n >> payload: JsonText\n current: $ResourceRef? >>\n) {{\n publication: resource/publish-json-snapshot(\"{}\")\n present: present-reference\n seed: keep ResourceRef? <= 1KiB for life\n payload >> publication.source\n publication.value >> present.reference\n present.selected >> seed\n seed >> current\n}}\n",hex(reference))
}
pub fn host_text(root: &Path, publish: bool, reference: &BoundedResourceRef) -> String {
    let json_bytes = u64::from(conduit_std_offers::JSON_SNAPSHOT_PREPARATION_BYTES);
    let state_bytes = 64 * 1024 * 1024 - if publish { json_bytes } else { 0 };
    let json_base = if publish {
        format!("base = {{kind: \"{}\", implementation: \"{}\", initialization: {{preparation-pool: \"local/json-preparation\", directory: {}, reference: \"{}\", operation: \"publish\", admission: \"operator-admitted\"}}}}\nneed = {{id: \"local/json\", class: \"{}\", slots: 1, bytes: 4096}}\nneed = {{id: \"local/json-preparation\", class: \"conduit.resource/runtime-memory@1\", slots: {json_bytes}, bytes: {json_bytes}}}",conduit_std_offers::JSON_SNAPSHOT_BASE,conduit_std_offers::JSON_SNAPSHOT_DIRECTORY_DRIVER,serde_json::to_string(&root.join("snapshots")).unwrap(),hex(reference),conduit_std_offers::JSON_SNAPSHOT_ACCESS_CLASS)
    } else {
        String::new()
    };
    format!(
        r#"host neutral-residence {{
 schema = 1
 target = {{architecture: "x86_64", machine: "computer", os: "linux"}}
 base = {{kind: "timer/monotonic", implementation: "hosted/monotonic-clock@1"}}
 base = {{kind: "{}", implementation: "{}", initialization: {{preparation-pool: "local/state-preparation", directory: {}}}}}
 {json_base}
 need = {{id: "local/state", class: "{}", slots: 1, bytes: 1024}}
 need = {{id: "local/state-preparation", class: "conduit.resource/runtime-memory@1", slots: {state_bytes}, bytes: {state_bytes}}}
 need = {{id: "local/timer", class: "conduit.resource/timer-slot@1", slots: 8, bytes: 512}}
 limits = {{static_memory_bytes: 16777216, heap_arena_bytes: 134217728, queue_items: 4096, buffered_bytes: 16777216, active_instances: 512, operation_slots: 256, timer_slots: 128, line_sessions: 64, evidence_items: 4096}}
}}"#,
        conduit_std_offers::BODY_STATE_DIRECTORY_BASE,
        conduit_std_offers::BODY_STATE_DIRECTORY_DRIVER,
        serde_json::to_string(&root.join("body-state")).unwrap(),
        conduit_std_offers::STATE_VALUE_DURABLE_RESOURCE_CLASS
    )
}
