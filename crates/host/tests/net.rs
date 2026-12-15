// @relation(SPH-HOST-011, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the TCP stack of the host port against a listener on the loopback interface.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use embedded_nal::{TcpClientStack, TcpError, TcpErrorKind, nb};
use hs_sophron_host::HostTcpStack;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::time::{Duration, Instant};

/// The longest time that a test waits for the loopback interface.
const PATIENCE: Duration = Duration::from_secs(2);

/// Repeats `operation` until it does not give `WouldBlock`, and gives the number of attempts that
/// gave `WouldBlock`.
fn until_ready<T, E>(mut operation: impl FnMut() -> nb::Result<T, E>) -> (Result<T, E>, u32) {
    let started = Instant::now();
    let mut blocked = 0;
    loop {
        match operation() {
            Ok(value) => return (Ok(value), blocked),
            Err(nb::Error::Other(error)) => return (Err(error), blocked),
            Err(nb::Error::WouldBlock) => blocked += 1,
        }
        assert!(
            started.elapsed() < PATIENCE,
            "the operation did not complete"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// @relation(SPH-HOST-011, scope=function, role=Verifies)
#[test]
fn host_stack_exchanges_bytes_without_blocking() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("address");
    let mut stack = HostTcpStack::new();
    let mut socket = stack.socket().expect("socket");
    let (connected, _) = until_ready(|| stack.connect(&mut socket, address));
    connected.expect("connect");
    let (mut peer, _) = listener.accept().expect("accept");

    let mut buffer = [0u8; 16];
    let started = Instant::now();
    let empty = stack.receive(&mut socket, &mut buffer);
    assert!(matches!(empty, Err(nb::Error::WouldBlock)));
    assert!(
        started.elapsed() < Duration::from_millis(50),
        "a receive with no bytes returns at once"
    );

    let (sent, _) = until_ready(|| stack.send(&mut socket, b"ping"));
    assert_eq!(sent.expect("send"), 4);
    let mut echoed = [0u8; 4];
    peer.read_exact(&mut echoed).expect("peer reads");
    assert_eq!(&echoed, b"ping");

    peer.write_all(b"pong").expect("peer writes");
    let (count, blocked) = until_ready(|| stack.receive(&mut socket, &mut buffer));
    assert_eq!(&buffer[..count.expect("receive")], b"pong");
    let _ = blocked;

    drop(peer);
    let (closed, _) = until_ready(|| stack.receive(&mut socket, &mut buffer));
    assert_eq!(
        closed.expect_err("the peer closed").kind(),
        TcpErrorKind::PipeClosed
    );
    stack.close(socket).expect("close");
}

/// @relation(SPH-HOST-011, scope=function, role=Verifies)
#[test]
fn connect_to_a_closed_port_fails_without_blocking() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address: SocketAddr = listener.local_addr().expect("address");
    drop(listener);
    let mut stack = HostTcpStack::new();
    let mut socket = stack.socket().expect("socket");
    let started = Instant::now();
    let first = stack.connect(&mut socket, address);
    assert!(
        started.elapsed() < Duration::from_millis(50),
        "a connect returns at once"
    );
    let (result, _) = match first {
        Err(nb::Error::WouldBlock) => until_ready(|| stack.connect(&mut socket, address)),
        Ok(()) => panic!("nothing listens on the port"),
        Err(nb::Error::Other(error)) => (Err(error), 0),
    };
    assert_eq!(result.expect_err("refused").kind(), TcpErrorKind::Other);
}
