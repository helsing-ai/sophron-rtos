// @relation(SPH-DRV-RPUSB-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The registers of the RP2350 USB controller that the device driver uses, and their bits (RP2350
//! datasheet, section 12.7).
//!
//! The driver reaches one window of 128 KiB: the dual-port RAM at offset 0, and the registers at
//! offset 0x10000. The registers have the atomic aliases of the chip at +0x2000 (set) and +0x3000
//! (clear); the dual-port RAM has none.

/// The access to the window of one controller, at offsets from its base.
pub trait Registers {
    /// Reads the word at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the word at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// The size of the dual-port RAM in bytes.
pub const DPRAM_BYTES: u32 = 0x1000;
/// The SETUP packet in the dual-port RAM: 8 bytes.
pub const SETUP_PACKET: u32 = 0x000;
/// The buffer of endpoint 0, shared by IN and OUT.
pub const EP0_BUFFER: u32 = 0x100;
/// The first data buffer of the other endpoints.
pub const FIRST_BUFFER: u32 = 0x180;
/// The size of one data buffer.
pub const BUFFER_BYTES: u32 = 64;

/// The endpoint control register of IN endpoint `n`, 1 to 15.
pub const fn in_control(n: u32) -> u32 {
    0x008_u32.wrapping_add(n.wrapping_sub(1).wrapping_mul(8))
}

/// The endpoint control register of OUT endpoint `n`, 1 to 15.
pub const fn out_control(n: u32) -> u32 {
    in_control(n).wrapping_add(4)
}

/// The buffer control register of IN endpoint `n`, 0 to 15.
pub const fn in_buffer_control(n: u32) -> u32 {
    0x080_u32.wrapping_add(n.wrapping_mul(8))
}

/// The buffer control register of OUT endpoint `n`, 0 to 15.
pub const fn out_buffer_control(n: u32) -> u32 {
    in_buffer_control(n).wrapping_add(4)
}

/// Endpoint control: the endpoint is enabled.
pub const EP_ENABLE: u32 = 1 << 31;
/// Endpoint control: an interrupt for each buffer that the controller completes.
pub const EP_INT_PER_BUFFER: u32 = 1 << 29;
/// Endpoint control: the endpoint type, in bits 26 and 27.
pub const EP_TYPE_SHIFT: u32 = 26;

/// Buffer control: the buffer holds data (IN: the processor filled it; OUT: the controller did).
pub const BUF_FULL: u32 = 1 << 15;
/// Buffer control: the last buffer of the transfer.
pub const BUF_LAST: u32 = 1 << 14;
/// Buffer control: the data PID, DATA1 when set.
pub const BUF_DATA1: u32 = 1 << 13;
/// Buffer control: send STALL.
pub const BUF_STALL: u32 = 1 << 11;
/// Buffer control: the controller owns the buffer.
pub const BUF_AVAILABLE: u32 = 1 << 10;
/// Buffer control: the length of the transfer, bits 0 to 9.
pub const BUF_LENGTH: u32 = 0x3FF;

/// The base of the registers in the window.
const REGS: u32 = 0x1_0000;
/// The offset of the set alias of a register.
pub const SET: u32 = 0x2000;

/// ADDR_ENDP: the device address, bits 0 to 6.
pub const ADDR_ENDP: u32 = REGS;
/// MAIN_CTRL: CONTROLLER_EN in bit 0; PHY_ISO in bit 2 resets to 1 and isolates the PHY.
pub const MAIN_CTRL: u32 = REGS + 0x040;
/// MAIN_CTRL.CONTROLLER_EN in device mode, with PHY_ISO clear.
pub const MAIN_CTRL_DEVICE: u32 = 1;
/// SIE_CTRL.
pub const SIE_CTRL: u32 = REGS + 0x04C;
/// SIE_CTRL.EP0_INT_1BUF: an interrupt for each buffer of endpoint 0.
pub const SIE_CTRL_EP0_INT_1BUF: u32 = 1 << 29;
/// SIE_CTRL.PULLUP_EN: the D+ pull-up that connects the device.
pub const SIE_CTRL_PULLUP_EN: u32 = 1 << 16;
/// SIE_STATUS. The event bits clear on a write of 1.
pub const SIE_STATUS: u32 = REGS + 0x050;
/// SIE_STATUS.BUS_RESET.
pub const SIE_BUS_RESET: u32 = 1 << 19;
/// SIE_STATUS.SETUP_REC: a SETUP packet is in the dual-port RAM.
pub const SIE_SETUP_REC: u32 = 1 << 17;
/// BUFF_STATUS: bit 2n for IN endpoint n, bit 2n + 1 for OUT endpoint n. A write of 1 clears a bit.
pub const BUFF_STATUS: u32 = REGS + 0x058;
/// EP_STALL_ARM: bit 0 for IN endpoint 0, bit 1 for OUT endpoint 0. A SETUP packet clears both.
pub const EP_STALL_ARM: u32 = REGS + 0x068;
/// USB_MUXING.
pub const USB_MUXING: u32 = REGS + 0x074;
/// USB_MUXING: TO_PHY and SOFTCON.
pub const USB_MUXING_PHY: u32 = (1 << 3) | 1;
/// USB_PWR.
pub const USB_PWR: u32 = REGS + 0x078;
/// USB_PWR: VBUS_DETECT_OVERRIDE_EN and VBUS_DETECT, for a board with no VBUS detect input.
pub const USB_PWR_VBUS_FORCED: u32 = (1 << 3) | (1 << 2);
/// INTE.
pub const INTE: u32 = REGS + 0x090;
/// INTE: SETUP_REQ, BUS_RESET and BUFF_STATUS.
pub const INTE_DEVICE: u32 = (1 << 16) | (1 << 12) | (1 << 4);
