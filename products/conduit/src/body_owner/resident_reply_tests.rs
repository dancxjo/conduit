//! Follow the acknowledged composite Face as each resident reply arrives.
//! Text consumption is independent of acoustic delivery.
use super::{host, Owner, Viewer};
use host::body_execution::FaceContributionRefusal;
use host::spoken_face_mask::{SpokenFaceSession, SpokenReplyProgress};

pub(super) struct Readout {
    identity: String,
    admitted: std::time::Instant,
    seen: Option<conduit_kernel::RequestId>,
    reader: Option<SpokenFaceSession>,
    segments: Vec<String>,
}

impl Readout {
    pub(super) fn new(identity: String) -> Self {
        Self {
            identity,
            admitted: std::time::Instant::now(),
            seen: None,
            reader: None,
            segments: Vec::new(),
        }
    }

    pub(super) fn progress(
        &mut self,
        owner: &Owner,
        output: Option<&super::room::Output>,
        viewer: &mut Viewer,
    ) -> Option<String> {
        let chat = owner.current_chat_contribution().unwrap()?;
        if self.seen == Some(chat.request()) {
            return None;
        }
        let play = owner.session.realization().unwrap().play.as_ref().unwrap();
        let fragment = match chat.current_fragment_for(play) {
            Ok(fragment) => fragment,
            Err(FaceContributionRefusal::Superseded) => return None,
            Err(error) => panic!("current Chat contribution refused: {error:?}"),
        };
        let face = owner.local_face_snapshot().unwrap();
        let mask = viewer.present(&face);
        let show = mask.show().unwrap();
        if let Some(reader) = &mut self.reader {
            reader.refresh_silently(face.clone(), show.clone()).unwrap();
        }
        let reader = self
            .reader
            .get_or_insert_with(|| SpokenFaceSession::new(face.clone(), show.clone()).unwrap());
        loop {
            let position = match reader
                .poll_body_reply_for_turn(&face, show, &self.identity)
                .unwrap()
            {
                SpokenReplyProgress::Waiting => {
                    self.seen = Some(chat.request());
                    return None;
                }
                SpokenReplyProgress::SourceClosed => break,
                SpokenReplyProgress::Interrupted(position) => {
                    panic!("interrupted text observation: {position:?}")
                }
                SpokenReplyProgress::Segment(position) => position,
            };
            assert_eq!(usize::from(position.index), self.segments.len());
            let readout = reader.take_text_readout().unwrap().unwrap();
            assert_eq!(readout.show_id, show.show_id.as_str());
            assert_eq!(readout.face_revision, face.revision);
            let [clause] = readout.clauses.as_slice() else {
                panic!("one committed row expected")
            };
            if let Some(lab) = output {
                lab.send(lab.turn, position.index, clause);
                if position.index == 0 {
                    eprintln!(
                        "Chat admission to first Face readout {:?}",
                        self.admitted.elapsed()
                    );
                }
            }
            self.segments.push(clause.clone());
        }
        self.seen = Some(chat.request());
        let cites_turn = |p: &conduit_face::FaceProperty| matches!(&p.value, conduit_face::FacePropertyValue::Identity(id) if id == &self.identity);
        let visible: Vec<_> = fragment
            .text
            .iter()
            .filter(|text| {
                fragment.properties.iter().any(|p| {
                    p.name == conduit_chat::CHAT_REPLY_TO_TURN_PROPERTY
                        && p.subject == text.subject
                        && cites_turn(p)
                })
            })
            .map(|t| t.text.as_str())
            .collect();
        assert_eq!(self.segments, visible);
        Some(self.segments.join(" "))
    }
}
