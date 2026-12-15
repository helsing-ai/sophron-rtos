// @relation(SPH-DRV-DWC2-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The registers of the Synopsys DWC2 USB OTG core that the device driver uses, and their bits.
//!
//! The offsets and the bits are those of the core, which each chip family places at its own base
//! address. The STM32H7 reference manual, RM0433, gives them in its USB on-the-go chapter. The
//! offset of an endpoint register wraps for an endpoint number that the core does not have; the
//! driver gives only the numbers of its configuration (SPH-DRV-USB-002).

/// The access to the registers of one core, at offsets from its base.
pub trait Registers {
    /// Reads the word register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the word register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// GOTGCTL: the OTG control and status.
pub const GOTGCTL: u32 = 0x000;
/// GOTGCTL.BVALOEN: the software gives the B-session valid signal, in place of the VBUS sensing.
pub const GOTGCTL_BVALOEN: u32 = 1 << 6;
/// GOTGCTL.BVALOVAL: the value of the B-session valid signal that the software gives.
pub const GOTGCTL_BVALOVAL: u32 = 1 << 7;
/// GOTGINT: the OTG interrupt events. A write of 1 clears a bit.
pub const GOTGINT: u32 = 0x004;
/// GOTGINT.SEDET: the B-session ended, because VBUS is no longer valid.
pub const GOTGINT_SEDET: u32 = 1 << 2;
/// GAHBCFG: the AHB configuration.
pub const GAHBCFG: u32 = 0x008;
/// GAHBCFG.GINTMSK: the core gives its interrupt.
pub const GAHBCFG_GINTMSK: u32 = 1;
/// GUSBCFG: the USB configuration.
pub const GUSBCFG: u32 = 0x00C;
/// GUSBCFG.PHYSEL: the full-speed serial transceiver.
pub const GUSBCFG_PHYSEL: u32 = 1 << 6;
/// GUSBCFG.TRDT: the shift of the USB turnaround time field.
pub const GUSBCFG_TRDT_SHIFT: u32 = 10;
/// GUSBCFG.TRDT: the mask of the USB turnaround time field.
pub const GUSBCFG_TRDT_MASK: u32 = 0xF << GUSBCFG_TRDT_SHIFT;
/// GUSBCFG.FDMOD: the core is a device, whatever the ID pin gives.
pub const GUSBCFG_FDMOD: u32 = 1 << 30;
/// GRSTCTL: the reset control.
pub const GRSTCTL: u32 = 0x010;
/// GRSTCTL.CSRST: the core soft reset.
pub const GRSTCTL_CSRST: u32 = 1;
/// GRSTCTL.RXFFLSH: the receive FIFO flush.
pub const GRSTCTL_RXFFLSH: u32 = 1 << 4;
/// GRSTCTL.TXFFLSH: the transmit FIFO flush.
pub const GRSTCTL_TXFFLSH: u32 = 1 << 5;
/// GRSTCTL.TXFNUM: the shift of the field that selects the transmit FIFO to flush.
pub const GRSTCTL_TXFNUM_SHIFT: u32 = 6;
/// GRSTCTL.TXFNUM: the value that flushes each transmit FIFO.
pub const GRSTCTL_TXFNUM_ALL: u32 = 0x10;
/// GRSTCTL.AHBIDL: the AHB master is idle.
pub const GRSTCTL_AHBIDL: u32 = 1 << 31;
/// GINTSTS: the interrupt status. A write of 1 clears a bit that the software clears.
pub const GINTSTS: u32 = 0x014;
/// GINTMSK: the interrupt mask.
pub const GINTMSK: u32 = 0x018;
/// GINTSTS.CMOD: the core is in host mode.
pub const GINT_CMOD: u32 = 1;
/// GINTSTS.MMIS: mode mismatch.
pub const GINT_MMIS: u32 = 1 << 1;
/// GINTSTS.OTGINT: an OTG event is set in GOTGINT. It clears when GOTGINT is clear.
pub const GINT_OTGINT: u32 = 1 << 2;
/// GINTSTS.RXFLVL: the receive FIFO is not empty.
pub const GINT_RXFLVL: u32 = 1 << 4;
/// GINTSTS.USBSUSP: USB suspend.
pub const GINT_USBSUSP: u32 = 1 << 11;
/// GINTSTS.USBRST: USB reset.
pub const GINT_USBRST: u32 = 1 << 12;
/// GINTSTS.ENUMDNE: the enumeration of the speed is done.
pub const GINT_ENUMDNE: u32 = 1 << 13;
/// GINTSTS.IEPINT: an IN endpoint interrupt.
pub const GINT_IEPINT: u32 = 1 << 18;
/// GINTSTS.OEPINT: an OUT endpoint interrupt.
pub const GINT_OEPINT: u32 = 1 << 19;
/// GINTSTS.WKUPINT: a resume or a remote wakeup.
pub const GINT_WKUPINT: u32 = 1 << 31;
/// GRXSTSR: the receive status, read without the pop.
pub const GRXSTSR: u32 = 0x01C;
/// GRXSTSP: the receive status, read with the pop.
pub const GRXSTSP: u32 = 0x020;
/// GRXSTS.EPNUM: the mask of the endpoint number.
pub const GRXSTS_EPNUM_MASK: u32 = 0xF;
/// GRXSTS.BCNT: the shift of the byte count.
pub const GRXSTS_BCNT_SHIFT: u32 = 4;
/// GRXSTS.BCNT: the mask of the byte count, after the shift.
pub const GRXSTS_BCNT_MASK: u32 = 0x7FF;
/// GRXSTS.PKTSTS: the shift of the packet status.
pub const GRXSTS_PKTSTS_SHIFT: u32 = 17;
/// GRXSTS.PKTSTS: the mask of the packet status, after the shift.
pub const GRXSTS_PKTSTS_MASK: u32 = 0xF;
/// PKTSTS: an OUT data packet is in the FIFO.
pub const PKTSTS_OUT_DATA: u32 = 0b0010;
/// PKTSTS: an OUT transfer completed.
pub const PKTSTS_OUT_DONE: u32 = 0b0011;
/// PKTSTS: the SETUP stage completed.
pub const PKTSTS_SETUP_DONE: u32 = 0b0100;
/// PKTSTS: a SETUP data packet is in the FIFO.
pub const PKTSTS_SETUP_DATA: u32 = 0b0110;
/// GRXFSIZ: the receive FIFO size, in words.
pub const GRXFSIZ: u32 = 0x024;
/// DIEPTXF0: the transmit FIFO of IN endpoint 0: the depth in words in bits 31:16 and the start
/// address in bits 15:0.
pub const DIEPTXF0: u32 = 0x028;
/// GCCFG: the core configuration of the transceiver.
pub const GCCFG: u32 = 0x038;
/// GCCFG.PWRDWN: the transceiver is powered.
pub const GCCFG_PWRDWN: u32 = 1 << 16;
/// GCCFG.VBDEN: the VBUS sensing of the transceiver.
pub const GCCFG_VBDEN: u32 = 1 << 21;
/// DIEPTXFx for x from 1: the transmit FIFO of IN endpoint x.
pub const fn dieptxf(endpoint: u32) -> u32 {
    0x104_u32.wrapping_add(4_u32.wrapping_mul(endpoint.wrapping_sub(1)))
}

/// DCFG: the device configuration.
pub const DCFG: u32 = 0x800;
/// DCFG.DSPD: full speed on the internal transceiver.
pub const DCFG_DSPD_FULL: u32 = 0b11;
/// DCFG.DAD: the shift of the device address.
pub const DCFG_DAD_SHIFT: u32 = 4;
/// DCFG.DAD: the mask of the device address.
pub const DCFG_DAD_MASK: u32 = 0x7F << DCFG_DAD_SHIFT;
/// DCTL: the device control.
pub const DCTL: u32 = 0x804;
/// DCTL.RWUSIG: the device signals a remote wakeup.
pub const DCTL_RWUSIG: u32 = 1;
/// DCTL.SDIS: the device is disconnected.
pub const DCTL_SDIS: u32 = 1 << 1;
/// DSTS: the device status: SUSPSTS in bit 0, the frame number of the last SOF in bits 21:8.
pub const DSTS: u32 = 0x808;
/// DIEPMSK: the mask of the IN endpoint interrupts.
pub const DIEPMSK: u32 = 0x810;
/// DOEPMSK: the mask of the OUT endpoint interrupts.
pub const DOEPMSK: u32 = 0x814;
/// DAINTMSK: the mask of the interrupt of each endpoint: IN in bits 15:0, OUT in bits 31:16.
pub const DAINTMSK: u32 = 0x81C;

/// DIEPCTLx: the control of IN endpoint x.
pub const fn diepctl(endpoint: u32) -> u32 {
    0x900_u32.wrapping_add(0x20_u32.wrapping_mul(endpoint))
}
/// DIEPINTx: the interrupts of IN endpoint x.
pub const fn diepint(endpoint: u32) -> u32 {
    0x908_u32.wrapping_add(0x20_u32.wrapping_mul(endpoint))
}
/// DIEPTSIZx: the transfer size of IN endpoint x.
pub const fn dieptsiz(endpoint: u32) -> u32 {
    0x910_u32.wrapping_add(0x20_u32.wrapping_mul(endpoint))
}
/// DTXFSTSx: the free words of the transmit FIFO of IN endpoint x.
pub const fn dtxfsts(endpoint: u32) -> u32 {
    0x918_u32.wrapping_add(0x20_u32.wrapping_mul(endpoint))
}
/// DOEPCTLx: the control of OUT endpoint x.
pub const fn doepctl(endpoint: u32) -> u32 {
    0xB00_u32.wrapping_add(0x20_u32.wrapping_mul(endpoint))
}
/// DOEPINTx: the interrupts of OUT endpoint x.
pub const fn doepint(endpoint: u32) -> u32 {
    0xB08_u32.wrapping_add(0x20_u32.wrapping_mul(endpoint))
}
/// DOEPTSIZx: the transfer size of OUT endpoint x.
pub const fn doeptsiz(endpoint: u32) -> u32 {
    0xB10_u32.wrapping_add(0x20_u32.wrapping_mul(endpoint))
}
/// The FIFO window of endpoint x: a write pushes to its transmit FIFO, and a read pops from the
/// receive FIFO.
pub const fn fifo(endpoint: u32) -> u32 {
    0x1000_u32.wrapping_mul(endpoint.wrapping_add(1))
}

/// DxEPCTL.EPENA: the endpoint is enabled.
pub const EPCTL_EPENA: u32 = 1 << 31;
/// DxEPCTL.EPDIS: the endpoint is disabled.
pub const EPCTL_EPDIS: u32 = 1 << 30;
/// DxEPCTL.SD0PID: the next data PID is DATA0.
pub const EPCTL_SD0PID: u32 = 1 << 28;
/// DxEPCTL.SNAK: the endpoint answers NAK.
pub const EPCTL_SNAK: u32 = 1 << 27;
/// DxEPCTL.CNAK: the endpoint stops the NAK answer.
pub const EPCTL_CNAK: u32 = 1 << 26;
/// DIEPCTL.TXFNUM: the shift of the transmit FIFO number.
pub const EPCTL_TXFNUM_SHIFT: u32 = 22;
/// DxEPCTL.STALL: the endpoint answers STALL.
pub const EPCTL_STALL: u32 = 1 << 21;
/// DxEPCTL.EPTYP: the shift of the endpoint type.
pub const EPCTL_EPTYP_SHIFT: u32 = 18;
/// DxEPCTL.USBAEP: the endpoint is active in the configuration.
pub const EPCTL_USBAEP: u32 = 1 << 15;
/// DIEPCTL0.MPSIZ: a packet of 64 bytes on endpoint 0. Endpoint 0 gives the packet size as a
/// code; another endpoint gives it in bytes.
pub const EPCTL0_MPSIZ_64: u32 = 0b00;
/// DxEPINT.XFRC: the transfer completed.
pub const EPINT_XFRC: u32 = 1;
/// DxEPINT.EPDISD: the endpoint is disabled, after a write of EPDIS.
pub const EPINT_EPDISD: u32 = 1 << 1;
/// DOEPINT.STUP: the SETUP stage is done.
pub const EPINT_STUP: u32 = 1 << 3;
/// DxEPTSIZ.PKTCNT: the shift of the packet count.
pub const EPTSIZ_PKTCNT_SHIFT: u32 = 19;
/// DOEPTSIZ0.STUPCNT: three SETUP packets in a row.
pub const EPTSIZ_STUPCNT_3: u32 = 0b11 << 29;
