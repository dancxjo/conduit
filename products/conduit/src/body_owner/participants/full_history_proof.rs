//! Genuine Owner history → authenticated loopback → production native C ABI.
//! This proves CPU protocol/ABI composition, not Chromium, WASM or physical Show.
use super::*;
use conduit_face::{OwnerFaceSnapshotRequest, OWNER_FACE_REQUEST_SCHEMA};
use std::{fs, path::PathBuf};
mod abi;
mod assertions;
mod carrier;

pub(crate) struct BrowserHistoryProof {
    runtime: abi::Runtime,
    carrier: carrier::Carrier,
    snapshot: BrowserAdmittedSnapshot,
    window: String,
    output: Option<PathBuf>,
}
impl BrowserHistoryProof {
    pub(crate) fn prepare_if_requested(owner: &mut Owner, root: &Path) -> Option<Self> {
        let output = PathBuf::from(std::env::var_os(
            "CONDUIT_ENVIRONMENT_HISTORY64_BROWSER_PROOF_DIR",
        )?);
        let allowed = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/environment-recording-source")
            .canonicalize()
            .unwrap();
        assert!(output.is_absolute());
        assert!(output
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap()
            .starts_with(&allowed));
        fs::create_dir(&output).expect("proof directory must be fresh");
        Some(Self::prepare(owner, root, Some(output)))
    }

    pub(crate) fn prepare_local(owner: &mut Owner, root: &Path, output: Option<PathBuf>) -> Self {
        if let Some(output) = output.as_ref() {
            fs::create_dir(output).expect("proof directory must be fresh");
        }
        Self::prepare(owner, root, output)
    }

    fn prepare(owner: &mut Owner, root: &Path, output: Option<PathBuf>) -> Self {
        let (runtime, advertisement, key) = abi::Runtime::initialize();
        let mut carrier = carrier::Carrier::open();
        let binding = carrier.socket.binding().clone();
        let authorization = owner
            .browser_authorize_window(
                runtime.host.as_str(),
                Some(key.clone().try_into().unwrap()),
                60_000,
            )
            .unwrap();
        let (advertise, size) = carrier.send_to_owner(&In::Advertise {
            protocol: PROTOCOL,
            advertisement,
            friendly_label: "Native ABI full64 proof".into(),
            verifying_key: key,
            freshness_sequence: 1,
        });
        let challenge_frame = owner
            .browser_begin(&authorization.window_id, &binding, advertise, size)
            .unwrap();
        let received = carrier.send_to_browser(&challenge_frame);
        let Out::Challenge { challenge, .. } = serde_json::from_slice(&received).unwrap() else {
            panic!("owner did not issue the browser challenge");
        };
        let signature = runtime.sign(&challenge);
        let (proof, _) = carrier.send_to_owner(&In::AmbientProof {
            protocol: PROTOCOL,
            admission_id: challenge.admission_id.clone(),
            body_id: challenge.body_id,
            host_id: challenge.host_id,
            boot_id: challenge.boot_id,
            nonce: challenge.nonce.to_vec(),
            signature,
        });
        let snapshot = owner
            .browser_complete(root, &authorization.window_id, proof)
            .unwrap();
        carrier.prepare_profile(&snapshot);
        let admitted = carrier.send_to_browser(&Out::Admitted {
            protocol: PROTOCOL,
            credential: snapshot.credential.clone(),
        });
        assert!(matches!(serde_json::from_slice::<Out>(&admitted).unwrap(),
            Out::Admitted { credential, .. } if credential == snapshot.credential));
        Self {
            runtime,
            carrier,
            snapshot,
            window: authorization.window_id,
            output,
        }
    }

    pub(crate) fn finish(self, owner: &mut Owner, root: &Path) {
        self.verify(owner, root, None, 2);
    }

    pub(crate) fn verify_same_face(
        self,
        owner: &mut Owner,
        root: &Path,
        original: &conduit_face::Face,
    ) {
        self.verify(owner, root, Some(original), 2);
    }

    pub(crate) fn verify_paired_face(
        self,
        owner: &mut Owner,
        root: &Path,
        original: &conduit_face::Face,
    ) {
        self.verify(owner, root, Some(original), 4);
    }

    fn verify(
        mut self,
        owner: &mut Owner,
        root: &Path,
        original: Option<&conduit_face::Face>,
        channels: usize,
    ) {
        let credential = &self.snapshot.credential;
        let request = OwnerFaceSnapshotRequest {
            schema: OWNER_FACE_REQUEST_SCHEMA.into(),
            credential_id: credential.credential_id.as_str().into(),
            body_id: credential.body_id.clone(),
            part_id: credential.part_id.clone(),
            host_id: credential.host_id.clone(),
            boot_id: credential.boot_id.clone(),
            last_seen_revision: None,
            last_seen_identity: None,
        };
        let (incoming, _) = self.carrier.send_to_owner(&In::FaceSnapshotRequest {
            protocol: PROTOCOL,
            request: request.clone(),
        });
        assert!(
            matches!(incoming, In::FaceSnapshotRequest { request: current, .. } if current == request)
        );
        let evidence = self
            .carrier
            .socket
            .line_evidence(&self.snapshot, &self.window)
            .unwrap();
        let binding = self.carrier.socket.binding().clone();
        let route = owner
            .browser_mask_route(&self.window, credential, &binding, Some(&evidence))
            .unwrap();
        assert!(conduit_browser_mask_offer::full_profile::selected(
            &route.planned_mask
        ));
        let face = owner.face_snapshot(&request).unwrap();
        assert_eq!(face.identity, route.face_id);
        assert_eq!(face.revision, route.face_revision);
        assert_eq!(face.basis.body_id.as_ref(), Some(&request.body_id));
        assert!(owner.browser_face_response_bytes(&request, &face).is_some());
        let raw = serde_json::to_vec(&face).unwrap();
        let expected_samples = if let Some(original) = original {
            assert_eq!(&face, original);
            1
        } else {
            assert!(raw.len() > conduit_face::MAX_OWNER_FACE_RESPONSE_BYTES);
            64
        };
        let mut foreign = request.clone();
        foreign.boot_id = "boot/foreign".into();
        assert!(owner.browser_face_response_bytes(&foreign, &face).is_none());
        let frame = self.carrier.send_to_browser(&Out::FaceSnapshotResponse {
            protocol: PROTOCOL,
            response: OwnerFaceSnapshotResponse::Snapshot {
                schema: OWNER_FACE_RESPONSE_SCHEMA.into(),
                interactions_admitted: owner.has_current_home_navigation(&face)
                    || crate::durable_host_control::has_remote_mask_action(&face),
                face: Box::new(face.clone()),
                route: Some(Box::new(route)),
            },
        });
        let (basis, prepared) = self.runtime.prepare(&request.body_id, &frame);
        assert_eq!(prepared["show_state"], "prepared");
        assertions::complete_view(&face, &prepared, expected_samples, channels);
        let (available, show) = self.runtime.acknowledge(&prepared);
        assert_eq!(available["show_state"], "available");
        assertions::complete_view(&face, &available, expected_samples, channels);
        let (canonical, decoded) = self.runtime.canonical();
        assert_eq!(
            canonical, raw,
            "canonical export must preserve every original byte"
        );
        assert_eq!(decoded, face);
        let (ack, _) = self.carrier.send_to_owner(&In::FaceShowAcknowledgement {
            protocol: PROTOCOL,
            request: request.clone(),
            show: Box::new(show.clone()),
        });
        let In::FaceShowAcknowledgement {
            request: ack_request,
            show: ack_show,
            ..
        } = ack
        else {
            panic!("wrong Show return");
        };
        owner
            .acknowledge_browser_mask_show(&self.window, &binding, &ack_request, &ack_show)
            .unwrap();
        if let Some(output) = self.output.as_deref() {
            Self::write(
                output,
                "browser-advertisement.json",
                &serde_json::to_vec(self.snapshot.browser_advertisement.as_deref().unwrap())
                    .unwrap(),
            );
            Self::write(
                output,
                "owner-advertisement.json",
                &serde_json::to_vec(owner.host.advertisement()).unwrap(),
            );
            Self::write(output, "owner-frame.json", &frame);
            Self::write(output, "host-basis.json", &basis);
            Self::write(output, "canonical-face.json", &canonical);
            Self::write(
                output,
                "available-view.json",
                &serde_json::to_vec(&available).unwrap(),
            );
            Self::write(
                output,
                "show-receipt.json",
                &serde_json::to_vec(&show).unwrap(),
            );
            Self::write(
                output,
                "result.json",
                &serde_json::to_vec(&serde_json::json!({
                    "proof_class": "native-cpu-admission-loopback-abi", "body_id": request.body_id,
                    "browser_host": self.runtime.host, "browser_boot": self.runtime.boot,
                    "face_id": face.identity, "face_revision": face.revision.to_string(),
                    "face_bytes": raw.len(), "frame_bytes": frame.len(),
                    "full_readings_per_channel": (channels == 2).then_some(expected_samples),
                    "full_readings_per_producer": (channels == 4).then_some([1, 2]),
                    "channels": channels,
                    "chromium": false, "wasm": false, "physical_show": false,
                }))
                .unwrap(),
            );
        }
        owner.browser_leave(root, &self.window, credential).unwrap();
        assert!(owner
            .acknowledge_browser_mask_show(&self.window, &binding, &request, &show)
            .is_err());
        assert!(owner.browser_face_response_bytes(&request, &face).is_none());
        owner.browser_cancel_window(root, &self.window).unwrap();
        if let Some(output) = self.output {
            eprintln!(
                "authenticated recording history native ABI proof={}",
                output.display()
            );
        }
    }
    fn write(output: &Path, name: &str, bytes: &[u8]) {
        let path = output.join(name);
        assert!(!path.exists());
        fs::write(path, bytes).unwrap();
    }
}
