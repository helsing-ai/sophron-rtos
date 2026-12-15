// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-042, SPH-LIB-DEV-043, SPH-LIB-DEV-044, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register map of the MCP2518FD and the encoding of its SPI instruction header.
//!
//! Each register is 32 bits wide and goes on SPI with its low byte first. The page numbers refer
//! to the MCP2518FD data sheet DS20006027B.

/// The RESET command: the device resets each register and enters Configuration mode (table 4-1).
pub const CMD_RESET: u8 = 0x0;
/// The READ command (table 4-1).
pub const CMD_READ: u8 = 0x3;
/// The WRITE command (table 4-1).
pub const CMD_WRITE: u8 = 0x2;
/// The READ_CRC command: address, length, data, then the CRC from the device (table 4-1).
pub const CMD_READ_CRC: u8 = 0xB;
/// The WRITE_CRC command: address, length, data, then the CRC from the host. The device writes
/// each byte before it checks the CRC (section 4.3.3, p. 73).
pub const CMD_WRITE_CRC: u8 = 0xA;
/// The WRITE_SAFE command: address, one SFR byte or one RAM word, then the CRC. The device writes
/// the data only when the CRC matches (sections 4.3.4 and 4.3.7, p. 73 and 74).
pub const CMD_WRITE_SAFE: u8 = 0xC;

/// The start value of the SPI CRC: the device resets its CRC calculator to 0xFFFF when nCS goes
/// low (section 4.3.1, p. 72).
pub const CRC_INIT: u16 = 0xFFFF;
/// The generator polynomial of the SPI CRC, 0x8005 (section 4.3, p. 72).
pub const CRC_POLY: u16 = 0x8005;
/// The bytes of the CRC after the data of a CRC instruction, high byte first.
pub const CRC_BYTES: usize = 2;
/// The bytes of the header of READ_CRC and WRITE_CRC: the command and address, and the length.
pub const CRC_HEADER_BYTES: usize = 3;

/// The highest address that the 12-bit address field holds.
pub const ADDRESS_MAX: u16 = 0xFFF;

/// CAN control register.
pub const C1CON: u16 = 0x000;
/// Nominal bit time configuration register.
pub const C1NBTCFG: u16 = 0x004;
/// Data bit time configuration register.
pub const C1DBTCFG: u16 = 0x008;
/// Transmitter delay compensation register.
pub const C1TDC: u16 = 0x00C;
/// Interrupt register: flags in bits 15:0, enables in bits 31:16.
pub const C1INT: u16 = 0x01C;
/// Transmit and receive error count register.
pub const C1TREC: u16 = 0x034;
/// Bus diagnostic register 0.
pub const C1BDIAG0: u16 = 0x038;
/// Bus diagnostic register 1.
pub const C1BDIAG1: u16 = 0x03C;
/// Transmit event FIFO control register.
pub const C1TEFCON: u16 = 0x040;
/// Transmit event FIFO status register.
pub const C1TEFSTA: u16 = 0x044;
/// Control register of FIFO 1, the receive FIFO.
pub const C1FIFOCON1: u16 = 0x05C;
/// Status register of FIFO 1.
pub const C1FIFOSTA1: u16 = 0x060;
/// User address register of FIFO 1.
pub const C1FIFOUA1: u16 = 0x064;
/// Control register of FIFO 2, the transmit FIFO.
pub const C1FIFOCON2: u16 = 0x068;
/// Status register of FIFO 2.
pub const C1FIFOSTA2: u16 = 0x06C;
/// User address register of FIFO 2.
pub const C1FIFOUA2: u16 = 0x070;
/// Filter control register 0: filters 0 to 3.
pub const C1FLTCON0: u16 = 0x1D0;
/// Filter object register 0.
pub const C1FLTOBJ0: u16 = 0x1F0;
/// Mask register 0.
pub const C1MASK0: u16 = 0x1F4;
/// Oscillator control register.
pub const OSC: u16 = 0xE00;
/// Input and output control register.
pub const IOCON: u16 = 0xE04;
/// CRC register: the flags of the SPI CRC instructions (register 3-3, p. 20).
pub const CRC: u16 = 0xE08;
/// ECC control register (register 3-4, p. 21).
pub const ECCCON: u16 = 0xE0C;
/// ECC status register (register 3-5, p. 22).
pub const ECCSTAT: u16 = 0xE10;
/// Device ID register: ID in bits 7:4 and REV in bits 3:0 (register 3-6, p. 23).
pub const DEVID: u16 = 0xE14;
/// DEVID: the implemented bits. Bits 31:8 read 0.
pub const DEVID_MASK: u32 = 0xFF;

/// The first address of the message RAM.
pub const RAM_BASE: u16 = 0x400;
/// The first address after the message RAM: the RAM holds 2 KiB.
pub const RAM_END: u16 = 0xC00;

/// C1CON after a reset: Configuration mode in REQOP and OPMOD, TXQEN, STEF, WFT = 11, WAKFIL,
/// PXEDIS and ISOCRCEN (register 3-7, p. 26). BUSY is 0.
pub const C1CON_RESET: u32 = 0x0498_0760;
/// C1CON: the request operation mode field.
pub const C1CON_REQOP_MASK: u32 = 0x0700_0000;
/// C1CON: the shift of the request operation mode field.
pub const C1CON_REQOP_SHIFT: u32 = 24;
/// C1CON: the operation mode status field.
pub const C1CON_OPMOD_MASK: u32 = 0x00E0_0000;
/// C1CON: the shift of the operation mode status field.
pub const C1CON_OPMOD_SHIFT: u32 = 21;
/// C1CON: enable the transmit queue.
pub const C1CON_TXQEN: u32 = 1 << 20;
/// C1CON: store each transmitted message in the transmit event FIFO.
pub const C1CON_STEF: u32 = 1 << 19;
/// C1CON: transmit ESI in gateway mode.
pub const C1CON_ESIGM: u32 = 1 << 17;
/// C1CON: restrict the retransmission attempts to FIFOCON.TXAT.
pub const C1CON_RTXAT: u32 = 1 << 16;
/// C1CON: the controller is sending or receiving a frame. The controller sets it.
pub const C1CON_BUSY: u32 = 1 << 11;
/// C1CON: the wake-up filter time field, bits 10:9.
pub const C1CON_WFT_MASK: u32 = 0x3 << 9;
/// C1CON: the wake-up filter time T11FILTER, the reset value of WFT (register 3-7, p. 27).
pub const C1CON_WFT_T11FILTER: u32 = 0x3 << 9;
/// C1CON: enable the wake-up filter.
pub const C1CON_WAKFIL: u32 = 1 << 8;
/// C1CON: treat a protocol exception as a form error.
pub const C1CON_PXEDIS: u32 = 1 << 6;
/// C1CON: use the CRC of ISO 11898-1:2015 in CAN FD frames.
pub const C1CON_ISOCRCEN: u32 = 1 << 5;
/// C1CON: Configuration mode in the REQOP field.
pub const C1CON_REQOP_CONFIGURATION: u32 = 4 << C1CON_REQOP_SHIFT;

/// The full C1CON word of the bring-up. Each field keeps its reset value, but three: TXQEN is 0,
/// because the RAM layout has no transmit queue; ESIGM is 1, so that ESI is recessive in gateway
/// mode; RTXAT is 1, so that FIFOCON.TXAT limits the retransmissions. ISOCRCEN stays 1 for the
/// ISO CRC (SPH-LIB-DEV-042), and WFT stays T11FILTER.
pub const C1CON_CONFIGURED: u32 = C1CON_REQOP_CONFIGURATION
    | C1CON_STEF
    | C1CON_ESIGM
    | C1CON_RTXAT
    | C1CON_WFT_T11FILTER
    | C1CON_WAKFIL
    | C1CON_PXEDIS
    | C1CON_ISOCRCEN;
/// The C1CON bits that the read-back compares. The controller sets OPMOD and BUSY, and a change
/// of mode writes REQOP.
pub const C1CON_CONTROL: u32 = !(C1CON_REQOP_MASK | C1CON_OPMOD_MASK | C1CON_BUSY);

/// C1TDC: the automatic mode of the transmitter delay compensation, TDCMOD = 10, its reset value
/// (register 3-10, p. 31).
pub const TDC_TDCMOD_AUTO: u32 = 0x2 << 16;
/// C1TDC: the shift of TDCO, bits 14:8.
pub const TDC_TDCO_SHIFT: u32 = 8;
/// C1TDC: the largest positive TDCO, in system clocks.
pub const TDC_TDCO_MAX: u32 = 63;

/// C1INT: transmit FIFO flag.
pub const C1INT_TXIF: u32 = 1 << 0;
/// C1INT: receive FIFO flag.
pub const C1INT_RXIF: u32 = 1 << 1;
/// C1INT: time base counter overflow flag.
pub const C1INT_TBCIF: u32 = 1 << 2;
/// C1INT: operation mode change flag.
pub const C1INT_MODIF: u32 = 1 << 3;
/// C1INT: transmit event FIFO flag.
pub const C1INT_TEFIF: u32 = 1 << 4;
/// C1INT: ECC error flag.
pub const C1INT_ECCIF: u32 = 1 << 8;
/// C1INT: SPI CRC error flag.
pub const C1INT_SPICRCIF: u32 = 1 << 9;
/// C1INT: transmit attempts exhausted flag.
pub const C1INT_TXATIF: u32 = 1 << 10;
/// C1INT: receive FIFO overflow flag.
pub const C1INT_RXOVIF: u32 = 1 << 11;
/// C1INT: system error flag.
pub const C1INT_SERRIF: u32 = 1 << 12;
/// C1INT: CAN bus error flag.
pub const C1INT_CERRIF: u32 = 1 << 13;
/// C1INT: bus wake-up flag.
pub const C1INT_WAKIF: u32 = 1 << 14;
/// C1INT: invalid message flag.
pub const C1INT_IVMIF: u32 = 1 << 15;
/// C1INT: the flag bits. Bits 7 to 5 are unimplemented (register 3-14), so a write puts 0 in them.
pub const C1INT_FLAGS: u32 = C1INT_TXIF
    | C1INT_RXIF
    | C1INT_TBCIF
    | C1INT_MODIF
    | C1INT_TEFIF
    | C1INT_ECCIF
    | C1INT_SPICRCIF
    | C1INT_TXATIF
    | C1INT_RXOVIF
    | C1INT_SERRIF
    | C1INT_CERRIF
    | C1INT_WAKIF
    | C1INT_IVMIF;
/// C1INT: the HS/C flags. The hardware sets them and the application clears them with a write of
/// 0 (register 3-14, note 1, p. 36). Each other flag follows its source and is read-only.
pub const C1INT_CLEARABLE: u32 =
    C1INT_IVMIF | C1INT_WAKIF | C1INT_CERRIF | C1INT_SERRIF | C1INT_MODIF | C1INT_TBCIF;
/// C1INT: the enable bits.
pub const C1INT_ENABLES: u32 = 0xFFFF_0000;
/// C1INT: receive FIFO interrupt enable.
pub const C1INT_RXIE: u32 = 1 << 17;
/// C1INT: mode change interrupt enable.
pub const C1INT_MODIE: u32 = 1 << 19;
/// C1INT: transmit event FIFO interrupt enable.
pub const C1INT_TEFIE: u32 = 1 << 20;

/// The interrupts that the bring-up enables: receive, transmit event and mode change. The error
/// interrupts stay off, so that a bus with many errors does not hold the interrupt line.
pub const C1INT_INIT: u32 = C1INT_RXIE | C1INT_TEFIE | C1INT_MODIE;

/// C1TREC: the receive error counter field.
pub const C1TREC_REC_MASK: u32 = 0x0000_00FF;
/// C1TREC: the transmit error counter field.
pub const C1TREC_TEC_MASK: u32 = 0x0000_FF00;
/// C1TREC: the shift of the transmit error counter.
pub const C1TREC_TEC_SHIFT: u32 = 8;
/// C1TREC: the transmitter or the receiver is in the error warning state.
pub const C1TREC_EWARN: u32 = 1 << 16;
/// C1TREC: the receiver is in the error warning state.
pub const C1TREC_RXWARN: u32 = 1 << 17;
/// C1TREC: the transmitter is in the error warning state.
pub const C1TREC_TXWARN: u32 = 1 << 18;
/// C1TREC: the receiver is error passive.
pub const C1TREC_RXBP: u32 = 1 << 19;
/// C1TREC: the transmitter is error passive.
pub const C1TREC_TXBP: u32 = 1 << 20;
/// C1TREC: the transmitter is bus-off. The bit is also 1 in Configuration mode (p. 43).
pub const C1TREC_TXBO: u32 = 1 << 21;

/// FIFOCON: the not-full or not-empty interrupt enable.
pub const FIFOCON_TFNRFNIE: u32 = 1 << 0;
/// FIFOCON: the FIFO transmits.
pub const FIFOCON_TXEN: u32 = 1 << 7;
/// FIFOCON: increment the head or the tail of the FIFO.
pub const FIFOCON_UINC: u32 = 1 << 8;
/// FIFOCON: request the transmission of the queued messages.
pub const FIFOCON_TXREQ: u32 = 1 << 9;
/// FIFOCON: reset the FIFO.
pub const FIFOCON_FRESET: u32 = 1 << 10;
/// FIFOCON and TEFCON: the shift of the FIFO size field (bits 28:24).
pub const FIFOCON_FSIZE_SHIFT: u32 = 24;
/// FIFOCON: the shift of the payload size field (bits 31:29).
pub const FIFOCON_PLSIZE_SHIFT: u32 = 29;
/// FIFOCON and TEFCON: the bits that the read-back compares. The controller clears UINC, TXREQ
/// and FRESET.
pub const FIFOCON_CONTROL: u32 = !(FIFOCON_UINC | FIFOCON_TXREQ | FIFOCON_FRESET);
/// FIFOCON byte 1: UINC, for a single-byte write at the address of FIFOCON plus one.
pub const FIFOCON_BYTE1_UINC: u8 = 0x01;

/// FIFOSTA: the FIFO is not full (transmit) or not empty (receive).
pub const FIFOSTA_TFNRFNIF: u32 = 1 << 0;

/// TEFCON: the not-empty interrupt enable.
pub const TEFCON_TEFNEIE: u32 = 1 << 0;
/// TEFCON: increment the tail of the transmit event FIFO.
pub const TEFCON_UINC: u32 = 1 << 8;
/// TEFSTA: the transmit event FIFO is not empty.
pub const TEFSTA_TEFNEIF: u32 = 1 << 0;

/// FLTCON0: enable filter 0.
pub const FLTCON0_FLTEN0: u32 = 1 << 7;
/// FLTCON0: filter 0 stores into FIFO 1.
pub const FLTCON0_FIFO1: u32 = 0x01;
/// FLTOBJ: with MASK.MIDE = 1, match only extended frames (register 3-33, p. 62).
pub const FLTOBJ_EXIDE: u32 = 1 << 30;
/// MASK: match only the kind of identifier that FLTOBJ.EXIDE gives. With MIDE = 0 the filter
/// matches standard and extended frames (register 3-34, p. 63).
pub const MASK_MIDE: u32 = 1 << 30;

/// CRC: a WRITE_CRC or WRITE_SAFE instruction had a CRC mismatch. HS/C.
pub const CRC_CRCERRIF: u32 = 1 << 16;
/// CRC: a CRC instruction ended before its CRC, or its length did not match. HS/C.
pub const CRC_FERRIF: u32 = 1 << 17;
/// CRC: the two flags.
pub const CRC_FLAGS: u32 = CRC_CRCERRIF | CRC_FERRIF;

/// ECCCON: turn on the error correction code of the RAM.
pub const ECCCON_ECCEN: u32 = 1 << 0;
/// ECCCON: the single error interrupt enable.
pub const ECCCON_SECIE: u32 = 1 << 1;
/// ECCCON: the double error interrupt enable.
pub const ECCCON_DEDIE: u32 = 1 << 2;
/// ECCCON after the bring-up: ECCEN, SECIE and DEDIE, as errata item 2 states. PARITY stays 0;
/// the controller uses it only when ECCEN is 0.
pub const ECCCON_CONFIGURED: u32 = ECCCON_ECCEN | ECCCON_SECIE | ECCCON_DEDIE;
/// ECCSTAT: a single-bit error was found in a RAM word. HS/C.
pub const ECCSTAT_SECIF: u32 = 1 << 1;
/// ECCSTAT: a double-bit error was found in a RAM word. HS/C.
pub const ECCSTAT_DEDIF: u32 = 1 << 2;
/// ECCSTAT: the two flags.
pub const ECCSTAT_FLAGS: u32 = ECCSTAT_SECIF | ECCSTAT_DEDIF;
/// ECCSTAT: the shift of ERRADDR, the address of the last RAM word with an error, bits 27:16.
pub const ECCSTAT_ERRADDR_SHIFT: u32 = 16;
/// ECCSTAT: the ERRADDR field after its shift.
pub const ECCSTAT_ERRADDR_MASK: u32 = 0xFFF;

/// OSC: the clock is running and stable.
pub const OSC_OSCRDY: u32 = 1 << 10;
/// OSC: the PLL is locked.
pub const OSC_PLLRDY: u32 = 1 << 8;
/// OSC: the divider of the CLKO pin, bits 6:5.
pub const OSC_CLKODIV_MASK: u32 = 0x3 << 5;
/// The OSC bits that the identity check compares: OSCRDY, PLLRDY and CLKODIV. The other bits
/// are status or are not known to read a fixed value after a reset.
pub const OSC_IDENTITY_MASK: u32 = OSC_OSCRDY | OSC_PLLRDY | OSC_CLKODIV_MASK;
/// OSC after a reset with a stable oscillator: OSCRDY = 1, the PLL off, CLKODIV = 11 (divide by
/// 10).
pub const OSC_RESET: u32 = OSC_OSCRDY | OSC_CLKODIV_MASK;

/// IOCON: the interrupt pins are open-drain (register 3-2, p. 18).
pub const IOCON_INTOD: u32 = 1 << 30;
/// IOCON: the GPIO1 pin is a GPIO, not the receive interrupt pin. Reset value 1.
pub const IOCON_PM1: u32 = 1 << 25;
/// IOCON: the GPIO0 pin is a GPIO, not the transmit interrupt pin. Reset value 1.
pub const IOCON_PM0: u32 = 1 << 24;
/// IOCON: byte 3, the only byte that the bring-up writes. It holds INTOD, SOF, TXCANOD, PM1 and
/// PM0.
pub const IOCON_BYTE3_MASK: u32 = 0xFF00_0000;
/// The IOCON bits of byte 3 after the bring-up: INTOD set, and SOF, TXCANOD, PM1 and PM0 at
/// their reset values. The other bytes keep their reset values, so XSTBYEN stays 0.
pub const IOCON_CONFIGURED: u32 = IOCON_INTOD | IOCON_PM1 | IOCON_PM0;

/// Message object word 0: the standard identifier.
pub const OBJ_SID_MASK: u32 = 0x7FF;
/// Message object word 0: the shift of the extended identifier.
pub const OBJ_EID_SHIFT: u32 = 11;
/// Message object word 0: the extended identifier field, after its shift.
pub const OBJ_EID_MASK: u32 = 0x3_FFFF;
/// Message object word 1: the data length code.
pub const OBJ_DLC_MASK: u32 = 0x0F;
/// Message object word 1: the identifier is extended.
pub const OBJ_IDE: u32 = 1 << 4;
/// Message object word 1: remote transmission request.
pub const OBJ_RTR: u32 = 1 << 5;
/// Message object word 1: bit rate switch.
pub const OBJ_BRS: u32 = 1 << 6;
/// Message object word 1: CAN FD frame.
pub const OBJ_FDF: u32 = 1 << 7;

/// Gives the two header bytes of an SPI instruction: the command in bits 7:4 of the first byte,
/// and the 12-bit address after it (figure 4-1, p. 69). Bits of `command` above 3 and of `address`
/// above 11 do not go on the bus.
pub fn instruction(command: u8, address: u16) -> [u8; 2] {
    let [high, low] = (address & ADDRESS_MAX).to_be_bytes();
    [((command & 0x0F) << 4) | high, low]
}

/// Gives the header of a READ_CRC or WRITE_CRC instruction for `bytes` data bytes at `address`.
/// The length field counts bytes for a register and 4-byte words for the RAM (sections 4.3.2 and
/// 4.3.5, p. 73 and 74). Gives `None` when the length does not fit its 8-bit field, or when a RAM
/// transfer is not whole words.
pub fn crc_header(command: u8, address: u16, bytes: usize) -> Option<[u8; CRC_HEADER_BYTES]> {
    let in_ram = (RAM_BASE..RAM_END).contains(&(address & ADDRESS_MAX));
    let length = if in_ram {
        if !bytes.is_multiple_of(4) {
            return None;
        }
        bytes / 4
    } else {
        bytes
    };
    let length = u8::try_from(length).ok()?;
    let [first, low] = instruction(command, address);
    Some([first, low, length])
}

/// Gives the SPI CRC of `data`: CRC-16 with the polynomial 0x8005, the start value 0xFFFF, the
/// most significant bit first, no reflection and no final XOR (section 4.3.1, p. 72). The check
/// value for the ASCII bytes `123456789` is 0xAEE7.
pub fn crc16(data: &[u8]) -> u16 {
    crc16_update(CRC_INIT, data)
}

/// Continues the SPI CRC `crc` over `data`, so that the CRC of an instruction can cover the header
/// and the data in two parts.
pub fn crc16_update(crc: u16, data: &[u8]) -> u16 {
    let mut crc = crc;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            let carry = crc & 0x8000 != 0;
            crc <<= 1;
            if carry {
                crc ^= CRC_POLY;
            }
        }
    }
    crc
}

/// Gives the command and the address of an instruction header.
pub fn decode_instruction(header: [u8; 2]) -> (u8, u16) {
    let [first, low] = header;
    (first >> 4, u16::from_be_bytes([first & 0x0F, low]))
}
