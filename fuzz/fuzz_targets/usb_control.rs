// @relation(SPH-DRV-USB-002, SPH-PROC-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Fuzzes the USB device stack through its poll function, with a bus that gives arbitrary SETUP and
//! OUT packets on endpoint 0.
//!
//! The host is outside the unit. The stack must answer each control request, stall it or ignore it,
//! and not panic (SPH-DRV-USB-002).
#![no_main]

use arbitrary::Arbitrary;
use std::sync::Mutex;
use libfuzzer_sys::fuzz_target;
use usb_device::bus::{PollResult, UsbBus, UsbBusAllocator};
use usb_device::endpoint::{EndpointAddress, EndpointType};
use usb_device::prelude::{StringDescriptors, UsbDeviceBuilder, UsbVidPid};
use usb_device::{LangID, Result, UsbDirection, UsbError};

#[derive(Arbitrary, Debug)]
struct Packet {
    setup: bool,
    bytes: Vec<u8>,
}

/// A bus that gives the packets of the input on endpoint 0, one at each poll.
struct FuzzBus {
    packets: Mutex<Vec<Packet>>,
    next_endpoint: Mutex<u8>,
}

impl UsbBus for FuzzBus {
    fn alloc_ep(
        &mut self,
        _direction: UsbDirection,
        address: Option<EndpointAddress>,
        _kind: EndpointType,
        _max_packet_size: u16,
        _interval: u8,
    ) -> Result<EndpointAddress> {
        if let Some(address) = address {
            return Ok(address);
        }
        let mut next = self.next_endpoint.lock().unwrap();
        let address = EndpointAddress::from_parts(usize::from(*next), UsbDirection::In);
        *next = next.saturating_add(1);
        Ok(address)
    }
    fn enable(&mut self) {}
    fn reset(&self) {}
    fn set_device_address(&self, _address: u8) {}
    fn write(&self, _endpoint: EndpointAddress, buffer: &[u8]) -> Result<usize> {
        Ok(buffer.len())
    }
    fn read(&self, _endpoint: EndpointAddress, buffer: &mut [u8]) -> Result<usize> {
        let mut packets = self.packets.lock().unwrap();
        let Some(packet) = packets.first() else {
            return Err(UsbError::WouldBlock);
        };
        let length = packet.bytes.len().min(buffer.len());
        buffer[..length].copy_from_slice(&packet.bytes[..length]);
        packets.remove(0);
        Ok(length)
    }
    fn set_stalled(&self, _endpoint: EndpointAddress, _stalled: bool) {}
    fn is_stalled(&self, _endpoint: EndpointAddress) -> bool {
        false
    }
    fn suspend(&self) {}
    fn resume(&self) {}
    fn poll(&self) -> PollResult {
        let packets = self.packets.lock().unwrap();
        let Some(packet) = packets.first() else {
            return PollResult::None;
        };
        PollResult::Data {
            ep_out: u16::from(!packet.setup),
            ep_in_complete: 1,
            ep_setup: u16::from(packet.setup),
        }
    }
}

fuzz_target!(|packets: Vec<Packet>| {
    let count = packets.len();
    let bus = UsbBusAllocator::new(FuzzBus {
        packets: Mutex::new(packets),
        next_endpoint: Mutex::new(1),
    });
    let strings = [StringDescriptors::new(LangID::EN)
        .manufacturer("Sophron")
        .product("fuzz")
        .serial_number("0")];
    let Ok(builder) = UsbDeviceBuilder::new(&bus, UsbVidPid(0x1209, 0x0001)).strings(&strings) else {
        return;
    };
    let Ok(mut device) = builder.build() else {
        return;
    };
    for _ in 0..=count {
        let _ = device.poll(&mut []);
    }
});
