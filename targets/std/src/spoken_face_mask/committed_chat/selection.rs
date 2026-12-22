//! Select history or the reply to one admitted interaction on the current Show.
use super::{
    BodyChatReplySegment, ChatReplyPosition, Face, MaskShow, ReplyCursor, SpokenFaceRefusal,
    SpokenFaceSession,
};

impl SpokenFaceSession {
    /// Begin the next eligible segment, skipping any interrupted turn.
    /// A later segment of the current reply cannot skip an unacknowledged index.
    pub fn begin_next_body_reply(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
    ) -> Result<Option<ChatReplyPosition>, SpokenFaceRefusal> {
        self.begin_eligible_reply(self.committed_body_replies(current_face, current_show)?)
    }

    /// Select a response to an admitted interaction even when this Mask was
    /// attached after earlier replies. There is no history fallback.
    pub fn begin_next_body_reply_for_turn(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
        identity: &str,
    ) -> Result<Option<ChatReplyPosition>, SpokenFaceRefusal> {
        self.check_current(current_face, current_show)?;
        let replies = conduit_chat::committed_chat_replies_for_turn(&self.face, identity)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
        self.begin_eligible_reply(replies)
    }

    fn begin_eligible_reply(
        &mut self,
        replies: Vec<BodyChatReplySegment>,
    ) -> Result<Option<ChatReplyPosition>, SpokenFaceRefusal> {
        let next = replies.into_iter().find(|segment| match self.reply_cursor {
            None => true,
            Some(ReplyCursor::Consumed(previous)) => {
                (*segment.turn(), *segment.index()) > (previous.turn, previous.index)
            }
            Some(ReplyCursor::Interrupted(previous)) => *segment.turn() > previous.turn,
        });
        next.map(|segment| self.begin_published_reply(segment))
            .transpose()
    }
}
