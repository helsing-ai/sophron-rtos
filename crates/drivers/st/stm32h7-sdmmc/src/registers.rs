// @relation(SPH-DRV-STM32H7-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The registers of the SDMMC peripheral of the STM32H7 that the driver uses, and their bits
//! (RM0433, section 55.10).

/// SDMMC_POWER: the power control.
pub const POWER: u32 = 0x000;
/// SDMMC_POWER.PWRCTRL: power-on, the clock runs to the card.
pub const POWER_ON: u32 = 0b11;
/// SDMMC_CLKCR: the clock control.
pub const CLKCR: u32 = 0x004;
/// SDMMC_CLKCR.WIDBUS: the shift of the bus width field; 1 is the 4-bit bus.
pub const CLKCR_WIDBUS_SHIFT: u32 = 14;
/// SDMMC_CLKCR.HWFC_EN: the hardware flow control, which stops the card clock when the FIFO cannot
/// take or give data.
pub const CLKCR_HWFC_EN: u32 = 1 << 17;
/// SDMMC_ARGR: the command argument.
pub const ARGR: u32 = 0x008;
/// SDMMC_CMDR: the command.
pub const CMDR: u32 = 0x00C;
/// SDMMC_CMDR.CMDTRANS: the command starts a data transfer.
pub const CMDR_CMDTRANS: u32 = 1 << 6;
/// SDMMC_CMDR.WAITRESP: the shift of the response field.
pub const CMDR_WAITRESP_SHIFT: u32 = 8;
/// SDMMC_CMDR.CPSMEN: the command path starts.
pub const CMDR_CPSMEN: u32 = 1 << 12;
/// SDMMC_RESP1R: bits 127 to 96 of a long response, or the short response.
pub const RESP1: u32 = 0x014;
/// SDMMC_RESP2R.
pub const RESP2: u32 = 0x018;
/// SDMMC_RESP3R.
pub const RESP3: u32 = 0x01C;
/// SDMMC_RESP4R.
pub const RESP4: u32 = 0x020;
/// SDMMC_DTIMER: the data timeout, in card clock periods.
pub const DTIMER: u32 = 0x024;
/// SDMMC_DLENR: the data length in bytes.
pub const DLENR: u32 = 0x028;
/// SDMMC_DCTRL: the data control.
pub const DCTRL: u32 = 0x02C;
/// SDMMC_DCTRL.DTDIR: from the card to the controller.
pub const DCTRL_DTDIR: u32 = 1 << 1;
/// SDMMC_DCTRL.DBLOCKSIZE: the shift of the block size field, a power of two.
pub const DCTRL_DBLOCKSIZE_SHIFT: u32 = 4;
/// SDMMC_STAR: the status.
pub const STAR: u32 = 0x034;
/// SDMMC_MASKR: the interrupt mask, with the bit of each flag of SDMMC_STAR that it enables.
pub const MASKR: u32 = 0x03C;
/// SDMMC_ICR: the interrupt clear. A write of 1 clears a flag of SDMMC_STAR.
pub const ICR: u32 = 0x038;
/// Each flag that SDMMC_ICR clears.
pub const ICR_ALL: u32 = 0x1FE0_0FFF;
/// SDMMC_IDMACTRLR: the internal DMA control.
pub const IDMACTRLR: u32 = 0x050;
/// SDMMC_IDMACTRLR.IDMAEN: the internal DMA moves the data.
pub const IDMACTRL_IDMAEN: u32 = 1;
/// SDMMC_IDMABASE0R: the address of the buffer of the internal DMA, word aligned.
pub const IDMABASE0R: u32 = 0x058;

/// SDMMC_STAR.CCRCFAIL: a response with a wrong CRC.
pub const STA_CCRCFAIL: u32 = 1;
/// SDMMC_STAR.DCRCFAIL: a data block with a wrong CRC.
pub const STA_DCRCFAIL: u32 = 1 << 1;
/// SDMMC_STAR.CTIMEOUT: no response.
pub const STA_CTIMEOUT: u32 = 1 << 2;
/// SDMMC_STAR.DTIMEOUT: no data, or a busy card, within SDMMC_DTIMER.
pub const STA_DTIMEOUT: u32 = 1 << 3;
/// SDMMC_STAR.TXUNDERR: the transmit FIFO ran empty.
pub const STA_TXUNDERR: u32 = 1 << 4;
/// SDMMC_STAR.RXOVERR: the receive FIFO overflowed.
pub const STA_RXOVERR: u32 = 1 << 5;
/// SDMMC_STAR.CMDREND: a response with a correct CRC.
pub const STA_CMDREND: u32 = 1 << 6;
/// SDMMC_STAR.CMDSENT: a command with no response is sent.
pub const STA_CMDSENT: u32 = 1 << 7;
/// SDMMC_STAR.DATAEND: the data transfer ended with no error.
pub const STA_DATAEND: u32 = 1 << 8;
/// SDMMC_STAR.CPSMACT: the command path is active.
pub const STA_CPSMACT: u32 = 1 << 13;
/// SDMMC_STAR.IDMATE: the internal DMA failed.
pub const STA_IDMATE: u32 = 1 << 27;
