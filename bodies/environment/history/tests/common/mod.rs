use conduit_dht11_observation::recording::{PreparedRecordingChunk, RecordingDisposition as D};
use conduit_dht11_observation::{ObservationContract, PreparedObservationQuantityForms};
use conduit_environment_history::*;
mod identity;
pub use identity::{basis, context};
pub fn chunk(events: &[(u64, u64, bool)]) -> String {
    let contract = ObservationContract::prepare().unwrap();
    let mut forms = PreparedObservationQuantityForms::prepare(&contract).unwrap();
    let observation = forms.unpack(&[198, 0, 78, 2]).unwrap().to_vec();
    let mut chunk = PreparedRecordingChunk::prepare(context(), &contract).unwrap();
    for &(seq, time, available) in events {
        chunk
            .append(
                seq,
                time,
                if available { D::Available } else { D::Checksum },
                available.then_some(observation.as_slice()),
            )
            .unwrap();
    }
    chunk.seal().unwrap().into()
}
pub fn prepared(chunks: u16) -> PreparedHistoryFace {
    PreparedHistoryFace::prepare(context(), &ObservationContract::prepare().unwrap(), chunks)
        .unwrap()
}

#[allow(dead_code)] // Shared by the history interpretation proof targets.
pub fn face(fragment: conduit_face::FaceFragment) -> conduit_face::Face {
    let basis = basis();
    conduit_face::Face::new_with_semantics(
        1,
        conduit_face::FaceBasis {
            body_id: None,
            wake_id: None,
            source_document_id: Some("source/history-proof".into()),
            checked_plot_id: Some(basis.checked_plot_id),
            expanded_plot_id: Some("expanded/history-proof".into()),
            plan_id: Some(basis.plan_id),
            active_play_id: Some(basis.active_play_id),
            sign_ids: vec![],
        },
        fragment.subjects,
        fragment.relationships,
        fragment.properties,
        vec![],
        vec![],
        vec![],
    )
    .unwrap()
}
