// @relation(SPH-DRV-STM32L4-032, SPH-DRV-STM32L4-033, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The offsets and the bits of the USART registers (RM0394, section 39.8) and of the DMA registers
//! (RM0394, section 11.6) that the driver uses. Each offset is from the base of its peripheral.

/// The offset of USART_CR1 (RM0394, section 39.8.1).
pub const CR1: u32 = 0x00;
/// The offset of USART_CR2 (RM0394, section 39.8.2).
pub const CR2: u32 = 0x04;
/// The offset of USART_CR3 (RM0394, section 39.8.3).
pub const CR3: u32 = 0x08;
/// The offset of USART_BRR (RM0394, section 39.8.4).
pub const BRR: u32 = 0x0C;
/// The offset of USART_ISR (RM0394, section 39.8.8).
pub const ISR: u32 = 0x1C;
/// The offset of USART_ICR (RM0394, section 39.8.9).
pub const ICR: u32 = 0x20;
/// The offset of USART_RDR (RM0394, section 39.8.10). The DMA channel reads this address.
pub const RDR: u32 = 0x24;
/// The offset of USART_TDR (RM0394, section 39.8.11).
pub const TDR: u32 = 0x28;

/// CR1.UE: the USART is enabled. A write of 0 resets the flags of USART_ISR.
pub const CR1_UE: u32 = 1;
/// CR1.RE: the receiver is enabled.
pub const CR1_RE: u32 = 1 << 2;
/// CR1.TE: the transmitter is enabled.
pub const CR1_TE: u32 = 1 << 3;
/// CR1.M0: with M1, the word length. M1 and M0 at 0 give 8 data bits.
pub const CR1_M0: u32 = 1 << 12;
/// CR1.OVER8: oversampling by 8. At 0, oversampling by 16.
pub const CR1_OVER8: u32 = 1 << 15;
/// CR1.M1: with M0, the word length.
pub const CR1_M1: u32 = 1 << 28;
/// CR2.STOP: the field of the stop bits. At 0, one stop bit.
pub const CR2_STOP: u32 = 0b11 << 12;
/// CR3.DMAR: the DMA serves the receiver.
pub const CR3_DMAR: u32 = 1 << 6;
/// CR3.ONEBIT: one sample for each bit. At 0, the majority of three samples, and NF is reported.
pub const CR3_ONEBIT: u32 = 1 << 11;
/// CR3.OVRDIS: no overrun detection. At 0, ORE is reported.
pub const CR3_OVRDIS: u32 = 1 << 12;
/// CR3.DDRE: the DMA stops on a reception error. At 0, it goes on with the next correct byte.
pub const CR3_DDRE: u32 = 1 << 13;
/// ISR.FE: framing error.
pub const ISR_FE: u32 = 1 << 1;
/// ISR.NF: noise detected.
pub const ISR_NF: u32 = 1 << 2;
/// ISR.ORE: overrun error. At least one byte is lost.
pub const ISR_ORE: u32 = 1 << 3;
/// ISR.RXNE: USART_RDR holds a received byte.
pub const ISR_RXNE: u32 = 1 << 5;
/// ISR.TXE: USART_TDR can take the next byte.
pub const ISR_TXE: u32 = 1 << 7;
/// ICR.FECF: clears FE.
pub const ICR_FECF: u32 = 1 << 1;
/// ICR.NCF: clears NF.
pub const ICR_NCF: u32 = 1 << 2;
/// ICR.ORECF: clears ORE.
pub const ICR_ORECF: u32 = 1 << 3;

/// The value of USART_CR1 after the start: 8 data bits, oversampling by 16, no parity, no
/// interrupt, the transmitter and the receiver on (SPH-DRV-STM32L4-032).
pub const CR1_VALUE: u32 = CR1_UE | CR1_RE | CR1_TE;
/// The value of USART_CR2 after the start: one stop bit, and each other function off.
pub const CR2_VALUE: u32 = 0;
/// The value of USART_CR3 after the start: DMA reception, three samples (ONEBIT = 0), overrun
/// detection (OVRDIS = 0), and the DMA goes on after a reception error (DDRE = 0).
pub const CR3_VALUE: u32 = CR3_DMAR;

/// The offset of DMA_ISR (RM0394, section 11.6.1).
pub const DMA_ISR: u32 = 0x00;
/// The offset of DMA_IFCR (RM0394, section 11.6.2).
pub const DMA_IFCR: u32 = 0x04;
/// The offset of DMA_CSELR (RM0394, section 11.6.7).
pub const DMA_CSELR: u32 = 0xA8;
/// The offset of DMA_CCR1 (RM0394, section 11.6.3).
const DMA_CCR1: u32 = 0x08;
/// The offset of DMA_CNDTR1 (RM0394, section 11.6.4).
const DMA_CNDTR1: u32 = 0x0C;
/// The offset of DMA_CPAR1 (RM0394, section 11.6.5).
const DMA_CPAR1: u32 = 0x10;
/// The offset of DMA_CMAR1 (RM0394, section 11.6.6).
const DMA_CMAR1: u32 = 0x14;
/// The distance from the registers of one channel to the registers of the next.
const DMA_CHANNEL_STRIDE: u32 = 0x14;
/// The number of channels of one DMA controller (RM0394, section 11.3.1, table 44).
pub const DMA_CHANNELS: u8 = 7;
/// The bits of one channel in DMA_ISR, DMA_IFCR and DMA_CSELR.
pub const DMA_CHANNEL_BITS: u32 = 4;
/// The request selection field of channel 1 in DMA_CSELR. Channel x is at bit 4 × (x - 1).
pub const CSELR_FIELD: u32 = 0xF;
/// The highest request selection: the field has four bits.
pub const MAX_REQUEST: u8 = 15;
/// IFCR.CGIF1: clears each flag of channel 1. Channel x is at bit 4 × (x - 1).
pub const IFCR_CGIF: u32 = 1;

/// CCR.EN: the channel is enabled. A transfer error clears it.
pub const CCR_EN: u32 = 1;
/// CCR.TCIE: transfer complete interrupt.
pub const CCR_TCIE: u32 = 1 << 1;
/// CCR.HTIE: half transfer interrupt.
pub const CCR_HTIE: u32 = 1 << 2;
/// CCR.TEIE: transfer error interrupt.
pub const CCR_TEIE: u32 = 1 << 3;
/// CCR.DIR: read from memory. At 0, read from the peripheral.
pub const CCR_DIR: u32 = 1 << 4;
/// CCR.CIRC: circular mode.
pub const CCR_CIRC: u32 = 1 << 5;
/// CCR.PINC: peripheral increment.
pub const CCR_PINC: u32 = 1 << 6;
/// CCR.MINC: memory increment.
pub const CCR_MINC: u32 = 1 << 7;
/// CCR.PSIZE: the field of the peripheral size. At 0, 8 bits.
pub const CCR_PSIZE: u32 = 0b11 << 8;
/// CCR.MSIZE: the field of the memory size. At 0, 8 bits.
pub const CCR_MSIZE: u32 = 0b11 << 10;
/// CCR.PL at 11: the priority level very high.
pub const CCR_PL_VERY_HIGH: u32 = 0b11 << 12;
/// CCR.MEM2MEM: memory-to-memory mode.
pub const CCR_MEM2MEM: u32 = 1 << 14;

/// The value of DMA_CCRx after the start: from the peripheral to memory, 8 bits on each side,
/// memory increment, circular mode, the priority very high, no interrupt, enabled
/// (SPH-DRV-STM32L4-033).
pub const CCR_VALUE: u32 = CCR_MINC | CCR_CIRC | CCR_PL_VERY_HIGH | CCR_EN;

/// The registers of one DMA channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    /// The channel, 1 to 7.
    pub number: u8,
    /// The offset of DMA_CCRx.
    pub ccr: u32,
    /// The offset of DMA_CNDTRx.
    pub cndtr: u32,
    /// The offset of DMA_CPARx.
    pub cpar: u32,
    /// The offset of DMA_CMARx.
    pub cmar: u32,
    /// The first bit of the channel in DMA_IFCR and DMA_CSELR: 4 × (x - 1).
    pub shift: u32,
}

impl Channel {
    /// Gives the registers of channel `number`, or `None` outside 1 to 7.
    pub fn new(number: u8) -> Option<Channel> {
        let in_range = (1..=DMA_CHANNELS).contains(&number);
        if !in_range {
            return None;
        }
        let index = u32::from(number.saturating_sub(1));
        let step = index.saturating_mul(DMA_CHANNEL_STRIDE);
        Some(Channel {
            number,
            ccr: DMA_CCR1.saturating_add(step),
            cndtr: DMA_CNDTR1.saturating_add(step),
            cpar: DMA_CPAR1.saturating_add(step),
            cmar: DMA_CMAR1.saturating_add(step),
            shift: index.saturating_mul(DMA_CHANNEL_BITS),
        })
    }

    /// Gives the bit of DMA_IFCR that clears each flag of the channel.
    pub fn clear_flags(self) -> u32 {
        IFCR_CGIF.checked_shl(self.shift).unwrap_or(0)
    }

    /// Gives the mask of the request selection field of the channel in DMA_CSELR.
    pub fn selection_mask(self) -> u32 {
        CSELR_FIELD.checked_shl(self.shift).unwrap_or(0)
    }

    /// Gives the request selection field of the channel in a value of DMA_CSELR.
    pub fn selection_of(self, cselr: u32) -> u32 {
        cselr.checked_shr(self.shift).unwrap_or(0) & CSELR_FIELD
    }

    /// Gives `cselr` with the request selection field of the channel set to `request`, and each
    /// other field kept.
    pub fn with_selection(self, cselr: u32, request: u8) -> u32 {
        let field = (u32::from(request) & CSELR_FIELD)
            .checked_shl(self.shift)
            .unwrap_or(0);
        (cselr & !self.selection_mask()) | field
    }
}
