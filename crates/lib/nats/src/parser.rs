// @relation(SPH-LIB-MSG-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A streaming parser of the commands that a NATS server sends.

/// The maximum length of a subject in bytes (SPH-LIB-MSG-004).
pub const MAX_SUBJECT: usize = 128;
/// The maximum length of a protocol line in bytes (SPH-LIB-MSG-006).
pub const MAX_LINE: usize = 512;
/// The maximum payload in bytes (SPH-LIB-MSG-004, SPH-LIB-MSG-006).
pub const MAX_PAYLOAD: usize = 1024;

/// A complete `MSG` command from the server: `MSG <subject> <sid> [reply] <size>` and its
/// payload.
#[derive(Debug, PartialEq, Eq)]
pub struct Msg<'parser> {
    /// The subject.
    pub subject: &'parser [u8],
    /// The subscription identifier.
    pub sid: u32,
    /// The reply subject, or empty.
    pub reply: &'parser [u8],
    /// The payload.
    pub payload: &'parser [u8],
}

/// A defect of the byte stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// A line is longer than [`MAX_LINE`].
    LineTooLong,
    /// A payload is longer than [`MAX_PAYLOAD`].
    PayloadTooLong,
    /// A command is not known or not well formed.
    Malformed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Line,
    Payload { size: usize },
}

/// The parser state. It holds one line and one payload.
pub struct Parser {
    line: [u8; MAX_LINE],
    line_len: usize,
    payload: [u8; MAX_PAYLOAD],
    payload_len: usize,
    phase: Phase,
    header: MsgHeader,
}

#[derive(Clone, Copy, Debug, Default)]
struct MsgHeader {
    subject: (usize, usize),
    reply: (usize, usize),
    sid: u32,
}

/// The result of one byte.
pub enum Step {
    /// More bytes are needed.
    More,
    /// A command is complete. Read it with [`Parser::command`].
    Ready(Kind),
    /// The stream is broken.
    Failed(ParseError),
}

/// The kind of a complete command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `INFO`.
    Info,
    /// `PING`.
    Ping,
    /// `PONG`.
    Pong,
    /// `+OK`.
    Ok,
    /// `-ERR`.
    Err,
    /// `MSG`.
    Msg,
}

impl Parser {
    /// Creates a parser at the start of a stream.
    pub const fn new() -> Parser {
        Parser {
            line: [0; MAX_LINE],
            line_len: 0,
            payload: [0; MAX_PAYLOAD],
            payload_len: 0,
            phase: Phase::Line,
            header: MsgHeader {
                subject: (0, 0),
                reply: (0, 0),
                sid: 0,
            },
        }
    }

    /// Returns to the start of a stream.
    pub fn reset(&mut self) {
        self.line_len = 0;
        self.payload_len = 0;
        self.phase = Phase::Line;
    }

    /// Takes one byte.
    pub fn push(&mut self, byte: u8) -> Step {
        if let Phase::Payload { size } = self.phase {
            return self.push_payload(byte, size);
        }
        if byte == b'\n' {
            return self.end_line();
        }
        let Some(slot) = self.line.get_mut(self.line_len) else {
            return Step::Failed(ParseError::LineTooLong);
        };
        *slot = byte;
        self.line_len += 1;
        Step::More
    }

    fn push_payload(&mut self, byte: u8, size: usize) -> Step {
        let in_body = self.payload_len < size;
        if in_body {
            let Some(slot) = self.payload.get_mut(self.payload_len) else {
                return Step::Failed(ParseError::PayloadTooLong);
            };
            *slot = byte;
            self.payload_len += 1;
            return Step::More;
        }
        let terminator = self.payload_len - size;
        self.payload_len += 1;
        if terminator == 0 && byte == b'\r' {
            return Step::More;
        }
        if terminator == 1 && byte == b'\n' {
            self.phase = Phase::Line;
            return Step::Ready(Kind::Msg);
        }
        Step::Failed(ParseError::Malformed)
    }

    fn end_line(&mut self) -> Step {
        let mut end = self.line_len;
        if end > 0 && self.line.get(end - 1) == Some(&b'\r') {
            end -= 1;
        }
        self.line_len = 0;
        let Some(line) = self.line.get(..end) else {
            return Step::Failed(ParseError::Malformed);
        };
        let word = first_word(line);
        let upper = |text: &[u8]| text.eq_ignore_ascii_case(word);
        if upper(b"PING") {
            return Step::Ready(Kind::Ping);
        }
        if upper(b"PONG") {
            return Step::Ready(Kind::Pong);
        }
        if upper(b"+OK") {
            return Step::Ready(Kind::Ok);
        }
        if upper(b"-ERR") {
            return Step::Ready(Kind::Err);
        }
        if upper(b"INFO") {
            return Step::Ready(Kind::Info);
        }
        if upper(b"MSG") {
            return self.start_msg(end);
        }
        Step::Failed(ParseError::Malformed)
    }

    /// Splits the line into fields separated by spaces or tabs. Gives `None` for more than five.
    fn fields(&self, end: usize) -> Option<([(usize, usize); 5], usize)> {
        let mut fields = [(0usize, 0usize); 5];
        let mut count = 0;
        let mut start: Option<usize> = None;
        for index in 0..=end {
            let byte = self
                .line
                .get(index)
                .copied()
                .filter(|_| index < end)
                .unwrap_or(b' ');
            let space = byte == b' ' || byte == b'\t';
            if !space && start.is_none() {
                start = Some(index);
            }
            let Some(from) = start.filter(|_| space) else {
                continue;
            };
            *fields.get_mut(count)? = (from, index);
            count += 1;
            start = None;
        }
        Some((fields, count))
    }

    fn start_msg(&mut self, end: usize) -> Step {
        let Some((fields, count)) = self.fields(end) else {
            return Step::Failed(ParseError::Malformed);
        };
        let (subject, sid, reply, size) = match count {
            4 => (fields[1], fields[2], (0, 0), fields[3]),
            5 => (fields[1], fields[2], fields[3], fields[4]),
            _ => return Step::Failed(ParseError::Malformed),
        };
        let (Some(sid), Some(size)) = (self.number(sid), self.number(size)) else {
            return Step::Failed(ParseError::Malformed);
        };
        let Ok(sid) = u32::try_from(sid) else {
            return Step::Failed(ParseError::Malformed);
        };
        if size > MAX_PAYLOAD {
            return Step::Failed(ParseError::PayloadTooLong);
        }
        self.header = MsgHeader {
            subject,
            reply,
            sid,
        };
        self.payload_len = 0;
        self.phase = Phase::Payload { size };
        Step::More
    }

    fn number(&self, (from, to): (usize, usize)) -> Option<usize> {
        let digits = self.line.get(from..to)?;
        if digits.is_empty() || digits.len() > 9 {
            return None;
        }
        let mut value = 0usize;
        for digit in digits {
            if !digit.is_ascii_digit() {
                return None;
            }
            value = value * 10 + usize::from(digit - b'0');
        }
        Some(value)
    }

    /// Gives the `MSG` command that the last [`Step::Ready`] completed.
    pub fn msg(&self) -> Msg<'_> {
        let (subject_from, subject_to) = self.header.subject;
        let (reply_from, reply_to) = self.header.reply;
        let size = self.payload_len.saturating_sub(2);
        Msg {
            subject: self.line.get(subject_from..subject_to).unwrap_or(&[]),
            sid: self.header.sid,
            reply: self.line.get(reply_from..reply_to).unwrap_or(&[]),
            payload: self.payload.get(..size).unwrap_or(&[]),
        }
    }
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

fn first_word(line: &[u8]) -> &[u8] {
    let end = line
        .iter()
        .position(|byte| *byte == b' ' || *byte == b'\t')
        .unwrap_or(line.len());
    line.get(..end).unwrap_or(&[])
}
