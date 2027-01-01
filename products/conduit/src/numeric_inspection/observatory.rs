//! Read-only, post-retirement projection. Only preparation accepts external
//! records. The immutable borrow fixes the entire revision for the lifetime
//! of the view, even when two runs have the same authored source.
use super::{ObservationKind, ObservatorySnapshot, PresentedSpectrum};
use conduit_face::{
    render_linear_face, Face, FaceBasis, FaceContributionBasis, FaceDisclosure,
    FaceDisclosureLevel, FaceFragment, FaceProperty, FacePropertyValue as Value, FaceRelationship,
    FaceRelationshipKind, FaceRole, FaceSubject, FaceText, LinearFace,
};
use conduit_observatory::lane_evidence::{render_lane_evidence, LaneEvidence};
use sha2::{Digest, Sha256};

/// One historical closed-numeric command. Carries no actions, live worker
/// availability or Mask receipt. A new report always requires new validation.
pub struct SpectrumFace<'report> {
    snapshot: &'report ObservatorySnapshot,
    fragment: FaceFragment,
    face: Face,
    linear: LinearFace,
}

impl<'report> SpectrumFace<'report> {
    pub fn prepare(snapshot: &'report ObservatorySnapshot) -> Result<Option<Self>, String> {
        let rows = super::completed(snapshot)?;
        let Some(first) = rows.first() else {
            return Ok(None);
        };
        super::retired::check(snapshot, &rows)?;
        let plan = first.plan;
        let basis = FaceBasis {
            body_id: None,
            wake_id: None,
            source_document_id: Some(plan.source_document_id.clone()),
            checked_plot_id: Some(plan.checked_plot_id.clone()),
            expanded_plot_id: Some(plan.expanded_plot_id.clone()),
            plan_id: Some(plan.plan_id.clone()),
            active_play_id: Some(first.play.active_play_id.clone()),
            sign_ids: snapshot
                .observations
                .iter()
                .map(|s| s.sign_id.clone())
                .collect(),
        };
        let fragment = project(
            first,
            &rows,
            snapshot.hosts[0].advertisement.offer_generation.0,
        )?;
        fragment
            .validate_bounds()
            .map_err(|e| format!("spectrum contribution {e:?}"))?;
        let face = Face::new_with_semantics(
            1,
            basis,
            fragment.subjects.clone(),
            fragment.relationships.clone(),
            fragment.properties.clone(),
            fragment.text.clone(),
            vec![],
            fragment.disclosures.clone(),
        )
        .map_err(|e| format!("spectrum Face {e:?}"))?;
        let linear =
            render_linear_face(&face).map_err(|e| format!("linear spectrum Face {e:?}"))?;
        Ok(Some(Self {
            snapshot,
            fragment,
            face,
            linear,
        }))
    }

    pub fn snapshot(&self) -> &'report ObservatorySnapshot {
        self.snapshot
    }
    pub fn contribution(&self) -> &FaceFragment {
        &self.fragment
    }
    pub fn face(&self) -> &Face {
        &self.face
    }
    pub fn linear(&self) -> &LinearFace {
        &self.linear
    }
}

fn property(f: &mut FaceFragment, subject: &str, name: &str, value: Value) {
    f.properties.push(FaceProperty {
        subject: subject.into(),
        name: name.into(),
        value,
    });
}

fn primary(f: &mut FaceFragment, subject: &str, text: String) {
    f.disclosures.push(FaceDisclosure {
        subject: subject.into(),
        level: FaceDisclosureLevel::Primary,
    });
    f.text.push(FaceText {
        subject: subject.into(),
        text,
    });
}

fn child(f: &mut FaceFragment, root: &str, id: &str, role: FaceRole, name: String) {
    f.subjects.push(FaceSubject {
        identity: id.into(),
        role,
        name,
    });
    f.relationships.push(FaceRelationship {
        source: root.into(),
        target: id.into(),
        kind: FaceRelationshipKind::Contains,
    });
}

fn project(
    first: &PresentedSpectrum<'_>,
    rows: &[PresentedSpectrum<'_>],
    retired: u64,
) -> Result<FaceFragment, String> {
    let plan = first.plan;
    let part = &plan.fragments[0];
    let root = &format!("observatory/spectra/{}", first.play.active_play_id.as_str());
    let mut f = FaceFragment {
        basis: FaceContributionBasis {
            checked_plot_id: plan.checked_plot_id.clone(),
            plan_id: plan.plan_id.clone(),
            active_play_id: first.play.active_play_id.clone(),
            required_interaction_context: None,
        },
        subjects: vec![FaceSubject {
            identity: root.clone(),
            role: FaceRole::Document,
            name: "Spectra from a completed Play".into(),
        }],
        relationships: vec![],
        composition: vec![],
        properties: vec![],
        text: vec![],
        actions: vec![],
        disclosures: vec![],
        temporal_references: vec![],
        temporal_facts: vec![],
    };
    for (key, value) in [
        ("host", part.host_id.as_str()),
        ("boot", part.boot_id.as_str()),
        ("terminal-sign", first.terminal.sign_id.as_str()),
    ] {
        property(&mut f, root, key, Value::Identity(value.into()));
    }
    property(
        &mut f,
        root,
        "planned-generation",
        Value::Count(part.offer_generation.0),
    );
    property(&mut f, root, "retired-generation", Value::Count(retired));
    let steps = first.play.linux_steps.as_deref();
    let evidence = match steps {
        Some(pair) => {
            if rows.len() != 2
                || pair.samples.iter().any(|s| {
                    !rows.iter().any(|r| {
                        r.producer.placement_id == s.placement
                            && r.producer_region.region_id == s.region
                    })
                })
            {
                return Err("worker evidence does not match both presented producers".into());
            }
            pair.render(plan, first.play)
        }
        None => render_lane_evidence(plan, LaneEvidence::Missing),
    }
    .map_err(|e| format!("lane evidence {e:?}"))?;
    for (index, line) in evidence.lines().enumerate() {
        property(
            &mut f,
            root,
            &format!("lane-evidence-{index}"),
            Value::Text(line.into()),
        );
    }
    property(
        &mut f,
        root,
        "candidate-costs",
        Value::Text("unknown".into()),
    );
    let mut bytes = 0u64;
    let mut lanes = 0u64;
    for (i, r) in part.execution_regions.iter().enumerate() {
        let storage = r
            .scheduling
            .worker_storage()
            .ok_or("missing planned worker storage")?;
        let id = r.region_id.as_str();
        child(
            &mut f,
            root,
            id,
            FaceRole::Region,
            format!("Logical region {}", i + 1),
        );
        for (key, value) in [
            ("lane-pool", r.lane_resource.pool_id.as_str()),
            ("worker-memory-pool", storage.binding.pool_id.as_str()),
            ("execution-profile", r.execution_profile_id.as_str()),
        ] {
            property(&mut f, id, key, Value::Identity(value.into()));
        }
        for (key, n) in [
            ("lane-units", r.lane_resource.units),
            ("worker-bytes", storage.binding.units),
            ("stack-bytes", storage.stack_bytes),
            ("scratch-bytes", storage.scratch_bytes),
            ("cord-byte-capacity", r.requirements.cord_byte_capacity),
            ("mandatory-sign-bytes", r.requirements.mandatory_sign_bytes),
        ] {
            property(&mut f, id, key, Value::Count(n.into()));
        }
        bytes += u64::from(storage.binding.units);
        lanes += u64::from(r.lane_resource.units);
    }
    primary(
        &mut f,
        root,
        format!(
            "Host {}   Boot {}",
            part.host_id.as_str(),
            part.boot_id.as_str()
        ),
    );
    for text in [
        format!("DFT Back {}", first.producer.implementation_id.as_str()),
        format!(
            "Planned logical regions {}   Lane units {lanes}   Worker bytes {bytes}",
            part.execution_regions.len()
        ),
        "Candidate costs are unknown.".into(),
    ] {
        f.text.push(FaceText {
            subject: root.clone(),
            text,
        });
    }
    if let Some(pair) = steps {
        let summary = evidence.lines().last().ok_or("missing overlap status")?;
        f.text.push(FaceText {
            subject: root.clone(),
            text: format!("Linux transform Steps   {summary}"),
        });
        for row in rows {
            let sample = pair
                .samples
                .iter()
                .find(|s| s.placement == row.producer.placement_id)
                .ok_or("unmeasured transform")?;
            let time = sample.time;
            let queue = time.start_ns - sample.queued_ns;
            let wait = time.committed_ns.ok_or("missing Back completion")? - time.end_ns;
            let id = &format!("observatory/spectrum/{}", row.face.sign_id.as_str());
            for (key, value) in [
                ("worker-tid", time.tid as u64),
                ("worker-cpu-ns", time.cpu_ns),
                ("queue-wait-ns", queue),
                ("commit-wait-ns", wait),
                ("step-start-ns", time.start_ns),
                ("step-end-ns", time.end_ns),
                ("consumed-sequence", sample.consumed.into()),
                ("completed-sequence", sample.completed.into()),
            ] {
                property(&mut f, id, key, Value::Count(value));
            }
            f.text.push(FaceText {
                subject: root.clone(),
                text: format!(
                    "{}  tid={} cpu_ns={} queue_ns={queue} commit_wait_ns={wait}",
                    row.label, time.tid, time.cpu_ns
                ),
            });
        }
    } else {
        f.text.push(FaceText {
            subject: root.clone(),
            text: "Queue waits and worker identities are unknown.".into(),
        });
        f.text.push(FaceText {
            subject: root.clone(),
            text: "Worker CPU times and physical overlap were not recorded.".into(),
        });
    }
    f.text.push(FaceText {
        subject: root.clone(),
        text: "Retained spectra in presentation order (real, imaginary)".into(),
    });
    for (i, row) in rows.iter().enumerate() {
        spectrum(&mut f, root, i, row)?;
    }
    Ok(f)
}

fn spectrum(
    f: &mut FaceFragment,
    root: &str,
    ordinal: usize,
    row: &PresentedSpectrum<'_>,
) -> Result<(), String> {
    let id = &format!("observatory/spectrum/{}", row.face.sign_id.as_str());
    child(f, root, id, FaceRole::Info, row.label.into());
    f.relationships.push(FaceRelationship {
        source: id.clone(),
        target: row.producer_region.region_id.as_str().into(),
        kind: FaceRelationshipKind::Observes,
    });
    let face = row
        .face
        .face_id
        .as_ref()
        .ok_or("missing presentation identity")?;
    let ObservationKind::ValuePresented { value, .. } = &row.face.kind else {
        return Err("missing presented spectrum".into());
    };
    for (key, value) in [
        ("gear", row.producer.gear_id.as_str()),
        ("placement", row.producer.placement_id.as_str()),
        ("back", row.producer.implementation_id.as_str()),
        ("artifact", row.producer.artifact_id.as_str()),
        ("presentation-cord", row.face_input.connection_id.as_str()),
        ("result-cord", row.result_input.connection_id.as_str()),
        ("presentation", face.as_str()),
        ("presentation-sign", row.face.sign_id.as_str()),
        ("result-sign", row.result.sign_id.as_str()),
        ("value-kind", value.value_kind.as_str()),
    ] {
        property(f, id, key, Value::Identity(value.into()));
    }
    property(f, id, "presentation-index", Value::Count(ordinal as u64));
    // The full vector exceeds MAX_FACE_VALUE_BYTES. Keep it in the exact
    // result receipt and bind even the bins outside the preview here.
    property(
        f,
        id,
        "encoded-sha256",
        Value::Text(format!("{:x}", Sha256::digest(&value.encoded))),
    );
    let b = &row.bins;
    primary(
        f,
        id,
        format!(
            "{}  bins 0, 1, 2  ({}, {})  ({}, {})  ({}, {})",
            row.label,
            component(b[0]),
            component(b[1]),
            component(b[2]),
            component(b[3]),
            component(b[4]),
            component(b[5])
        ),
    );
    Ok(())
}

// Keep the round-tripping digits even for tiny residuals, without forcing
// the terminal Mask to split a long sequence of zeros across rows.
fn component(value: f32) -> String {
    let decimal = value.to_string();
    let exponential = format!("{value:e}");
    if decimal.len() > exponential.len() {
        exponential
    } else {
        decimal
    }
}
