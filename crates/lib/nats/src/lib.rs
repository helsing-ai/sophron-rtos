// @relation(SPH-LIB-MSG-001, SPH-LIB-MSG-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A sans-IO NATS client for Sophron QM tasks.
//!
//! The client does no input or output (SPH-LIB-MSG-002). The task gives it received bytes with
//! [`Client::receive`], and the client writes the bytes to send into a buffer that the task supplies.
//! Time is a parameter. The client is `no_std` and does not allocate, so it runs in a Sophron QM task
//! on the host and on a target. It runs only in QM tasks (SPH-LIB-MSG-001).
//!
//! # Use
//!
//! 1. Create a [`Client`] with a reply-subject prefix that is unique to it.
//! 2. Call [`Client::transport_connected`] when the TCP connection opens.
//! 3. Give each received chunk to [`Client::receive`]. The client reports each [`Event`] through a
//!    closure.
//! 4. Send the bytes of [`Client::take_output`] on the connection.
//! 5. After [`Event::Connected`], call [`Client::publish`], [`Client::subscribe`] and
//!    [`Client::request`]. Give the time to [`Client::request`] and [`Client::expire`], and use
//!    [`Client::next_deadline`] for the timer of the task.
//! 6. Call [`Client::transport_closed`] when the connection closes.
//!
//! A subject is refused when it is empty, longer than [`MAX_SUBJECT`] or holds white space
//! (SPH-LIB-MSG-004). A payload is at most [`MAX_PAYLOAD`] bytes. The tables of subscriptions and open
//! requests are of fixed size: [`MAX_SUBSCRIPTIONS`] and [`MAX_REQUESTS`].
//!
//! # Example
//!
//! Connect with scripted server bytes, then publish.
//!
//! ```rust
//! use hs_sophron_nats::{Client, ClientError, Event, State};
//!
//! fn main() -> Result<(), ClientError> {
//!     let mut client = Client::new(b"_INBOX.example")?;
//!     client.transport_connected();
//!
//!     // The server sends INFO, and the client answers with CONNECT and PING.
//!     client.receive(b"INFO {\"server_id\":\"x\"}\r\n", |_| {});
//!     let mut out = [0u8; 512];
//!     let sent = client.take_output(&mut out);
//!     assert!(out.starts_with(b"CONNECT"));
//!     assert!(sent > 0);
//!
//!     // The server answers PONG, and the connection is up.
//!     let mut connected = false;
//!     client.receive(b"PONG\r\n", |event| connected = event == Event::Connected);
//!     assert!(connected);
//!     assert_eq!(client.state(), State::Connected);
//!
//!     client.publish(b"flight.status", b"", b"ok")?;
//!     let sent = client.take_output(&mut out);
//!     assert_eq!(out.get(..sent), Some(&b"PUB flight.status 2\r\nok\r\n"[..]));
//!     Ok(())
//! }
//! ```
//!
//! For the protocol exchanges of a client, see `crates/lib/nats/tests/client.rs`.
//!
//! # Requirements
//!
//! SPH-LIB-MSG-001 and SPH-LIB-MSG-002. The client cites SPH-LIB-MSG-003 to SPH-LIB-MSG-007 at the
//! functions that implement them.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

mod client;
mod parser;
mod writer;

pub use client::{Client, ClientError, Event, MAX_REQUESTS, MAX_SUBSCRIPTIONS, RequestId, State};
pub use parser::{MAX_LINE, MAX_PAYLOAD, MAX_SUBJECT, ParseError};
