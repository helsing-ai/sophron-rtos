// @relation(DEMO-NUCLEO-H7-007, DEMO-NUCLEO-H7-008, DEMO-NUCLEO-H7-009, DEMO-NUCLEO-H7-010, DEMO-NUCLEO-H7-011, DEMO-NUCLEO-H7-012, DEMO-S32K3-007, DEMO-S32K3-008, DEMO-S32K3-009, DEMO-S32K3-010, DEMO-S32K3-011, DEMO-S32K3-012, SPH-PORT-092, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// The image of the network task `net`, which the NUCLEO-H753ZI and the FRDM-A-S32K358
// demonstrations include in their module `image`. The task owns `eth`, its interrupt and one DMA
// buffer. It brings up the PHY at MDIO address 0 when the PHY is one of the parts of `PHY_PARTS`,
// advertises the link of the board only, and runs smoltcp with the MAC address from the device ID
// and the IPv4 address of the manifest. smoltcp answers ARP and each ICMP echo request, and a UDP
// socket on port 7 sends each datagram back to its sender. The console shows the start and each
// change of the link.
//
// The including file gives `BUS_HZ`, the bus clock of the MAC from its chip layer, and `PHY_PARTS`,
// the PHY parts of its board. The interrupt, the link and the address come from the start code that
// the build tool writes from the manifest and the board, so the task holds no fact of a board.
//
// A failure of the MAC or of the PHY ends the task with a console line. The supervisor restarts it,
// and the task resets the MAC at its start.

#[allow(
    dead_code,
    reason = "the declarations of the whole system; each task uses part"
)]
mod declarations {
    include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
}
use declarations::*;
include!(concat!(env!("OUT_DIR"), "/start_net.rs"));

use embedded_io::Write;
use hs_sophron_device_cores::phy::{Abilities, Event, Identity, Mdio, Phy};
use hs_sophron_dwc_eqos::{Config, Eqos, Link};
use hs_sophron_io::RemoteWriter;
use hs_sophron_net::smoltcp::iface::{self, Interface, SocketSet, SocketStorage};
use hs_sophron_net::smoltcp::socket::udp;
use hs_sophron_net::smoltcp::time::Instant;
use hs_sophron_net::smoltcp::wire::{EthernetAddress, IpCidr, Ipv4Address};
use hs_sophron_net::{SmoltcpDevice, mac_address};
use hs_sophron_task::{Received, Start, Sys, Task, Timer};
use hs_sophron_task_rt::{DmaBuffer, Region};

type Mac = Eqos<Region, DmaBuffer>;

/// The MDIO address of the PHY: the straps of each board pull its address bits low
/// (BOARD-NUCLEO-H7-010, BOARD-FRDM-S32K3-007).
const PHY_ADDRESS: u8 = 0;
/// The UDP echo port (RFC 862).
const ECHO_PORT: u16 = 7;
/// The interval of the PHY poll while the link is down.
const PHY_DOWN_US: u64 = 50_000;
/// The interval of the PHY poll while the link is up: the PHY interrupt does not reach the
/// processor.
const PHY_UP_US: u64 = 1_000_000;
/// The polls that the reset of the PHY may take: 1 s at [`PHY_DOWN_US`].
const PHY_RESET_POLLS: u32 = 20;
/// The largest UDP payload in one Ethernet frame: 1500 bytes less the IPv4 and UDP headers.
const UDP_PAYLOAD: usize = 1472;

/// The MDIO bus of the MAC, for the PHY core.
struct Bus<'a>(&'a mut Mac);

impl Mdio for Bus<'_> {
    type Error = hs_sophron_dwc_eqos::Error;

    fn read(&mut self, phy: u8, register: u8) -> Result<u16, Self::Error> {
        self.0.mdio_read(phy, register)
    }

    fn write(&mut self, phy: u8, register: u8, value: u16) -> Result<(), Self::Error> {
        self.0.mdio_write(phy, register, value)
    }
}

/// Gives the one ability that the PHY advertises: the link of the board (DEMO-NUCLEO-H7-012,
/// DEMO-S32K3-012).
fn abilities_of(link: Link) -> Abilities {
    match (link.fast, link.full_duplex) {
        (true, true) => Abilities::TX100_FULL,
        (true, false) => Abilities::TX100_HALF,
        (false, true) => Abilities::T10_FULL,
        (false, false) => Abilities::T10_HALF,
    }
}

/// Writes `value` into `out` at `length` when it has room, and gives the new length.
fn put(out: &mut [u8], length: usize, value: u8) -> usize {
    let Some(slot) = out.get_mut(length) else {
        return length;
    };
    *slot = value;
    length + 1
}

/// Writes `bytes` as hexadecimal digits separated by `separator` into `out`, and gives the
/// number of bytes written.
fn hex(bytes: &[u8], separator: u8, out: &mut [u8]) -> usize {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut length = 0;
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 {
            length = put(out, length, separator);
        }
        length = put(out, length, DIGITS[usize::from(byte >> 4)]);
        length = put(out, length, DIGITS[usize::from(byte & 0xF)]);
    }
    length
}

/// Writes `value` as decimal digits with no leading zero into `out` at `length`, and gives the new
/// length.
fn decimal(out: &mut [u8], length: usize, value: u8) -> usize {
    let mut length = length;
    if value >= 100 {
        length = put(out, length, b'0' + value / 100);
    }
    if value >= 10 {
        length = put(out, length, b'0' + (value / 10) % 10);
    }
    put(out, length, b'0' + value % 10)
}

/// Writes the IPv4 address and the prefix length as `a.b.c.d/p` into `out`, and gives the number of
/// bytes written.
fn address_text(address: [u8; 4], prefix: u8, out: &mut [u8]) -> usize {
    let mut length = 0;
    for (index, byte) in address.iter().enumerate() {
        if index > 0 {
            length = put(out, length, b'.');
        }
        length = decimal(out, length, *byte);
    }
    length = put(out, length, b'/');
    decimal(out, length, prefix)
}

/// Writes the line of the start: the MAC address, the IPv4 address and the prefix length that the
/// task uses from the manifest, and the PHY part that it found (DEMO-NUCLEO-H7-011,
/// DEMO-S32K3-011).
fn report_start<W: Write>(console: &mut W, mac: &[u8; 6], part: Identity) {
    let mut text = [0u8; 17];
    let length = hex(mac, b':', &mut text);
    let _ = console.write_all(b"net: MAC ");
    let _ = console.write_all(&text[..length]);
    let mut address = [0u8; 18];
    let length = address_text(ids::NETWORK_ADDRESS, ids::NETWORK_PREFIX, &mut address);
    let _ = console.write_all(b", ");
    let _ = console.write_all(&address[..length]);
    let _ = console.write_all(b" from the manifest, PHY ");
    let _ = console.write_all(part.name.as_bytes());
    let _ = console.write_all(b"\n");
}

/// Writes the line of a change of the link (DEMO-NUCLEO-H7-011, DEMO-S32K3-011).
fn report_link<W: Write>(console: &mut W, link: Option<Link>) {
    let Some(link) = link else {
        let _ = console.write_all(b"net: link down\n");
        return;
    };
    let speed: &[u8] = if link.fast { b"100" } else { b"10" };
    let duplex: &[u8] = if link.full_duplex { b"full" } else { b"half" };
    let _ = console.write_all(b"net: link up, ");
    let _ = console.write_all(speed);
    let _ = console.write_all(b" Mbit/s, ");
    let _ = console.write_all(duplex);
    let _ = console.write_all(b" duplex\n");
}

/// Ends the task with a console line. The supervisor restarts it.
fn fail<W: Write>(console: &mut W, message: &[u8]) {
    let _ = console.write_all(b"net: ");
    let _ = console.write_all(message);
    let _ = console.write_all(b"\n");
}

/// The time of smoltcp, from the clock of the kernel.
fn now<S: Sys>(sys: &S) -> Instant {
    Instant::from_micros(i64::try_from(sys.now_us()).unwrap_or(i64::MAX))
}

/// Starts the MAC with the MAC address from the device ID and the link of the board, and starts the
/// PHY. Gives `None` after the console line of a failure.
fn start_link<S: Sys, W: Write>(
    sys: &S,
    peripherals: NetPeripherals,
    console: &mut W,
) -> Option<(Mac, Phy, [u8; 6])> {
    let Some(id) = sys.device_id() else {
        fail(console, b"no device ID");
        return None;
    };
    let mac = mac_address(&id);
    let link = Link {
        fast: peripherals.eth_link_speed_mbps == 100,
        full_duplex: peripherals.eth_link_full_duplex,
    };
    let config = Config {
        bus_hz: super::BUS_HZ,
        mac,
        link,
    };
    // The software reset of the MAC clears each interrupt enable and each status flag that an
    // earlier run of the task left, before the task unmasks the interrupt (SPH-PORT-092).
    let Ok(mut eqos) = Eqos::new(peripherals.eth, peripherals.eth_frames, config) else {
        fail(console, b"the MAC did not start: no reference clock");
        return None;
    };
    let phy = Phy::start(
        &mut Bus(&mut eqos),
        PHY_ADDRESS,
        super::PHY_PARTS,
        abilities_of(link),
        PHY_RESET_POLLS,
    );
    let Ok(phy) = phy else {
        fail(console, b"no accepted PHY at MDIO address 0");
        return None;
    };
    Some((eqos, phy, mac))
}

/// Creates the smoltcp interface with the MAC address and the IPv4 address of the manifest.
fn start_interface<S: Sys>(sys: &S, device: &mut SmoltcpDevice<Mac>, mac: [u8; 6]) -> Interface {
    let mut config = iface::Config::new(EthernetAddress(mac).into());
    config.random_seed = sys.now_us();
    let mut iface = Interface::new(config, device, now(sys));
    let [a, b, c, d] = ids::NETWORK_ADDRESS;
    iface.update_ip_addrs(|addresses| {
        let address = IpCidr::new(Ipv4Address::new(a, b, c, d).into(), ids::NETWORK_PREFIX);
        let _ = addresses.push(address);
    });
    iface
}

/// The PHY, the MAC under smoltcp, and the UDP echo socket.
struct Station<'a> {
    phy: Phy,
    device: SmoltcpDevice<Mac>,
    iface: Interface,
    sockets: SocketSet<'a>,
    echo: iface::SocketHandle,
}

impl Station<'_> {
    /// Polls the PHY when its poll is due, and reports a change of the link (DEMO-NUCLEO-H7-011,
    /// DEMO-S32K3-011). Gives the time of the next poll, or `None` after the console line of a
    /// failure.
    fn poll_phy<S: Sys, W: Write>(&mut self, sys: &S, due: u64, console: &mut W) -> Option<u64> {
        if sys.now_us() < due {
            return Some(due);
        }
        let Ok(event) = self.phy.poll(&mut Bus(self.device.frames())) else {
            fail(console, b"the PHY failed");
            return None;
        };
        if let Event::Up(link) = event {
            let link = Link {
                fast: link.fast,
                full_duplex: link.full_duplex,
            };
            self.device.frames().set_link(link);
            report_link(console, Some(link));
        }
        if event == Event::Down {
            report_link(console, None);
        }
        let interval = if self.phy.link().is_some() {
            PHY_UP_US
        } else {
            PHY_DOWN_US
        };
        Some(sys.now_us().saturating_add(interval))
    }

    /// Moves the frames: smoltcp answers ARP and ICMP echo, and the UDP socket sends each
    /// datagram back to its sender (DEMO-NUCLEO-H7-009, DEMO-NUCLEO-H7-010, DEMO-S32K3-009,
    /// DEMO-S32K3-010).
    fn exchange<S: Sys>(&mut self, sys: &S, buffer: &mut [u8]) {
        let _ = self
            .iface
            .poll(now(sys), &mut self.device, &mut self.sockets);
        let socket = self.sockets.get_mut::<udp::Socket>(self.echo);
        while let Ok((length, meta)) = socket.recv_slice(buffer) {
            let reply = buffer.get(..length).unwrap_or(&[]);
            let _ = socket.send_slice(reply, meta.endpoint);
        }
        let _ = self
            .iface
            .poll(now(sys), &mut self.device, &mut self.sockets);
        self.device.frames().commit();
    }

    /// The time at which smoltcp next needs a poll.
    fn next_poll<S: Sys>(&mut self, sys: &S) -> u64 {
        let delay = self
            .iface
            .poll_delay(now(sys), &self.sockets)
            .map_or(u64::MAX, |delay| delay.total_micros());
        sys.now_us().saturating_add(delay)
    }
}

/// Serves the network until the MAC or the PHY fails. `irq` is the interrupt of `eth` and its
/// notification bit, from the manifest.
fn serve<S: Sys, W: Write>(
    sys: &S,
    timer: &mut Timer<S>,
    station: &mut Station<'_>,
    console: &mut W,
    irq: (u8, u32),
) {
    let (irq, irq_bit) = irq;
    let mut echo_buffer = [0u8; UDP_PAYLOAD];
    let mut phy_due = sys.now_us();
    sys.unmask_irq(irq);
    // HA-ALLOW(HA-BOUNDED-LOOP): the task serves the network for as long as the system runs.
    loop {
        let Some(due) = station.poll_phy(sys, phy_due, console) else {
            return;
        };
        phy_due = due;
        if station.device.frames().service().is_err() {
            return fail(console, b"fatal bus error of the DMA");
        }
        station.exchange(sys, &mut echo_buffer);
        timer.arm(station.next_poll(sys).min(phy_due));
        sys.unmask_irq(irq);
        let Received::Notified(_) = sys.recv(irq_bit | timer.bit(), false) else {
            continue;
        };
    }
}

pub struct Net;

impl Task for Net {
    type Handles = hs_sophron_task_rt::TaskHandles<NetHandles, NetPeripherals>;

    fn run<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        handles: hs_sophron_task_rt::TaskHandles<NetHandles, NetPeripherals>,
    ) {
        let mut console = RemoteWriter::new(sys, ids::CONSOLE);
        let Some(irq) = handles.peripherals.eth_irq else {
            return fail(&mut console, b"the manifest gives no interrupt of eth");
        };
        let Some((eqos, phy, mac)) = start_link(sys, handles.peripherals, &mut console) else {
            return;
        };
        report_start(&mut console, &mac, phy.part());
        let mut device = SmoltcpDevice::new(eqos);
        let iface = start_interface(sys, &mut device, mac);
        let mut rx_meta = [udp::PacketMetadata::EMPTY; 4];
        let mut tx_meta = [udp::PacketMetadata::EMPTY; 4];
        let mut rx_payload = [0u8; 2 * UDP_PAYLOAD];
        let mut tx_payload = [0u8; 2 * UDP_PAYLOAD];
        let mut socket = udp::Socket::new(
            udp::PacketBuffer::new(&mut rx_meta[..], &mut rx_payload[..]),
            udp::PacketBuffer::new(&mut tx_meta[..], &mut tx_payload[..]),
        );
        if socket.bind(ECHO_PORT).is_err() {
            return fail(&mut console, b"the UDP echo socket did not bind");
        }
        let mut storage = [SocketStorage::EMPTY];
        let mut sockets = SocketSet::new(&mut storage[..]);
        let echo = sockets.add(socket);
        let mut station = Station {
            phy,
            device,
            iface,
            sockets,
            echo,
        };
        serve(sys, &mut timer, &mut station, &mut console, irq);
    }
}
