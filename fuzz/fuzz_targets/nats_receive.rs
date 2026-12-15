// @relation(SPH-LIB-MSG-002, SPH-LIB-MSG-006, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Fuzzes `Client::receive` with arbitrary server bytes cut at arbitrary points.
//!
//! The target feeds the same bytes to three clients: in one piece, one byte at a time, and in
//! pieces of the lengths that the input gives. It checks that `receive` does not panic, that the
//! events are the same for each cut, and that the output and the state are the same.
#![no_main]

use arbitrary::Arbitrary;
use hs_sophron_nats::{Client, Event, ParseError, RequestId, State};
use libfuzzer_sys::fuzz_target;

const INFO: &[u8] = b"INFO {}\r\n";

#[derive(Arbitrary, Debug)]
struct Input {
    /// Connect the client before the bytes arrive, so that the fuzzer reaches the MSG path.
    handshake: bool,
    subscriptions: Vec<u8>,
    requests: u8,
    cuts: Vec<u8>,
    bytes: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Connected,
    Message {
        tag: u32,
        subject: Vec<u8>,
        reply: Vec<u8>,
        payload: Vec<u8>,
    },
    Reply {
        request: RequestId,
        payload: Vec<u8>,
    },
    ProtocolError(ParseError),
    ServerError,
}

fn own(event: Event<'_>) -> Seen {
    match event {
        Event::Connected => Seen::Connected,
        Event::Message {
            tag,
            subject,
            reply,
            payload,
        } => Seen::Message {
            tag,
            subject: subject.to_vec(),
            reply: reply.to_vec(),
            payload: payload.to_vec(),
        },
        Event::Reply { request, payload } => Seen::Reply {
            request,
            payload: payload.to_vec(),
        },
        Event::ProtocolError(error) => Seen::ProtocolError(error),
        Event::ServerError => Seen::ServerError,
    }
}

fn drain(client: &mut Client) -> Vec<u8> {
    let mut buffer = vec![0u8; 16384];
    let count = client.take_output(&mut buffer);
    buffer.truncate(count);
    buffer
}

fn client(input: &Input) -> Client {
    let mut client = Client::new(b"_INBOX.f").expect("valid inbox");
    for (tag, subject) in input.subscriptions.iter().take(8).enumerate() {
        let subject = [b'a' + subject % 4];
        let _ = client.subscribe(&subject, tag as u32);
    }
    client.transport_connected();
    if input.handshake {
        client.receive(INFO, |_| {});
        client.receive(b"PONG\r\n", |_| {});
        for _ in 0..input.requests % 5 {
            let _ = client.request(b"svc", b"q", 0, 1_000);
        }
    }
    let _ = drain(&mut client);
    client
}

fn feed(client: &mut Client, pieces: &mut dyn Iterator<Item = &[u8]>) -> Vec<Seen> {
    let mut seen = Vec::new();
    for piece in pieces {
        client.receive(piece, |event| seen.push(own(event)));
    }
    seen
}

fn state_and_output(client: &mut Client) -> (State, Vec<u8>) {
    (client.state(), drain(client))
}

fuzz_target!(|input: Input| {
    let bytes = &input.bytes;
    let mut whole = client(&input);
    let whole_seen = feed(&mut whole, &mut std::iter::once(&bytes[..]));

    let mut single = client(&input);
    let single_seen = feed(&mut single, &mut bytes.chunks(1));
    assert_eq!(whole_seen, single_seen, "byte-by-byte feed changes the events");

    let mut cut = client(&input);
    let mut rest = &bytes[..];
    let mut pieces = Vec::new();
    for length in input.cuts.iter().cycle().take(bytes.len()) {
        if rest.is_empty() {
            break;
        }
        let length = usize::from(*length).min(rest.len());
        let (piece, tail) = rest.split_at(length);
        pieces.push(piece);
        rest = tail;
    }
    pieces.push(rest);
    let cut_seen = feed(&mut cut, &mut pieces.into_iter());
    assert_eq!(whole_seen, cut_seen, "arbitrary cuts change the events");

    let reference = state_and_output(&mut whole);
    assert_eq!(reference, state_and_output(&mut single));
    assert_eq!(reference, state_and_output(&mut cut));
});
