<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Support matrix

This page gives the support level of each board, architecture layer, chip layer, peripheral driver,
device core and demonstration system. A recipe writes the tables from the declarations, so the
tables are the levels that the code states.

## Levels

Each architecture layer, chip layer, board, peripheral driver, device core and demonstration
system states a support level (SPH-PROC-040). The level states what Helsing commits to do for the
component.

| Level | Name | Commitment |
| --- | --- | --- |
| 0 | Experimental | None. The component can fail to build or to run. |
| 1 | Unmaintained | The component ran on its hardware on a recorded date. The full check builds and checks it. A defect that only the hardware shows is not corrected. |
| 2 | Maintained | The full check builds and tests the component, and a release runs it on its hardware. A defect is corrected. |
| 3 | Assured | Level 2, with hardware tests from continuous integration for each release candidate and an independent review of each change. |

A component has no higher level than the parts that it runs on (SPH-PROC-041). A board has no
higher level than its architecture layer and its chip layer. A QM driver of a level 3 board can
have level 2, because the safety function does not depend on it.

The full check builds and checks each component of level 1, 2 and 3 (SPH-PROC-042). A failure of
any of them fails the check, and names the component. The full check does not build a component of
level 0.

Each component states its level in its own declaration: `support` in a board declaration, and
`support` in `[package.metadata.helsing]` of a crate. A component can also state `support_target`,
the level that Helsing aims for. The rules on levels read `support` only. The recipe
`just support-levels` checks the levels, and `just support-matrix` writes the tables of this page
from them.
[Board declarations](reference/boards.md) and [Source layout](development/source-layout.md) give
the keys.

The matrix shows the public components only.

## Tables

The recipe `just support-matrix` writes these tables from the declarations (SPH-PROC-047). The
full check fails when a table differs from them. **Level** is the level that the component meets.
**Target** is the level that Helsing aims for, when the component states one.

### Boards

<!-- support-table: boards -->
| Board | Declaration | Architecture layers | Chip layer | Level | Target |
| --- | --- | --- | --- | --- | --- |
| `disco-u5/b-u585i-iot02a` | `boards/disco-u5/b-u585i-iot02a.toml` | `armv8m-hf` | `stm32u5` | 2 Maintained | — |
| `frdm-s32k3/frdm-a-s32k358` | `boards/frdm-s32k3/frdm-a-s32k358.toml` | `armv7m-hf` | `s32k3` | 2 Maintained | — |
| `host/posix` | `boards/host/posix.toml` | `host` | `host` | 2 Maintained | — |
| `mps-cmsdk/qemu-an386` | `boards/mps-cmsdk/qemu-an386.toml` | `armv7m-hf` | `qemu-mps2` | 2 Maintained | 2 Maintained |
| `mps-cmsdk/qemu-an500` | `boards/mps-cmsdk/qemu-an500.toml` | `armv7m-hf` | `qemu-mps2` | 2 Maintained | 2 Maintained |
| `mps3-sse200/qemu-an524` | `boards/mps3-sse200/qemu-an524.toml` | `armv8m` | `qemu-an524` | 2 Maintained | 2 Maintained |
| `nucleo-h7/nucleo-h753zi` | `boards/nucleo-h7/nucleo-h753zi.toml` | `armv7m-hf` | `stm32h7x3` | 2 Maintained | — |
| `nucleo-l4/nucleo-l433rc-p` | `boards/nucleo-l4/nucleo-l433rc-p.toml` | `armv7m-hf` | `stm32l4` | 1 Unmaintained | 1 Unmaintained |
| `qemu-l4/qemu-b-l475e-iot01a` | `boards/qemu-l4/qemu-b-l475e-iot01a.toml` | `armv7m-hf` | `stm32l4` | 0 Experimental | 1 Unmaintained |
| `rp2350-arm/rp2350-pizero` | `boards/rp2350-arm/rp2350-pizero.toml` | `armv8m` | `rp2350` | 1 Unmaintained | — |
| `rp2350-hybrid/rp2350-pizero` | `boards/rp2350-hybrid/rp2350-pizero.toml` | `armv8m`, `rv32` | `rp2350` | 0 Experimental | — |
<!-- end support-table -->

### Architecture layers

<!-- support-table: arch -->
| Architecture layer | Crate | Boards | Level | Target |
| --- | --- | --- | --- | --- |
| `host` | `crates/host` | `host/posix` | 2 Maintained | — |
| `armv7m` | `crates/targets/arch/armv7m` | `frdm-s32k3/frdm-a-s32k358`, `mps-cmsdk/qemu-an386`, `mps-cmsdk/qemu-an500`, `nucleo-h7/nucleo-h753zi`, `nucleo-l4/nucleo-l433rc-p`, `qemu-l4/qemu-b-l475e-iot01a` | 2 Maintained | 3 Assured |
| `armv8m` | `crates/targets/arch/armv8m` | `disco-u5/b-u585i-iot02a`, `mps3-sse200/qemu-an524`, `rp2350-arm/rp2350-pizero`, `rp2350-hybrid/rp2350-pizero` | 2 Maintained | — |
| `rv32` | `crates/targets/arch/rv32` | `rp2350-hybrid/rp2350-pizero` | 0 Experimental | — |
<!-- end support-table -->

### Chip layers

<!-- support-table: chip -->
| Chip layer | Crate | Boards | Level | Target |
| --- | --- | --- | --- | --- |
| `host` | `crates/host` | `host/posix` | 2 Maintained | — |
| `qemu-an524` | `crates/targets/chip/qemu-an524` | `mps3-sse200/qemu-an524` | 2 Maintained | 2 Maintained |
| `qemu-mps2` | `crates/targets/chip/qemu-mps2` | `mps-cmsdk/qemu-an386`, `mps-cmsdk/qemu-an500` | 2 Maintained | 2 Maintained |
| `rp2350` | `crates/targets/chip/rp2350` | `rp2350-arm/rp2350-pizero`, `rp2350-hybrid/rp2350-pizero` | 1 Unmaintained | — |
| `s32k3` | `crates/targets/chip/s32k3` | `frdm-s32k3/frdm-a-s32k358` | 2 Maintained | 3 Assured |
| `stm32h7x3` | `crates/targets/chip/stm32h7x3` | `nucleo-h7/nucleo-h753zi` | 2 Maintained | 2 Maintained |
| `stm32l4` | `crates/targets/chip/stm32l4` | `nucleo-l4/nucleo-l433rc-p`, `qemu-l4/qemu-b-l475e-iot01a` | 1 Unmaintained | 1 Unmaintained |
| `stm32u5` | `crates/targets/chip/stm32u5` | `disco-u5/b-u585i-iot02a` | 2 Maintained | 2 Maintained |
<!-- end support-table -->

### Peripheral drivers

<!-- support-table: drivers -->
| Driver | Profile | Level | Target |
| --- | --- | --- | --- |
| `crates/drivers/arm/cmsdk-uart` | qm | 2 Maintained | — |
| `crates/drivers/arm/pl022-spi` | qm | 1 Unmaintained | — |
| `crates/drivers/nxp/lpuart` | qm | 1 Unmaintained | — |
| `crates/drivers/raspberrypi/rp2350-usb` | qm | 1 Unmaintained | — |
| `crates/drivers/st/stm32-i2c` | safety | 2 Maintained | 2 Maintained |
| `crates/drivers/st/stm32h7-dma` | qm | 2 Maintained | — |
| `crates/drivers/st/stm32h7-fdcan` | safety | 1 Unmaintained | 2 Maintained |
| `crates/drivers/st/stm32h7-gpio` | safety | 2 Maintained | 2 Maintained |
| `crates/drivers/st/stm32h7-iwdg` | safety | 2 Maintained | 2 Maintained |
| `crates/drivers/st/stm32h7-sdmmc` | qm | 2 Maintained | — |
| `crates/drivers/st/stm32h7-spi` | safety | 2 Maintained | 2 Maintained |
| `crates/drivers/st/stm32l4-adc` | qm | 0 Experimental | — |
| `crates/drivers/st/stm32l4-bxcan` | qm | 0 Experimental | — |
| `crates/drivers/st/stm32l4-flash` | qm | 0 Experimental | — |
| `crates/drivers/st/stm32l4-usart` | qm | 0 Experimental | — |
| `crates/drivers/synopsys/dwc-eqos` | qm | 2 Maintained | — |
| `crates/drivers/synopsys/dwc2-usb` | qm | 2 Maintained | — |
<!-- end support-table -->

### Devices

A device core is one feature of the crate `crates/lib/device-cores`, so it states its level for
each device. The author of a system enables the feature of each device that the system has. The
transport is the bus that the device core uses. The peripheral drivers above give the bus on each
chip.

#### Sensors

<!-- support-table: sensors -->
| Part | What it is | Transport | Feature | Level |
| --- | --- | --- | --- | --- |
| AKM AK09918C | 3-axis magnetometer | I2C | `ak09918c` | 0 Experimental |
| Amphenol All Sensors AUAV | Differential and absolute pressure, two channels, factory compensation | I2C | `auav` | 0 Experimental |
| Analog Devices ADXL345 | 3-axis accelerometer | SPI | `adxl345` | 0 Experimental |
| Bosch BMM150 | 3-axis magnetometer, factory compensation | I2C | `bmm150` | 0 Experimental |
| Bosch BMM350 | 3-axis magnetometer, factory compensation | I2C | `bmm350` | 0 Experimental |
| Bosch BMP388, BMP390 | Barometer, pressure and temperature, factory trimming coefficients | I2C | `bmp388` | 0 Experimental |
| Honeywell HMC5883L | 3-axis magnetometer | I2C | `hmc5883l` | 0 Experimental |
| Infineon DPS310 | Barometer, pressure and temperature, calibration coefficients | I2C | `dps310` | 0 Experimental |
| MEMSIC MMC5616WA | 3-axis magnetometer | I2C | `mmc5616wa` | 0 Experimental |
| PNI RM3100 | 3-axis magneto-inductive magnetometer, self-test | I2C | `rm3100` | 0 Experimental |
| QST QMC5883L | 3-axis magnetometer | I2C | `qmc5883l` | 0 Experimental |
| ST HTS221 | Relative humidity and temperature, calibration of the part | I2C | `hts221` | 0 Experimental |
| ST IIS2MDC | 3-axis magnetometer, temperature compensation, self-test | I2C | `iis2mdc` | 0 Experimental |
| ST ILPS22QS | Barometer, pressure and temperature | I2C | `ilps22qs` | 0 Experimental |
| ST ISM330DHCX | 6-axis IMU, self-test, pulsed data-ready | I2C | `ism330dhcx` | 0 Experimental |
| ST LPS22HH | Barometer, pressure and temperature | I2C | `lps22hh` | 0 Experimental |
| TDK ICM-42670-P | 6-axis IMU, FIFO | SPI | `icm42670p` | 0 Experimental |
| TDK ICM-42688-P, IIM-42652, IIM-42653 | 6-axis IMU, FIFO | SPI | `icm42688p` | 0 Experimental |
| TDK ICM-45686 | 6-axis IMU, FIFO with watermark | SPI | `icm45686` | 0 Experimental |
| TDK ICP-10125 | Barometer, pressure and temperature, factory calibration | I2C | `icp10125` | 0 Experimental |
| TDK ICP-201xx | Barometer, pressure and temperature | SPI | `icp201xx` | 0 Experimental |
| TE MS4525DO | Differential pressure for airspeed, with stale and fault status | I2C | `ms4525do` | 0 Experimental |
| TI INA226, INA228, INA237, INA238 | Power monitor, bus voltage, current and power | I2C | `ina2xx` | 0 Experimental |
| YDLIDAR SDM15 | Single-point LIDAR, distance with start sequence and self-test | serial | `sdm15` | 0 Experimental |
<!-- end support-table -->

#### Protocols

A protocol core reaches each device that speaks the protocol, not one part.

<!-- support-table: protocols -->
| Protocol | What it reaches | Transport | Feature | Level |
| --- | --- | --- | --- | --- |
| CRSF | Radio-control receiver, 16 channels and link statistics in; telemetry out | serial | `crsf` | 2 Maintained |
| DroneCAN (UAVCAN v0) | Rangefinder, air data, magnetometer and GNSS fix in; ESC command, arming, parameters and node status out | CAN | `dronecan` | 2 Maintained |
<!-- end support-table -->

#### Controllers

A controller core drives a separate part that carries the frames of a network. The management
transport in this table is the bus through which the core reaches the part:

- An Ethernet PHY sits between the MAC of the chip and the cable. The MAC driver in the peripheral
  drivers above reaches it through MDIO. MII or RMII carries the frames and is not the transport.
- A CAN controller on SPI carries its frames and its management on the same bus.

<!-- support-table: controllers -->
| Part | What it is | Management transport | Feature | Level |
| --- | --- | --- | --- | --- |
| Microchip LAN8742A | 10/100 Ethernet PHY, Clause 22 bring-up and link state | MDIO | `phy` | 2 Maintained |
| Microchip MCP2518FD | CAN FD controller, classic CAN and CAN FD frames | SPI | `mcp2518fd` | 0 Experimental |
<!-- end support-table -->

#### Features

<!-- support-table: features -->
| What it does | Feature | Level |
| --- | --- | --- |
| AES-256-XTS encryption of a block device | `fde` | 2 Maintained |
| Alignment of a remote clock to the local clock | `clocksync` | 2 Maintained |
| Scan of an I2C bus for bring-up, compared with the declared devices | `i2c_scan` | 0 Experimental |
| Synthesis of DroneCAN broadcasts and faults for the bench; never in a flight build | `synth` | 2 Maintained |
| The node side of DroneCAN: node status, air data, magnetic field and range out; node information, parameter, restart and firmware update services | `dronecan_node` | 0 Experimental |
<!-- end support-table -->

### Demonstration systems

A task crate of a demonstration system states the level of its system.

<!-- support-table: demonstrations -->
| Demonstration crate | Boards | Level | Target |
| --- | --- | --- | --- |
| `demos/b-u585i-iot02a` | `disco-u5/b-u585i-iot02a` | 2 Maintained | — |
| `demos/b-u585i-iot02a-i2c` | `disco-u5/b-u585i-iot02a` | 1 Unmaintained | — |
| `demos/basic` | `host/posix` | 2 Maintained | — |
| `demos/basic/tasks` | — | 2 Maintained | — |
| `demos/model-task` | `mps-cmsdk/qemu-an386` | 2 Maintained | — |
| `demos/nucleo-h753zi` | `nucleo-h7/nucleo-h753zi` | 2 Maintained | — |
| `demos/nucleo-h753zi-can` | `nucleo-h7/nucleo-h753zi` | 1 Unmaintained | — |
| `demos/nucleo-l433rc-p` | `nucleo-l4/nucleo-l433rc-p` | 1 Unmaintained | 1 Unmaintained |
| `demos/qemu` | `mps-cmsdk/qemu-an386`, `mps-cmsdk/qemu-an500` | 2 Maintained | — |
| `demos/qemu-perf` | `mps-cmsdk/qemu-an386`, `mps-cmsdk/qemu-an500` | 2 Maintained | — |
| `demos/qemu-perf-v8` | `mps3-sse200/qemu-an524` | 2 Maintained | — |
| `demos/qemu-v8` | `mps3-sse200/qemu-an524` | 2 Maintained | — |
| `demos/recorder` | `host/posix` | 2 Maintained | — |
| `demos/recorder-parts` | — | 2 Maintained | — |
| `demos/recorder/tasks` | — | 2 Maintained | — |
| `demos/rp2350` | `rp2350-arm/rp2350-pizero` | 1 Unmaintained | — |
| `demos/rp2350-compound` | `rp2350-arm/rp2350-pizero` | 1 Unmaintained | — |
| `demos/rp2350-hybrid` | `rp2350-hybrid/rp2350-pizero` | 0 Experimental | — |
| `demos/rp2350-hybrid/core1` | — | 0 Experimental | — |
| `demos/s32k3` | `frdm-s32k3/frdm-a-s32k358` | 2 Maintained | — |
<!-- end support-table -->

[Porting to a new chip](targets/porting.md) tells you how to add a chip layer or an architecture layer.

## Related pages

- [Targets and board families](targets/targets.md) describes each board, family and layer.
- [Peripheral drivers](drivers/overview.md) gives the function and the requirements of each driver.
