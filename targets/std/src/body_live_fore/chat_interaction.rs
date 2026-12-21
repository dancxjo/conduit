//! Admit one current Chat action from any acknowledged Mask of the committed Face.
use super::{BodyLiveForeAdmission, BodyLiveForeQueue};
use conduit_chat::{CHAT_MESSAGE_INPUT, CHAT_MESSAGE_TARGET, CHAT_SEND_ACTION};
use conduit_face::{Face, FaceInteraction, MaskShow, FACE_VALUE_KIND, UTF8_TEXT_VALUE_KIND};
use conduit_tongues::{
    encode_committed_user_message, CommittedUserMessage, CHAT_MESSAGE_VALUE_KIND,
};

impl BodyLiveForeQueue {
    /// Stage a typed Chat action in the same Play that published its Face.
    /// Preserve the interaction identity as the source of the committed turn.
    pub fn submit_chat_action(
        &self,
        committed: &crate::CommittedForeValue<'_>,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<BodyLiveForeAdmission, String> {
        let text = self.checked_chat_text(committed, show, interaction)?;
        self.submit_chat_message(&CommittedUserMessage {
            turn_identity: format!("face-interaction/{}/turn", interaction.identity.as_str()),
            role: "user".into(),
            source: conduit_tongues::FACE_ACTION_CHAT_SOURCE.into(),
            text: std::str::from_utf8(text)
                .map_err(|_| "Chat action text is not UTF-8")?
                .into(),
        })
    }

    pub(crate) fn submit_recognized_chat_action(
        &self,
        committed: &crate::CommittedForeValue<'_>,
        show: &MaskShow,
        interaction: &FaceInteraction,
        message: &CommittedUserMessage,
    ) -> Result<BodyLiveForeAdmission, String> {
        if self.checked_chat_text(committed, show, interaction)?
            != conduit_tongues::project_committed_turn_text(message)
                .map_err(|why| format!("recognized Chat message refused: {why:?}"))?
                .as_bytes()
        {
            return Err("recognized Chat message differs from the selected action".into());
        }
        self.submit_chat_message(message)
    }

    fn checked_chat_text<'a>(
        &self,
        committed: &crate::CommittedForeValue<'_>,
        show: &MaskShow,
        interaction: &'a FaceInteraction,
    ) -> Result<&'a [u8], String> {
        if self.port().value_kind.as_str() != CHAT_MESSAGE_VALUE_KIND {
            return Err("selected Fore does not take committed Chat messages".into());
        }
        let scope = committed.scope();
        if scope.fore.value_kind.as_str() != FACE_VALUE_KIND
            || !self.matches_committed_fragment(scope)
        {
            return Err("Chat Face and input Fore belong to different Plays".into());
        }
        let face: Face = serde_json::from_slice(committed.bytes())
            .map_err(|why| format!("committed Chat Face refused: {why}"))?;
        interaction
            .validate_against(&face, show)
            .map_err(|why| format!("current Chat interaction refused: {why:?}"))?;
        let [argument] = interaction.arguments.as_slice() else {
            return Err("Chat action needs one text argument".into());
        };
        if interaction.action_id != CHAT_SEND_ACTION
            || interaction.target != CHAT_MESSAGE_TARGET
            || argument.name != CHAT_MESSAGE_INPUT
            || argument.value_kind != UTF8_TEXT_VALUE_KIND
        {
            return Err("interaction does not select the ordinary Chat submission".into());
        }
        Ok(&argument.value)
    }

    fn submit_chat_message(
        &self,
        message: &CommittedUserMessage,
    ) -> Result<BodyLiveForeAdmission, String> {
        let encoded = encode_committed_user_message(message)
            .map_err(|why| format!("committed Chat message refused: {why:?}"))?;
        self.submit(&encoded)
    }
}
