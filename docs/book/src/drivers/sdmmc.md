<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# The STM32H7 SDMMC driver: `hs-sophron-stm32h7-sdmmc`

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Features | `task`: the register access and the DMA buffer through the handles that the start code gives a task (SPH-PORT-042, SPH-BLD-018). `model`: the access of a test to its model of the peripheral. |
| Requirements | SPH-DRV-STM32H7-003, SPH-DRV-STM32H7-004, SPH-PORT-039, SPH-LIB-BLK-003 |

The crate is the driver of the SDMMC peripheral of the STM32H7 for an SD card. `Sdmmc<R, B, D>`
implements `SplitDevice<512>`. The type parameters are these:

- `R: Registers` is the register access of one instance of the peripheral.
- `B: DmaBlock` is the DMA buffer of the task. The internal DMA of the peripheral moves each block
  to and from it.
- `D: CardDetect` is the card detect switch. `NoDetect` is for a board with no switch.

`Sdmmc::new(registers, buffer, detect, Config { kernel_hz })` creates the driver. The driver holds
no address of a board. It identifies the card at its first operation, and again after an operation
fails (SPH-DRV-STM32H7-004). Each call of `progress` runs at most one step, so the driver never
waits for the card. A pause that the SD specification requires gives a `Progress::Wait`.

A driver task serves an `Sdmmc` through a `BlockServer`. Refer to
[Block devices and storage](../libraries/storage.md).

## Related pages

- [Peripheral drivers](overview.md)
- [Block devices and storage](../libraries/storage.md)
