<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# API documentation

The API documentation is the rustdoc output of each library crate of the workspace. The Pages site
publishes it in the directory `api/`, next to the directory `book/`. The directory has no index
page of its own. The recipe `just api-docs`
builds the same documentation into `target/doc`, with warnings denied.

Each link below opens the index of one crate. The link name is the library name of the crate: the
package name with each hyphen changed to an underscore. The profile column gives the profile from
the `[package.metadata.helsing]` table of the crate.

## Kernel and portability

<!-- crate-table: api-kernel -->
| Crate | Profile | Description |
| --- | --- | --- |
| [`hs_sophron_cell`](../api/hs_sophron_cell/index.html) | `safety` | Sophron single-writer cells and rings |
| [`hs_sophron_health`](../api/hs_sophron_health/index.html) | `safety` | Sophron health task: the health reports of the tasks, their policies and the health record |
| [`hs_sophron_kernel`](../api/hs_sophron_kernel/index.html) | `safety` | Sophron kernel core: a deterministic state machine |
| [`hs_sophron_port`](../api/hs_sophron_port/index.html) | `safety` | Sophron portability crate: returned waits and plain types |
| [`hs_sophron_register`](../api/hs_sophron_register/index.html) | `safety` | Sophron peripheral registers: an address that the compiler checks, and the one volatile access |
| [`hs_sophron_shim_core`](../api/hs_sophron_shim_core/index.html) | `safety` | Sophron shim core: the target-independent part of each architecture shim |
| [`hs_sophron_supervisor`](../api/hs_sophron_supervisor/index.html) | `safety` | Sophron supervisor task: the QM restart policy |
| [`hs_sophron_table`](../api/hs_sophron_table/index.html) | `safety` | Sophron image table layout |
| [`hs_sophron_task`](../api/hs_sophron_task/index.html) | `safety` | Sophron task interface and system-call types |
| [`hs_sophron_task_rt`](../api/hs_sophron_task_rt/index.html) | `safety` | Sophron task runtime: start code, panic handler and the task interface over the system call instruction |
| [`hs_sophron_watchdog`](../api/hs_sophron_watchdog/index.html) | `safety` | Sophron watchdog task: the watch windows of the tasks and the service of the hardware watchdogs |
<!-- end crate-table -->

## Architecture and chip layers

<!-- crate-table: api-layer -->
| Crate | Profile | Description |
| --- | --- | --- |
| [`hs_sophron_arch_armv7m`](../api/hs_sophron_arch_armv7m/index.html) | `safety` | Sophron architecture layer for ARMv7-M: memory protection unit encoding, fault classification, context switch |
| [`hs_sophron_arch_armv8m`](../api/hs_sophron_arch_armv8m/index.html) | `safety` | Sophron architecture layer for ARMv8-M in Secure state, soft-float and hard-float: PMSAv8 memory protection unit encoding, stack limits, fault classification, context switch |
| [`hs_sophron_arch_rv32`](../api/hs_sophron_arch_rv32/index.html) | `safety` | Sophron architecture layer for an RV32IMAC hart with machine and user modes: NAPOT physical memory protection, fault classification, context switch |
| [`hs_sophron_chip_qemu_an524`](../api/hs_sophron_chip_qemu_an524/index.html) | `safety` | Sophron chip layer for the QEMU machine mps3-an524: SSE-200 dual timer, peripheral protection controllers, semihosting safe state |
| [`hs_sophron_chip_qemu_mps2`](../api/hs_sophron_chip_qemu_mps2/index.html) | `safety` | Sophron chip layer for the QEMU MPS2 machines (mps2-an386, mps2-an500): dual-timer time base and alarm, semihosting safe state |
| [`hs_sophron_chip_rp2350`](../api/hs_sophron_chip_rp2350/index.html) | `safety` | Sophron chip layer for the RP2350 on its Arm cores: TIMER0 and TIMER1 time bases, ACCESSCTRL bus permission and the domain of core 1, the start of core 1, RESETS, controlled pins and the IMAGE_DEF boot block |
| [`hs_sophron_chip_s32k3`](../api/hs_sophron_chip_s32k3/index.html) | `safety` | Sophron chip layer for the NXP S32K358 on its CM7_0 lockstep pair: image header, RAM initialisation, PLL clocks, STM_0 time base, interrupt routing, XRDC domains of the DMA masters, controlled pins and the safe state |
| [`hs_sophron_chip_stm32h7x3`](../api/hs_sophron_chip_stm32h7x3/index.html) | `safety` | Sophron chip layer for the STM32H743 and STM32H753: clocks, caches, TIM2 time base and alarm, safe state |
| [`hs_sophron_chip_stm32l4`](../api/hs_sophron_chip_stm32l4/index.html) | `qm` | Sophron chip layer for the STM32L431 and STM32L433 (QM): clock tree from a 24 MHz crystal or the HSI16, TIM2 time base and alarm, task peripherals, controlled pins, safe state |
| [`hs_sophron_chip_stm32u5`](../api/hs_sophron_chip_stm32u5/index.html) | `safety` | Sophron chip layer for the STM32U575 and STM32U585 with TrustZone enabled: clocks, ICACHE, TIM2 time base and alarm, GTZC and MPCBB attributes, safe state |
<!-- end crate-table -->

## Libraries

<!-- crate-table: api-storage,driver,usb,messaging,update -->
| Crate | Profile | Description |
| --- | --- | --- |
| [`hs_sophron_block_device`](../api/hs_sophron_block_device/index.html) | `qm` | Blocking block device interface for the storage crates |
| [`hs_sophron_cmsdk_uart`](../api/hs_sophron_cmsdk_uart/index.html) | `qm` | Sophron driver of the Arm CMSDK APB UART, for any base address, behind embedded-io (QM) |
| [`hs_sophron_device_cores`](../api/hs_sophron_device_cores/index.html) | `qm` | Portable protocol cores for devices: DroneCAN, CRSF, clock alignment, sector encryption, sensors on a bus |
| [`hs_sophron_dwc_eqos`](../api/hs_sophron_dwc_eqos/index.html) | `qm` | Sophron driver of the Synopsys DWC Ethernet QoS MAC and its DMA, behind the frame device trait of hs-sophron-net, with Clause 22 MDIO access (QM) |
| [`hs_sophron_dwc2_usb`](../api/hs_sophron_dwc2_usb/index.html) | `qm` | Sophron driver of the Synopsys DWC2 USB OTG core in device mode at full speed, behind the usb-device UsbBus trait (QM) |
| [`hs_sophron_exfat`](../api/hs_sophron_exfat/index.html) | `qm` | Blocking exFAT for flight recorders and configuration storage, no allocator, no panics |
| [`hs_sophron_io`](../api/hs_sophron_io/index.html) | `qm` | Sophron QM byte streams between tasks: an embedded-io writer over requests to a driver task, and the serving loop of the driver task |
| [`hs_sophron_lpuart`](../api/hs_sophron_lpuart/index.html) | `qm` | Sophron driver of the NXP LPUART as a transmitter, for any base address, behind embedded-io (QM) |
| [`hs_sophron_mcap`](../api/hs_sophron_mcap/index.html) | `qm` | Portable no_std MCAP record writer for flight recorders |
| [`hs_sophron_nats`](../api/hs_sophron_nats/index.html) | `qm` | Sans-IO NATS client for Sophron QM tasks: no allocation, no async |
| [`hs_sophron_net`](../api/hs_sophron_net/index.html) | `qm` | Sophron network frames: a frame device trait for a MAC driver, a MAC address from the device ID, and the smoltcp device over a frame device (QM) |
| [`ota_format`](../api/ota_format/index.html) | `qm` | Firmware image trailer format and SHA-256 and ed25519 verification |
| [`hs_sophron_pl022_spi`](../api/hs_sophron_pl022_spi/index.html) | `qm` | Sophron driver of the Arm PrimeCell PL022 synchronous serial port as the SPI controller, for any base address, behind embedded-hal SpiBus (QM) |
| [`hs_sophron_rp2350_usb`](../api/hs_sophron_rp2350_usb/index.html) | `qm` | Sophron driver of the RP2350 USB controller in device mode at full speed, behind the usb-device UsbBus trait (QM) |
| [`hs_sophron_rtt`](../api/hs_sophron_rtt/index.html) | `qm` | Sophron console over the debug port: one SEGGER RTT up-buffer in the data region of a task, behind embedded-io, that never waits for a debugger (QM) |
| [`hs_sophron_safe_io`](../api/hs_sophron_safe_io/index.html) | `safety` | Sophron Safety pin path between tasks: the GPIO driver task, its remote pin, the SPI device with a remote chip select, and the embedded-hal delay over the timer handle |
| [`hs_sophron_sd`](../api/hs_sophron_sd/index.html) | `qm` | Sophron protocol core of an SD memory card in SD mode: commands, responses and the card initialisation, for any card controller (QM) |
| [`hs_sophron_stm32_i2c`](../api/hs_sophron_stm32_i2c/index.html) | `safety` | Sophron driver of the I2C peripheral of the STM32H7 and STM32U5 as the controller, for any base address, behind embedded-hal I2c |
| [`hs_sophron_stm32h7_dma`](../api/hs_sophron_stm32h7_dma/index.html) | `qm` | Sophron driver of the STM32H7 DMA1 and DMA2 engines for memory-to-memory transfers, for the DMA task (QM) |
| [`hs_sophron_stm32h7_fdcan`](../api/hs_sophron_stm32h7_fdcan/index.html) | `safety` | Sophron driver of the FDCAN1 and FDCAN2 controllers of the STM32H7: classic CAN and CAN FD through the shared message RAM, with a loopback self-test |
| [`hs_sophron_stm32h7_gpio`](../api/hs_sophron_stm32h7_gpio/index.html) | `safety` | Sophron driver of a GPIO port of the STM32H7, behind the port interface of the GPIO driver task |
| [`hs_sophron_stm32h7_iwdg`](../api/hs_sophron_stm32h7_iwdg/index.html) | `safety` | Sophron driver of the independent watchdog IWDG of the STM32H7, behind the watchdog interface of the watchdog task |
| [`hs_sophron_stm32h7_sdmmc`](../api/hs_sophron_stm32h7_sdmmc/index.html) | `qm` | Sophron driver of the STM32H7 SDMMC peripheral for an SD card, behind the blocking block device interface, for any base address (QM) |
| [`hs_sophron_stm32h7_spi`](../api/hs_sophron_stm32h7_spi/index.html) | `safety` | Sophron driver of the STM32H7 serial peripheral interface as the controller, for any base address, behind embedded-hal SpiBus |
| [`hs_sophron_stm32l4_adc`](../api/hs_sophron_stm32l4_adc/index.html) | `qm` | Sophron driver of the ADC of the STM32L41x to STM32L46x (RM0394): power-up, calibration and one run of single conversions of the internal reference and two channels, for any base address (QM) |
| [`hs_sophron_stm32l4_bxcan`](../api/hs_sophron_stm32l4_bxcan/index.html) | `qm` | Sophron driver of the bxCAN controller of the STM32L41x to STM32L46x (RM0394): classic CAN data frames with 29-bit identifiers through the three transmit mailboxes and receive FIFO 0, for any base address (QM) |
| [`hs_sophron_stm32l4_flash`](../api/hs_sophron_stm32l4_flash/index.html) | `qm` | Sophron driver of the main flash of the STM32L4: page erase and double word program in a range of pages that the owner states, with the sequences of the reference manual (QM) |
| [`hs_sophron_stm32l4_usart`](../api/hs_sophron_stm32l4_usart/index.html) | `qm` | Sophron driver of the USART of the STM32L4: reception through a DMA channel in circular mode, the reception error counts and a bounded blocking write, for any base address (QM) |
| [`hs_sophron_storage`](../api/hs_sophron_storage/index.html) | `qm` | Blocking storage layer: exFAT formatting and the partition table |
| [`usb_device`](../api/usb_device/index.html) | `qm` | USB device stack for embedded devices, vendored for Sophron with no reachable panic |
| [`hs_sophron_usbd_msc`](../api/hs_sophron_usbd_msc/index.html) | `qm` | USB mass storage class (Bulk-Only Transport, SCSI transparent command set) for usb-device |
| [`usbd_serial`](../api/usbd_serial/index.html) | `baseline` | USB CDC-ACM serial port class for usb-device, vendored for Sophron |
<!-- end crate-table -->

## Applications

<!-- crate-table: api-application -->
| Crate | Profile | Description |
| --- | --- | --- |
<!-- end crate-table -->

## Tools

<!-- crate-table: api-tool -->
| Crate | Profile | Description |
| --- | --- | --- |
| [`hs_ha_lint`](../api/hs_ha_lint/index.html) | `tool` | Build-time lint for the Sophron High-Assurance Rust Coding Standard |
| [`hs_sophron_build`](../api/hs_sophron_build/index.html) | `tool` | Sophron build tool: manifest to image table, region plan, linker script and task handles |
| [`hs_sophron_gdb`](../api/hs_sophron_gdb/index.html) | `baseline` | Sophron debug proxy: a gdb remote server that shows each task of an ARM target as a thread |
| [`hs_sophron_host`](../api/hs_sophron_host/index.html) | `baseline` | Sophron host port: an architecture shim for POSIX hosts |
| [`hs_sophron_monitor`](../api/hs_sophron_monitor/index.html) | `qm` | Sophron system monitor: the status block that the shim records for a debug build |
| [`hs_sophron_trace`](../api/hs_sophron_trace/index.html) | `baseline` | Sophron trace converter: the scheduler trace of a run as a Chrome JSON trace for the Perfetto user interface |
<!-- end crate-table -->

## Demonstrations

| Crate | Profile | Description |
| --- | --- | --- |
| [`hs_sophron_demo_tasks`](../api/hs_sophron_demo_tasks/index.html) | `baseline` | The tasks of the basic demonstration. |
| [`hs_sophron_demo_recorder_tasks`](../api/hs_sophron_demo_recorder_tasks/index.html) | `baseline` | The tasks of the recorder demonstration. |
