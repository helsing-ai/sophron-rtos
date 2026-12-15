// @relation(SPH-DRV-RPUSB-001, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the RP2350 USB device driver against a model of the controller: the bring-up, the
//! allocation of the buffers, a SETUP packet, OUT and IN transfers, the data PIDs, a stall, a bus
//! reset, and an enumeration request through the `usb-device` stack.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_rp2350_usb::registers::*;
use hs_sophron_rp2350_usb::{Config, Registers, Rp2350Bus};
use std::collections::BTreeMap;
use usb_device::bus::{PollResult, UsbBus, UsbBusAllocator};
use usb_device::device::{StringDescriptors, UsbDeviceBuilder, UsbVidPid};
use usb_device::endpoint::{EndpointAddress, EndpointType};
use usb_device::{UsbDirection, UsbError};

/// The offset of the clear alias of a register.
const CLR: u32 = 0x3000;

/// A model of the controller: a word file, the atomic aliases of the registers, the bits that clear
/// on a write of 1, and each write in order.
#[derive(Default)]
struct Controller {
    words: BTreeMap<u32, u32>,
    writes: Vec<(u32, u32)>,
}

impl Controller {
    fn value(&self, offset: u32) -> u32 {
        self.words.get(&offset).copied().unwrap_or(0)
    }

    /// The host sends a SETUP packet: the controller puts it at offset 0 and sets SETUP_REC.
    fn setup(&mut self, packet: [u8; 8]) {
        self.words
            .insert(0, u32::from_le_bytes(packet[..4].try_into().unwrap()));
        self.words
            .insert(4, u32::from_le_bytes(packet[4..].try_into().unwrap()));
        let status = self.value(SIE_STATUS) | SIE_SETUP_REC;
        self.words.insert(SIE_STATUS, status);
    }

    /// The host sends an OUT packet to an armed endpoint: the controller fills its buffer, writes
    /// back the length and FULL, and sets the bit of the buffer in BUFF_STATUS.
    fn out_packet(&mut self, number: u32, buffer: u32, bytes: &[u8]) {
        let control = self.value(out_buffer_control(number));
        assert_ne!(control & BUF_AVAILABLE, 0, "endpoint {number} OUT is armed");
        for (index, chunk) in bytes.chunks(4).enumerate() {
            let mut word = [0u8; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            self.words
                .insert(buffer + 4 * index as u32, u32::from_le_bytes(word));
        }
        let length = u32::try_from(bytes.len()).unwrap();
        let written = (control & BUF_DATA1) | BUF_FULL | length;
        self.words.insert(out_buffer_control(number), written);
        self.complete(2 * number + 1);
    }

    /// The host takes the IN packet of an armed endpoint.
    fn in_taken(&mut self, number: u32) {
        let control = self.value(in_buffer_control(number));
        assert_ne!(control & BUF_AVAILABLE, 0, "endpoint {number} IN is armed");
        self.words.insert(
            in_buffer_control(number),
            control & !(BUF_AVAILABLE | BUF_FULL),
        );
        self.complete(2 * number);
    }

    fn complete(&mut self, bit: u32) {
        let done = self.value(BUFF_STATUS) | 1 << bit;
        self.words.insert(BUFF_STATUS, done);
    }

    fn bus_reset(&mut self) {
        let status = self.value(SIE_STATUS) | SIE_BUS_RESET;
        self.words.insert(SIE_STATUS, status);
    }

    /// The bytes of an IN packet that the driver handed over: its buffer and its length.
    fn in_packet(&self, number: u32, buffer: u32) -> Vec<u8> {
        let length = self.value(in_buffer_control(number)) & BUF_LENGTH;
        let mut bytes = Vec::new();
        for index in 0..length.div_ceil(4) {
            bytes.extend(self.value(buffer + 4 * index).to_le_bytes());
        }
        bytes.truncate(length as usize);
        bytes
    }

    fn index_of(&self, offset: u32) -> Option<usize> {
        self.writes
            .iter()
            .position(|(written, _)| *written == offset)
    }
}

impl Registers for Controller {
    fn read(&mut self, offset: u32) -> u32 {
        self.value(offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        let register = offset >= 0x1_0000;
        if register && offset & 0x3000 == SET {
            let base = offset - SET;
            let set = self.value(base) | value;
            self.words.insert(base, set);
            return;
        }
        if register && offset & 0x3000 == CLR {
            let base = offset - CLR;
            let cleared = self.value(base) & !value;
            self.words.insert(base, cleared);
            return;
        }
        if offset == SIE_STATUS || offset == BUFF_STATUS {
            let cleared = self.value(offset) & !value;
            self.words.insert(offset, cleared);
            return;
        }
        self.words.insert(offset, value);
    }
}

const NO_VBUS: Config = Config { vbus_detect: false };

fn address(number: usize, direction: UsbDirection) -> EndpointAddress {
    EndpointAddress::from_parts(number, direction)
}

/// A bus with control endpoint 0 and a bulk endpoint 1 of each direction, enabled.
fn ready_bus(config: Config) -> Rp2350Bus<Controller> {
    let mut bus = Rp2350Bus::new(Controller::default(), config);
    for direction in [UsbDirection::Out, UsbDirection::In] {
        bus.alloc_ep(direction, None, EndpointType::Control, 64, 0)
            .unwrap();
        bus.alloc_ep(direction, None, EndpointType::Bulk, 64, 0)
            .unwrap();
    }
    bus.enable();
    bus
}

fn with_model<T>(bus: &Rp2350Bus<Controller>, look: impl FnOnce(&mut Controller) -> T) -> T {
    let mut result = None;
    bus.registers_mut(|model| result = Some(look(model)));
    result.unwrap()
}

fn data_of(result: PollResult) -> (u16, u16, u16) {
    let PollResult::Data {
        ep_out,
        ep_in_complete,
        ep_setup,
    } = result
    else {
        panic!("a data event");
    };
    (ep_out, ep_in_complete, ep_setup)
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn enable_clears_the_phy_isolation_forces_vbus_and_connects_last() {
    let bus = ready_bus(NO_VBUS);
    let model = bus.release();
    assert_eq!(model.value(USB_MUXING), USB_MUXING_PHY);
    assert_eq!(model.value(USB_PWR), USB_PWR_VBUS_FORCED);
    assert_eq!(
        model.value(MAIN_CTRL),
        MAIN_CTRL_DEVICE,
        "a full write of MAIN_CTRL clears PHY_ISO"
    );
    assert_eq!(model.value(INTE), INTE_DEVICE);
    let pull_up = model.index_of(SIE_CTRL + SET).expect("the pull-up is set");
    assert_eq!(model.writes[pull_up].1, SIE_CTRL_PULLUP_EN);
    assert_eq!(pull_up, model.writes.len() - 1, "the device connects last");
    let enable = model.index_of(MAIN_CTRL).unwrap();
    assert!(model.index_of(USB_MUXING).unwrap() < enable);
    assert_eq!(
        model.value(SIE_CTRL),
        SIE_CTRL_EP0_INT_1BUF | SIE_CTRL_PULLUP_EN
    );
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn a_board_with_vbus_detect_keeps_the_detect_of_the_controller() {
    let model = ready_bus(Config { vbus_detect: true }).release();
    assert_eq!(model.index_of(USB_PWR), None);
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn each_endpoint_gets_its_own_buffer_and_control_word() {
    let model = ready_bus(NO_VBUS).release();
    let bulk = EP_ENABLE | EP_INT_PER_BUFFER | 2 << EP_TYPE_SHIFT;
    assert_eq!(model.value(out_control(1)), bulk | FIRST_BUFFER);
    assert_eq!(
        model.value(in_control(1)),
        bulk | (FIRST_BUFFER + BUFFER_BYTES)
    );
    assert_eq!(
        model.value(out_buffer_control(1)),
        BUF_AVAILABLE | 64,
        "bulk OUT is armed for DATA0"
    );
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn an_isochronous_or_a_large_endpoint_is_refused() {
    let mut bus = Rp2350Bus::new(Controller::default(), NO_VBUS);
    let iso = EndpointType::Isochronous {
        synchronization: usb_device::endpoint::IsochronousSynchronizationType::NoSynchronization,
        usage: usb_device::endpoint::IsochronousUsageType::Data,
    };
    assert_eq!(
        bus.alloc_ep(UsbDirection::In, None, iso, 64, 1),
        Err(UsbError::Unsupported)
    );
    assert_eq!(
        bus.alloc_ep(UsbDirection::In, None, EndpointType::Bulk, 128, 0),
        Err(UsbError::EndpointMemoryOverflow)
    );
    let first = bus
        .alloc_ep(UsbDirection::In, None, EndpointType::Bulk, 64, 0)
        .unwrap();
    assert_eq!(
        bus.alloc_ep(UsbDirection::In, Some(first), EndpointType::Bulk, 64, 0),
        Err(UsbError::InvalidEndpoint)
    );
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn a_setup_packet_is_read_and_endpoint_zero_continues_with_data1() {
    let bus = ready_bus(NO_VBUS);
    let packet = [0x80, 6, 0, 1, 0, 0, 18, 0];
    with_model(&bus, |model| model.setup(packet));
    assert_eq!(data_of(bus.poll()), (0, 0, 1));
    let mut read = [0u8; 8];
    assert_eq!(bus.read(address(0, UsbDirection::Out), &mut read), Ok(8));
    assert_eq!(read, packet);
    assert!(
        matches!(bus.poll(), PollResult::None),
        "the SETUP is reported until read"
    );
    let reply = [1u8; 18];
    assert_eq!(bus.write(address(0, UsbDirection::In), &reply), Ok(18));
    let control = with_model(&bus, |model| model.value(in_buffer_control(0)));
    assert_eq!(
        control,
        BUF_AVAILABLE | BUF_FULL | BUF_LAST | BUF_DATA1 | 18
    );
    let out = with_model(&bus, |model| model.value(out_buffer_control(0)));
    assert_eq!(
        out,
        BUF_AVAILABLE | BUF_DATA1 | 64,
        "the status stage takes DATA1"
    );
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn an_in_packet_hands_over_its_buffer_with_available_last_and_toggles_its_pid() {
    let bus = ready_bus(NO_VBUS);
    let buffer = FIRST_BUFFER + BUFFER_BYTES;
    let first = with_model(&bus, |model| model.writes.len());
    assert_eq!(bus.write(address(1, UsbDirection::In), b"hello"), Ok(5));
    let (packet, writes) = with_model(&bus, |model| {
        (model.in_packet(1, buffer), model.writes[first..].to_vec())
    });
    assert_eq!(packet, b"hello");
    let control: Vec<u32> = writes
        .iter()
        .filter(|(offset, _)| *offset == in_buffer_control(1))
        .map(|(_, value)| *value)
        .collect();
    assert_eq!(
        control,
        vec![
            BUF_FULL | BUF_LAST | 5,
            BUF_FULL | BUF_LAST | 5 | BUF_AVAILABLE
        ],
        "the length and the PID go before AVAILABLE"
    );
    assert_eq!(
        bus.write(address(1, UsbDirection::In), b"x"),
        Err(UsbError::WouldBlock),
        "the controller owns the buffer"
    );
    with_model(&bus, |model| model.in_taken(1));
    assert_eq!(data_of(bus.poll()), (0, 0b10, 0));
    assert!(
        matches!(bus.poll(), PollResult::None),
        "a completion is reported one time"
    );
    bus.write(address(1, UsbDirection::In), b"x").unwrap();
    let control = with_model(&bus, |model| model.value(in_buffer_control(1)));
    assert_ne!(control & BUF_DATA1, 0, "the second packet is DATA1");
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn an_out_packet_is_held_until_read_and_the_endpoint_is_armed_again() {
    let bus = ready_bus(NO_VBUS);
    with_model(&bus, |model| model.out_packet(1, FIRST_BUFFER, &[9; 31]));
    assert_eq!(data_of(bus.poll()), (0b10, 0, 0));
    assert_eq!(data_of(bus.poll()), (0b10, 0, 0), "held until read");
    let mut read = [0u8; 64];
    assert_eq!(bus.read(address(1, UsbDirection::Out), &mut read), Ok(31));
    assert_eq!(read[..31], [9; 31]);
    let control = with_model(&bus, |model| model.value(out_buffer_control(1)));
    assert_eq!(control, BUF_AVAILABLE | BUF_DATA1 | 64, "armed for DATA1");
    assert_eq!(
        bus.read(address(1, UsbDirection::Out), &mut read),
        Err(UsbError::WouldBlock)
    );
    let mut short = [0u8; 4];
    with_model(&bus, |model| model.out_packet(1, FIRST_BUFFER, &[1; 8]));
    bus.poll();
    assert_eq!(
        bus.read(address(1, UsbDirection::Out), &mut short),
        Err(UsbError::BufferOverflow)
    );
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn a_stall_of_endpoint_zero_arms_its_stall_bit_and_a_bulk_unstall_resets_the_pid() {
    let bus = ready_bus(NO_VBUS);
    bus.set_stalled(address(0, UsbDirection::In), true);
    let (arm, control) = with_model(&bus, |model| {
        (model.value(EP_STALL_ARM), model.value(in_buffer_control(0)))
    });
    assert_eq!(arm, 1);
    assert_ne!(control & BUF_STALL, 0);
    assert!(bus.is_stalled(address(0, UsbDirection::In)));
    with_model(&bus, |model| model.setup([0; 8]));
    bus.poll();
    assert!(
        !bus.is_stalled(address(0, UsbDirection::In)),
        "a SETUP packet ends the stall"
    );

    bus.write(address(1, UsbDirection::In), b"a").unwrap();
    with_model(&bus, |model| model.in_taken(1));
    bus.poll();
    bus.set_stalled(address(1, UsbDirection::In), true);
    assert_eq!(
        bus.write(address(1, UsbDirection::In), b"b"),
        Err(UsbError::WouldBlock)
    );
    bus.set_stalled(address(1, UsbDirection::In), false);
    bus.write(address(1, UsbDirection::In), b"b").unwrap();
    let control = with_model(&bus, |model| model.value(in_buffer_control(1)));
    assert_eq!(
        control & BUF_DATA1,
        0,
        "the clear of a halt resets the PID to DATA0"
    );
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn a_bus_reset_is_reported_and_the_address_returns_to_zero() {
    let bus = ready_bus(NO_VBUS);
    bus.set_device_address(5);
    assert_eq!(with_model(&bus, |model| model.value(ADDR_ENDP)), 5);
    with_model(&bus, |model| model.bus_reset());
    assert!(matches!(bus.poll(), PollResult::Reset));
    assert!(
        matches!(bus.poll(), PollResult::None),
        "one reset is reported one time"
    );
    bus.reset();
    assert_eq!(with_model(&bus, |model| model.value(ADDR_ENDP)), 0);
    let out = with_model(&bus, |model| model.value(out_buffer_control(1)));
    assert_eq!(out, BUF_AVAILABLE | 64, "bulk OUT is armed again for DATA0");
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn the_bus_makes_no_access_before_enable() {
    let mut bus = Rp2350Bus::new(Controller::default(), NO_VBUS);
    bus.alloc_ep(UsbDirection::In, None, EndpointType::Bulk, 64, 0)
        .unwrap();
    assert!(matches!(bus.poll(), PollResult::None));
    assert_eq!(
        bus.write(address(1, UsbDirection::In), b"x"),
        Err(UsbError::InvalidState)
    );
    assert!(bus.release().writes.is_empty());
}

/// @relation(SPH-DRV-RPUSB-001, scope=function, role=Verifies)
#[test]
fn the_stack_answers_get_descriptor_through_the_driver() {
    let allocator = UsbBusAllocator::new(Rp2350Bus::new(Controller::default(), NO_VBUS));
    let strings = StringDescriptors::default().product("test");
    let mut device = UsbDeviceBuilder::new(&allocator, UsbVidPid(0x1209, 0x0002))
        .strings(&[strings])
        .unwrap()
        .max_packet_size_0(64)
        .unwrap()
        .build()
        .expect("a device");
    device.poll(&mut []);
    device.bus().registers_mut(|model| model.bus_reset());
    device.poll(&mut []);
    // GET_DESCRIPTOR of the device descriptor, 18 bytes.
    device
        .bus()
        .registers_mut(|model| model.setup([0x80, 6, 0, 1, 0, 0, 64, 0]));
    device.poll(&mut []);
    let packet = with_model(device.bus(), |model| model.in_packet(0, EP0_BUFFER));
    assert_eq!(packet.len(), 18);
    assert_eq!(packet[0..2], [18, 1]);
    assert_eq!(
        packet[8..12],
        [0x09, 0x12, 0x02, 0x00],
        "vendor 0x1209, product 0x0002"
    );
}
