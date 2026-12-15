<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Peripheral drivers

A peripheral driver moves bytes or words through the registers of one peripheral of a chip. It
is a crate in `crates/drivers/`, in a folder for the vendor of the peripheral design. Its
requirements are in `docs/requirements/drivers/`, with the prefix `SPH-DRV`.

A driver is not a library: a library holds no register of a chip. A task that owns a device uses
a peripheral driver for the bus, and a protocol core of `hs-sophron-device-cores` for the device.

Each peripheral driver crate serves one design of peripheral on each instance of it (SPH-PORT-030).
The base address is a parameter, and the driver holds no address of a board. The register access
goes through a `Registers` trait of the crate. The host tests give a model of the peripheral.

The `task` feature of each crate gives the register access through the peripheral handle that the
start code gives a task (SPH-PORT-042). A driver therefore holds no `unsafe` code. Each wait for a
status ends after a bounded number of reads (SPH-PORT-039).

| Crate | Profile | Function | Interface | Requirements | User |
| --- | --- | --- | --- | --- | --- |
| `hs-sophron-stm32h7-spi` | `safety` | The SPI peripheral as the controller, for 8-bit words. `Spi::start(registers, mode, divider)`, `Spi::health()`, `max_status_reads(bytes)`. `health` states whether `SPI_CFG1` and `SPI_CFG2` equal the values that `start` wrote. An operation does not start while the receive FIFO holds a byte. After an error the peripheral is reset and each read buffer holds zero. | `embedded-hal` `SpiBus` | SPH-PORT-030, SPH-DRV-STM32H7-001, SPH-DRV-STM32H7-006 to SPH-DRV-STM32H7-016, SPH-DRV-STM32H7-057, SPH-PORT-039 | [The STM32H7 demonstration](../demos/demos.md) |
| `hs-sophron-stm32-i2c` | `safety` | The I2C peripheral of the STM32H7 and the STM32U5 as the controller, with 7-bit addresses. `I2cBus::start(registers, timing)` refuses a timing that I2C_TIMINGR cannot hold. `I2cBus::health()` states whether `I2C_TIMINGR` and `I2C_CR1` equal the values that `start` wrote. `max_status_reads(bytes, segments)`. A transaction is checked before its first start. After an error the peripheral is reset and each read buffer holds zero. | `embedded-hal` `I2c` | SPH-PORT-030, SPH-DRV-STM32H7-002, SPH-DRV-STM32H7-018 to SPH-DRV-STM32H7-033, SPH-DRV-STM32H7-057, SPH-DRV-STM32H7-059, SPH-PORT-039 | [The STM32H7 demonstration](../demos/demos.md) |
| `hs-sophron-stm32h7-fdcan` | `safety` | FDCAN1 and FDCAN2, classic CAN and CAN FD. `BitTiming::nominal(kernel_hz, rate, sample)`, `Fdcan::start(registers, config)`, `transmit`, `receive`, `health`, `recover`, `check_configuration`, `self_test`, `max_reads(operation)`. One task owns the whole FDCAN block. Support level 1. | Its own `Frame` and `Id` types | SPH-PORT-030, SPH-DRV-STM32H7-035 to SPH-DRV-STM32H7-055, SPH-PORT-039 | `demos/nucleo-h753zi-can/src/can.rs` |
| `hs-sophron-stm32l4-bxcan` | `qm` | The bxCAN controller of the STM32L41x to STM32L46x, which have one bxCAN, classic CAN data frames with 29-bit identifiers. `BitTiming::compute(kernel_hz, rate, sample)`, `Bxcan::start(registers, config)`, `transmit`, `receive`, `health`, `recover`, `is_normal`, `max_reads(operation)`. One filter bank passes the extended data frames of an identifier and a mask. Support level 0. | Its own `Frame` and `Filter` types | SPH-PORT-030, SPH-DRV-STM32L4-001 to SPH-DRV-STM32L4-023, SPH-PORT-039 | A DroneCAN node outside this repository |
| `hs-sophron-stm32h7-dma` | `qm` | The DMA1 and DMA2 engines, for memory-to-memory transfers. `Dma::new(registers)`, `Dma::copy`. | The `Engine` trait of `hs_sophron_io::dma` | SPH-PORT-030, SPH-PORT-039, SPH-PORT-044 | [The STM32H7 demonstration](../demos/demos.md) |
| `hs-sophron-stm32l4-adc` | `qm` | The ADC of the STM32L41x to STM32L46x, which have one ADC. `Adc::new(registers, clock, config)` checks the VREFINT calibration value and the channels, `power_up()`, `run()` gives the counts of VREFINT and two channels, `vrefint_cal()`. Support level 0. | Its own `Registers` and `Clock` traits | SPH-PORT-030, SPH-DRV-STM32L4-060 to SPH-DRV-STM32L4-078, SPH-PORT-039 | None in this repository |
| `hs-sophron-stm32l4-flash` | `qm` | The main flash of the STM32L4. `Flash::new(bus, grant, part_pages)`, `erase(page)`, `program(address, bytes)`, `read(address)`. Each address outside the grant is refused before the first register access. Support level 0. | Its own `Bus` trait; `TaskBus::new` with the `task` feature refuses a pages region smaller than the grant | SPH-PORT-030, SPH-DRV-STM32L4-050 to SPH-DRV-STM32L4-053, SPH-PORT-039 | None in this repository |
| `hs-sophron-stm32l4-usart` | `qm` | The USART of the STM32L4, with reception through a DMA channel in circular mode. `Usart::start(usart, dma, buffer, config, now_us)`, `drain(now_us, out)`, `write(bytes)`, `counts()`, `health()`, `release()`. The task owns the DMA engine whole (SPH-PORT-045). Support level 0. | Its own `Registers` and `Buffer` traits | SPH-PORT-030, SPH-DRV-STM32L4-030 to SPH-DRV-STM32L4-040, SPH-PORT-039 | None in this repository |
| `hs-sophron-stm32h7-gpio` | `safety` | A GPIO port, for a GPIO driver task. `GpioPort::new(registers)` gives the `Port` of the `GpioServer`. | The port interface of the GPIO driver task | SPH-DRV-STM32H7-058, SPH-PORT-040 | [The STM32H7 demonstration](../demos/demos.md) |
| `hs-sophron-stm32h7-iwdg` | `safety` | The independent watchdog IWDG. `Iwdg::new(registers)`, `setting(timeout_us, earliest_us)`. | The watchdog interface of the watchdog task | SPH-CHIP-H7-016, SPH-SUP-025 | [The STM32H7 demonstration](../demos/demos.md) |
| `hs-sophron-cmsdk-uart` | `qm` | The Arm CMSDK APB UART. `Uart::start(registers, divisor)`. | `embedded-io` | SPH-PORT-030 | `demos/qemu/src/console.rs` |
| `hs-sophron-pl022-spi` | `qm` | The Arm PrimeCell PL022 synchronous serial port as the SPI controller, for 8-bit words. `Spi::start(registers, mode, clock)`, `Spi::set_clock(clock)`, `Clock::at_most(peripheral_hz, max_hz)`. A transfer keeps up to 8 bytes in flight in the FIFOs. | `embedded-hal` `SpiBus` | SPH-PORT-030, SPH-DRV-PL022-001, SPH-DRV-PL022-002, SPH-DRV-PL022-003 | `demos/rp2350/src/card.rs` |
| `hs-sophron-lpuart` | `qm` | The NXP LPUART, with 8 data bits, no parity and one stop bit. `Uart::start(registers, setting)`, `Setting::for_baud(clock_hz, baud)`, `Uart::listen(enabled)` for the receive interrupt. A read reports and clears a receiver overrun, a framing error, noise and a parity error. | `embedded-io` `Write`, `Read`, `ReadReady` | SPH-PORT-030, SPH-DRV-LPUART-001, SPH-DRV-LPUART-002, SPH-DRV-LPUART-003 | The S32K3 demonstration |
| `hs-sophron-dwc2-usb` | `qm` | The Synopsys DWC2 USB OTG core in device mode. | `usb-device` `UsbBus` | SPH-PORT-030, SPH-DRV-DWC2-001, SPH-DRV-USB-002 | Refer to [USB controllers](usb-controllers.md). |
| `hs-sophron-rp2350-usb` | `qm` | The USB controller of the RP2350 in device mode. | `usb-device` `UsbBus` | SPH-PORT-030, SPH-DRV-RPUSB-001, SPH-DRV-USB-002 | Refer to [USB controllers](usb-controllers.md). |
| `hs-sophron-stm32h7-sdmmc` | `qm` | The SDMMC peripheral for an SD card. | `SplitDevice<512>` | SPH-DRV-STM32H7-003, SPH-DRV-STM32H7-004 | Refer to [The STM32H7 SDMMC driver](sdmmc.md). |
| `hs-sophron-dwc-eqos` | `qm` | The Synopsys DWC Ethernet QoS MAC and its DMA, with Clause 22 MDIO access. It reads the configuration of the IP from its feature registers. | The frame device of `hs-sophron-net` | SPH-DRV-EQOS-001 to SPH-DRV-EQOS-017, SPH-PORT-039 | Refer to [The Ethernet MAC driver](ethernet.md). |

The SPI driver does not include the chip select. An `SpiDevice` frames each transaction with it.
In a Sophron system, `hs_sophron_safe_io::gpio::RemoteSpiDevice` joins an `SpiBus` and a
`RemotePin` of a GPIO driver task into an `SpiDevice` (SPH-PORT-081). The chip select goes high
after a failed operation, and a chip select that does not go low keeps each operation off the bus
(SPH-PORT-082). A delay operation waits for at least the requested time, on the clock of the task
(SPH-PORT-083).
`hs-sophron-safe-io` is a Safety crate, so the chip select path has the integrity of the SPI driver
when its GPIO driver task is a safety task (SPH-AC-047).

The I2C and SPI drivers of the STM32H7 are Safety crates, so their code obeys the rules of the
Safety profile. But a board with an STM32H7x3 is not a target for a safety function, because its
chip layer claims no DMA isolation (SPH-CHIP-H7-012).

The FDCAN driver takes the registers of the whole FDCAN block, not of one controller. The two
controllers share one clock bit, one reset bit and the message RAM, and each controller writes the
message RAM as a bus master, which the memory protection unit does not control. One task therefore
owns both controllers (SPH-CHIP-H7-040), and gives each instance its own range of the message RAM.
The driver writes the configuration only while CCCR.INIT and CCCR.CCE read 1, and reads it back
before the node joins the bus. After a bus-off the node stays off the bus until the task calls
`recover`. `health` reads the error counters and the error flags, and `check_configuration` compares
the configuration registers and the filters with the configuration of `start`; neither touches the
bus. `self_test` sends a frame through the internal loopback: the node is off the bus for the test,
so it is a start-up or on-demand test. The driver does not implement `embedded-can`: that trait has
no CAN FD frame.

The ADC driver of the STM32L4 powers up the ADC in the order of the reference manual, with the
regulator start-up time, the wait of erratum 2.7.2 after the calibration and the start time of the
VREFINT buffer. A run converts VREFINT twice, rejects the first result (erratum 2.7.9), and converts
two channels, each with its own ADSTART. The owner reads the factory calibration of VREFINT and
gives it to the driver, which checks it; the count of VREFINT and that value give the supply of the
ADC.

The bxCAN driver of the STM32L4 writes the configuration only in initialisation mode, and reads it
back before the node joins the bus. One filter bank in 32-bit mask mode passes the extended data
frames whose identifier matches, so the hardware discards each standard frame and each remote frame.
Receive FIFO 0 holds three frames and is locked against overrun: the owner empties it before a fourth
frame that passes the filter arrives, or sets `wake_on_receive` and empties it on the FIFO 0
interrupt. `health` reports a lost frame. After a bus-off the hardware recovers by itself, and
`recover` refuses while the controller is in normal mode, so that it cannot stop that recovery. When
the board has a transceiver with a silent pin, the owner releases it only when `is_normal` gives true.

The flash driver of the STM32L4 erases a page of 2 KB and programs an aligned double word, in a range of pages that its owner states. The flash interface also holds the wait states of the whole chip, so a chip layer gives it only to a safety task (SPH-PORT-105). Before each operation the driver waits for BSY to clear, clears the error flags and unlocks FLASH_CR; after it, the driver locks FLASH_CR again. Each wait is bounded by two times the longest time of the data sheet. After an erase the driver resets the data cache. A read of a double word with two ECC errors raises an NMI, which the chip layer reports (SPH-PORT-108).

The USART driver of the STM32L4 receives through a DMA channel in circular mode, because the USART
has no receive FIFO and a task that polls each millisecond cannot read each byte of a fast line. The
channel writes a DMA buffer of the task (SPH-BLD-018), and the task owns the DMA engine whole
(SPH-PORT-045). At each `drain` the driver gives the new bytes, counts and clears each framing error,
noise error and overrun, and counts a drain that came later than the time of N - 2 characters. A
write holds at most 16 bytes. Each wait for TXE ends after a number of reads that grows with the
ratio of the processor clock to the kernel clock, which `Config` states. `release` stops the channel
before it gives the buffer back.

The DMA driver covers DMA1, DMA2 and DMAMUX1 with one handle, so one task owns the engines. The DMA
task, not the driver, checks each request against the buffers of the clients.

The watchdog driver computes the setting at the nominal LSI frequency.

## Related pages

- [Libraries overview](../libraries/overview.md)
- [Device protocol cores](../libraries/device-cores.md)
- [Targets and board families](../targets/targets.md)
- [Support matrix](../support-matrix.md): the support level of each driver
- [Demonstrations](../demos/demos.md)
