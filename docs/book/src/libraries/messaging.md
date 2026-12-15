<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Messaging

This page describes the messaging crate: the NATS client `hs-sophron-nats`.

| Crate | Profile | Features | Requirements |
| --- | --- | --- | --- |
| `hs-sophron-nats` | `qm` | none | SPH-LIB-MSG-001 to SPH-LIB-MSG-007, SPH-LIB-MSG-010 |

The requirement document is `docs/requirements/libraries/70-messaging.sdoc`, with the prefix
`SPH-LIB-MSG`.

## Messaging is off the safety path

The messaging crates run only in QM tasks (SPH-LIB-MSG-001). A safety task does not depend on a
messaging crate. Data from a message reaches a safety task only as a fixed-layout value in a request,
and the safety task checks each field.

A messaging task reaches the network only through a network driver task (SPH-LIB-MSG-010,
SPH-PORT-033). It uses only the task interface, its cell handles and `no_std` crates. In
`hs-sophron-io`, the module `net` gives the client side of the network driver task.

The client sends no credential and checks no peer. The integrator authenticates each peer that can
change the unit, or shows that only an authenticated peer reaches that function (SPH-AC-061).

## `hs-sophron-nats`

The crate is a sans-IO NATS client (SPH-LIB-MSG-002). It is `no_std`, does not allocate and does not
use `async`. It does no input or output:

- The task gives the received bytes to `Client::receive`, in pieces of any size.
- The client writes the bytes to send into its output. The task takes them with
  `Client::take_output` into a buffer that it supplies.
- A time is a parameter.

`Client::new(inbox)` creates a client with the subject prefix of its inbox. The client has these
operations:

| Operation | Function | Requirement |
| --- | --- | --- |
| `transport_connected()` | Starts a new connection after the transport connected. | SPH-LIB-MSG-003 |
| `transport_closed()` | Records that the transport closed. | SPH-LIB-MSG-003 |
| `receive(bytes, on_event)` | Parses received bytes, and calls `on_event` for each `Event`. | SPH-LIB-MSG-006 |
| `take_output(out)` | Gives the bytes to send. | SPH-LIB-MSG-002 |
| `publish(subject, reply, payload)` | Writes a `PUB` command. | SPH-LIB-MSG-004 |
| `subscribe(subject, tag)` | Adds a subscription with a caller tag. | SPH-LIB-MSG-005 |
| `request(subject, payload, now_us, timeout_us)` | Sends a request with a reply subject in the inbox, and gives a `RequestId`. | SPH-LIB-MSG-007 |
| `expire(now_us, on_timeout)` | Removes each request whose deadline has passed. | SPH-LIB-MSG-007 |
| `next_deadline()` | Gives the earliest request deadline, for the task timer. | SPH-LIB-MSG-007 |
| `state()` | Gives the `State`. | SPH-LIB-MSG-003 |

After the first `INFO` line, the client sends one `CONNECT` line and a `PING`. It reports
`Event::Connected` when the `PONG` arrives (SPH-LIB-MSG-003). After a new connection, it sends a
`SUB` command for each subscription again (SPH-LIB-MSG-005). When the client has sent the `CONNECT`
line, `subscribe` also writes the `SUB` command of the new subscription, before or after the `PONG`.
A subscription that `subscribe` refuses takes no place in the table, and no `SUB` command goes out
for it (SPH-LIB-MSG-011). The client answers each `PING` with a `PONG`.

An `Event` is one of these:

| Event | Meaning |
| --- | --- |
| `Connected` | The server accepted the connection. |
| `Message { tag, subject, reply, payload }` | A message for the subscription with the caller tag `tag`. |
| `Reply { request, payload }` | The reply to an open request. |
| `ProtocolError(error)` | The received bytes broke the protocol. The client is disconnected. |
| `ServerError` | The server sent `-ERR`. The client is disconnected. |

The crate gives its limits as constants:

| Constant | Limit |
| --- | --- |
| `MAX_SUBJECT` | The length of a subject, in bytes. |
| `MAX_LINE` | The length of a received protocol line, in bytes. |
| `MAX_PAYLOAD` | The length of a payload, in bytes. |
| `MAX_SUBSCRIPTIONS` | The subscriptions that one client holds. |
| `MAX_REQUESTS` | The open requests that one client holds. |

`publish` refuses a subject that is empty, longer than `MAX_SUBJECT`, or holds white space, with
`ClientError::BadSubject`.

## Usage

A QM task uses the client as this example shows:

```rust,ignore
use hs_sophron_nats::{Client, Event};

let mut client = Client::new(b"_INBOX.sophron.gateway").expect("valid inbox");
client.subscribe(SENSOR_GET_LATEST_SUBJECT.as_bytes(), TAG_GET_LATEST)?;
client.transport_connected();

// For each piece of bytes from the network driver task:
client.receive(&chunk[..count], |event| {
    if let Event::Message { tag, reply, payload, .. } = event {
        // Keep the message, and answer it after the call.
    }
});

// Answer a request:
client.publish(reply, b"", &answer)?;

// Give the bytes to send to the network driver task:
let len = client.take_output(&mut outgoing);
```

## Related pages

- [Libraries overview](overview.md)
- [Demonstrations](../demos/demos.md)
