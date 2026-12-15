// @relation(SPH-LIB-MSG-002, SPH-LIB-MSG-003, SPH-LIB-MSG-004, SPH-LIB-MSG-005, SPH-LIB-MSG-006, SPH-LIB-MSG-007, SPH-LIB-MSG-011, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the NATS client against scripted server bytes.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_nats::{
    Client, ClientError, Event, MAX_PAYLOAD, MAX_REQUESTS, MAX_SUBSCRIPTIONS, ParseError,
    RequestId, State,
};

const INFO: &[u8] = b"INFO {\"server_id\":\"x\",\"version\":\"2.10.0\"}\r\n";

/// An owned copy of an event, for assertions.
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

fn feed(client: &mut Client, bytes: &[u8]) -> Vec<Seen> {
    let mut seen = Vec::new();
    client.receive(bytes, |event| {
        seen.push(match event {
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
        });
    });
    seen
}

fn output(client: &mut Client) -> String {
    let mut buffer = [0u8; 4096];
    let count = client.take_output(&mut buffer);
    String::from_utf8(buffer[..count].to_vec()).expect("protocol text")
}

fn connected() -> Client {
    let mut client = Client::new(b"_INBOX.test").expect("valid inbox");
    client.transport_connected();
    feed(&mut client, INFO);
    let _ = output(&mut client);
    assert_eq!(feed(&mut client, b"PONG\r\n"), [Seen::Connected]);
    client
}

/// @relation(SPH-LIB-MSG-003, scope=function, role=Verifies)
#[test]
fn info_gives_connect_ping_and_the_inbox_subscription() {
    let mut client = Client::new(b"_INBOX.test").expect("valid inbox");
    assert_eq!(client.state(), State::Disconnected);
    client.transport_connected();
    assert_eq!(client.state(), State::AwaitingInfo);
    assert!(feed(&mut client, INFO).is_empty());
    let sent = output(&mut client);
    assert!(
        sent.starts_with("CONNECT {\"verbose\":false,\"pedantic\":false"),
        "{sent}"
    );
    assert!(
        sent.contains("\r\nPING\r\nSUB _INBOX.test.* 0\r\n"),
        "{sent}"
    );
    assert_eq!(client.state(), State::AwaitingPong);
    assert_eq!(feed(&mut client, b"PONG\r\n"), [Seen::Connected]);
    assert_eq!(client.state(), State::Connected);
}

/// @relation(SPH-LIB-MSG-004, scope=function, role=Verifies)
#[test]
fn publish_writes_pub_with_and_without_reply() {
    let mut client = connected();
    client.publish(b"a.b", b"", b"hello").expect("publish");
    client.publish(b"a.c", b"r.1", b"").expect("publish");
    assert_eq!(
        output(&mut client),
        "PUB a.b 5\r\nhello\r\nPUB a.c r.1 0\r\n\r\n"
    );
}

/// @relation(SPH-LIB-MSG-004, scope=function, role=Verifies)
#[test]
fn publish_refuses_bad_subjects_and_long_payloads() {
    let mut client = connected();
    let long_subject = vec![b'a'; 129];
    let max_subject = vec![b'a'; 128];
    for subject in [&b""[..], b"a b", b"a\tb", b"a\r", b"a\n", &long_subject] {
        assert_eq!(
            client.publish(subject, b"", b""),
            Err(ClientError::BadSubject),
            "{subject:?}"
        );
    }
    assert!(client.publish(&max_subject, b"", b"").is_ok());
    assert_eq!(
        client.publish(b"x", b"bad reply", b""),
        Err(ClientError::BadSubject)
    );
    assert!(client.publish(b"x", b"", &[0; MAX_PAYLOAD]).is_ok());
    assert_eq!(
        client.publish(b"x", b"", &[0; MAX_PAYLOAD + 1]),
        Err(ClientError::PayloadTooLong)
    );
}

/// @relation(SPH-LIB-MSG-004, scope=function, role=Verifies)
#[test]
fn publish_before_connect_is_refused() {
    let mut client = Client::new(b"_INBOX.test").expect("valid inbox");
    assert_eq!(
        client.publish(b"x", b"", b""),
        Err(ClientError::NotConnected)
    );
}

/// @relation(SPH-LIB-MSG-005, scope=function, role=Verifies)
#[test]
fn subscriptions_are_sent_now_and_after_each_reconnect() {
    let mut client = Client::new(b"_INBOX.test").expect("valid inbox");
    client.subscribe(b"early", 7).expect("subscribe");
    client.transport_connected();
    feed(&mut client, INFO);
    assert!(output(&mut client).contains("SUB early 1\r\n"));
    feed(&mut client, b"PONG\r\n");
    client.subscribe(b"late", 8).expect("subscribe");
    assert_eq!(output(&mut client), "SUB late 2\r\n");
    client.transport_closed();
    client.transport_connected();
    feed(&mut client, INFO);
    let resent = output(&mut client);
    assert!(resent.contains("SUB early 1\r\nSUB late 2\r\n"), "{resent}");
}

/// @relation(SPH-LIB-MSG-005, scope=function, role=Verifies)
#[test]
fn subscription_added_while_awaiting_pong_is_sent_once() {
    let mut client = Client::new(b"_INBOX.test").expect("valid inbox");
    client.subscribe(b"early", 7).expect("subscribe");
    client.transport_connected();
    feed(&mut client, INFO);
    assert_eq!(client.state(), State::AwaitingPong);
    client.subscribe(b"topic.6", 6).expect("subscribe");
    assert_eq!(feed(&mut client, b"PONG\r\n"), [Seen::Connected]);
    let sent = output(&mut client);
    assert_eq!(sent.matches("SUB early 1\r\n").count(), 1, "{sent}");
    assert_eq!(sent.matches("SUB topic.6 2\r\n").count(), 1, "{sent}");
    let connect = sent.find("CONNECT ").expect("CONNECT is sent");
    let sub = sent.find("SUB topic.6 ").expect("SUB is sent");
    assert!(connect < sub, "the SUB follows the CONNECT: {sent}");
    client.transport_closed();
    client.transport_connected();
    feed(&mut client, INFO);
    let resent = output(&mut client);
    assert_eq!(resent.matches("SUB topic.6 2\r\n").count(), 1, "{resent}");
}

/// @relation(SPH-LIB-MSG-005, scope=function, role=Verifies)
#[test]
fn subscription_table_is_bounded() {
    let mut client = Client::new(b"_INBOX.test").expect("valid inbox");
    for tag in 0..u32::try_from(MAX_SUBSCRIPTIONS).unwrap() {
        client.subscribe(b"s", tag).expect("room");
    }
    assert_eq!(client.subscribe(b"s", 99), Err(ClientError::Full));
}

/// @relation(SPH-LIB-MSG-011, scope=function, role=Verifies)
#[test]
fn refused_subscription_takes_no_place_and_is_never_sent() {
    let mut client = connected();
    let payload = [0u8; MAX_PAYLOAD];
    for size in [MAX_PAYLOAD, 64, 0] {
        while client.publish(b"x", b"", &payload[..size]).is_ok() {}
    }
    assert_eq!(
        client.subscribe(b"refused", 99),
        Err(ClientError::BufferTooShort)
    );
    let _ = output(&mut client);
    for tag in 0..u32::try_from(MAX_SUBSCRIPTIONS).unwrap() {
        client.subscribe(b"s", tag).expect("room");
    }
    assert_eq!(client.subscribe(b"s", 100), Err(ClientError::Full));
    client.transport_closed();
    client.transport_connected();
    feed(&mut client, INFO);
    let resent = output(&mut client);
    assert!(!resent.contains("SUB refused"), "{resent}");
}

/// @relation(SPH-LIB-MSG-006, scope=function, role=Verifies)
#[test]
fn messages_arrive_in_pieces_of_any_size() {
    let mut client = connected();
    client.subscribe(b"telemetry.>", 42).expect("subscribe");
    let _ = output(&mut client);
    let stream = b"MSG telemetry.x 1 4\r\nab\r\n\r\nMSG telemetry.y 1 inbox.9 0\r\n\r\n";
    let mut seen = Vec::new();
    for byte in stream {
        seen.extend(feed(&mut client, std::slice::from_ref(byte)));
    }
    assert_eq!(
        seen,
        [
            Seen::Message {
                tag: 42,
                subject: b"telemetry.x".to_vec(),
                reply: vec![],
                payload: b"ab\r\n".to_vec()
            },
            Seen::Message {
                tag: 42,
                subject: b"telemetry.y".to_vec(),
                reply: b"inbox.9".to_vec(),
                payload: vec![]
            },
        ]
    );
}

/// @relation(SPH-LIB-MSG-006, scope=function, role=Verifies)
#[test]
fn ping_is_answered_and_ok_is_ignored() {
    let mut client = connected();
    assert!(feed(&mut client, b"+OK\r\nPING\r\n").is_empty());
    assert_eq!(output(&mut client), "PONG\r\n");
}

/// @relation(SPH-LIB-MSG-006, scope=function, role=Verifies)
#[test]
fn protocol_faults_disconnect() {
    let cases: [(&[u8], Seen); 4] = [
        (b"-ERR 'Authorization Violation'\r\n", Seen::ServerError),
        (b"HELLO\r\n", Seen::ProtocolError(ParseError::Malformed)),
        (
            b"MSG a 1 2000\r\n",
            Seen::ProtocolError(ParseError::PayloadTooLong),
        ),
        (
            b"MSG a 1 2\r\nabXY",
            Seen::ProtocolError(ParseError::Malformed),
        ),
    ];
    for (bytes, expected) in cases {
        let mut client = connected();
        assert_eq!(feed(&mut client, bytes), [expected], "{bytes:?}");
        assert_eq!(client.state(), State::Disconnected);
    }
    let mut client = connected();
    let long_line = vec![b'x'; 513];
    assert_eq!(
        feed(&mut client, &long_line),
        [Seen::ProtocolError(ParseError::LineTooLong)]
    );
}

/// @relation(SPH-LIB-MSG-007, scope=function, role=Verifies)
#[test]
fn request_gets_its_own_reply_subject_and_matches_the_reply() {
    let mut client = connected();
    let first = client
        .request(b"svc.get", b"q", 1_000, 500)
        .expect("request");
    let second = client
        .request(b"svc.get", b"", 1_000, 500)
        .expect("request");
    assert_ne!(first, second);
    assert_eq!(
        output(&mut client),
        format!(
            "PUB svc.get _INBOX.test.{} 1\r\nq\r\nPUB svc.get _INBOX.test.{} 0\r\n\r\n",
            first.0, second.0
        )
    );
    let reply = format!("MSG _INBOX.test.{} 0 3\r\nabc\r\n", second.0);
    assert_eq!(
        feed(&mut client, reply.as_bytes()),
        [Seen::Reply {
            request: second,
            payload: b"abc".to_vec()
        }]
    );
    assert!(
        feed(&mut client, reply.as_bytes()).is_empty(),
        "a second reply is ignored"
    );
}

/// @relation(SPH-LIB-MSG-007, scope=function, role=Verifies)
#[test]
fn request_without_reply_times_out() {
    let mut client = connected();
    let request = client.request(b"svc", b"", 1_000, 500).expect("request");
    assert_eq!(client.next_deadline(), Some(1_500));
    let mut timed_out = Vec::new();
    client.expire(1_499, |id| timed_out.push(id));
    assert!(timed_out.is_empty());
    client.expire(1_500, |id| timed_out.push(id));
    assert_eq!(timed_out, [request]);
    assert_eq!(client.next_deadline(), None);
}

/// @relation(SPH-LIB-MSG-007, scope=function, role=Verifies)
#[test]
fn open_requests_are_bounded() {
    let mut client = connected();
    for _ in 0..MAX_REQUESTS {
        client.request(b"svc", b"", 0, 10).expect("room");
    }
    assert_eq!(client.request(b"svc", b"", 0, 10), Err(ClientError::Full));
}

/// @relation(SPH-LIB-MSG-002, scope=function, role=Verifies)
#[test]
fn bad_inbox_is_refused() {
    assert!(Client::new(b"has space").is_err());
    assert!(Client::new(&[b'a'; 65]).is_err());
}
