// @relation(SPH-DRV-STM32L4-001, SPH-DRV-STM32L4-023, scope=file, role=Implements)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The registers of the bxCAN and their bits.
//!
//! The source of each value is RM0394 Rev 5, section 45.9 (pages 1518 to 1541). Each offset is an
//! offset from the base of the controller, and table 281 (pages 1538 to 1541) gives the register
//! map. The controller has one 1 KB register block (DS11453 Rev 3, table 18, page 82: CAN1 at
//! 0x4000_6400 to 0x4000_67FF). The highest offset that the driver uses is [`F0R2`].

/// CAN_MCR, the master control register (page 1518). Reset value 0x0001_0002.
pub const MCR: u32 = 0x000;
/// CAN_MSR, the master status register (page 1520). Reset value 0x0000_0C02.
pub const MSR: u32 = 0x004;
/// CAN_TSR, the transmit status register (page 1521). Reset value 0x1C00_0000.
pub const TSR: u32 = 0x008;
/// CAN_RF0R, the receive FIFO 0 register (page 1524).
pub const RF0R: u32 = 0x00C;
/// CAN_IER, the interrupt enable register (page 1524).
pub const IER: u32 = 0x014;
/// CAN_ESR, the error status register (page 1526).
pub const ESR: u32 = 0x018;
/// CAN_BTR, the bit timing register (page 1527). Reset value 0x0123_0000.
pub const BTR: u32 = 0x01C;

/// CAN_TI0R, the identifier register of transmit mailbox 0 (page 1529).
pub const TI0R: u32 = 0x180;
/// CAN_TDT0R, the data length register of transmit mailbox 0 (page 1530).
pub const TDT0R: u32 = 0x184;
/// CAN_TDL0R, data bytes 0 to 3 of transmit mailbox 0 (page 1530).
pub const TDL0R: u32 = 0x188;
/// CAN_TDH0R, data bytes 4 to 7 of transmit mailbox 0 (page 1531).
pub const TDH0R: u32 = 0x18C;
/// The distance between two transmit mailboxes: mailbox x starts at [`TI0R`] + x × 0x10 (page
/// 1529).
pub const MAILBOX_STRIDE: u32 = 0x10;
/// The number of transmit mailboxes (section 45.3.3, page 1500).
pub const MAILBOXES: u32 = 3;

/// CAN_RI0R, the identifier register of the output mailbox of receive FIFO 0 (page 1531).
pub const RI0R: u32 = 0x1B0;
/// CAN_RDT0R, the data length register of the output mailbox of receive FIFO 0 (page 1532).
pub const RDT0R: u32 = 0x1B4;
/// CAN_RDL0R, data bytes 0 to 3 of the output mailbox of receive FIFO 0 (page 1533).
pub const RDL0R: u32 = 0x1B8;
/// CAN_RDH0R, data bytes 4 to 7 of the output mailbox of receive FIFO 0 (page 1533).
pub const RDH0R: u32 = 0x1BC;

/// CAN_FMR, the filter master register (page 1534). Reset value 0x2A1C_0E01.
pub const FMR: u32 = 0x200;
/// CAN_FM1R, the filter mode register (page 1534).
pub const FM1R: u32 = 0x204;
/// CAN_FS1R, the filter scale register (page 1535).
pub const FS1R: u32 = 0x20C;
/// CAN_FFA1R, the filter FIFO assignment register (page 1535).
pub const FFA1R: u32 = 0x214;
/// CAN_FA1R, the filter activation register (page 1536).
pub const FA1R: u32 = 0x21C;
/// CAN_F0R1, register 1 of filter bank 0: the identifier in mask mode (page 1536).
pub const F0R1: u32 = 0x240;
/// CAN_F0R2, register 2 of filter bank 0: the mask in mask mode (page 1536).
pub const F0R2: u32 = 0x244;
/// The distance between two filter banks: bank i starts at [`F0R1`] + i × 8 (table 281).
pub const FILTER_BANK_STRIDE: u32 = 8;
/// The number of filter banks (section 45.7.4, page 1508).
pub const FILTER_BANKS: u32 = 14;

/// CAN_MCR.INRQ: the initialisation request.
pub const MCR_INRQ: u32 = 1;
/// CAN_MCR.SLEEP: the Sleep mode request. The bit is set after reset.
pub const MCR_SLEEP: u32 = 1 << 1;
/// CAN_MCR.TXFP: the transmit mailboxes send in the order of the requests.
pub const MCR_TXFP: u32 = 1 << 2;
/// CAN_MCR.RFLM: a full receive FIFO discards the next frame.
pub const MCR_RFLM: u32 = 1 << 3;
/// CAN_MCR.NART: no automatic retransmission.
pub const MCR_NART: u32 = 1 << 4;
/// CAN_MCR.AWUM: automatic wake-up from Sleep mode.
pub const MCR_AWUM: u32 = 1 << 5;
/// CAN_MCR.ABOM: automatic bus-off management.
pub const MCR_ABOM: u32 = 1 << 6;
/// CAN_MCR.TTCM: time-triggered communication mode. ES0318 Rev 11, section 2.21.1 (page 39):
/// the mode is not supported, and the bit must stay 0.
pub const MCR_TTCM: u32 = 1 << 7;
/// CAN_MCR.RESET: the software master reset. The bit clears itself.
pub const MCR_RESET: u32 = 1 << 15;
/// CAN_MCR.DBF: the controller stops while the core is halted by the debugger. The bit is set
/// after reset.
pub const MCR_DBF: u32 = 1 << 16;
/// The options that the driver sets (SPH-DRV-STM32L4-001, SPH-DRV-STM32L4-012). NART, AWUM, TTCM
/// and DBF stay 0.
pub const MCR_OPTIONS: u32 = MCR_TXFP | MCR_RFLM | MCR_ABOM;
/// The bits of CAN_MCR that the driver writes and reads back. RESET reads 0.
pub const MCR_CONTROL: u32 = MCR_INRQ
    | MCR_SLEEP
    | MCR_TXFP
    | MCR_RFLM
    | MCR_NART
    | MCR_AWUM
    | MCR_ABOM
    | MCR_TTCM
    | MCR_DBF;

/// CAN_MSR.INAK: the controller is in initialisation mode.
pub const MSR_INAK: u32 = 1;
/// CAN_MSR.SLAK: the controller is in Sleep mode.
pub const MSR_SLAK: u32 = 1 << 1;
/// INAK and SLAK. The controller is in normal mode when both are 0 (section 45.4, page 1501).
pub const MSR_MODE: u32 = MSR_INAK | MSR_SLAK;

/// CAN_TSR.ABRQ0, ABRQ1 and ABRQ2: abort the request of each transmit mailbox.
pub const TSR_ABRQ_ALL: u32 = (1 << 7) | (1 << 15) | (1 << 23);
/// The position of CAN_TSR.CODE: the number of the next empty transmit mailbox.
pub const TSR_CODE_SHIFT: u32 = 24;
/// The width mask of CAN_TSR.CODE.
pub const TSR_CODE_MASK: u32 = 0b11;
/// CAN_TSR.TME0: transmit mailbox 0 is empty. TME1 and TME2 follow at the next two bits.
pub const TSR_TME0: u32 = 1 << 26;
/// CAN_TSR.TME0, TME1 and TME2.
pub const TSR_TME_ALL: u32 = 0b111 << 26;

/// CAN_RF0R.FMP0: the number of frames in receive FIFO 0.
pub const RF0R_FMP: u32 = 0b11;
/// CAN_RF0R.FULL0: receive FIFO 0 holds three frames. Cleared by a write of 1.
pub const RF0R_FULL: u32 = 1 << 3;
/// CAN_RF0R.FOVR0: receive FIFO 0 lost a frame. Cleared by a write of 1.
pub const RF0R_FOVR: u32 = 1 << 4;
/// CAN_RF0R.RFOM0: release the output mailbox. The hardware clears it when the release is done.
pub const RF0R_RFOM: u32 = 1 << 5;

/// CAN_IER.FMPIE0: the FIFO 0 interrupt while FIFO 0 holds a frame (page 1526).
pub const IER_FMPIE0: u32 = 1 << 1;
/// The defined bits of CAN_IER: TMEIE to FOVIE1 (bits 0 to 6), EWGIE to LECIE (bits 8 to 11),
/// ERRIE (bit 15), WKUIE (bit 16) and SLKIE (bit 17).
pub const IER_ALL: u32 = 0x0003_8F7F;

/// CAN_ESR.EWGF: an error counter reached the warning level of 96.
pub const ESR_EWGF: u32 = 1;
/// CAN_ESR.EPVF: an error counter is above 127, the error passive level.
pub const ESR_EPVF: u32 = 1 << 1;
/// CAN_ESR.BOFF: the controller is in the bus-off state.
pub const ESR_BOFF: u32 = 1 << 2;
/// The position of CAN_ESR.LEC, the last error code.
pub const ESR_LEC_SHIFT: u32 = 4;
/// The width mask of CAN_ESR.LEC.
pub const ESR_LEC_MASK: u32 = 0b111;
/// CAN_ESR.LEC = 0b111, the code that only software sets.
pub const ESR_LEC_SOFTWARE: u32 = 0b111 << 4;
/// The position of CAN_ESR.TEC, the low byte of the 9-bit transmit error counter.
pub const ESR_TEC_SHIFT: u32 = 16;
/// The position of CAN_ESR.REC, the receive error counter.
pub const ESR_REC_SHIFT: u32 = 24;

/// The fields of CAN_BTR: SILM (bit 31), LBKM (bit 30), SJW (bits 25:24), TS2 (bits 22:20), TS1
/// (bits 19:16) and BRP (bits 9:0). The other bits are reserved and stay 0.
pub const BTR_FIELDS: u32 = 0xC37F_03FF;

/// CAN_TIxR.TXRQ: the transmit request.
pub const ID_TXRQ: u32 = 1;
/// CAN_TIxR.RTR and CAN_RIxR.RTR: a remote frame.
pub const ID_RTR: u32 = 1 << 1;
/// CAN_TIxR.IDE and CAN_RIxR.IDE: an extended identifier.
pub const ID_IDE: u32 = 1 << 2;
/// The position of the 29-bit identifier in CAN_TIxR, CAN_RIxR and a 32-bit filter register:
/// EXID bits 28:18 in bits 31:21 and EXID bits 17:0 in bits 20:3 (pages 1529 and 1531, figure 491).
pub const ID_SHIFT: u32 = 3;
/// CAN_TDTxR.DLC and CAN_RDTxR.DLC: the data length code (bits 3:0).
pub const DLC_MASK: u32 = 0xF;

/// CAN_FMR.FINIT: filter initialisation mode. While it is 1, the controller receives no frame.
pub const FMR_FINIT: u32 = 1;
/// The reset value of CAN_FMR. Bits 31:1 are reserved and must keep this value (page 1534).
pub const FMR_RESET: u32 = 0x2A1C_0E01;
/// The reserved bits of CAN_FMR at their reset value, with FINIT at 0.
pub const FMR_RESERVED: u32 = FMR_RESET & !FMR_FINIT;
/// The defined bits of CAN_FM1R, CAN_FS1R, CAN_FFA1R and CAN_FA1R: one bit for each filter bank.
pub const FILTER_BITS: u32 = 0x3FFF;
/// The bit of filter bank 0 in CAN_FS1R and CAN_FA1R.
pub const BANK0: u32 = 1;
