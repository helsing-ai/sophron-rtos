<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# The Ethernet MAC driver: `hs-sophron-dwc-eqos`

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Features | `task`: the register access and the DMA buffer through the handles that the start code gives a task (SPH-PORT-042, SPH-TGT-012, SPH-TGT-013). |
| Requirements | SPH-DRV-EQOS-001 to SPH-DRV-EQOS-017, SPH-PORT-039 |

The crate is the driver of the Synopsys DWC Ethernet QoS MAC and its DMA. The STM32H7 and the S32K358
hold this MAC. The driver holds no fact of one chip family: the chip layer selects the PHY interface
and starts the clocks, the task gives the bus clock, the MAC address and the link of the board in a
`Config`, and the driver reads the configuration of the IP from its feature registers.

`Eqos<R, M>` has these type parameters:

- `R: Registers` is the register access of the MAC.
- `M: DmaMemory` is one DMA buffer of the task, of `BUFFER_BYTES` bytes or more. It holds the
  receive ring, the transmit ring and a frame buffer for each descriptor (SPH-DRV-EQOS-002). The
  driver reads and writes each descriptor word with a volatile access, and executes a barrier
  through it.

`Eqos::new(registers, buffer, config)` resets the MAC, reads its features, places the rings, sets
the MAC, the MTL and the DMA, and starts them with the link of `config` (SPH-DRV-EQOS-017). The
software reset ends only when the clocks from the PHY run, so a missing reference clock gives
`Error::ResetTimeout` (SPH-DRV-EQOS-006). The driver refuses a buffer whose address is not a
multiple of 8, because a 64-bit bus ignores bits 2:0 of a descriptor address (SPH-DRV-EQOS-016).

## The configuration of the IP

The driver reads `MAC_HW_Feature0` to `MAC_HW_Feature2` after the software reset, and `Eqos::features`
gives the result (SPH-DRV-EQOS-011):

| Feature | STM32H753 | S32K358 | What the driver does with it |
| --- | --- | --- | --- |
| Gigabit support, `GMIISEL` | No | Yes | Sets `MAC_Configuration.PS` for 10 or 100 Mbit/s on a MAC with gigabit support (SPH-DRV-EQOS-012). |
| Queues, `TXQCNT` and `RXQCNT` | 1 each way | 3 each way | With more than one queue, enables transmit queue 0 and receive queue 0 (SPH-DRV-EQOS-013). |
| FIFO sizes | 2048 bytes each way | 16384 bytes each way | With more than one queue, gives queue 0 the whole FIFO in `TQS` and `RQS`. |

The driver also sets fixed bursts with address-aligned beats in `DMA_SysBus_Mode` (SPH-DRV-EQOS-014),
and masks each counter interrupt of the MMC (SPH-DRV-EQOS-015). The driver uses channel 0 and queue 0
only.

## The frame device

`Eqos` implements the `FrameDevice` trait of `hs-sophron-net`. The trait gives a receive part and a
transmit part, which the owner borrows at the same time (SPH-DRV-EQOS-009). The smoltcp device of
`hs-sophron-net` takes a frame device, so the driver does not depend on smoltcp.

The driver writes the `OWN` word of a descriptor after each other word (SPH-DRV-EQOS-003). Only
`Eqos::commit` writes a tail pointer, after one barrier. The task calls it after each poll of the
network stack. A tail pointer is an absolute address: the DMA owns each descriptor below it.

`Eqos::service` reads and clears the status of the channel. A fatal bus error is
`Error::FatalBusError`, after which the driver sends and receives no frame (SPH-DRV-EQOS-008). The
DMA does not recover from it (ES0392, errata 2.26.12 and 2.26.13), so the task ends, and the chip
layer resets the MAC at its restart.

## Settings from the errata of the STM32H7

The driver uses these settings on each chip. They are valid settings of the IP, and they cost
nothing where the erratum does not apply.

| Setting | Reason |
| --- | --- |
| `ETH_DMAMR.DA` = 1, `TXPR` = 0: fixed priority, receive first | ES0392, erratum 2.26.14: the round-robin weights are wrong (SPH-DRV-EQOS-004). |
| Store and forward for transmit and receive | The same erratum (SPH-DRV-EQOS-004). |
| No ARP offload | ES0392, erratum 2.26.21: the offload compares the address bytes in the wrong order (SPH-DRV-EQOS-005). |
| A frame with an error, or in two descriptors, goes back to the DMA | The frame holds wrong bytes or is too long (SPH-DRV-EQOS-007). |

The task advertises the link of the board only. The NUCLEO-H753ZI states 100BASE-TX full duplex,
because of erratum 2.26.20 at 10 Mbit/s on RMII (BOARD-NUCLEO-H7-011).

## MDIO

`Eqos::mdio_read(phy, register)` and `Eqos::mdio_write(phy, register, value)` reach a Clause 22
register of a PHY (SPH-DRV-EQOS-010). The driver computes the MDC divider from `Config::bus_hz`, so
that MDC stays below 2.5 MHz. The `phy` module of `hs-sophron-device-cores` brings up the PHY through
an `Mdio` trait; the task joins the two crates.

## The network library: `hs-sophron-net`

| Item | Use | Requirement |
| --- | --- | --- |
| `FrameDevice`, `Receive`, `Transmit` | The interface of a MAC driver. | SPH-LIB-NET-001 |
| `SmoltcpDevice` | The smoltcp 0.14 `phy::Device` over a frame device, behind the feature `smoltcp`. | SPH-LIB-NET-002 |
| `mac_address(&DeviceId)` | A locally administered unicast MAC address from the device ID. | SPH-LIB-NET-003 |

smoltcp holds panic calls, so no Safety crate depends on the feature `smoltcp`.

## Related pages

- [Peripheral drivers](overview.md)
- [Device protocol cores](../libraries/device-cores.md)
- [Connect the NUCLEO-H753ZI to Ethernet](../guides/connect-the-nucleo-h753zi-to-ethernet.md)
- [Connect the FRDM-A-S32K358 to Ethernet](../guides/connect-the-frdm-a-s32k358-to-ethernet.md)
- [Demonstrations](../demos/demos.md)
