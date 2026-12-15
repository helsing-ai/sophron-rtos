// @relation(SPH-DRV-EQOS-001, SPH-DRV-EQOS-011, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The registers of the Synopsys DWC Ethernet QoS MAC that the driver uses, and their bits, at
//! offsets from the base of the MAC: the MAC block at 0x0000, the MTL block at 0x0C00 and the DMA
//! block at 0x1000. The names are those of the IP. The offsets and the bits agree in RM0433,
//! section 58.11 (STM32H7, IP 4.2) and in the S32K3 reference manual, section 76.17 (S32K358,
//! IP 5.2); the STM32H7 manual names each register with the prefix `ETH_`.

/// ETH_MACCR: the MAC configuration.
pub const MACCR: u32 = 0x0000;
/// MACCR.RE: the receiver is on.
pub const MACCR_RE: u32 = 1;
/// MACCR.TE: the transmitter is on.
pub const MACCR_TE: u32 = 1 << 1;
/// MACCR.DM: full duplex.
pub const MACCR_DM: u32 = 1 << 13;
/// MACCR.FES: 100 Mbit/s.
pub const MACCR_FES: u32 = 1 << 14;
/// MACCR.PS: 10 or 100 Mbit/s on a MAC with gigabit support; reserved on a MAC without it
/// (SPH-DRV-EQOS-012).
pub const MACCR_PS: u32 = 1 << 15;
/// MACCR.ACS: the MAC removes the pad and the frame check sequence of a frame with a length field.
pub const MACCR_ACS: u32 = 1 << 20;
/// MACCR.CST: the MAC removes the frame check sequence of a frame with a type field.
pub const MACCR_CST: u32 = 1 << 21;
/// MACCR.ARPEN: the ARP offload. The driver never sets it (SPH-DRV-EQOS-005).
pub const MACCR_ARPEN: u32 = 1 << 31;
/// ETH_MACPFR: the packet filter.
pub const MACPFR: u32 = 0x0008;
/// MAC_RxQ_Ctrl0: the enable of each receive queue. Only a MAC with more than one receive queue has
/// it (SPH-DRV-EQOS-013).
pub const MAC_RXQ_CTRL0: u32 = 0x00A0;
/// MAC_RxQ_Ctrl0.RXQ0EN = 0b10: receive queue 0 takes generic traffic.
pub const RXQ0EN_GENERIC: u32 = 0b10;
/// MAC_HW_Feature0: the first set of the features of the configuration (SPH-DRV-EQOS-011).
pub const MAC_HW_FEATURE0: u32 = 0x011C;
/// MAC_HW_Feature0.GMIISEL: the MAC supports 1000 Mbit/s.
pub const HW_FEATURE0_GMIISEL: u32 = 1 << 1;
/// MAC_HW_Feature1: the second set of the features, with the FIFO sizes.
pub const MAC_HW_FEATURE1: u32 = 0x0120;
/// The shift of MAC_HW_Feature1.TXFIFOSIZE: the transmit FIFO holds 128 << the field bytes.
pub const HW_FEATURE1_TXFIFOSIZE_SHIFT: u32 = 6;
/// The shift of MAC_HW_Feature1.RXFIFOSIZE: the receive FIFO holds 128 << the field bytes.
pub const HW_FEATURE1_RXFIFOSIZE_SHIFT: u32 = 0;
/// The width mask of a FIFO size field of MAC_HW_Feature1.
pub const HW_FEATURE1_FIFOSIZE_MASK: u32 = 0x1F;
/// MAC_HW_Feature2: the third set of the features, with the queue counts.
pub const MAC_HW_FEATURE2: u32 = 0x0124;
/// The shift of MAC_HW_Feature2.TXQCNT: the number of transmit queues minus one.
pub const HW_FEATURE2_TXQCNT_SHIFT: u32 = 6;
/// The shift of MAC_HW_Feature2.RXQCNT: the number of receive queues minus one.
pub const HW_FEATURE2_RXQCNT_SHIFT: u32 = 0;
/// The width mask of a queue count field of MAC_HW_Feature2.
pub const HW_FEATURE2_QCNT_MASK: u32 = 0xF;
/// ETH_MACMDIOAR: the MDIO address.
pub const MACMDIOAR: u32 = 0x0200;
/// MACMDIOAR.MB: an MDIO operation runs.
pub const MDIOAR_MB: u32 = 1;
/// MACMDIOAR.GOC for a read.
pub const MDIOAR_GOC_READ: u32 = 0b11 << 2;
/// MACMDIOAR.GOC for a write.
pub const MDIOAR_GOC_WRITE: u32 = 0b01 << 2;
/// The shift of MACMDIOAR.CR, the MDC divider.
pub const MDIOAR_CR_SHIFT: u32 = 8;
/// The shift of MACMDIOAR.RDA, the register address.
pub const MDIOAR_RDA_SHIFT: u32 = 16;
/// The shift of MACMDIOAR.PA, the PHY address.
pub const MDIOAR_PA_SHIFT: u32 = 21;
/// ETH_MACMDIODR: the MDIO data.
pub const MACMDIODR: u32 = 0x0204;
/// ETH_MACA0HR: bytes 4 and 5 of the MAC address.
pub const MACA0HR: u32 = 0x0300;
/// MACA0HR.AE: address 0 is enabled; it reads 1 at all times.
pub const MACA0HR_AE: u32 = 1 << 31;
/// ETH_MACA0LR: bytes 0 to 3 of the MAC address. A write of it loads both address registers.
pub const MACA0LR: u32 = 0x0304;
/// ETH_MMC_RX_INTERRUPT_MASK.
pub const MMC_RX_INTERRUPT_MASK: u32 = 0x070C;
/// ETH_MMC_TX_INTERRUPT_MASK.
pub const MMC_TX_INTERRUPT_MASK: u32 = 0x0710;
/// Each counter interrupt of a mask register (SPH-DRV-EQOS-015). The configuration decides which
/// bits hold a counter, and no feature register states them, so the driver sets each bit. The S32K3
/// reference manual shows the other bits as reserved and read-only; the bench reads both masks back
/// on each chip.
pub const MMC_MASK_ALL: u32 = u32::MAX;
/// ETH_MTLTXQOMR: the operating mode of the transmit queue.
pub const MTLTXQOMR: u32 = 0x0D00;
/// MTLTXQOMR.TSF: store and forward for transmit.
pub const MTLTXQOMR_TSF: u32 = 1 << 1;
/// MTLTXQOMR.TXQEN = 0b10: transmit queue 0 is enabled. The field is read-write only on a MAC with
/// more than one transmit queue (SPH-DRV-EQOS-013).
pub const MTLTXQOMR_TXQEN_ENABLED: u32 = 0b10 << 2;
/// The shift of MTLTXQOMR.TQS: the queue holds (TQS + 1) × 256 bytes.
pub const MTLTXQOMR_TQS_SHIFT: u32 = 16;
/// The shift of MTLRXQOMR.RQS: the queue holds (RQS + 1) × 256 bytes.
pub const MTLRXQOMR_RQS_SHIFT: u32 = 20;
/// The width mask of TQS and RQS.
pub const QUEUE_SIZE_MASK: u32 = 0x3F;
/// ETH_MTLRXQOMR: the operating mode of the receive queue.
pub const MTLRXQOMR: u32 = 0x0D30;
/// MTLRXQOMR.RSF: store and forward for receive.
pub const MTLRXQOMR_RSF: u32 = 1 << 5;
/// ETH_DMAMR: the DMA mode.
pub const DMAMR: u32 = 0x1000;
/// DMAMR.SWR: the software reset. It ends only when each clock from the PHY runs.
pub const DMAMR_SWR: u32 = 1;
/// DMAMR.DA: fixed priority between the receive DMA and the transmit DMA.
pub const DMAMR_DA: u32 = 1 << 1;
/// DMAMR.TXPR: the transmit DMA first. The driver keeps it clear, so that receive is first.
pub const DMAMR_TXPR: u32 = 1 << 11;
/// ETH_DMASBMR: the system bus mode.
pub const DMASBMR: u32 = 0x1004;
/// DMASBMR.FB: bursts of fixed length (SPH-DRV-EQOS-014).
pub const DMASBMR_FB: u32 = 1;
/// DMASBMR.AAL: address-aligned bursts.
pub const DMASBMR_AAL: u32 = 1 << 12;
/// ETH_DMACCR: the channel control. DSL = 0 keeps the descriptors next to each other.
pub const DMACCR: u32 = 0x1100;
/// ETH_DMACTXCR: the transmit control of the channel.
pub const DMACTXCR: u32 = 0x1104;
/// DMACTXCR.ST: the transmit DMA runs.
pub const DMACTXCR_ST: u32 = 1;
/// ETH_DMACRXCR: the receive control of the channel.
pub const DMACRXCR: u32 = 0x1108;
/// DMACRXCR.SR: the receive DMA runs.
pub const DMACRXCR_SR: u32 = 1;
/// The shift of DMACRXCR.RBSZ. The field holds the buffer size in bytes, a multiple of 4, in bits 14
/// to 1.
pub const DMACRXCR_RBSZ_SHIFT: u32 = 1;
/// The shift of the burst length field of DMACTXCR and DMACRXCR.
pub const PBL_SHIFT: u32 = 16;
/// ETH_DMACTXDLAR: the address of the transmit descriptor list.
pub const DMACTXDLAR: u32 = 0x1114;
/// ETH_DMACRXDLAR: the address of the receive descriptor list.
pub const DMACRXDLAR: u32 = 0x111C;
/// ETH_DMACTXDTPR: the transmit tail pointer, an absolute address.
pub const DMACTXDTPR: u32 = 0x1120;
/// ETH_DMACRXDTPR: the receive tail pointer, an absolute address.
pub const DMACRXDTPR: u32 = 0x1128;
/// ETH_DMACTXRLR: the transmit ring length, minus one.
pub const DMACTXRLR: u32 = 0x112C;
/// ETH_DMACRXRLR: the receive ring length, minus one.
pub const DMACRXRLR: u32 = 0x1130;
/// ETH_DMACIER: the interrupt enables of the channel.
pub const DMACIER: u32 = 0x1134;
/// ETH_DMACSR: the status of the channel. A write of 1 clears a flag.
pub const DMACSR: u32 = 0x1160;
/// DMACSR.TI and DMACIER.TIE: a frame is sent.
pub const DMA_TI: u32 = 1;
/// DMACSR.RI and DMACIER.RIE: a frame is received.
pub const DMA_RI: u32 = 1 << 6;
/// DMACSR.RBU and DMACIER.RBUE: the receive DMA found no free descriptor, and stopped.
pub const DMA_RBU: u32 = 1 << 7;
/// DMACSR.FBE and DMACIER.FBEE: a fatal bus error.
pub const DMA_FBE: u32 = 1 << 12;
/// DMACSR.AIS and DMACIER.AIE: the abnormal interrupt summary.
pub const DMA_AIS: u32 = 1 << 14;
/// DMACSR.NIS and DMACIER.NIE: the normal interrupt summary.
pub const DMA_NIS: u32 = 1 << 15;

/// Descriptor word 3, read and write-back formats: the DMA owns the descriptor.
pub const DES3_OWN: u32 = 1 << 31;
/// Descriptor word 3, write-back format: a context descriptor.
pub const DES3_CTXT: u32 = 1 << 30;
/// Descriptor word 3: the first descriptor of a frame.
pub const DES3_FD: u32 = 1 << 29;
/// Descriptor word 3: the last descriptor of a frame.
pub const DES3_LD: u32 = 1 << 28;
/// Receive descriptor word 3, write-back format: the error summary.
pub const RDES3_ES: u32 = 1 << 15;
/// Receive descriptor word 3, write-back format: the packet length.
pub const RDES3_PL: u32 = 0x7FFF;
/// Receive descriptor word 3, read format: an interrupt when the DMA closes the descriptor.
pub const RDES3_IOC: u32 = 1 << 30;
/// Receive descriptor word 3, read format: buffer 1 is valid.
pub const RDES3_BUF1V: u32 = 1 << 24;
/// Transmit descriptor word 2: an interrupt when the DMA closes the descriptor.
pub const TDES2_IOC: u32 = 1 << 31;
/// Transmit descriptor word 2 and word 3: the length field.
pub const TDES_LENGTH: u32 = 0x3FFF;
