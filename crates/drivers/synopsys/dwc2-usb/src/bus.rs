// @relation(SPH-DRV-DWC2-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The `UsbBus` of the DWC2 core: the core initialisation, the endpoints, and the moves of each
//! packet through the FIFO windows (RM0433, the device programming model).

use crate::endpoints::{
    Buffer, Endpoint, Endpoints, Held, MAX_ENDPOINTS, MAX_PACKET, RX_FIFO_WORDS, plan,
};
use crate::registers::*;
use core::cell::{Cell, RefCell};
use usb_device::bus::{PollResult, UsbBus};
use usb_device::endpoint::{EndpointAddress, EndpointType};
use usb_device::{Result, UsbDirection, UsbError};

/// The largest number of status reads in a wait for the core. A core that does not answer within it
/// has failed.
const MAX_POLLS: u32 = 100_000;

/// The facts of one chip family that the driver needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The size of the FIFO RAM, in words.
    pub fifo_words: u32,
    /// The number of endpoints of each direction, endpoint 0 included.
    pub endpoints: usize,
    /// The USB turnaround time, GUSBCFG.TRDT, for the AHB clock of the chip.
    pub turnaround: u32,
    /// True when the board connects VBUS to the VBUS sensing input of the core. The core then
    /// connects the device only while VBUS is valid. When false, the driver holds the device session
    /// valid.
    pub vbus_detect: bool,
}

/// What the driver holds besides the registers. It is a copy type in a `Cell`, so that no access
/// can fail (SPH-DRV-USB-002).
#[derive(Clone, Copy)]
struct State {
    inputs: Endpoints,
    outputs: Endpoints,
    buffers: [Buffer; MAX_ENDPOINTS],
}

/// The DWC2 core as a USB device at full speed.
pub struct Dwc2Bus<R: Registers> {
    registers: RefCell<R>,
    config: Config,
    state: Cell<State>,
    stalled_in: Cell<u16>,
    stalled_out: Cell<u16>,
    /// True when the core soft reset completed at `enable`. A core whose clock or supply does not
    /// run never completes it, and an access to its FIFO windows can stall the bus, so the driver
    /// touches such a core no more.
    started: Cell<bool>,
    /// Bit `n` set: the reset of the host activated IN endpoint `n`, so it takes data.
    active_in: Cell<u16>,
}

// SAFETY: `UsbBus` requires `Sync`, for an executor or an interrupt handler that shares the bus. A
// Sophron task has one thread of execution, and the kernel gives an interrupt to a task only as a
// notification bit, so no two threads use the bus, and the `RefCell` and `Cell` fields are never
// shared between threads (SPH-DRV-DWC2-001).
#[allow(unsafe_code)]
unsafe impl<R: Registers> Sync for Dwc2Bus<R> {}

impl<R: Registers> Dwc2Bus<R> {
    /// Creates the driver of the core that `registers` reaches. It makes no access before
    /// [`UsbBus::enable`].
    pub fn new(registers: R, config: Config) -> Dwc2Bus<R> {
        Dwc2Bus {
            registers: RefCell::new(registers),
            config,
            state: Cell::new(State {
                inputs: Endpoints::EMPTY,
                outputs: Endpoints::EMPTY,
                buffers: [Buffer::EMPTY; MAX_ENDPOINTS],
            }),
            stalled_in: Cell::new(0),
            stalled_out: Cell::new(0),
            started: Cell::new(false),
            active_in: Cell::new(0),
        }
    }

    /// Reads GINTSTS, DSTS, DOEPCTL1 and DIEPCTL2 into `words`, for a report of the state of a core
    /// that started. A core that did not start gives no register.
    pub fn registers_read(&self, words: &mut [u32; 4]) {
        if !self.started.get() {
            return;
        }
        for (word, offset) in words
            .iter_mut()
            .zip([GINTSTS, DSTS, doepctl(1), diepctl(2)])
        {
            *word = self.read(offset);
        }
    }

    /// Tells whether the core started at `enable`: its soft reset completed. A core that did not
    /// start has no running clock or supply, and the driver does not touch it.
    pub fn is_started(&self) -> bool {
        self.started.get()
    }

    /// Gives the registers back.
    pub fn release(self) -> R {
        self.registers.into_inner()
    }

    /// Gives `change` the registers, so that a test can change its model of the core between two
    /// calls of the stack.
    #[cfg(feature = "model")]
    pub fn registers_mut(&self, change: impl FnOnce(&mut R)) {
        if let Ok(mut registers) = self.registers.try_borrow_mut() {
            change(&mut registers);
        }
    }

    /// Reads a register. Each access borrows the registers and releases them before it returns,
    /// so a borrow never fails; a read that could not borrow gives zero (SPH-DRV-USB-002).
    fn read(&self, offset: u32) -> u32 {
        let Ok(mut registers) = self.registers.try_borrow_mut() else {
            return 0;
        };
        registers.read(offset)
    }

    fn write(&self, offset: u32, value: u32) {
        if let Ok(mut registers) = self.registers.try_borrow_mut() {
            registers.write(offset, value);
        }
    }

    fn modify(&self, offset: u32, clear: u32, set: u32) {
        if let Ok(mut registers) = self.registers.try_borrow_mut() {
            let value = registers.read(offset);
            registers.write(offset, (value & !clear) | set);
        }
    }

    /// Waits until the bits `mask` of `offset` are `set` or clear. Gives false when the core does not
    /// answer within [`MAX_POLLS`] reads.
    fn wait(&self, offset: u32, mask: u32, set: bool) -> bool {
        for _ in 0..MAX_POLLS {
            let value = self.read(offset) & mask;
            if (value != 0) == set {
                return true;
            }
        }
        false
    }

    /// The core soft reset, from an idle AHB master (RM0433, GRSTCTL.CSRST).
    fn soft_reset(&self) -> bool {
        if !self.wait(GRSTCTL, GRSTCTL_AHBIDL, true) {
            return false;
        }
        self.write(GRSTCTL, GRSTCTL_CSRST);
        self.wait(GRSTCTL, GRSTCTL_CSRST, false)
    }

    /// Programs the receive FIFO and the transmit FIFO of each IN endpoint.
    fn program_fifos(&self) -> Result<()> {
        let state = self.state.get();
        let Some(planned) = plan(self.config.fifo_words, &state.inputs) else {
            return Err(UsbError::EndpointMemoryOverflow);
        };
        self.write(GRXFSIZ, RX_FIFO_WORDS);
        for number in 0..MAX_ENDPOINTS {
            let Some((start, depth)) = planned.tx.get(number) else {
                continue;
            };
            let value = depth << 16 | start;
            if number == 0 {
                self.write(DIEPTXF0, value);
                continue;
            }
            let Ok(endpoint) = u32::try_from(number) else {
                continue;
            };
            if *depth != 0 && number < self.config.endpoints {
                self.write(dieptxf(endpoint), value);
            }
        }
        Ok(())
    }

    /// Flushes each transmit FIFO and the receive FIFO.
    fn flush_fifos(&self) {
        let all = GRSTCTL_TXFNUM_ALL << GRSTCTL_TXFNUM_SHIFT;
        self.write(GRSTCTL, all | GRSTCTL_TXFFLSH);
        let _ = self.wait(GRSTCTL, GRSTCTL_TXFFLSH, false);
        self.write(GRSTCTL, GRSTCTL_RXFFLSH);
        let _ = self.wait(GRSTCTL, GRSTCTL_RXFFLSH, false);
    }

    /// Ends a transfer of IN endpoint `index` that the host did not take. A write of 0 to EPENA
    /// does not end it: the core ends it on EPDIS, and reports EPDISD (RM0433, the IN endpoint
    /// disable). Without this, a packet armed before a bus reset keeps the endpoint enabled after
    /// the reset flushes its FIFO, and the endpoint takes no packet again.
    fn disable_in(&self, index: u32) {
        if self.read(diepctl(index)) & EPCTL_EPENA == 0 {
            return;
        }
        self.modify(diepctl(index), 0, EPCTL_SNAK | EPCTL_EPDIS);
        let _ = self.wait(diepint(index), EPINT_EPDISD, true);
        self.write(diepint(index), EPINT_EPDISD);
    }

    /// Gives the core its device session. With VBUS sensing the core takes the session from VBUS.
    /// Without it the core needs a valid B-device session to enable its D+ pull-up, so the driver
    /// holds one.
    fn configure_session(&self) {
        let session = GOTGCTL_BVALOEN | GOTGCTL_BVALOVAL;
        if self.config.vbus_detect {
            self.modify(GCCFG, 0, GCCFG_PWRDWN | GCCFG_VBDEN);
            self.modify(GOTGCTL, session, 0);
        } else {
            self.modify(GCCFG, GCCFG_VBDEN, GCCFG_PWRDWN);
            self.modify(GOTGCTL, 0, session);
        }
    }

    /// Clears the OTG events, and gives true when the session ended. The `UsbBus` trait has no event
    /// for the loss of VBUS, so the stack sees a suspend. No IN endpoint takes data until the next
    /// bus reset activates it, because the core with no session takes no packet into its FIFOs.
    fn end_session(&self) -> bool {
        let events = self.read(GOTGINT);
        self.write(GOTGINT, events);
        if events & GOTGINT_SEDET == 0 {
            return false;
        }
        self.active_in.set(0);
        true
    }

    /// Arms OUT endpoint 0 for SETUP packets and one data packet.
    fn arm_control_out(&self) {
        let size = EPTSIZ_STUPCNT_3 | 1 << EPTSIZ_PKTCNT_SHIFT | MAX_PACKET as u32;
        self.write(doeptsiz(0), size);
        self.modify(doepctl(0), 0, EPCTL_EPENA | EPCTL_CNAK);
    }

    /// Arms OUT endpoint `number` for one packet of `max_packet` bytes.
    fn arm_out(&self, number: u32, max_packet: u16) {
        if number == 0 {
            self.arm_control_out();
            return;
        }
        self.write(
            doeptsiz(number),
            1 << EPTSIZ_PKTCNT_SHIFT | u32::from(max_packet),
        );
        self.modify(doepctl(number), 0, EPCTL_EPENA | EPCTL_CNAK);
    }

    /// Activates the endpoints of the configuration that `alloc_ep` recorded (RM0433, the endpoint
    /// activation).
    fn activate_endpoints(&self) {
        let state = self.state.get();
        let mut mask = 1 | 1 << 16;
        for number in 1..self.config.endpoints.min(MAX_ENDPOINTS) {
            let Ok(index) = u32::try_from(number) else {
                continue;
            };
            if let Some(endpoint) = state.inputs.get(number) {
                let control = EPCTL_USBAEP
                    | EPCTL_SD0PID
                    | EPCTL_SNAK
                    | index << EPCTL_TXFNUM_SHIFT
                    | kind_bits(endpoint.kind)
                    | u32::from(endpoint.max_packet);
                self.write(diepctl(index), control);
                mask |= 1_u32.checked_shl(index).unwrap_or(0);
            }
            if let Some(endpoint) = state.outputs.get(number) {
                let control = EPCTL_USBAEP
                    | EPCTL_SD0PID
                    | kind_bits(endpoint.kind)
                    | u32::from(endpoint.max_packet);
                self.write(doepctl(index), control);
                mask |= 1_u32.checked_shl(index.saturating_add(16)).unwrap_or(0);
            }
        }
        self.write(DAINTMSK, mask);
        // Endpoint 0 and each IN endpoint of the configuration take data from here on.
        self.active_in
            .set(u16::try_from(mask & 0xFFFF).unwrap_or(0));
        self.arm_outputs();
    }

    /// Arms each OUT endpoint whose buffer is empty.
    fn arm_outputs(&self) {
        let state = self.state.get();
        let mut armed = [None; MAX_ENDPOINTS];
        for number in 0..MAX_ENDPOINTS {
            let empty = state.buffers.get(number).map(|buffer| buffer.held) == Some(Held::Empty);
            let endpoint = state.outputs.get(number);
            if let (Some(endpoint), true, Some(slot)) = (endpoint, empty, armed.get_mut(number)) {
                *slot = Some(endpoint.max_packet);
            }
        }
        for number in 0..MAX_ENDPOINTS {
            let max_packet = armed.get(number).copied().flatten();
            let (Some(max_packet), Ok(index)) = (max_packet, u32::try_from(number)) else {
                continue;
            };
            self.arm_out(index, max_packet);
        }
    }

    /// Takes one entry of the receive FIFO (RM0433, the packet read). A data packet for an endpoint
    /// whose buffer still holds a packet stays in the FIFO, so that no packet replaces another. The
    /// end of a SETUP stage arms OUT endpoint 0 again, because the core disables it.
    fn pop_receive(&self) {
        let status = self.read(GRXSTSR);
        let number = status & GRXSTS_EPNUM_MASK;
        let kind = (status >> GRXSTS_PKTSTS_SHIFT) & GRXSTS_PKTSTS_MASK;
        let setup = kind == PKTSTS_SETUP_DATA;
        let data = setup || kind == PKTSTS_OUT_DATA;
        let Ok(index) = usize::try_from(number) else {
            return;
        };
        if data && !self.buffer_empty(index) {
            return;
        }
        let _ = self.read(GRXSTSP);
        let count = (status >> GRXSTS_BCNT_SHIFT) & GRXSTS_BCNT_MASK;
        let Ok(length) = usize::try_from(count) else {
            return;
        };
        let mut packet = [0u8; MAX_PACKET];
        self.pop_words(&mut packet, length);
        if kind == PKTSTS_SETUP_DONE {
            self.arm_control_out();
        }
        if setup {
            self.end_control_in(number);
        }
        if !data {
            return;
        }
        let mut state = self.state.get();
        let Some(buffer) = state.buffers.get_mut(index) else {
            return;
        };
        buffer.bytes = packet;
        buffer.held = if setup {
            Held::Setup
        } else {
            Held::Data(length.min(MAX_PACKET))
        };
        self.state.set(state);
    }

    /// Tells whether OUT endpoint `index` holds no packet.
    fn buffer_empty(&self, index: usize) -> bool {
        let state = self.state.get();
        let held = state.buffers.get(index).map(|buffer| buffer.held);
        held == Some(Held::Empty)
    }

    /// A SETUP packet starts a new control transfer: the stall of IN endpoint `number` ends, and a
    /// packet of the last transfer that waits in its transmit FIFO is dropped.
    fn end_control_in(&self, number: u32) {
        let bit = 1u16.checked_shl(number).unwrap_or(0);
        self.stalled_in.set(self.stalled_in.get() & !bit);
        self.modify(diepctl(number), EPCTL_STALL, 0);
        let waiting = self.read(dieptsiz(number)) >> EPTSIZ_PKTCNT_SHIFT & 0x3FF;
        if waiting == 0 {
            return;
        }
        self.write(GRSTCTL, number << GRSTCTL_TXFNUM_SHIFT | GRSTCTL_TXFFLSH);
        let _ = self.wait(GRSTCTL, GRSTCTL_TXFFLSH, false);
    }

    /// Pops `length` bytes from the receive FIFO into `packet`, word by word. Bytes after the
    /// packet are popped and dropped, so that the FIFO stays in step.
    fn pop_words(&self, packet: &mut [u8; MAX_PACKET], length: usize) {
        let words = length.div_ceil(4);
        for word in 0..words {
            let value = self.read(fifo(0)).to_le_bytes();
            let start = word.saturating_mul(4);
            let kept = length.saturating_sub(start).min(4);
            if let Some(slot) = packet.get_mut(start..start.saturating_add(kept)) {
                crate::copy_bytes(slot, &value);
            }
        }
    }

    /// Gives the IN endpoints whose transfer completed, and clears their interrupt.
    fn completed_inputs(&self) -> u16 {
        let mut completed = 0u16;
        for number in 0..self.config.endpoints.min(MAX_ENDPOINTS) {
            let Ok(index) = u32::try_from(number) else {
                continue;
            };
            let interrupts = self.read(diepint(index));
            if interrupts & EPINT_XFRC != 0 {
                self.write(diepint(index), EPINT_XFRC);
                completed |= bit_of(number);
            }
        }
        completed
    }

    /// Clears the interrupts of each OUT endpoint. The receive FIFO gives the packets; the
    /// interrupts only end a transfer.
    fn clear_outputs(&self) {
        for number in 0..self.config.endpoints.min(MAX_ENDPOINTS) {
            let Ok(index) = u32::try_from(number) else {
                continue;
            };
            let interrupts = self.read(doepint(index));
            if interrupts != 0 {
                self.write(doepint(index), interrupts);
            }
        }
    }

    /// Gives the OUT endpoints that hold a data packet, and those that hold a SETUP packet.
    fn held_outputs(&self) -> (u16, u16) {
        let state = self.state.get();
        let mut data = 0u16;
        let mut setup = 0u16;
        for number in 0..MAX_ENDPOINTS {
            let Some(buffer) = state.buffers.get(number) else {
                continue;
            };
            if let Held::Data(_) = buffer.held {
                data |= bit_of(number);
            }
            if let Held::Setup = buffer.held {
                setup |= bit_of(number);
            }
        }
        (data, setup)
    }
}

/// The bit of endpoint `number` in a mask of the stack, or no bit for a number beyond the mask.
fn bit_of(number: usize) -> u16 {
    let Ok(shift) = u32::try_from(number) else {
        return 0;
    };
    1_u16.checked_shl(shift).unwrap_or(0)
}

/// The DxEPCTL.EPTYP bits of an endpoint type.
fn kind_bits(kind: EndpointType) -> u32 {
    let code = if let EndpointType::Control = kind {
        0
    } else if let EndpointType::Isochronous { .. } = kind {
        1
    } else if let EndpointType::Bulk = kind {
        2
    } else {
        3
    };
    code << EPCTL_EPTYP_SHIFT
}

impl<R: Registers> UsbBus for Dwc2Bus<R> {
    fn alloc_ep(
        &mut self,
        direction: UsbDirection,
        address: Option<EndpointAddress>,
        kind: EndpointType,
        max_packet_size: u16,
        _interval: u8,
    ) -> Result<EndpointAddress> {
        if usize::from(max_packet_size) > MAX_PACKET {
            return Err(UsbError::EndpointMemoryOverflow);
        }
        let mut state = self.state.get();
        let endpoints = if let UsbDirection::In = direction {
            &mut state.inputs
        } else {
            &mut state.outputs
        };
        let number = if let Some(address) = address {
            address.index()
        } else if let EndpointType::Control = kind {
            0
        } else {
            let Some(number) = endpoints.free(self.config.endpoints) else {
                return Err(UsbError::EndpointOverflow);
            };
            number
        };
        let taken = endpoints.get(number).is_some();
        if taken || number >= self.config.endpoints {
            return Err(UsbError::InvalidEndpoint);
        }
        endpoints.set(
            number,
            Endpoint {
                kind,
                max_packet: max_packet_size,
            },
        );
        let Ok(index) = u8::try_from(number) else {
            return Err(UsbError::InvalidEndpoint);
        };
        self.state.set(state);
        Ok(EndpointAddress::from_parts(usize::from(index), direction))
    }

    fn enable(&mut self) {
        // The soft reset completes only when the clock of the selected transceiver runs, so the
        // full-speed transceiver is selected first.
        if !self.wait(GRSTCTL, GRSTCTL_AHBIDL, true) {
            return;
        }
        self.modify(
            GUSBCFG,
            GUSBCFG_TRDT_MASK,
            GUSBCFG_FDMOD | GUSBCFG_PHYSEL | self.config.turnaround << GUSBCFG_TRDT_SHIFT,
        );
        if !self.soft_reset() || !self.wait(GINTSTS, GINT_CMOD, false) {
            return;
        }
        self.started.set(true);
        self.configure_session();
        self.write(DCFG, DCFG_DSPD_FULL);
        if self.program_fifos().is_err() {
            return;
        }
        self.flush_fifos();
        self.write(DIEPMSK, EPINT_XFRC);
        self.write(DOEPMSK, EPINT_XFRC | EPINT_STUP);
        self.write(
            GINTMSK,
            GINT_USBRST
                | GINT_ENUMDNE
                | GINT_USBSUSP
                | GINT_WKUPINT
                | GINT_RXFLVL
                | GINT_IEPINT
                | GINT_OEPINT
                | GINT_OTGINT,
        );
        self.write(GINTSTS, u32::MAX);
        self.write(GAHBCFG, GAHBCFG_GINTMSK);
        self.modify(DCTL, DCTL_SDIS, 0);
    }

    fn reset(&self) {
        if !self.started.get() {
            return;
        }
        for number in 0..self.config.endpoints.min(MAX_ENDPOINTS) {
            let Ok(index) = u32::try_from(number) else {
                continue;
            };
            self.modify(doepctl(index), 0, EPCTL_SNAK);
            self.disable_in(index);
        }
        let mut state = self.state.get();
        state.buffers = [Buffer::EMPTY; MAX_ENDPOINTS];
        self.state.set(state);
        self.stalled_in.set(0);
        self.stalled_out.set(0);
        self.modify(DCFG, DCFG_DAD_MASK, 0);
        self.flush_fifos();
        let _ = self.program_fifos();
        self.write(diepctl(0), EPCTL0_MPSIZ_64 | EPCTL_SNAK);
        self.activate_endpoints();
    }

    fn set_device_address(&self, address: u8) {
        if !self.started.get() {
            return;
        }
        self.modify(DCFG, DCFG_DAD_MASK, u32::from(address) << DCFG_DAD_SHIFT);
    }

    fn write(&self, address: EndpointAddress, buf: &[u8]) -> Result<usize> {
        if !self.started.get() {
            return Err(UsbError::InvalidState);
        }
        let number = address.index();
        let Ok(index) = u32::try_from(number) else {
            return Err(UsbError::InvalidEndpoint);
        };
        // An IN endpoint that the reset did not activate does not take data, and a push into its
        // FIFO window can stall the bus.
        if self.active_in.get() & bit_of(number) == 0 {
            return Err(UsbError::WouldBlock);
        }
        let max_packet = {
            let state = self.state.get();
            let Some(endpoint) = state.inputs.get(number) else {
                return Err(UsbError::InvalidEndpoint);
            };
            usize::from(endpoint.max_packet)
        };
        if buf.len() > max_packet {
            return Err(UsbError::BufferOverflow);
        }
        let busy = number != 0 && self.read(diepctl(index)) & EPCTL_EPENA != 0;
        let words = buf.len().div_ceil(4);
        let free = usize::try_from(self.read(dtxfsts(index)) & 0xFFFF).unwrap_or(0);
        if busy || words > free {
            return Err(UsbError::WouldBlock);
        }
        let Ok(length) = u32::try_from(buf.len()) else {
            return Err(UsbError::BufferOverflow);
        };
        self.write(dieptsiz(index), 1 << EPTSIZ_PKTCNT_SHIFT | length);
        self.modify(diepctl(index), EPCTL_STALL, EPCTL_EPENA | EPCTL_CNAK);
        for chunk in buf.chunks(4) {
            let mut word = [0u8; 4];
            if let Some(slot) = word.get_mut(..chunk.len()) {
                crate::copy_bytes(slot, chunk);
            }
            self.write(fifo(index), u32::from_le_bytes(word));
        }
        Ok(buf.len())
    }

    fn read(&self, address: EndpointAddress, buf: &mut [u8]) -> Result<usize> {
        if !self.started.get() {
            return Err(UsbError::InvalidState);
        }
        let number = address.index();
        let mut state = self.state.get();
        let Some(buffer) = state.buffers.get_mut(number) else {
            return Err(UsbError::InvalidEndpoint);
        };
        let length = if let Held::Data(length) = buffer.held {
            length
        } else if let Held::Setup = buffer.held {
            8
        } else {
            return Err(UsbError::WouldBlock);
        };
        let (Some(target), Some(source)) = (buf.get_mut(..length), buffer.bytes.get(..length))
        else {
            return Err(UsbError::BufferOverflow);
        };
        crate::copy_bytes(target, source);
        buffer.held = Held::Empty;
        let max_packet = state
            .outputs
            .get(number)
            .map(|endpoint| endpoint.max_packet);
        self.state.set(state);
        if let (Some(max_packet), Ok(index)) = (max_packet, u32::try_from(number)) {
            self.arm_out(index, max_packet);
        }
        Ok(length)
    }

    fn set_stalled(&self, address: EndpointAddress, stalled: bool) {
        if !self.started.get() {
            return;
        }
        let number = address.index();
        let Ok(index) = u32::try_from(number) else {
            return;
        };
        let bit = 1u16.checked_shl(index).unwrap_or(0);
        let (control, flags) = if let UsbDirection::In = address.direction() {
            (diepctl(index), &self.stalled_in)
        } else {
            (doepctl(index), &self.stalled_out)
        };
        if stalled {
            self.modify(control, 0, EPCTL_STALL);
            flags.set(flags.get() | bit);
            return;
        }
        self.modify(control, EPCTL_STALL, EPCTL_SD0PID);
        flags.set(flags.get() & !bit);
    }

    fn is_stalled(&self, address: EndpointAddress) -> bool {
        let Ok(index) = u32::try_from(address.index()) else {
            return false;
        };
        let bit = 1u16.checked_shl(index).unwrap_or(0);
        let flags = if let UsbDirection::In = address.direction() {
            self.stalled_in.get()
        } else {
            self.stalled_out.get()
        };
        flags & bit != 0
    }

    fn suspend(&self) {}

    fn resume(&self) {}

    fn poll(&self) -> PollResult {
        if !self.started.get() {
            return PollResult::None;
        }
        let status = self.read(GINTSTS);
        // A bus reset gives USBRST at its start and ENUMDNE at its end. The stack resets the
        // endpoints one time, at the end, so that no reset runs between the two halves.
        if status & GINT_USBRST != 0 {
            self.write(GINTSTS, GINT_USBRST);
        }
        if status & GINT_ENUMDNE != 0 {
            self.write(GINTSTS, GINT_ENUMDNE);
            return PollResult::Reset;
        }
        if status & GINT_WKUPINT != 0 {
            self.write(GINTSTS, GINT_WKUPINT);
            return PollResult::Resume;
        }
        if status & GINT_USBSUSP != 0 {
            self.write(GINTSTS, GINT_USBSUSP);
            return PollResult::Suspend;
        }
        if status & GINT_OTGINT != 0 && self.end_session() {
            return PollResult::Suspend;
        }
        if status & GINT_RXFLVL != 0 {
            self.pop_receive();
        }
        let completed = if status & GINT_IEPINT != 0 {
            self.completed_inputs()
        } else {
            0
        };
        if status & GINT_OEPINT != 0 {
            self.clear_outputs();
        }
        let (data, setup) = self.held_outputs();
        let any = completed | data | setup;
        if any == 0 {
            return PollResult::None;
        }
        PollResult::Data {
            ep_out: data,
            ep_in_complete: completed,
            ep_setup: setup,
        }
    }

    const QUIRK_SET_ADDRESS_BEFORE_STATUS: bool = true;
}
