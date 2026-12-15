// @relation(SPH-LIB-MSC-001, SPH-LIB-MSC-002, SPH-LIB-MSC-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The mass storage interface of `usb-device`: the descriptors, the class requests, and the packets
//! between the bulk endpoints and the [`Transport`] (SPH-LIB-MSC-001).

use crate::BLOCK;
use crate::transport::{BlockRequest, InPacket, Transport};
use usb_device::Result;
use usb_device::class_prelude::*;

/// The interface class of mass storage.
pub const USB_CLASS_MSC: u8 = 0x08;
/// The SCSI transparent command set.
const SUBCLASS_SCSI: u8 = 0x06;
/// The Bulk-Only Transport.
const PROTOCOL_BOT: u8 = 0x50;
/// The class request Bulk-Only Mass Storage Reset.
const REQUEST_RESET: u8 = 0xFF;
/// The class request Get Max LUN.
const REQUEST_GET_MAX_LUN: u8 = 0xFE;
/// The largest bulk packet of a full-speed device.
const PACKET: usize = 64;

/// One logical unit as a mass storage interface.
pub struct MscClass<'a, B: UsbBus> {
    interface: InterfaceNumber,
    read_ep: EndpointOut<'a, B>,
    write_ep: EndpointIn<'a, B>,
    transport: Transport,
    pending: Option<([u8; PACKET], usize)>,
}

impl<'a, B: UsbBus> MscClass<'a, B> {
    /// Creates the interface for a medium of `blocks` blocks, with bulk endpoints of
    /// `max_packet_size` bytes (64 for a full-speed device).
    pub fn new<'alloc: 'a>(
        alloc: &'alloc UsbBusAllocator<B>,
        max_packet_size: u16,
        blocks: u32,
        vendor: [u8; 8],
        product: [u8; 16],
    ) -> Result<MscClass<'a, B>> {
        Ok(MscClass {
            interface: alloc.interface(),
            read_ep: alloc.bulk(max_packet_size)?,
            write_ep: alloc.bulk(max_packet_size)?,
            transport: Transport::new(blocks, vendor, product),
            pending: None,
        })
    }

    /// The block that the class asks its owner to read or to write (SPH-LIB-MSC-012).
    pub fn request(&self) -> Option<BlockRequest> {
        self.transport.request()
    }

    /// The block to write for [`BlockRequest::Write`].
    pub fn block(&self) -> &[u8; BLOCK] {
        self.transport.block()
    }

    /// Gives the block that the owner read, or `None` when the read failed, and continues.
    pub fn read_done(&mut self, block: Option<&[u8; BLOCK]>) {
        self.transport.read_done(block);
        self.pump();
    }

    /// Tells the result of the write that the class asked, and continues.
    pub fn write_done(&mut self, ok: bool) {
        self.transport.write_done(ok);
        self.pump();
    }

    /// Moves packets: each OUT packet that the transport takes, and each IN packet that it gives,
    /// until neither side can move.
    fn pump(&mut self) {
        // HA-ALLOW(HA-BOUNDED-LOOP): each pass moves one packet; the endpoints refuse when full.
        loop {
            if self.transport.stalled() {
                self.read_ep.stall();
                self.write_ep.stall();
                return;
            }
            let wrote = self.write_in();
            let read = self.read_out();
            if !wrote && !read {
                return;
            }
        }
    }

    /// Writes the next IN packet. Gives true when a packet left or a stall was set.
    fn write_in(&mut self) -> bool {
        if self.pending.is_none() {
            let mut packet = [0u8; PACKET];
            let size = usize::from(self.write_ep.max_packet_size()).min(PACKET);
            let Some(next) = self
                .transport
                .next_in(packet.get_mut(..size).unwrap_or(&mut []))
            else {
                return false;
            };
            let InPacket::Data(len) = next else {
                self.write_ep.stall();
                return true;
            };
            self.pending = Some((packet, len));
        }
        let Some((packet, len)) = self.pending else {
            return false;
        };
        if self
            .write_ep
            .write(packet.get(..len).unwrap_or(&[]))
            .is_err()
        {
            return false;
        }
        self.pending = None;
        true
    }

    /// Reads an OUT packet when the transport takes one. Gives true when a packet was taken.
    fn read_out(&mut self) -> bool {
        if self.transport.request().is_some() || self.pending.is_some() {
            return false;
        }
        let mut packet = [0u8; PACKET];
        let Ok(len) = self.read_ep.read(&mut packet) else {
            return false;
        };
        self.transport.take_out(packet.get(..len).unwrap_or(&[]))
    }
}

impl<B: UsbBus> UsbClass<B> for MscClass<'_, B> {
    fn get_configuration_descriptors(&self, writer: &mut DescriptorWriter) -> Result<()> {
        writer.interface(self.interface, USB_CLASS_MSC, SUBCLASS_SCSI, PROTOCOL_BOT)?;
        writer.endpoint(&self.read_ep)?;
        writer.endpoint(&self.write_ep)?;
        Ok(())
    }

    fn reset(&mut self) {
        self.transport.reset();
        self.pending = None;
    }

    fn poll(&mut self) {
        self.pump();
    }

    fn control_in(&mut self, xfer: ControlIn<B>) {
        let request = xfer.request();
        let ours = request.request_type == control::RequestType::Class
            && request.recipient == control::Recipient::Interface
            && request.index == u16::from(u8::from(self.interface));
        if ours && request.request == REQUEST_GET_MAX_LUN {
            let _ = xfer.accept_with(&[0]);
        }
    }

    fn control_out(&mut self, xfer: ControlOut<B>) {
        let request = xfer.request();
        let ours = request.request_type == control::RequestType::Class
            && request.recipient == control::Recipient::Interface
            && request.index == u16::from(u8::from(self.interface));
        if ours && request.request == REQUEST_RESET {
            self.transport.reset();
            self.pending = None;
            self.read_ep.unstall();
            self.write_ep.unstall();
            let _ = xfer.accept();
        }
    }
}
