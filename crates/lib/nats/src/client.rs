// @relation(SPH-LIB-MSG-003, SPH-LIB-MSG-004, SPH-LIB-MSG-005, SPH-LIB-MSG-006, SPH-LIB-MSG-007, SPH-LIB-MSG-011, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The client state machine.

use crate::parser::{Kind, MAX_PAYLOAD, MAX_SUBJECT, Msg, ParseError, Parser, Step};
use crate::writer::Out;

/// The maximum number of subscriptions (SPH-LIB-MSG-005).
pub const MAX_SUBSCRIPTIONS: usize = 8;
/// The maximum number of open requests (SPH-LIB-MSG-007).
pub const MAX_REQUESTS: usize = 4;

/// The subscription identifier of the inbox subscription.
const INBOX_SID: u32 = 0;
/// The maximum length of the inbox prefix.
const MAX_INBOX: usize = 64;
/// The output queue holds one largest `PUB` (verb, subject, reply, size, payload and two line
/// ends) with room for a `PONG` and the subscriptions of a reconnect.
const OUTPUT_LEN: usize =
    2 * (MAX_PAYLOAD + 2 * MAX_SUBJECT + 32) + MAX_SUBSCRIPTIONS * (MAX_SUBJECT + 16);

/// The identity of an open request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId(pub u32);

/// The connection state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No connection, or the connection failed.
    Disconnected,
    /// The transport is connected; the client waits for `INFO`.
    AwaitingInfo,
    /// `CONNECT` and `PING` are sent; the client waits for `PONG`.
    AwaitingPong,
    /// The server accepted the connection.
    Connected,
}

/// What the client reports to the task.
#[derive(Debug, PartialEq, Eq)]
pub enum Event<'client> {
    /// The connection is established (SPH-LIB-MSG-003).
    Connected,
    /// A message for a subscription (SPH-LIB-MSG-006).
    Message {
        /// The caller tag of the subscription.
        tag: u32,
        /// The subject.
        subject: &'client [u8],
        /// The reply subject, or empty.
        reply: &'client [u8],
        /// The payload.
        payload: &'client [u8],
    },
    /// The reply to a request (SPH-LIB-MSG-007).
    Reply {
        /// The request.
        request: RequestId,
        /// The payload.
        payload: &'client [u8],
    },
    /// The connection failed; the client is disconnected (SPH-LIB-MSG-006).
    ProtocolError(ParseError),
    /// The server sent `-ERR`; the client is disconnected.
    ServerError,
}

/// A refused operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientError {
    /// The subject is empty, too long, or holds white space (SPH-LIB-MSG-004).
    BadSubject,
    /// The payload is longer than [`crate::MAX_PAYLOAD`].
    PayloadTooLong,
    /// The subscription table or the request table is full.
    Full,
    /// The output buffer is too short.
    BufferTooShort,
    /// The client is not connected.
    NotConnected,
}

#[derive(Clone, Copy)]
struct Subscription {
    sid: u32,
    tag: u32,
    subject: [u8; MAX_SUBJECT],
    subject_len: usize,
}

#[derive(Clone, Copy)]
struct OpenRequest {
    id: u32,
    deadline_us: u64,
}

/// The NATS client.
pub struct Client {
    state: State,
    parser: Parser,
    subscriptions: [Option<Subscription>; MAX_SUBSCRIPTIONS],
    requests: [Option<OpenRequest>; MAX_REQUESTS],
    next_sid: u32,
    next_request: u32,
    inbox: [u8; MAX_INBOX],
    inbox_len: usize,
    pending: [u8; OUTPUT_LEN],
    pending_len: usize,
}

/// Tells whether a subject is valid (SPH-LIB-MSG-004).
fn valid_subject(subject: &[u8]) -> bool {
    let length_ok = !subject.is_empty() && subject.len() <= MAX_SUBJECT;
    let clean = !subject
        .iter()
        .any(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'));
    length_ok && clean
}

impl Client {
    /// Creates a client. `inbox` is the prefix of the reply subjects, unique to this client, for
    /// example `_INBOX.sophron.client1`.
    ///
    /// # Errors
    ///
    /// Refuses an inbox that is not a valid subject or is longer than 64 bytes.
    pub fn new(inbox: &[u8]) -> Result<Client, ClientError> {
        let fits = inbox.len() <= MAX_INBOX && valid_subject(inbox);
        if !fits {
            return Err(ClientError::BadSubject);
        }
        let mut client = Client {
            state: State::Disconnected,
            parser: Parser::new(),
            subscriptions: [None; MAX_SUBSCRIPTIONS],
            requests: [None; MAX_REQUESTS],
            next_sid: 1,
            next_request: 1,
            inbox: [0; MAX_INBOX],
            inbox_len: inbox.len(),
            pending: [0; OUTPUT_LEN],
            pending_len: 0,
        };
        client.inbox[..inbox.len()].copy_from_slice(inbox);
        Ok(client)
    }

    /// Gives the connection state.
    pub fn state(&self) -> State {
        self.state
    }

    /// Starts a new connection after the transport connected. Open requests are dropped.
    pub fn transport_connected(&mut self) {
        self.parser.reset();
        self.pending_len = 0;
        self.requests = [None; MAX_REQUESTS];
        self.state = State::AwaitingInfo;
    }

    /// Records that the transport closed.
    pub fn transport_closed(&mut self) {
        self.state = State::Disconnected;
        self.requests = [None; MAX_REQUESTS];
    }

    /// Takes the bytes that the client wants to send, into `out`. Gives the number of bytes.
    pub fn take_output(&mut self, out: &mut [u8]) -> usize {
        let count = self.pending_len.min(out.len());
        out[..count].copy_from_slice(&self.pending[..count]);
        self.pending.copy_within(count..self.pending_len, 0);
        self.pending_len -= count;
        count
    }

    fn queue(&mut self, write: impl FnOnce(&mut Out<'_>)) -> Result<(), ClientError> {
        let mut out = Out::new(&mut self.pending, self.pending_len);
        write(&mut out);
        let Some(len) = out.finish() else {
            return Err(ClientError::BufferTooShort);
        };
        self.pending_len = len;
        Ok(())
    }

    /// Takes received bytes, and calls `on_event` for each event (SPH-LIB-MSG-006).
    pub fn receive(&mut self, bytes: &[u8], mut on_event: impl FnMut(Event<'_>)) {
        for byte in bytes {
            let unconnected = self.state == State::Disconnected;
            if unconnected {
                return;
            }
            let step = self.parser.push(*byte);
            if let Step::Failed(error) = step {
                self.state = State::Disconnected;
                on_event(Event::ProtocolError(error));
                return;
            }
            if let Step::Ready(kind) = step {
                self.handle(kind, &mut on_event);
            }
        }
    }

    fn handle(&mut self, kind: Kind, on_event: &mut impl FnMut(Event<'_>)) {
        match kind {
            Kind::Info => self.on_info(on_event),
            Kind::Ping => {
                let queued = self.queue(|out| out.bytes(b"PONG\r\n"));
                if queued.is_err() {
                    self.fail(on_event);
                }
            }
            Kind::Pong => {
                if self.state == State::AwaitingPong {
                    self.state = State::Connected;
                    on_event(Event::Connected);
                }
            }
            Kind::Ok => {}
            Kind::Err => {
                self.state = State::Disconnected;
                on_event(Event::ServerError);
            }
            Kind::Msg => self.on_msg(on_event),
        }
    }

    fn fail(&mut self, on_event: &mut impl FnMut(Event<'_>)) {
        self.state = State::Disconnected;
        on_event(Event::ProtocolError(ParseError::Malformed));
    }

    fn on_info(&mut self, on_event: &mut impl FnMut(Event<'_>)) {
        if self.state != State::AwaitingInfo {
            return;
        }
        let connect: &[u8] =
            b"CONNECT {\"verbose\":false,\"pedantic\":false,\"name\":\"sophron\",\"lang\":\"rust\",\"version\":\"0.1.0\",\"protocol\":1}\r\nPING\r\n";
        let mut queued = self.queue(|out| out.bytes(connect));
        let inbox_len = self.inbox_len;
        let inbox = self.inbox;
        if queued.is_ok() {
            queued = self.queue(|out| {
                out.bytes(b"SUB ");
                out.bytes(&inbox[..inbox_len]);
                out.bytes(b".* 0\r\n");
            });
        }
        let subscriptions = self.subscriptions;
        for subscription in subscriptions.iter().flatten() {
            if queued.is_ok() {
                queued = self.queue(|out| write_sub(out, subscription));
            }
        }
        if queued.is_err() {
            self.fail(on_event);
            return;
        }
        self.state = State::AwaitingPong;
    }

    fn on_msg(&mut self, on_event: &mut impl FnMut(Event<'_>)) {
        let Msg {
            subject,
            sid,
            reply,
            payload,
        } = self.parser.msg();
        if sid == INBOX_SID {
            let inbox = &self.inbox[..self.inbox_len];
            let Some(id) = parse_reply_id(subject, inbox) else {
                return;
            };
            let slot = self
                .requests
                .iter_mut()
                .find(|slot| slot.is_some_and(|request| request.id == id));
            let Some(slot) = slot else {
                return;
            };
            *slot = None;
            on_event(Event::Reply {
                request: RequestId(id),
                payload,
            });
            return;
        }
        let subscription = self
            .subscriptions
            .iter()
            .flatten()
            .find(|subscription| subscription.sid == sid);
        let Some(subscription) = subscription else {
            return;
        };
        on_event(Event::Message {
            tag: subscription.tag,
            subject,
            reply,
            payload,
        });
    }

    /// Writes a `PUB` command (SPH-LIB-MSG-004).
    ///
    /// # Errors
    ///
    /// Refuses a bad subject, a payload that is too long, or a full output buffer.
    pub fn publish(
        &mut self,
        subject: &[u8],
        reply: &[u8],
        payload: &[u8],
    ) -> Result<(), ClientError> {
        if self.state != State::Connected {
            return Err(ClientError::NotConnected);
        }
        let reply_ok = reply.is_empty() || valid_subject(reply);
        if !(valid_subject(subject) && reply_ok) {
            return Err(ClientError::BadSubject);
        }
        if payload.len() > MAX_PAYLOAD {
            return Err(ClientError::PayloadTooLong);
        }
        self.queue(|out| {
            out.bytes(b"PUB ");
            out.bytes(subject);
            out.bytes(b" ");
            if !reply.is_empty() {
                out.bytes(reply);
                out.bytes(b" ");
            }
            out.number(payload.len());
            out.bytes(b"\r\n");
            out.bytes(payload);
            out.bytes(b"\r\n");
        })
    }

    /// Adds a subscription with a caller tag (SPH-LIB-MSG-005). The `SUB` goes out now when the
    /// client has sent `CONNECT` on the connection, and again on each new connection. A refused
    /// subscription leaves nothing in the table (SPH-LIB-MSG-011).
    ///
    /// # Errors
    ///
    /// Refuses a bad subject, a full table, or a full output buffer.
    pub fn subscribe(&mut self, subject: &[u8], tag: u32) -> Result<(), ClientError> {
        if !valid_subject(subject) {
            return Err(ClientError::BadSubject);
        }
        let Some(index) = self.subscriptions.iter().position(Option::is_none) else {
            return Err(ClientError::Full);
        };
        let mut subscription = Subscription {
            sid: self.next_sid,
            tag,
            subject: [0; MAX_SUBJECT],
            subject_len: subject.len(),
        };
        subscription.subject[..subject.len()].copy_from_slice(subject);
        // `on_info` writes the table one time for each connection. The server accepts a `SUB` that
        // follows the `CONNECT`, also before the `PONG`, so a later subscription goes out now. The
        // table takes the subscription only after its `SUB` is queued.
        let connect_sent = matches!(self.state, State::AwaitingPong | State::Connected);
        if connect_sent {
            self.queue(|out| write_sub(out, &subscription))?;
        }
        self.subscriptions[index] = Some(subscription);
        self.next_sid += 1;
        Ok(())
    }

    /// Sends a request with a reply subject in the inbox (SPH-LIB-MSG-007).
    ///
    /// # Errors
    ///
    /// Refuses as [`Client::publish`] does, or when [`MAX_REQUESTS`] requests are open.
    pub fn request(
        &mut self,
        subject: &[u8],
        payload: &[u8],
        now_us: u64,
        timeout_us: u64,
    ) -> Result<RequestId, ClientError> {
        let Some(index) = self.requests.iter().position(Option::is_none) else {
            return Err(ClientError::Full);
        };
        let id = self.next_request;
        let mut reply = [0u8; MAX_INBOX + 12];
        let mut out = Out::new(&mut reply, 0);
        out.bytes(&self.inbox[..self.inbox_len]);
        out.bytes(b".");
        out.number(usize::try_from(id).unwrap_or(0));
        let Some(reply_len) = out.finish() else {
            return Err(ClientError::BufferTooShort);
        };
        self.publish(subject, &reply[..reply_len], payload)?;
        self.requests[index] = Some(OpenRequest {
            id,
            deadline_us: now_us.saturating_add(timeout_us),
        });
        self.next_request = self.next_request.wrapping_add(1).max(1);
        Ok(RequestId(id))
    }

    /// Removes each request whose deadline has passed, and calls `on_timeout` for it.
    pub fn expire(&mut self, now_us: u64, mut on_timeout: impl FnMut(RequestId)) {
        for slot in &mut self.requests {
            let Some(request) = *slot else {
                continue;
            };
            if now_us >= request.deadline_us {
                *slot = None;
                on_timeout(RequestId(request.id));
            }
        }
    }

    /// Gives the earliest request deadline, for the task timer.
    pub fn next_deadline(&self) -> Option<u64> {
        self.requests
            .iter()
            .flatten()
            .map(|request| request.deadline_us)
            .min()
    }
}

fn write_sub(out: &mut Out<'_>, subscription: &Subscription) {
    out.bytes(b"SUB ");
    out.bytes(&subscription.subject[..subscription.subject_len]);
    out.bytes(b" ");
    out.number(usize::try_from(subscription.sid).unwrap_or(0));
    out.bytes(b"\r\n");
}

/// Gives the request number of a reply subject `<inbox>.<number>`.
fn parse_reply_id(subject: &[u8], inbox: &[u8]) -> Option<u32> {
    let rest = subject.strip_prefix(inbox)?.strip_prefix(b".")?;
    if rest.is_empty() || rest.len() > 9 {
        return None;
    }
    let mut value = 0u32;
    for digit in rest {
        if !digit.is_ascii_digit() {
            return None;
        }
        value = value * 10 + u32::from(digit - b'0');
    }
    Some(value)
}
