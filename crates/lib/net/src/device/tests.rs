// @relation(SPH-LIB-NET-002, SPH-LIB-NET-001, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure"
)]
use super::*;
use smoltcp::iface::{Config, Interface, SocketSet, SocketStorage};
use smoltcp::socket::udp;
use smoltcp::wire::{EthernetAddress, IpCidr, Ipv4Address};
use std::collections::VecDeque;

const BOARD_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x4E, 0x45, 0x4D];
const HOST_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];

/// The receive part of the fake device: the frames that the test gives.
#[derive(Default)]
struct FakeRx(VecDeque<Vec<u8>>);

/// The transmit part of the fake device: each sent frame, and a number of free buffers.
#[derive(Default)]
struct FakeTx {
    sent: Vec<Vec<u8>>,
    free: usize,
}

impl Receive for FakeRx {
    fn has_frame(&mut self) -> bool {
        !self.0.is_empty()
    }

    fn receive<R, F: FnOnce(&[u8]) -> R>(&mut self, f: F) -> Result<R, F> {
        match self.0.pop_front() {
            Some(frame) => Ok(f(&frame)),
            None => Err(f),
        }
    }
}

impl Transmit for FakeTx {
    fn can_send(&mut self) -> bool {
        self.free > 0
    }

    fn send<R, F: FnOnce(&mut [u8]) -> R>(&mut self, len: usize, f: F) -> Result<R, F> {
        if self.free == 0 || len > MAX_FRAME {
            return Err(f);
        }
        let mut frame = vec![0; len];
        let value = f(&mut frame);
        self.sent.push(frame);
        Ok(value)
    }
}

#[derive(Default)]
struct Fake {
    rx: FakeRx,
    tx: FakeTx,
}

impl FrameDevice for Fake {
    type Rx = FakeRx;
    type Tx = FakeTx;

    fn parts(&mut self) -> (&mut FakeRx, &mut FakeTx) {
        (&mut self.rx, &mut self.tx)
    }
}

/// The Internet checksum of `bytes` (RFC 1071).
fn checksum(bytes: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for pair in bytes.chunks(2) {
        let word = u32::from(pair[0]) << 8 | u32::from(*pair.get(1).unwrap_or(&0));
        sum += word;
    }
    while sum > 0xFFFF {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// An Ethernet frame from the host to `destination` with `ethertype` and `payload`.
fn ethernet(destination: [u8; 6], ethertype: u16, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::new();
    frame.extend_from_slice(&destination);
    frame.extend_from_slice(&HOST_MAC);
    frame.extend_from_slice(&ethertype.to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

/// An IPv4 packet from 192.168.77.1 to 192.168.77.2 with `protocol` and `payload`.
fn ipv4(protocol: u8, payload: &[u8]) -> Vec<u8> {
    let length = (20 + payload.len()) as u16;
    let mut header = vec![0x45, 0, 0, 0, 0, 1, 0, 0, 64, protocol, 0, 0];
    header[2..4].copy_from_slice(&length.to_be_bytes());
    header.extend_from_slice(&[192, 168, 77, 1, 192, 168, 77, 2]);
    let sum = checksum(&header);
    header[10..12].copy_from_slice(&sum.to_be_bytes());
    header.extend_from_slice(payload);
    header
}

fn arp_request() -> Vec<u8> {
    let mut arp = vec![0, 1, 8, 0, 6, 4, 0, 1];
    arp.extend_from_slice(&HOST_MAC);
    arp.extend_from_slice(&[192, 168, 77, 1]);
    arp.extend_from_slice(&[0; 6]);
    arp.extend_from_slice(&[192, 168, 77, 2]);
    ethernet([0xFF; 6], 0x0806, &arp)
}

fn echo_request(data: &[u8]) -> Vec<u8> {
    let mut icmp = vec![8, 0, 0, 0, 0x12, 0x34, 0, 1];
    icmp.extend_from_slice(data);
    let sum = checksum(&icmp);
    icmp[2..4].copy_from_slice(&sum.to_be_bytes());
    ethernet(BOARD_MAC, 0x0800, &ipv4(1, &icmp))
}

fn udp_datagram(port: u16, data: &[u8]) -> Vec<u8> {
    let length = (8 + data.len()) as u16;
    let mut udp = Vec::new();
    udp.extend_from_slice(&40000u16.to_be_bytes());
    udp.extend_from_slice(&port.to_be_bytes());
    udp.extend_from_slice(&length.to_be_bytes());
    udp.extend_from_slice(&[0, 0]);
    udp.extend_from_slice(data);
    ethernet(BOARD_MAC, 0x0800, &ipv4(17, &udp))
}

/// The interface, the socket set with a UDP echo socket on port 7, and the device.
struct Stack {
    iface: Interface,
    sockets: SocketSet<'static>,
    handle: smoltcp::iface::SocketHandle,
    device: SmoltcpDevice<Fake>,
}

impl Stack {
    fn new(free: usize) -> Stack {
        let mut device = SmoltcpDevice::new(Fake::default());
        device.frames().tx.free = free;
        let config = Config::new(EthernetAddress(BOARD_MAC).into());
        let mut iface = Interface::new(config, &mut device, Instant::from_millis(0));
        iface.update_ip_addrs(|addresses| {
            addresses
                .push(IpCidr::new(Ipv4Address::new(192, 168, 77, 2).into(), 24))
                .unwrap();
        });
        let storage: &'static mut [SocketStorage<'static>] =
            Box::leak(Box::new([SocketStorage::EMPTY]));
        let mut sockets = SocketSet::new(storage);
        let buffer = || {
            udp::PacketBuffer::new(
                Vec::leak(vec![udp::PacketMetadata::EMPTY; 4]),
                Vec::leak(vec![0u8; 4096]),
            )
        };
        let mut socket = udp::Socket::new(buffer(), buffer());
        socket.bind(7).unwrap();
        let handle = sockets.add(socket);
        Stack {
            iface,
            sockets,
            handle,
            device,
        }
    }

    /// Gives the interface one frame, polls it, and serves the echo socket.
    fn deliver(&mut self, frame: Vec<u8>) -> Vec<Vec<u8>> {
        self.device.frames().rx.0.push_back(frame);
        let now = Instant::from_millis(1);
        self.iface.poll(now, &mut self.device, &mut self.sockets);
        let socket = self.sockets.get_mut::<udp::Socket>(self.handle);
        let mut data = [0u8; 2048];
        while let Ok((len, meta)) = socket.recv_slice(&mut data) {
            socket.send_slice(&data[..len], meta.endpoint).unwrap();
        }
        self.iface.poll(now, &mut self.device, &mut self.sockets);
        std::mem::take(&mut self.device.frames().tx.sent)
    }
}

/// @relation(SPH-LIB-NET-002, scope=function, role=Verifies)
#[test]
fn an_arp_request_for_the_address_is_answered() {
    let mut stack = Stack::new(4);
    let sent = stack.deliver(arp_request());
    assert_eq!(sent.len(), 1, "{sent:02x?}");
    let reply = &sent[0];
    assert_eq!(reply[0..6], HOST_MAC);
    assert_eq!(reply[12..14], [0x08, 0x06]);
    assert_eq!(reply[20..22], [0, 2], "an ARP reply");
    assert_eq!(reply[22..28], BOARD_MAC);
    assert_eq!(reply[28..32], [192, 168, 77, 2]);
}

/// @relation(SPH-LIB-NET-002, scope=function, role=Verifies)
#[test]
fn an_echo_request_is_answered_with_its_data() {
    let mut stack = Stack::new(4);
    stack.deliver(arp_request());
    let sent = stack.deliver(echo_request(b"Sophron!"));
    assert_eq!(sent.len(), 1, "{sent:02x?}");
    let reply = &sent[0];
    assert_eq!(reply[12..14], [0x08, 0x00]);
    assert_eq!(reply[23], 1, "ICMP");
    assert_eq!(reply[30..34], [192, 168, 77, 1]);
    assert_eq!(reply[34], 0, "an echo reply");
    assert_eq!(
        reply[38..42],
        [0x12, 0x34, 0, 1],
        "the identifier and the sequence"
    );
    assert_eq!(&reply[42..], b"Sophron!");
}

/// @relation(SPH-LIB-NET-002, scope=function, role=Verifies)
#[test]
fn a_udp_datagram_to_port_7_comes_back_to_its_sender() {
    let mut stack = Stack::new(4);
    stack.deliver(arp_request());
    let sent = stack.deliver(udp_datagram(7, b"ping"));
    assert_eq!(sent.len(), 1, "{sent:02x?}");
    let reply = &sent[0];
    assert_eq!(reply[23], 17, "UDP");
    assert_eq!(reply[34..36], [0, 7], "from port 7");
    assert_eq!(
        reply[36..38],
        40000u16.to_be_bytes(),
        "to the port of the sender"
    );
    assert_eq!(&reply[42..], b"ping");
}

/// @relation(SPH-LIB-NET-002, scope=function, role=Verifies)
#[test]
fn a_datagram_to_another_port_gets_no_echo() {
    let mut stack = Stack::new(4);
    stack.deliver(arp_request());
    let sent = stack.deliver(udp_datagram(9, b"ping"));
    assert!(sent.iter().all(|frame| frame[23] != 17), "{sent:02x?}");
}

/// @relation(SPH-LIB-NET-001, SPH-LIB-NET-002, scope=function, role=Verifies)
#[test]
fn a_received_frame_waits_while_no_transmit_buffer_is_free() {
    let mut stack = Stack::new(0);
    let sent = stack.deliver(arp_request());
    assert!(sent.is_empty());
    assert_eq!(stack.device.lost(), 0);
    assert_eq!(stack.device.frames().rx.0.len(), 1, "the frame waits");
    stack.device.frames().tx.free = 1;
    stack.iface.poll(
        Instant::from_millis(2),
        &mut stack.device,
        &mut stack.sockets,
    );
    assert_eq!(
        stack.device.frames().tx.sent.len(),
        1,
        "the answer goes out"
    );
    assert_eq!(stack.device.lost(), 0);
}

/// @relation(SPH-LIB-NET-002, scope=function, role=Verifies)
#[test]
fn a_token_with_no_frame_or_buffer_gives_an_empty_frame_and_counts_a_lost_frame() {
    use smoltcp::phy::{RxToken as _, TxToken as _};
    let mut fake = Fake::default();
    let len = RxToken(&mut fake.rx).consume(|frame| frame.len());
    assert_eq!(len, 0);
    let mut discard = [0u8; MAX_FRAME];
    let mut lost = 0;
    let token = TxToken {
        tx: &mut fake.tx,
        discard: &mut discard,
        lost: &mut lost,
    };
    assert_eq!(token.consume(60, |buffer| buffer.len()), 60);
    assert_eq!(lost, 1);
}
