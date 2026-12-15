// @relation(SPH-DRV-RPUSB-001, SPH-DRV-USB-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The `UsbBus` of the RP2350 USB controller: the bring-up, the endpoint buffers in the dual-port
//! RAM, and the hand-over of each buffer through its buffer control register (RP2350 datasheet,
//! sections 12.7.3.7 and 12.7.3.8).

use crate::registers::*;
use core::cell::{Cell, RefCell};
use usb_device::bus::{PollResult, UsbBus};
use usb_device::endpoint::{EndpointAddress, EndpointType};
use usb_device::{Result, UsbDirection, UsbError};

/// The number of endpoints of each direction, endpoint 0 included.
const ENDPOINTS: usize = 16;
/// The largest packet of a full-speed bulk, interrupt or control endpoint.
const MAX_PACKET: u16 = 64;

/// The facts of the board that the driver needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// True when the board connects VBUS to a VBUS detect input of the controller. When false, the
    /// driver holds the VBUS detect valid through its override (SPH-DRV-RPUSB-001).
    pub vbus_detect: bool,
}

/// One endpoint of one direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pipe {
    allocated: bool,
    /// The endpoint type code of the endpoint control register.
    kind: u32,
    max_packet: u16,
    /// The offset of the data buffer in the dual-port RAM.
    buffer: u32,
    /// The data PID of the next packet: DATA1 when true.
    data1: bool,
    /// IN: the controller owns a filled buffer. OUT: the controller owns an empty buffer.
    armed: bool,
    /// OUT: the length of a received packet that the stack did not read.
    held: Option<u32>,
    stalled: bool,
}

impl Pipe {
    const EMPTY: Pipe = Pipe {
        allocated: false,
        kind: 0,
        max_packet: 0,
        buffer: 0,
        data1: false,
        armed: false,
        held: None,
        stalled: false,
    };
}

/// The RP2350 USB controller as a USB device at full speed. Each endpoint is a copy type in its own
/// `Cell`, so that no access can fail (SPH-DRV-USB-002) and a call copies only the endpoint that it
/// changes.
pub struct Rp2350Bus<R: Registers> {
    registers: RefCell<R>,
    config: Config,
    inputs: [Cell<Pipe>; ENDPOINTS],
    outputs: [Cell<Pipe>; ENDPOINTS],
    /// The next free data buffer in the dual-port RAM.
    next_buffer: Cell<u32>,
    /// A SETUP packet waits in the dual-port RAM.
    setup: Cell<bool>,
    enabled: Cell<bool>,
}

// SAFETY: `UsbBus` requires `Sync`, for an executor or an interrupt handler that shares the bus. A
// Sophron task has one thread of execution, and the kernel gives an interrupt to a task only as a
// notification bit, so no two threads use the bus, and the `RefCell` and `Cell` fields are never
// shared between threads (SPH-DRV-RPUSB-001).
#[allow(unsafe_code)]
unsafe impl<R: Registers> Sync for Rp2350Bus<R> {}

impl<R: Registers> Rp2350Bus<R> {
    /// Creates the driver of the controller that `registers` reaches. It makes no access before
    /// [`UsbBus::enable`].
    pub fn new(registers: R, config: Config) -> Rp2350Bus<R> {
        let endpoint_zero = Pipe {
            buffer: EP0_BUFFER,
            ..Pipe::EMPTY
        };
        let inputs = [const { Cell::new(Pipe::EMPTY) }; ENDPOINTS];
        let outputs = [const { Cell::new(Pipe::EMPTY) }; ENDPOINTS];
        if let (Some(input), Some(output)) = (inputs.first(), outputs.first()) {
            input.set(endpoint_zero);
            output.set(endpoint_zero);
        }
        Rp2350Bus {
            registers: RefCell::new(registers),
            config,
            inputs,
            outputs,
            next_buffer: Cell::new(FIRST_BUFFER),
            setup: Cell::new(false),
            enabled: Cell::new(false),
        }
    }

    /// Gives a copy of endpoint `number` of a direction, or `None` beyond the endpoints.
    fn pipe(&self, input: bool, number: usize) -> Option<Pipe> {
        let pipes = if input { &self.inputs } else { &self.outputs };
        pipes.get(number).map(Cell::get)
    }

    /// Stores endpoint `number` of a direction.
    fn store(&self, input: bool, number: usize, pipe: Pipe) {
        let pipes = if input { &self.inputs } else { &self.outputs };
        if let Some(cell) = pipes.get(number) {
            cell.set(pipe);
        }
    }

    /// Gives the registers back.
    pub fn release(self) -> R {
        self.registers.into_inner()
    }

    /// Gives `change` the registers, so that a test can change its model of the controller between
    /// two calls of the stack.
    #[cfg(feature = "model")]
    pub fn registers_mut(&self, change: impl FnOnce(&mut R)) {
        if let Ok(mut registers) = self.registers.try_borrow_mut() {
            change(&mut registers);
        }
    }

    /// Reads a word. Each access borrows the registers and releases them before it returns, so a
    /// borrow never fails; a read that could not borrow gives zero (SPH-DRV-USB-002).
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

    /// Gives the buffer to the controller. The controller can run on a slower clock than the
    /// processor, so it gets the length and the PID before the AVAILABLE bit; the read between
    /// the writes lets at least one cycle of clk_usb pass (RP2350 datasheet, section 12.7.3.7.1).
    fn hand_over(&self, register: u32, value: u32) {
        self.write(register, value);
        let _ = self.read(register);
        self.write(register, value | BUF_AVAILABLE);
    }

    /// Gives an OUT buffer to the controller for the next packet.
    fn arm_out(&self, number: usize, pipe: &mut Pipe) {
        let pid = if pipe.data1 { BUF_DATA1 } else { 0 };
        let register = out_buffer_control(index_of(number));
        self.hand_over(register, pid | u32::from(pipe.max_packet));
        pipe.armed = true;
    }

    /// Copies `length` bytes of the dual-port RAM at `offset` into `target`.
    fn copy_out(&self, offset: u32, target: &mut [u8]) {
        let mut address = offset;
        for chunk in target.chunks_mut(4) {
            let word = self.read(address);
            crate::copy_bytes(chunk, &word.to_le_bytes());
            address = address.wrapping_add(4);
        }
    }

    /// Copies `source` into the dual-port RAM at `offset`, one word at a time.
    fn copy_in(&self, offset: u32, source: &[u8]) {
        let mut address = offset;
        for chunk in source.chunks(4) {
            let mut word = [0u8; 4];
            crate::copy_bytes(&mut word, chunk);
            self.write(address, u32::from_le_bytes(word));
            address = address.wrapping_add(4);
        }
    }

    /// A SETUP packet arrived: the controller cleared EP_STALL_ARM, and the data stage and the
    /// status stage of endpoint 0 both start with DATA1 (USB 2.0, section 8.5.3).
    fn take_setup(&self) {
        self.setup.set(true);
        if let Some(mut input) = self.pipe(true, 0) {
            input.data1 = true;
            input.stalled = false;
            input.armed = false;
            self.write(in_buffer_control(0), 0);
            self.store(true, 0, input);
        }
        if let Some(mut output) = self.pipe(false, 0) {
            output.data1 = true;
            output.stalled = false;
            output.held = None;
            self.arm_out(0, &mut output);
            self.store(false, 0, output);
        }
    }

    /// Takes the buffers that the controller completed: each IN buffer is free again, and each OUT
    /// buffer holds a packet. Gives the bits of the completed IN endpoints.
    fn take_buffers(&self) -> u16 {
        let done = self.read(BUFF_STATUS);
        if done == 0 {
            return 0;
        }
        self.write(BUFF_STATUS, done);
        let mut completed = 0u16;
        for number in 0..ENDPOINTS {
            let in_bit = 1u32
                .checked_shl(index_of(number).wrapping_mul(2))
                .unwrap_or(0);
            if done & in_bit != 0 {
                completed |= self.take_in(number);
            }
            if done & in_bit.wrapping_shl(1) != 0 {
                self.take_out(number);
            }
        }
        completed
    }

    /// The controller sent the packet of IN endpoint `number`, so its buffer is free. Gives the bit
    /// of the endpoint.
    fn take_in(&self, number: usize) -> u16 {
        let Some(mut input) = self.pipe(true, number) else {
            return 0;
        };
        input.armed = false;
        self.store(true, number, input);
        bit_of(number)
    }

    /// The controller filled the buffer of OUT endpoint `number`: the stack reads the packet.
    fn take_out(&self, number: usize) {
        let control = self.read(out_buffer_control(index_of(number)));
        let Some(mut output) = self.pipe(false, number) else {
            return;
        };
        output.armed = false;
        output.held = Some(control & BUF_LENGTH);
        output.data1 = !output.data1;
        self.store(false, number, output);
    }

    /// Writes the endpoint control register of each allocated endpoint other than endpoint 0.
    fn configure_endpoints(&self) {
        for number in 1..ENDPOINTS {
            let index = index_of(number);
            if let Some(input) = self.pipe(true, number).filter(|pipe| pipe.allocated) {
                self.write(in_control(index), control_word(&input));
            }
            if let Some(output) = self.pipe(false, number).filter(|pipe| pipe.allocated) {
                self.write(out_control(index), control_word(&output));
            }
        }
    }

    /// Gives each endpoint its state after a bus reset: DATA0, no stall, no data, and each OUT
    /// endpoint armed. Endpoint 0 waits for a SETUP packet.
    fn reset_endpoints(&self) {
        self.setup.set(false);
        for number in 0..ENDPOINTS {
            if let Some(mut input) = self.pipe(true, number) {
                input.data1 = false;
                input.armed = false;
                input.stalled = false;
                self.write(in_buffer_control(index_of(number)), 0);
                self.store(true, number, input);
            }
            if let Some(mut output) = self.pipe(false, number) {
                self.reset_out(number, &mut output);
                self.store(false, number, output);
            }
        }
    }
}

impl<R: Registers> Rp2350Bus<R> {
    /// Gives OUT endpoint `number` DATA0, no stall and no data, and arms it when it is allocated
    /// and is not endpoint 0, which waits for a SETUP packet.
    fn reset_out(&self, number: usize, output: &mut Pipe) {
        output.data1 = false;
        output.held = None;
        output.stalled = false;
        output.armed = false;
        self.write(out_buffer_control(index_of(number)), 0);
        let armed = output.allocated && number != 0;
        if armed {
            self.arm_out(number, output);
        }
    }
}

/// The endpoint control word of an allocated endpoint.
fn control_word(pipe: &Pipe) -> u32 {
    EP_ENABLE | EP_INT_PER_BUFFER | pipe.kind << EP_TYPE_SHIFT | pipe.buffer
}

/// The endpoint number as a register index; the number is below [`ENDPOINTS`].
fn index_of(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(0)
}

fn bit_of(number: usize) -> u16 {
    1u16.checked_shl(index_of(number)).unwrap_or(0)
}

/// The endpoint type code: control 0, isochronous 1, bulk 2, interrupt 3.
fn kind_code(kind: EndpointType) -> Option<u32> {
    if let EndpointType::Control = kind {
        return Some(0);
    }
    if let EndpointType::Bulk = kind {
        return Some(2);
    }
    if let EndpointType::Interrupt = kind {
        return Some(3);
    }
    None
}

impl<R: Registers> UsbBus for Rp2350Bus<R> {
    fn alloc_ep(
        &mut self,
        direction: UsbDirection,
        address: Option<EndpointAddress>,
        kind: EndpointType,
        max_packet_size: u16,
        _interval: u8,
    ) -> Result<EndpointAddress> {
        // The driver does not serve isochronous endpoints, whose buffers are larger.
        let Some(code) = kind_code(kind) else {
            return Err(UsbError::Unsupported);
        };
        if max_packet_size > MAX_PACKET {
            return Err(UsbError::EndpointMemoryOverflow);
        }
        let input = matches!(direction, UsbDirection::In);
        let number = if let Some(address) = address {
            address.index()
        } else if code == 0 {
            0
        } else {
            let free = (1..ENDPOINTS).find(|number| {
                self.pipe(input, *number)
                    .is_some_and(|pipe| !pipe.allocated)
            });
            let Some(number) = free else {
                return Err(UsbError::EndpointOverflow);
            };
            number
        };
        let Some(mut pipe) = self.pipe(input, number) else {
            return Err(UsbError::InvalidEndpoint);
        };
        if pipe.allocated {
            return Err(UsbError::InvalidEndpoint);
        }
        pipe.allocated = true;
        pipe.kind = code;
        pipe.max_packet = max_packet_size;
        if number != 0 {
            let start = self.next_buffer.get();
            let end = start.saturating_add(BUFFER_BYTES);
            if end > DPRAM_BYTES {
                return Err(UsbError::EndpointMemoryOverflow);
            }
            pipe.buffer = start;
            self.next_buffer.set(end);
        }
        self.store(input, number, pipe);
        Ok(EndpointAddress::from_parts(number, direction))
    }

    /// The bring-up of the RP2350 datasheet, section 12.7.4.2: the dual-port RAM cleared, the
    /// controller on the PHY, the VBUS detect, the controller in device mode with PHY_ISO clear,
    /// the interrupts, the endpoints, and the pull-up last. The chip layer released the controller
    /// from reset and runs clk_usb at 48 MHz.
    fn enable(&mut self) {
        for offset in (0..DPRAM_BYTES).step_by(4) {
            self.write(offset, 0);
        }
        self.write(USB_MUXING, USB_MUXING_PHY);
        if !self.config.vbus_detect {
            self.write(USB_PWR, USB_PWR_VBUS_FORCED);
        }
        self.write(MAIN_CTRL, MAIN_CTRL_DEVICE);
        self.write(SIE_CTRL, SIE_CTRL_EP0_INT_1BUF);
        self.write(INTE, INTE_DEVICE);
        self.configure_endpoints();
        self.reset_endpoints();
        self.enabled.set(true);
        self.write(SIE_CTRL + SET, SIE_CTRL_PULLUP_EN);
    }

    fn reset(&self) {
        if !self.enabled.get() {
            return;
        }
        self.write(ADDR_ENDP, 0);
        self.reset_endpoints();
    }

    /// The stack calls this after the status stage of SET_ADDRESS, as USB 2.0, section 9.4.6
    /// states.
    fn set_device_address(&self, address: u8) {
        self.write(ADDR_ENDP, u32::from(address & 0x7F));
    }

    fn write(&self, address: EndpointAddress, buf: &[u8]) -> Result<usize> {
        if !self.enabled.get() {
            return Err(UsbError::InvalidState);
        }
        let number = address.index();
        let Some(mut pipe) = self.pipe(true, number).filter(|pipe| pipe.allocated) else {
            return Err(UsbError::InvalidEndpoint);
        };
        if buf.len() > usize::from(pipe.max_packet) {
            return Err(UsbError::BufferOverflow);
        }
        if pipe.armed || pipe.stalled {
            return Err(UsbError::WouldBlock);
        }
        let Ok(length) = u32::try_from(buf.len()) else {
            return Err(UsbError::BufferOverflow);
        };
        self.copy_in(pipe.buffer, buf);
        let pid = if pipe.data1 { BUF_DATA1 } else { 0 };
        self.hand_over(
            in_buffer_control(index_of(number)),
            BUF_FULL | BUF_LAST | pid | length,
        );
        pipe.data1 = !pipe.data1;
        pipe.armed = true;
        self.store(true, number, pipe);
        Ok(buf.len())
    }

    fn read(&self, address: EndpointAddress, buf: &mut [u8]) -> Result<usize> {
        if !self.enabled.get() {
            return Err(UsbError::InvalidState);
        }
        let number = address.index();
        if number == 0 && self.setup.get() {
            let Some(target) = buf.get_mut(..8) else {
                return Err(UsbError::BufferOverflow);
            };
            self.copy_out(SETUP_PACKET, target);
            self.setup.set(false);
            return Ok(8);
        }
        let Some(mut pipe) = self.pipe(false, number).filter(|pipe| pipe.allocated) else {
            return Err(UsbError::InvalidEndpoint);
        };
        let Some(length) = pipe.held else {
            return Err(UsbError::WouldBlock);
        };
        let Ok(count) = usize::try_from(length) else {
            return Err(UsbError::BufferOverflow);
        };
        let Some(target) = buf.get_mut(..count) else {
            return Err(UsbError::BufferOverflow);
        };
        self.copy_out(pipe.buffer, target);
        pipe.held = None;
        self.arm_out(number, &mut pipe);
        self.store(false, number, pipe);
        Ok(count)
    }

    /// A stall of endpoint 0 needs its EP_STALL_ARM bit as well as the STALL bit; the next SETUP
    /// packet clears both (RP2350 datasheet, section 12.7.3.8.1). The end of a stall of another
    /// endpoint resets its data PID to DATA0 (USB 2.0, section 9.4.5).
    fn set_stalled(&self, address: EndpointAddress, stalled: bool) {
        let number = address.index();
        let index = index_of(number);
        let input = matches!(address.direction(), UsbDirection::In);
        let (register, arm_bit) = if input {
            (in_buffer_control(index), 1)
        } else {
            (out_buffer_control(index), 2)
        };
        let Some(mut pipe) = self.pipe(input, number) else {
            return;
        };
        if stalled {
            if number == 0 {
                self.write(EP_STALL_ARM + SET, arm_bit);
            }
            self.hand_over(register, BUF_STALL);
            pipe.stalled = true;
            pipe.armed = false;
            self.store(input, number, pipe);
            return;
        }
        if !pipe.stalled {
            return;
        }
        pipe.stalled = false;
        if number != 0 {
            pipe.data1 = false;
        }
        self.write(register, 0);
        if !input && pipe.held.is_none() {
            self.arm_out(number, &mut pipe);
        }
        self.store(input, number, pipe);
    }

    fn is_stalled(&self, address: EndpointAddress) -> bool {
        let input = matches!(address.direction(), UsbDirection::In);
        self.pipe(input, address.index())
            .is_some_and(|pipe| pipe.stalled)
    }

    fn suspend(&self) {}

    fn resume(&self) {}

    fn poll(&self) -> PollResult {
        if !self.enabled.get() {
            return PollResult::None;
        }
        let status = self.read(SIE_STATUS);
        if status & SIE_BUS_RESET != 0 {
            self.write(SIE_STATUS, SIE_BUS_RESET);
            return PollResult::Reset;
        }
        if status & SIE_SETUP_REC != 0 {
            self.write(SIE_STATUS, SIE_SETUP_REC);
            self.take_setup();
        }
        let completed = self.take_buffers();
        let mut data = 0u16;
        for (number, pipe) in self.outputs.iter().enumerate() {
            if pipe.get().held.is_some() {
                data |= bit_of(number);
            }
        }
        let setup = u16::from(self.setup.get());
        if completed | data | setup == 0 {
            return PollResult::None;
        }
        PollResult::Data {
            ep_out: data,
            ep_in_complete: completed,
            ep_setup: setup,
        }
    }
}
