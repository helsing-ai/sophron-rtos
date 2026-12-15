// @relation(SPH-DRV-DWC2-001, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the DWC2 device driver against a model of the core: the initialisation, the FIFO plan,
//! a SETUP packet, OUT and IN transfers, a stall and a USB reset.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_dwc2_usb::registers::*;
use hs_sophron_dwc2_usb::{Config, Dwc2Bus, Registers};
use std::collections::{BTreeMap, VecDeque};
use usb_device::bus::{PollResult, UsbBus};
use usb_device::endpoint::{EndpointAddress, EndpointType};
use usb_device::{UsbDirection, UsbError};

const CONFIG: Config = Config {
    fifo_words: 1024,
    endpoints: 9,
    turnaround: 9,
    vbus_detect: false,
};

/// The configuration of a board that connects VBUS to the sensing input of the core.
const SENSING: Config = Config {
    vbus_detect: true,
    ..CONFIG
};

/// A model of the core: a register file, the words that the receive FIFO pops, and each write.
#[derive(Default)]
struct Core {
    values: BTreeMap<u32, u32>,
    receive: VecDeque<u32>,
    writes: Vec<(u32, u32)>,
    /// True for a core whose clock or supply does not run: its soft reset never completes.
    stopped: bool,
}

impl Core {
    fn value(&self, offset: u32) -> u32 {
        self.values.get(&offset).copied().unwrap_or(0)
    }

    /// Puts one packet into the receive FIFO: its status, then its data words.
    fn receive(&mut self, endpoint: u32, kind: u32, bytes: &[u8]) {
        let count = u32::try_from(bytes.len()).unwrap();
        let status = endpoint | count << GRXSTS_BCNT_SHIFT | kind << GRXSTS_PKTSTS_SHIFT;
        self.receive.push_back(status);
        for chunk in bytes.chunks(4) {
            let mut word = [0u8; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            self.receive.push_back(u32::from_le_bytes(word));
        }
        let status = self.value(GINTSTS) | GINT_RXFLVL;
        self.values.insert(GINTSTS, status);
    }

    /// Ends the B-session, as the core does when VBUS is no longer valid.
    fn end_session(&mut self) {
        self.values.insert(GOTGINT, GOTGINT_SEDET);
        let status = self.value(GINTSTS) | GINT_OTGINT;
        self.values.insert(GINTSTS, status);
    }

    /// Puts the entry of a completed SETUP stage into the receive FIFO: a status with no data. The
    /// core then clears EPENA of OUT endpoint 0 (RM0433, the SETUP handling).
    fn setup_done(&mut self) {
        self.receive
            .push_back(PKTSTS_SETUP_DONE << GRXSTS_PKTSTS_SHIFT);
        let control = self.value(doepctl(0)) & !EPCTL_EPENA;
        self.values.insert(doepctl(0), control);
        let status = self.value(GINTSTS) | GINT_RXFLVL;
        self.values.insert(GINTSTS, status);
    }

    fn writes_to(&self, offset: u32) -> Vec<u32> {
        self.writes
            .iter()
            .filter(|(at, _)| *at == offset)
            .map(|(_, value)| *value)
            .collect()
    }
}

impl Registers for Core {
    fn read(&mut self, offset: u32) -> u32 {
        if offset == GRSTCTL {
            // The soft reset completes only when the clock of the selected transceiver runs.
            let selected = self.value(GUSBCFG) & GUSBCFG_PHYSEL != 0;
            if self.stopped || !selected {
                return GRSTCTL_AHBIDL | GRSTCTL_CSRST;
            }
            return GRSTCTL_AHBIDL;
        }
        if offset == GRXSTSR {
            return self.receive.front().copied().unwrap_or(0);
        }
        let pops = offset == GRXSTSP || offset == fifo(0);
        if pops {
            let word = self.receive.pop_front().unwrap_or(0);
            if self.receive.is_empty() {
                let status = self.value(GINTSTS) & !GINT_RXFLVL;
                self.values.insert(GINTSTS, status);
            }
            return word;
        }
        let free = (0..9).any(|endpoint| offset == dtxfsts(endpoint));
        if free {
            return 0x40;
        }
        self.value(offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        // A write of 0 to EPENA does not end a transfer; only EPDIS does, and the core then
        // reports EPDISD (RM0433, the IN endpoint disable).
        let in_control = (0..9).find(|e| offset == diepctl(*e));
        if let Some(endpoint) = in_control {
            let enabled = self.value(offset) & EPCTL_EPENA != 0;
            let disables = value & EPCTL_EPDIS != 0;
            let mut kept = value & !EPCTL_EPDIS;
            if enabled && disables {
                kept &= !EPCTL_EPENA;
                let events = self.value(diepint(endpoint)) | EPINT_EPDISD;
                self.values.insert(diepint(endpoint), events);
            } else if enabled {
                kept |= EPCTL_EPENA;
            }
            self.values.insert(offset, kept);
            return;
        }
        if offset == GOTGINT {
            // GINTSTS.OTGINT follows GOTGINT.
            let events = self.value(GOTGINT) & !value;
            self.values.insert(GOTGINT, events);
            if events == 0 {
                let status = self.value(GINTSTS) & !GINT_OTGINT;
                self.values.insert(GINTSTS, status);
            }
            return;
        }
        let clears =
            offset == GINTSTS || (0..9).any(|e| offset == diepint(e) || offset == doepint(e));
        if clears {
            let old = self.value(offset);
            self.values.insert(offset, old & !value);
            return;
        }
        self.values.insert(offset, value);
    }
}

/// The endpoint bits of a data result: OUT data, IN complete, SETUP. Each other result fails the
/// test with its name.
fn data_of(result: PollResult) -> (u16, u16, u16) {
    match result {
        PollResult::Data {
            ep_out,
            ep_in_complete,
            ep_setup,
        } => (ep_out, ep_in_complete, ep_setup),
        PollResult::None => panic!("no event, not data"),
        PollResult::Reset => panic!("a reset, not data"),
        PollResult::Suspend => panic!("a suspend, not data"),
        PollResult::Resume => panic!("a resume, not data"),
    }
}

/// Tells whether a poll gives no event.
fn is_none(result: PollResult) -> bool {
    match result {
        PollResult::None => true,
        PollResult::Data { .. } | PollResult::Reset | PollResult::Suspend | PollResult::Resume => {
            false
        }
    }
}

/// Tells whether a poll gives a suspend.
fn is_suspend(result: PollResult) -> bool {
    match result {
        PollResult::Suspend => true,
        PollResult::Data { .. } | PollResult::None | PollResult::Reset | PollResult::Resume => {
            false
        }
    }
}

/// Tells whether a poll gives a reset.
fn is_reset(result: PollResult) -> bool {
    match result {
        PollResult::Reset => true,
        PollResult::Data { .. } | PollResult::None | PollResult::Suspend | PollResult::Resume => {
            false
        }
    }
}

fn address(number: usize, direction: UsbDirection) -> EndpointAddress {
    EndpointAddress::from_parts(number, direction)
}

/// A bus with control endpoint 0 and one bulk endpoint 1 in each direction, enabled and reset.
fn ready_bus() -> Dwc2Bus<Core> {
    let mut bus = Dwc2Bus::new(Core::default(), CONFIG);
    for direction in [UsbDirection::Out, UsbDirection::In] {
        bus.alloc_ep(direction, None, EndpointType::Control, 64, 0)
            .unwrap();
        bus.alloc_ep(direction, None, EndpointType::Bulk, 64, 0)
            .unwrap();
    }
    bus.enable();
    bus.reset();
    bus
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn enable_makes_a_full_speed_device_and_connects_last() {
    let bus = ready_bus();
    let core = bus.release();
    let config = core.value(GUSBCFG);
    assert_ne!(config & GUSBCFG_FDMOD, 0, "the core is a device");
    assert_ne!(config & GUSBCFG_PHYSEL, 0, "the full-speed transceiver");
    assert_eq!((config & GUSBCFG_TRDT_MASK) >> GUSBCFG_TRDT_SHIFT, 9);
    assert_eq!(
        core.value(GCCFG) & GCCFG_PWRDWN,
        GCCFG_PWRDWN,
        "the transceiver is powered"
    );
    assert_eq!(core.value(DCFG) & 0b11, DCFG_DSPD_FULL);
    assert_eq!(core.value(DCTL) & DCTL_SDIS, 0, "the device is connected");
    let connect = core.writes.iter().rposition(|(at, _)| *at == DCTL).unwrap();
    let fifo = core
        .writes
        .iter()
        .position(|(at, _)| *at == GRXFSIZ)
        .unwrap();
    assert!(
        fifo < connect,
        "the FIFOs are programmed before the device connects"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn the_fifo_plan_fits_the_ram_and_gives_each_in_endpoint_its_fifo() {
    let core = ready_bus().release();
    let receive = core.value(GRXFSIZ);
    let tx0 = core.value(DIEPTXF0);
    let tx1 = core.value(dieptxf(1));
    assert_eq!(
        tx0 & 0xFFFF,
        receive,
        "IN endpoint 0 follows the receive FIFO"
    );
    assert_eq!(
        tx1 & 0xFFFF,
        (tx0 & 0xFFFF) + (tx0 >> 16),
        "IN endpoint 1 follows endpoint 0"
    );
    assert!((tx1 & 0xFFFF) + (tx1 >> 16) <= 1024);
    assert!(
        core.writes_to(dieptxf(2)).is_empty(),
        "no FIFO for an endpoint that is not allocated"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_setup_packet_is_read_as_eight_bytes_on_endpoint_zero() {
    let bus = ready_bus();
    let request = [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00];
    bus.registers_mut(|core| core.receive(0, PKTSTS_SETUP_DATA, &request));
    let (_, _, ep_setup) = data_of(bus.poll());
    assert_eq!(ep_setup, 1);
    let mut buffer = [0u8; 64];
    let length = bus
        .read(address(0, UsbDirection::Out), &mut buffer)
        .unwrap();
    assert_eq!(&buffer[..length], &request);
    let again = bus.read(address(0, UsbDirection::Out), &mut buffer);
    assert_eq!(
        again,
        Err(UsbError::WouldBlock),
        "a packet is read one time"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn an_out_packet_is_read_and_the_endpoint_is_armed_again() {
    let bus = ready_bus();
    bus.registers_mut(|core| core.receive(1, PKTSTS_OUT_DATA, b"hello"));
    let (ep_out, _, _) = data_of(bus.poll());
    assert_eq!(ep_out, 0b10);
    let mut buffer = [0u8; 64];
    let length = bus
        .read(address(1, UsbDirection::Out), &mut buffer)
        .unwrap();
    assert_eq!(&buffer[..length], b"hello");
    let core = bus.release();
    let control = core.value(doepctl(1));
    assert_ne!(
        control & EPCTL_EPENA,
        0,
        "the endpoint is armed for the next packet"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn an_in_packet_is_pushed_into_the_fifo_of_its_endpoint() {
    let bus = ready_bus();
    let sent = bus.write(address(1, UsbDirection::In), b"abcdef").unwrap();
    assert_eq!(sent, 6);
    let core = bus.release();
    let words = core.writes_to(fifo(1));
    assert_eq!(
        words,
        [
            u32::from_le_bytes(*b"abcd"),
            u32::from_le_bytes([b'e', b'f', 0, 0])
        ]
    );
    assert_eq!(core.value(dieptsiz(1)), 1 << EPTSIZ_PKTCNT_SHIFT | 6);
    assert_ne!(core.value(diepctl(1)) & EPCTL_EPENA, 0);
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_busy_in_endpoint_or_a_long_packet_is_refused() {
    let bus = ready_bus();
    bus.write(address(1, UsbDirection::In), b"first").unwrap();
    let busy = bus.write(address(1, UsbDirection::In), b"second");
    assert_eq!(
        busy,
        Err(UsbError::WouldBlock),
        "the first packet has not left"
    );
    let long = bus.write(address(0, UsbDirection::In), &[0u8; 65]);
    assert_eq!(long, Err(UsbError::BufferOverflow));
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_completed_in_transfer_is_reported_one_time() {
    let bus = ready_bus();
    bus.registers_mut(|core| {
        core.values.insert(diepint(1), EPINT_XFRC);
        core.values.insert(GINTSTS, GINT_IEPINT);
    });
    let (_, ep_in_complete, _) = data_of(bus.poll());
    assert_eq!(ep_in_complete, 0b10);
    assert!(is_none(bus.poll()), "the completion is reported one time");
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_stall_is_set_and_cleared_on_its_endpoint() {
    let bus = ready_bus();
    let endpoint = address(1, UsbDirection::In);
    bus.set_stalled(endpoint, true);
    assert!(bus.is_stalled(endpoint));
    assert!(!bus.is_stalled(address(1, UsbDirection::Out)));
    bus.set_stalled(endpoint, false);
    assert!(!bus.is_stalled(endpoint));
    let core = bus.release();
    let stalls: Vec<u32> = core
        .writes_to(diepctl(1))
        .iter()
        .map(|value| value & EPCTL_STALL)
        .collect();
    assert!(stalls.contains(&EPCTL_STALL) && stalls.last() == Some(&0));
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_usb_reset_is_reported_and_the_device_address_is_set() {
    let bus = ready_bus();
    bus.registers_mut(|core| {
        core.values.insert(GINTSTS, GINT_USBRST | GINT_ENUMDNE);
    });
    assert!(is_reset(bus.poll()));
    bus.set_device_address(0x2A);
    let core = bus.release();
    assert_eq!((core.value(DCFG) & DCFG_DAD_MASK) >> DCFG_DAD_SHIFT, 0x2A);
    assert_eq!(
        core.value(GINTSTS) & (GINT_USBRST | GINT_ENUMDNE),
        0,
        "the reset interrupts are cleared"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn one_bus_reset_is_reported_one_time() {
    let bus = ready_bus();
    bus.registers_mut(|core| {
        core.values.insert(GINTSTS, GINT_USBRST);
    });
    assert!(
        is_none(bus.poll()),
        "the start of a bus reset is not reported"
    );
    bus.registers_mut(|core| {
        core.values.insert(GINTSTS, GINT_ENUMDNE);
    });
    assert!(
        is_reset(bus.poll()),
        "the end of the enumeration is reported"
    );
    assert!(is_none(bus.poll()), "the reset is reported one time");
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn an_endpoint_beyond_the_core_is_refused() {
    let mut bus = Dwc2Bus::new(
        Core::default(),
        Config {
            endpoints: 2,
            ..CONFIG
        },
    );
    bus.alloc_ep(UsbDirection::In, None, EndpointType::Bulk, 64, 0)
        .unwrap();
    let full = bus.alloc_ep(UsbDirection::In, None, EndpointType::Bulk, 64, 0);
    assert_eq!(full, Err(UsbError::EndpointOverflow));
    let large = bus.alloc_ep(UsbDirection::Out, None, EndpointType::Bulk, 128, 0);
    assert_eq!(large, Err(UsbError::EndpointMemoryOverflow));
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_packet_waits_in_the_fifo_while_the_last_one_is_not_read() {
    let bus = ready_bus();
    bus.registers_mut(|core| {
        core.receive(1, PKTSTS_OUT_DATA, b"first");
        core.receive(1, PKTSTS_OUT_DATA, b"second");
    });
    let (ep_out, _, _) = data_of(bus.poll());
    assert_eq!(ep_out, 0b10);
    let (ep_out, _, _) = data_of(bus.poll());
    assert_eq!(ep_out, 0b10, "the first packet is still there");
    let mut buffer = [0u8; 64];
    let length = bus
        .read(address(1, UsbDirection::Out), &mut buffer)
        .unwrap();
    assert_eq!(
        &buffer[..length],
        b"first",
        "the second packet did not replace the first"
    );
    let _ = bus.poll();
    let length = bus
        .read(address(1, UsbDirection::Out), &mut buffer)
        .unwrap();
    assert_eq!(&buffer[..length], b"second");
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn the_end_of_a_setup_stage_arms_endpoint_zero_again() {
    let bus = ready_bus();
    bus.registers_mut(|core| {
        core.receive(0, PKTSTS_SETUP_DATA, &[0; 8]);
        core.setup_done();
    });
    let _ = bus.poll();
    let _ = bus.poll();
    let core = bus.release();
    assert_ne!(
        core.value(doepctl(0)) & EPCTL_EPENA,
        0,
        "OUT endpoint 0 takes the next packet"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_new_setup_packet_ends_a_stall_and_flushes_endpoint_zero() {
    let bus = ready_bus();
    bus.set_stalled(address(0, UsbDirection::In), true);
    bus.registers_mut(|core| {
        core.values.insert(dieptsiz(0), 1 << EPTSIZ_PKTCNT_SHIFT);
        core.receive(0, PKTSTS_SETUP_DATA, &[0; 8]);
    });
    let _ = bus.poll();
    assert!(
        !bus.is_stalled(address(0, UsbDirection::In)),
        "a SETUP packet ends the stall"
    );
    let core = bus.release();
    let flush = GRSTCTL_TXFFLSH;
    let flushed = core
        .writes_to(GRSTCTL)
        .iter()
        .any(|value| value & flush != 0 && (value >> GRSTCTL_TXFNUM_SHIFT) & 0x1F == 0);
    assert!(flushed, "the transmit FIFO of endpoint 0 is flushed");
}

/// A bus with endpoint 0 and bulk endpoint 1 in each direction, enabled but not yet reset.
fn enabled_bus(core: Core) -> Dwc2Bus<Core> {
    enabled_bus_with(core, CONFIG)
}

fn enabled_bus_with(core: Core, config: Config) -> Dwc2Bus<Core> {
    let mut bus = Dwc2Bus::new(core, config);
    for direction in [UsbDirection::Out, UsbDirection::In] {
        bus.alloc_ep(direction, None, EndpointType::Control, 64, 0)
            .unwrap();
        bus.alloc_ep(direction, None, EndpointType::Bulk, 64, 0)
            .unwrap();
    }
    bus.enable();
    bus
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_core_that_does_not_start_is_not_touched_again() {
    let bus = enabled_bus(Core {
        stopped: true,
        ..Core::default()
    });
    assert!(!bus.is_started(), "the soft reset did not complete");
    let mut before = 0;
    bus.registers_mut(|core| before = core.writes.len());
    let written = bus.write(address(1, UsbDirection::In), b"data");
    assert_eq!(written, Err(UsbError::InvalidState));
    assert!(is_none(bus.poll()));
    let core = bus.release();
    assert_eq!(
        core.writes.len(),
        before,
        "no register access after the failed start"
    );
    assert!(core.writes_to(fifo(1)).is_empty(), "no FIFO access");
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn an_in_endpoint_takes_no_data_before_the_reset_activates_it() {
    let bus = enabled_bus(Core::default());
    assert!(bus.is_started());
    let early = bus.write(address(1, UsbDirection::In), b"data");
    assert_eq!(
        early,
        Err(UsbError::WouldBlock),
        "the host has not reset the device"
    );
    bus.reset();
    let late = bus.write(address(1, UsbDirection::In), b"data");
    assert_eq!(late, Ok(4));
    let core = bus.release();
    assert_eq!(
        core.writes_to(fifo(1)).len(),
        1,
        "one FIFO push, after the reset"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn the_transceiver_is_selected_before_the_soft_reset() {
    let bus = enabled_bus(Core::default());
    assert!(bus.is_started(), "the soft reset completed");
    let core = bus.release();
    let select = core
        .writes
        .iter()
        .position(|(at, value)| *at == GUSBCFG && value & GUSBCFG_PHYSEL != 0)
        .expect("the full-speed transceiver is selected");
    let reset = core
        .writes
        .iter()
        .position(|(at, value)| *at == GRSTCTL && value & GRSTCTL_CSRST != 0)
        .expect("the core is reset");
    assert!(
        select < reset,
        "the transceiver is selected before the reset"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn the_device_connects_without_vbus_sensing() {
    let bus = enabled_bus(Core::default());
    let core = bus.release();
    assert_eq!(core.value(GCCFG) & GCCFG_VBDEN, 0, "no VBUS sensing");
    let session = GOTGCTL_BVALOEN | GOTGCTL_BVALOVAL;
    assert_eq!(
        core.value(GOTGCTL) & session,
        session,
        "a forced B-device session"
    );
    let forced = core
        .writes
        .iter()
        .position(|(at, _)| *at == GOTGCTL)
        .unwrap();
    let connect = core.writes.iter().rposition(|(at, _)| *at == DCTL).unwrap();
    assert!(
        forced < connect,
        "the session is valid before the device connects"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_bus_reset_ends_an_in_transfer_that_the_host_did_not_take() {
    let bus = ready_bus();
    let first = bus.write(address(1, UsbDirection::In), b"before");
    assert_eq!(first, Ok(6));
    bus.reset();
    let mut control = 0;
    bus.registers_mut(|core| control = core.value(diepctl(1)));
    assert_eq!(control & EPCTL_EPENA, 0, "the reset disabled the endpoint");
    let second = bus.write(address(1, UsbDirection::In), b"after");
    assert_eq!(second, Ok(5), "the endpoint takes a packet after the reset");
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn with_vbus_sensing_the_core_takes_the_session_from_vbus() {
    let bus = enabled_bus_with(Core::default(), SENSING);
    let core = bus.release();
    assert_eq!(
        core.value(GCCFG) & (GCCFG_VBDEN | GCCFG_PWRDWN),
        GCCFG_VBDEN | GCCFG_PWRDWN,
        "VBUS sensing on a powered transceiver"
    );
    assert_eq!(
        core.value(GOTGCTL) & GOTGCTL_BVALOEN,
        0,
        "no forced session"
    );
    assert_ne!(
        core.value(GINTMSK) & GINT_OTGINT,
        0,
        "the end of a session gives an interrupt"
    );
    let sensing = core
        .writes
        .iter()
        .position(|(at, value)| *at == GCCFG && value & GCCFG_VBDEN != 0)
        .unwrap();
    let connect = core.writes.iter().rposition(|(at, _)| *at == DCTL).unwrap();
    assert!(
        sensing < connect,
        "the sensing is on before the device connects"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn the_end_of_a_session_is_reported_and_stops_the_in_endpoints() {
    let mut bus = Dwc2Bus::new(Core::default(), SENSING);
    for direction in [UsbDirection::Out, UsbDirection::In] {
        bus.alloc_ep(direction, None, EndpointType::Control, 64, 0)
            .unwrap();
        bus.alloc_ep(direction, None, EndpointType::Bulk, 64, 0)
            .unwrap();
    }
    bus.enable();
    bus.reset();
    assert_eq!(bus.write(address(1, UsbDirection::In), b"data"), Ok(4));
    bus.registers_mut(|core| {
        // The host takes the packet, then the cable is removed.
        let control = core.value(diepctl(1)) & !EPCTL_EPENA;
        core.values.insert(diepctl(1), control);
        core.end_session();
    });
    assert!(is_suspend(bus.poll()), "the end of the session is reported");
    assert!(is_none(bus.poll()), "one time");
    assert_eq!(
        bus.write(address(1, UsbDirection::In), b"data"),
        Err(UsbError::WouldBlock),
        "no data without a session"
    );
    bus.reset();
    assert_eq!(
        bus.write(address(1, UsbDirection::In), b"data"),
        Ok(4),
        "the next bus reset activates the endpoint"
    );
    let core = bus.release();
    assert_eq!(core.value(GOTGINT), 0, "the event is cleared");
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn without_vbus_sensing_an_otg_event_ends_no_session() {
    let bus = enabled_bus(Core::default());
    bus.registers_mut(|core| {
        core.values.insert(GOTGINT, 1 << 17);
        let status = core.value(GINTSTS) | GINT_OTGINT;
        core.values.insert(GINTSTS, status);
    });
    assert!(
        is_none(bus.poll()),
        "an event that is not SEDET is no suspend"
    );
    let core = bus.release();
    assert_eq!(core.value(GOTGINT), 0, "the event is cleared");
}
