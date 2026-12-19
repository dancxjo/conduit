//! Project the canonical Body context wire without materializing owned identities.
use super::{BodyChatRefusal as Refusal, BODY_CONVERSATIONAL_SUMMARY_SCHEMA};
use conduit_body::{
    MAXIMUM_BODY_DISPLAY_NAME_BYTES, MAXIMUM_CONVERSATION_HOSTS, MAXIMUM_CONVERSATION_LINES,
    MAXIMUM_CONVERSATION_PLOTS, MAXIMUM_CONVERSATION_SIGNS,
};
use serde::Serialize;

pub(super) struct ContextProjection {
    name: [u8; MAXIMUM_BODY_DISPLAY_NAME_BYTES],
    name_len: usize,
    hosts: u16,
    present: u16,
    plots: u16,
    execution: &'static str,
    lines: [u16; 3],
}

#[derive(Serialize)]
pub(super) struct Summary<'a> {
    schema: &'static str,
    display_name: &'a str,
    lifecycle: &'static str,
    present_hosts: u16,
    offline_hosts: u16,
    active_plots: u16,
    execution: &'static str,
    ready_lines: u16,
    unavailable_lines: u16,
    unknown_lines: u16,
}

impl ContextProjection {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, Refusal> {
        if bytes.len() > super::MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
            return Err(Refusal::ContextBoundExceeded);
        }
        core::str::from_utf8(bytes).map_err(|_| Refusal::MalformedContext)?;
        let mut input = Wire(bytes);
        input.expect(b"{\"schema\":")?;
        if input.string()?.0 != b"conduit.body/conversation-context-value@2" {
            return Err(Refusal::WrongContextSchema);
        }
        input.expect(b",\"display_name\":")?;
        let (raw_name, name_len) = input.string()?;
        if name_len == 0 || name_len > MAXIMUM_BODY_DISPLAY_NAME_BYTES {
            return Err(Refusal::MalformedContext);
        }
        let mut name = [0; MAXIMUM_BODY_DISPLAY_NAME_BYTES];
        let mut raw_name = Wire(raw_name);
        for byte in &mut name[..name_len] {
            *byte = raw_name.string_byte()?;
        }
        input.expect(b",\"body_id\":")?;
        let body = input.string()?.0;
        input.expect(b",\"wake_id\":")?;
        let wake = input.string()?.0;
        input.expect(b",\"wake_sequence\":")?;
        let sequence = input.number()?;
        input.expect(b",\"basis\":{\"body_id\":")?;
        let basis_body = input.string()?.0;
        input.expect(b",\"wake_id\":")?;
        let basis_wake = input.string()?.0;
        input.expect(b",\"wake_sequence\":")?;
        let basis_sequence = input.number()?;
        if (body, wake, sequence) != (basis_body, basis_wake, basis_sequence) {
            return Err(Refusal::MalformedContext);
        }
        input.expect(b",\"revision\":")?;
        input.number()?;
        input.expect(b"},\"hosts\":")?;
        let mut present = 0;
        let hosts = input.list(MAXIMUM_CONVERSATION_HOSTS, |input| {
            input.expect(b"{\"host_id\":")?;
            input.string()?;
            input.expect(b",\"present\":")?;
            if input.take(b"true") {
                present += 1;
            } else {
                input.expect(b"false")?;
            }
            input.expect(b"}")
        })?;
        input.expect(b",\"active_plots\":")?;
        let plots = input.string_list(MAXIMUM_CONVERSATION_PLOTS)?;
        input.expect(b",\"current_plan_id\":")?;
        let planned = input.optional_string()?;
        input.expect(b",\"active_play_id\":")?;
        let playing = input.optional_string()?;
        input.expect(b",\"lines\":")?;
        let mut lines = [0; 3];
        input.list(MAXIMUM_CONVERSATION_LINES, |input| {
            input.expect(b"{\"line_id\":")?;
            if input.string()?.1 == 0 {
                return Err(Refusal::MalformedContext);
            }
            input.expect(b",\"source_host_id\":")?;
            input.string()?;
            input.expect(b",\"target_host_id\":")?;
            input.string()?;
            input.expect(b",\"availability\":")?;
            let availability = if input.take(b"\"Ready\"") {
                0
            } else if input.take(b"\"Unavailable\"") {
                1
            } else {
                input.expect(b"null")?;
                2
            };
            lines[availability] += 1;
            input.expect(b",\"availability_sign_id\":")?;
            input.optional_string()?;
            input.expect(b"}")
        })?;
        input.expect(b",\"recent_sign_ids\":")?;
        input.string_list(MAXIMUM_CONVERSATION_SIGNS)?;
        input.expect(b"}")?;
        if !input.0.is_empty() {
            return Err(Refusal::MalformedContext);
        }
        Ok(Self {
            name,
            name_len,
            hosts,
            present,
            plots,
            execution: if playing {
                "playing"
            } else if planned {
                "planned"
            } else {
                "idle"
            },
            lines,
        })
    }

    pub(super) fn summary(&self) -> Summary<'_> {
        Summary {
            schema: BODY_CONVERSATIONAL_SUMMARY_SCHEMA,
            display_name: core::str::from_utf8(&self.name[..self.name_len])
                .expect("canonical name is UTF-8"),
            lifecycle: "awake",
            present_hosts: self.present,
            offline_hosts: self.hosts - self.present,
            active_plots: self.plots,
            execution: self.execution,
            ready_lines: self.lines[0],
            unavailable_lines: self.lines[1],
            unknown_lines: self.lines[2],
        }
    }
}

struct Wire<'a>(&'a [u8]);

impl<'a> Wire<'a> {
    fn take(&mut self, prefix: &[u8]) -> bool {
        if let Some(tail) = self.0.strip_prefix(prefix) {
            self.0 = tail;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, prefix: &[u8]) -> Result<(), Refusal> {
        self.take(prefix)
            .then_some(())
            .ok_or(Refusal::MalformedContext)
    }

    fn number(&mut self) -> Result<u64, Refusal> {
        let count = self
            .0
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let (digits, tail) = self.0.split_at(count);
        if digits.len() > 1 && digits[0] == b'0' {
            return Err(Refusal::MalformedContext);
        }
        let number = core::str::from_utf8(digits)
            .expect("ASCII digits")
            .parse()
            .map_err(|_| Refusal::MalformedContext)?;
        self.0 = tail;
        Ok(number)
    }

    fn string_byte(&mut self) -> Result<u8, Refusal> {
        let (&byte, tail) = self.0.split_first().ok_or(Refusal::MalformedContext)?;
        self.0 = tail;
        match byte {
            b'\\' => {
                let (&escaped, tail) = self.0.split_first().ok_or(Refusal::MalformedContext)?;
                self.0 = tail;
                match escaped {
                    b'\\' | b'"' => Ok(escaped),
                    b'b' => Ok(8),
                    b't' => Ok(9),
                    b'n' => Ok(10),
                    b'f' => Ok(12),
                    b'r' => Ok(13),
                    b'u' => {
                        self.expect(b"00")?;
                        let [high, low, rest @ ..] = self.0 else {
                            return Err(Refusal::MalformedContext);
                        };
                        let low = match low {
                            b'0'..=b'9' => low - b'0',
                            b'a'..=b'f' => low - b'a' + 10,
                            _ => return Err(Refusal::MalformedContext),
                        };
                        let code = match high {
                            b'0' => low,
                            b'1' => 16 + low,
                            _ => return Err(Refusal::MalformedContext),
                        };
                        if matches!(code, 8..=10 | 12 | 13) {
                            return Err(Refusal::MalformedContext);
                        }
                        self.0 = rest;
                        Ok(code)
                    }
                    _ => Err(Refusal::MalformedContext),
                }
            }
            0..=31 | b'"' => Err(Refusal::MalformedContext),
            _ => Ok(byte),
        }
    }

    fn string(&mut self) -> Result<(&'a [u8], usize), Refusal> {
        self.expect(b"\"")?;
        let raw = self.0;
        let mut decoded_len = 0;
        while !self.take(b"\"") {
            self.string_byte()?;
            decoded_len += 1;
        }
        Ok((&raw[..raw.len() - self.0.len() - 1], decoded_len))
    }

    fn optional_string(&mut self) -> Result<bool, Refusal> {
        if self.take(b"null") {
            Ok(false)
        } else {
            self.string().map(|_| true)
        }
    }

    fn string_list(&mut self, maximum: usize) -> Result<u16, Refusal> {
        self.list(maximum, |input| input.string().map(|_| ()))
    }

    fn list(
        &mut self,
        maximum: usize,
        mut element: impl FnMut(&mut Self) -> Result<(), Refusal>,
    ) -> Result<u16, Refusal> {
        self.expect(b"[")?;
        if self.take(b"]") {
            return Ok(0);
        }
        for count in 1..=maximum {
            element(self)?;
            if self.take(b"]") {
                return u16::try_from(count).map_err(|_| Refusal::MalformedContext);
            }
            self.expect(b",")?;
        }
        Err(Refusal::MalformedContext)
    }
}
