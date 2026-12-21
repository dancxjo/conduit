//! Commands over one exact acknowledged Face and its bounded reading cursors.
use super::*;
use crate::hosted_microphone::PlaybackEchoTurn;
use conduit_face::FaceInteraction;
use conduit_tongues::CommittedUserMessage;

/// Disposition of an admitted spoken turn at this exact Face.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpokenRecognitionRoute {
    PerceptionOnly,
    Reading(ReaderResult),
    Conversation(CommittedUserMessage),
}

/// Spoken input expressed through the same acknowledged action as other Masks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpokenRecognitionInteraction {
    PerceptionOnly,
    Reading(ReaderResult),
    Chat(SpokenChatAction),
}

/// The exact committed turn and the acknowledged Chat action that exposed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpokenChatAction {
    message: CommittedUserMessage,
    interaction: FaceInteraction,
}

impl SpokenChatAction {
    pub fn message(&self) -> &CommittedUserMessage {
        &self.message
    }

    pub fn interaction(&self) -> &FaceInteraction {
        &self.interaction
    }

    /// The owner supplies its current Face and the selected conversation Fore.
    /// Acceptance is finite staging under that Play's existing queue bounds.
    pub fn submit_to_chat_input(
        &self,
        committed: &crate::CommittedForeValue<'_>,
        show: &MaskShow,
        ingress: &crate::BodyLiveForeQueue,
    ) -> Result<crate::BodyLiveForeAdmission, String> {
        if ingress.port().value_kind.as_str() != conduit_tongues::CHAT_MESSAGE_VALUE_KIND {
            return Err("selected Fore does not take committed Chat messages".into());
        }
        let scope = committed.scope();
        if scope.fore.value_kind.as_str() != conduit_face::FACE_VALUE_KIND
            || !ingress.matches_committed_fragment(scope)
        {
            return Err("Chat Face and input Fore belong to different Plays".into());
        }
        let face: Face = serde_json::from_slice(committed.bytes())
            .map_err(|why| format!("committed Chat Face refused: {why}"))?;
        self.interaction
            .validate_against(&face, show)
            .map_err(|why| format!("current Chat interaction refused: {why:?}"))?;
        let encoded = conduit_tongues::encode_committed_user_message(&self.message)
            .map_err(|why| format!("committed Chat message refused: {why:?}"))?;
        ingress.submit(&encoded)
    }
}

impl SpokenFaceSession {
    /// Route one echo-qualified turn from the selected speech input. The
    /// caller has already established this encounter's addressing authority.
    /// An ordinary clock or name request is read from the current Face.
    pub fn route_recognized_turn(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
        turn: &PlaybackEchoTurn<'_>,
        addresses: Option<&conduit_text::AddressSet>,
        sequence: u64,
    ) -> Result<SpokenRecognitionRoute, SpokenFaceRefusal> {
        let Some(event) = turn.user_event() else {
            return Ok(SpokenRecognitionRoute::PerceptionOnly);
        };
        self.check_current(current_face, current_show)?;
        let event = conduit_tongues::decode_recognition_event(event)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
        let message = conduit_tongues::committed_user_message(&event)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?
            .ok_or(SpokenFaceRefusal::InvalidValue)?;
        let encoded = conduit_tongues::encode_committed_user_message(&message)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
        match self.command_reading_message(
            current_face,
            current_show,
            &message,
            &encoded,
            addresses,
            sequence,
        )? {
            Some(result) => Ok(SpokenRecognitionRoute::Reading(result)),
            None => Ok(SpokenRecognitionRoute::Conversation(message)),
        }
    }

    /// Prepare an action for the owner to admit after acoustic qualification.
    /// Keep the committed recognition identity alongside the ordinary action.
    pub fn route_recognized_interaction(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
        turn: &PlaybackEchoTurn<'_>,
        addresses: Option<&conduit_text::AddressSet>,
        sequence: u64,
    ) -> Result<SpokenRecognitionInteraction, SpokenFaceRefusal> {
        match self.route_recognized_turn(current_face, current_show, turn, addresses, sequence)? {
            SpokenRecognitionRoute::PerceptionOnly => {
                Ok(SpokenRecognitionInteraction::PerceptionOnly)
            }
            SpokenRecognitionRoute::Reading(result) => {
                Ok(SpokenRecognitionInteraction::Reading(result))
            }
            SpokenRecognitionRoute::Conversation(message) => {
                let interaction =
                    self.submit_chat_message(current_face, current_show, &message, sequence)?;
                Ok(SpokenRecognitionInteraction::Chat(SpokenChatAction {
                    message,
                    interaction,
                }))
            }
        }
    }

    /// Resolve an explicit reading from a committed turn delivered by the
    /// admitted speech input. Use the selected addresses to recognize an
    /// optional vocative. Other messages belong to the conversation action.
    pub fn command_committed_reading(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
        encoded_message: &[u8],
        addresses: Option<&conduit_text::AddressSet>,
        sequence: u64,
    ) -> Result<Option<ReaderResult>, SpokenFaceRefusal> {
        let message = conduit_tongues::decode_committed_user_message(encoded_message)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
        self.command_reading_message(
            current_face,
            current_show,
            &message,
            encoded_message,
            addresses,
            sequence,
        )
    }

    fn command_reading_message(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
        message: &CommittedUserMessage,
        encoded_message: &[u8],
        addresses: Option<&conduit_text::AddressSet>,
        sequence: u64,
    ) -> Result<Option<ReaderResult>, SpokenFaceRefusal> {
        let mut command = ReaderCommand::requested_reading(&message.text);
        if let Some(addresses) = addresses.filter(|_| command.is_none()) {
            let addressed = addresses
                .detect(&message.text)
                .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
            if let conduit_text::AddressDetection::Addressed(addressed) = addressed {
                command = ReaderCommand::requested_reading(addressed.utterance());
            }
        }
        let Some(command) = command else {
            return Ok(None);
        };
        let result = self.command(current_face, current_show, command, sequence)?;
        self.correlation.update(b"committed-recognition-message\0");
        self.correlation
            .update((encoded_message.len() as u64).to_le_bytes());
        self.correlation.update(encoded_message);
        Ok(Some(result))
    }

    /// The caller must supply its *current* producer Face and currently
    /// acknowledged Show. A stale session cannot continue to act or speak.
    pub fn command(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
        command: ReaderCommand,
        sequence: u64,
    ) -> Result<ReaderResult, SpokenFaceRefusal> {
        if command != ReaderCommand::Stop {
            self.check_current(current_face, current_show)?;
        }
        if (self.pending.is_some() || self.pending_batch.is_some())
            && command != ReaderCommand::Stop
        {
            return Err(SpokenFaceRefusal::SpeechPressure);
        }
        let mut interrupted = None;
        let mut interaction = None;
        let mut cancel_stream_identity = None;
        match command {
            ReaderCommand::Help => {
                if self.reading.take().is_some() {
                    interrupted = Some(self.finish_turn(SpokenTurnOutcome::Cancelled));
                }
                let mut guide = String::from("Enter one command per line. Type help to repeat this guide. Type summary for the useful overview. Type read remaining for three current items, then more items to continue. Type read current items for the complete primary-item stream. Type read all for the complete view; next, previous, or repeat to move. Type next action to find a control. Type focus followed by an offered action ID when you know it, or focus action followed by its announced name. If a name is shared, include for and the announced target. Type edit followed by the announced argument name and new value, then type activate to apply it. Type stop to interrupt speech, or quit to leave.");
                if self
                    .face
                    .subjects
                    .iter()
                    .any(|subject| subject.role == FaceRole::Gear)
                {
                    guide.push_str(" Type read graph to hear the structure. Type inspect graph followed by a Gear, Port, or Cord name to hear its details. Type inspect exact graph followed by the name to spell out identifiers.");
                }
                self.begin_message(guide);
            }
            ReaderCommand::Summary => {
                let wording = primary_face_clauses(&self.face)?.join(" ");
                if wording.len() > 4_096 {
                    return Err(SpokenFaceRefusal::VoiceBound);
                }
                if self.reading.take().is_some() {
                    interrupted = Some(self.finish_turn(SpokenTurnOutcome::Cancelled));
                }
                self.begin_message(wording);
            }
            ReaderCommand::ReadItemPage | ReaderCommand::MoreItems => {
                let mut cursor = if command == ReaderCommand::ReadItemPage {
                    SpokenItemCursor::new(&self.face)?
                } else {
                    self.item_cursor
                        .clone()
                        .ok_or(SpokenFaceRefusal::InvalidValue)?
                };
                let page = cursor.next_page(&self.face)?;
                if command == ReaderCommand::MoreItems && self.reading.is_some() {
                    return Err(SpokenFaceRefusal::SpeechPressure);
                }
                let mut clauses = page.clauses;
                if clauses.is_empty() {
                    clauses.push("No more current items.".into());
                }
                if page.more {
                    clauses.push("Type more items to continue.".into());
                }
                if self.reading.take().is_some() {
                    interrupted = Some(self.finish_turn(SpokenTurnOutcome::Cancelled));
                }
                self.begin_message(clauses.join(" "));
                self.item_cursor = Some(cursor);
            }
            ReaderCommand::ReadProjection(selection) => {
                self.cursor
                    .read_projection(
                        &self.face,
                        &selection.navigation,
                        &selection.projection,
                        &selection.cursor,
                    )
                    .map_err(reading_refusal)?;
                if self.reading.take().is_some() {
                    interrupted = Some(self.finish_turn_receipt(SpokenTurnOutcome::Cancelled));
                }
                self.begin_cursor_clauses(selection.speech);
            }
            ReaderCommand::ReadAll
            | ReaderCommand::ReadCurrentTime
            | ReaderCommand::ReadBodyName
            | ReaderCommand::ReadRole(_)
            | ReaderCommand::ReadCurrentItems
            | ReaderCommand::Next
            | ReaderCommand::Previous
            | ReaderCommand::Repeat
            | ReaderCommand::NextSubject
            | ReaderCommand::PreviousSubject
            | ReaderCommand::NextAction
            | ReaderCommand::PreviousAction
            | ReaderCommand::NextRole(_)
            | ReaderCommand::PreviousRole(_)
            | ReaderCommand::FocusSubject(_)
            | ReaderCommand::FocusAction(_) => {
                let speech = match command {
                    ReaderCommand::ReadCurrentTime => ProjectionSpeech::CivilMinute,
                    ReaderCommand::ReadBodyName => ProjectionSpeech::BodyName,
                    _ => ProjectionSpeech::Exact,
                };
                let reading_command = match command {
                    ReaderCommand::ReadCurrentTime => FaceReadingCommand::ReadRoleProperty(
                        FaceRole::Semantic(conduit_core::kind_id("time/civil-observation")),
                        conduit_face::FaceDisclosureLevel::Primary,
                        "local-time".into(),
                    ),
                    ReaderCommand::ReadBodyName => FaceReadingCommand::ReadRoleProperty(
                        FaceRole::Body,
                        conduit_face::FaceDisclosureLevel::Primary,
                        "canonical-name".into(),
                    ),
                    ReaderCommand::ReadRole(role) => FaceReadingCommand::ReadRoleWording(
                        role,
                        conduit_face::FaceDisclosureLevel::Primary,
                    ),
                    ReaderCommand::ReadAll => FaceReadingCommand::ReadAll,
                    ReaderCommand::ReadCurrentItems => FaceReadingCommand::ReadRoleAtDisclosure(
                        FaceRole::Item,
                        conduit_face::FaceDisclosureLevel::Primary,
                    ),
                    ReaderCommand::Next => FaceReadingCommand::Next,
                    ReaderCommand::Previous => FaceReadingCommand::Previous,
                    ReaderCommand::Repeat => FaceReadingCommand::Repeat,
                    ReaderCommand::NextSubject => FaceReadingCommand::NextSubject,
                    ReaderCommand::PreviousSubject => FaceReadingCommand::PreviousSubject,
                    ReaderCommand::NextAction => FaceReadingCommand::NextAction,
                    ReaderCommand::PreviousAction => FaceReadingCommand::PreviousAction,
                    ReaderCommand::NextRole(role) => FaceReadingCommand::NextRole(role),
                    ReaderCommand::PreviousRole(role) => FaceReadingCommand::PreviousRole(role),
                    ReaderCommand::FocusSubject(identity) => {
                        FaceReadingCommand::FocusSubject(identity)
                    }
                    ReaderCommand::FocusAction(identity) => {
                        FaceReadingCommand::FocusAction(identity)
                    }
                    _ => unreachable!(),
                };
                let moving_backward = matches!(
                    reading_command,
                    FaceReadingCommand::Previous
                        | FaceReadingCommand::PreviousSubject
                        | FaceReadingCommand::PreviousAction
                        | FaceReadingCommand::PreviousRole(_)
                );
                let reading_role =
                    matches!(&reading_command, FaceReadingCommand::ReadRoleWording(_, _));
                let reading_current_items = matches!(
                    reading_command,
                    FaceReadingCommand::ReadRoleAtDisclosure(
                        FaceRole::Item,
                        conduit_face::FaceDisclosureLevel::Primary
                    )
                );
                let outcome = self
                    .cursor
                    .command(&self.face, reading_command)
                    .map_err(reading_refusal)?;
                // A refused focus must leave the existing turn and its cursor
                // intact. Once navigation succeeds, retire only the old speech
                // turn; stopping the cursor here would discard its new range.
                if self.reading.take().is_some() {
                    interrupted = Some(self.finish_turn_receipt(SpokenTurnOutcome::Cancelled));
                }
                if outcome.at_boundary {
                    self.begin_message(if reading_current_items {
                        "No current items.".into()
                    } else if speech == ProjectionSpeech::CivilMinute {
                        "The current time is unavailable.".into()
                    } else if speech == ProjectionSpeech::BodyName {
                        "My name is unavailable.".into()
                    } else if reading_role {
                        "No matching current subject.".into()
                    } else if moving_backward {
                        "No previous matching item. Focus unchanged.".into()
                    } else {
                        "No next matching item. Focus unchanged.".into()
                    });
                } else {
                    self.begin_cursor_clauses(speech);
                }
            }
            ReaderCommand::Stop => {
                self.reading = None;
                self.cursor
                    .command(&self.face, FaceReadingCommand::Stop)
                    .map_err(reading_refusal)?;
                cancel_stream_identity = self
                    .pending
                    .as_ref()
                    .map(|packet| packet.segment.stream_identity.clone())
                    .or_else(|| {
                        self.pending_batch
                            .as_ref()
                            .map(|batch| batch.stream_identity.clone())
                    });
                self.cancel_requested = cancel_stream_identity.is_some();
                if cancel_stream_identity.is_none() {
                    interrupted = Some(self.finish_turn(SpokenTurnOutcome::Cancelled));
                }
            }
            ReaderCommand::Edit { argument, value } => {
                let (action_id, value_name) = self.validated_edit(&argument, &value)?;
                if self.reading.take().is_some() {
                    interrupted = Some(self.finish_turn(SpokenTurnOutcome::Cancelled));
                }
                self.drafts.retain(|(owner, _), _| owner == &action_id);
                self.drafts.insert((action_id, argument), value);
                self.begin_message(format!("{value_name} is ready. Activate to apply it."));
            }
            ReaderCommand::Activate => {
                let (accepted, action_name) = self.validated_activation(sequence)?;
                interaction = Some(accepted);
                if self.reading.take().is_some() {
                    interrupted = Some(self.finish_turn(SpokenTurnOutcome::Cancelled));
                }
                self.drafts.clear();
                self.begin_message(format!("{action_name} requested. Waiting for the result."));
            }
        }
        Ok(ReaderResult {
            interaction,
            reading: self.reading.is_some(),
            focused_clause: self.cursor.focused_index(),
            cancel_stream_identity,
            interrupted,
        })
    }
}
