<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Board declarations

A board family is the unit of binary compatibility of task executables (SPH-PORT-020). A board is
one piece of hardware of a family (SPH-PORT-021). Each board of a family runs the same task
executables, and each board has its own kernel executable (SPH-PORT-024).

## Files

| Declaration | File | Requirement |
| --- | --- | --- |
| Family `F` | `boards/F/F.toml` | SPH-PORT-022 |
| Board `B` of family `F` | `boards/F/B.toml` | SPH-PORT-022 |

The build tool reads the `boards` directory of the nearest parent directory of the manifest that
holds one. Each file is flat TOML: it states each value itself. The parser refuses an unknown key,
and it refuses a board file that names a family other than the family of its directory.

The build tool reads the declarations in `crates/tools/build/src/board.rs`.

## Family keys

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `instruction_set` | string | The instruction set of the task executables: `thumbv7m`, `thumbv7em`, `thumbv8m`, `riscv32imac`, or `host` for the host port. | SPH-PORT-020 |
| `float_abi` | string | The floating-point ABI of the task executables: `soft`, `hard`, or `native` for the host port. | SPH-PORT-020 |
| `region_rules` | string | The rules of the memory protection unit: `pmsav7`, `pmsav8`, `napot`, or `none` for a family without one. | SPH-PORT-020, SPH-BLD-005 |
| `task_regions` | integer | The number of regions that one task can use. It is 0 exactly when `region_rules` is `none`. | SPH-PORT-020 |
| `[task_code]` | area | The memory area of the task code. | SPH-PORT-020, SPH-PORT-023 |
| `[task_data]` | area | The memory area of the task data. It does not overlap `[task_code]`. | SPH-PORT-020, SPH-PORT-023 |
| `dma_masters` | array of strings | The bus masters other than the processor that reach the task data area. The default is an empty array. | SPH-PORT-043 |
| `[[dma_domain]]` | array of tables | Each group of bus masters that share one bus-level access domain. A bus master in no group is alone in its domain. | SPH-BLD-056 |
| `[shared_data]` | area | For a family of more than one core: the memory that tasks of more than one core use. | SPH-MC-043 |
| `[[core]]` | array of tables | For a family of more than one core: the task data area of each core from core 1, in order. `[task_data]` is the area of core 0. | SPH-MC-043 |

A `[[core]]` entry of a family has these keys. The keys are flat:

| Key | Type | Meaning |
| --- | --- | --- |
| `index` | integer | The index of the core, from 1. |
| `task_data_base` | integer | The base of the task data area of the core. |
| `task_data_size` | integer | The size of the task data area of the core in bytes. |
| `instruction_set`, `float_abi`, `region_rules`, `task_regions` | as the family keys | For a core whose architecture is not the architecture of core 0: the architecture facts of the core. A core that states none of them has the facts of the family. A core that states `instruction_set` states the other three too (SPH-PORT-067). |

A `[[dma_domain]]` entry of a family has this key:

| Key | Type | Meaning |
| --- | --- | --- |
| `masters` | array of strings | The bus masters of the group, two or more, each in `dma_masters`. No bus master is in two groups. |

The build tool refuses a manifest that gives the peripherals, the DMA buffers or the block buffers
of the bus masters of one group to more than one task. A block buffer belongs to its block driver
task for this rule.

The build tool builds and plans each task with the facts of its core (SPH-PORT-068).

No two task areas of a family overlap. A family with a `[[core]]` entry states `[shared_data]`, and a
family of one core does not.

An area is a table with these keys:

| Key | Type | Meaning |
| --- | --- | --- |
| `base` | integer | The base address. |
| `size` | integer | The size in bytes. |

The build tool accepts these combinations of `instruction_set`, `float_abi` and `region_rules`:

| `instruction_set` | `float_abi` | `region_rules` |
| --- | --- | --- |
| `thumbv7m` | `soft` | `pmsav7` |
| `thumbv7em` | `soft` | `pmsav7` |
| `thumbv7em` | `hard` | `pmsav7` |
| `thumbv8m` | `soft` | `pmsav8` |
| `thumbv8m` | `hard` | `pmsav8` |
| `riscv32imac` | `soft` | `napot` |
| `host` | `native` | `none` |

## Board keys

| Key | Type | Required | Meaning | Requirement |
| --- | --- | --- | --- | --- |
| `family` | string | yes | The family of the board. It is the name of the directory of the file. | SPH-PORT-021, SPH-PORT-022 |
| `architecture` | string | yes | The architecture layer. | SPH-PORT-021, SPH-PORT-025 |
| `chip` | string | yes | The chip layer. | SPH-PORT-021 |
| `support` | integer | yes, except for a fixture | The support level of the board, from 0 to 3. It is not higher than the level of its architecture layers and its chip layer. The build does not read it; `just support-levels` checks it, and `just support-matrix` writes it into [the support matrix](../support-matrix.md). | SPH-PROC-040, SPH-PROC-041 |
| `support_target` | integer | no | The support level that Helsing aims for, from 0 to 3. It is not lower than `support`. The build does not read it; `just support-levels` checks it, and `just support-matrix` writes it into [the support matrix](../support-matrix.md). | SPH-PROC-040 |
| `fixture` | boolean | no | True for a board that only a check uses, such as `test-board`. A fixture states no `support`, is not a target, and is not in the support matrix. The default is false. | SPH-PROC-040 |
| `mpu_regions` | integer | yes | The number of regions of the memory protection unit. It is not less than `task_regions` of the family. | SPH-PORT-021 |
| `boot_area` | integer | no | The size in bytes from the base of the kernel code in which the boot ROM of the chip looks for its boot block. The link fails when the boot block of the chip layer ends past it. | SPH-BLD-032 |
| `boot_block_first` | boolean | no | True when the boot ROM of the chip reads the boot block at the base of the kernel code. The boot block is then first, the image metadata record stays at its offset, and the vector table follows at offset 0x800. The default is false. | SPH-BLD-040 |
| `dma_isolation` | boolean | no | True when the chip layer confines each bus master to its DMA buffers. The kernel build fails when the value differs from the claim of the chip layer. The default is false. | SPH-BLD-046 |
| `[oscillator]` | table | no | The external oscillator of the chip: `frequency_hz`, an integer, and `mode`, `crystal` or `external` for a clock that another circuit drives. The kernel build fails when the chip layer does not serve it. A board with no external oscillator states none. | SPH-PORT-075, SPH-BLD-041 |
| `[[memory]]` | array of tables | no | The memory areas of the board. Each task area of the family is inside one memory area. | SPH-PORT-021, SPH-PORT-023 |
| `[kernel_code]` | area | yes | The memory area of the kernel code. It does not overlap a task area of the family. | SPH-PORT-021 |
| `[kernel_data]` | area | yes | The memory area of the kernel data. It does not overlap a task area of the family. | SPH-PORT-021 |
| `[[peripheral]]` | array of tables | no | The peripherals that a manifest can give to a task. | SPH-PORT-021 |
| `[[task_area]]` | array of tables | no | The task memory areas of the product, such as parameter pages in flash, that a manifest can give to a task. | SPH-PORT-111, SPH-BLD-062 |
| `[[spi_device]]` | array of tables | no | The devices on the SPI buses. | SPH-PORT-028 |
| `[[i2c_device]]` | array of tables | no | The devices on the I2C buses. | SPH-PORT-028 |
| `[[interrupt_line]]` | array of tables | no | The lines of the shared interrupt controllers. | SPH-PORT-029 |
| `[[interrupt_source]]` | array of tables | no | The sources of the interrupt lines that the board divides. | SPH-PORT-066 |
| `[[peripheral_pin]]` | array of tables | no | The pins of each peripheral, with their alternate functions and output stages. | SPH-PORT-070, SPH-BLD-037 |
| `[[controlled_pin]]` | array of tables | no | The controlled pins, with their inactive states. | SPH-PORT-054, SPH-BLD-031 |
| `[[fault_pin]]` | array of tables | no | The pins on which the chip signals a fault: `signal`, as the chip layer names it, `port` and `pin`. The build fails when two entries name one signal or one pin, or when a controlled pin, an output pin, a pin of a peripheral, the chip select of an SPI device or the card detect switch of a peripheral names the pin of an entry. The kernel build of the chip layer checks the entries; the S32K3 chip layer needs `eout0` and `eout1`, the pads of FCCU_ERR0 and FCCU_ERR1. | SPH-BLD-063, SPH-CHIP-S32K3-050 |
| `[[output_pin]]` | array of tables | no | The output pins that a GPIO driver task drives, other than the chip selects. | SPH-PORT-104, SPH-BLD-058 |
| `safe_state_stops` | array of strings | no | The peripherals that the safe-state operation stops, as the chip layer names them. | SPH-PORT-054, SPH-BLD-031 |
| `debug_safe_state` | string | no | The end of the safe state of a debug build: `halt`, or `bootloader` for the ROM bootloader of the chip. The default is `halt`. The kernel build fails when the board states `bootloader` and the chip layer cannot start it. | SPH-PORT-071, SPH-BLD-038 |
| `doorbell_irq` | integer | no | For a board of more than one core: the interrupt of the doorbell of each core. | SPH-MC-011 |
| `[[core]]` | array of tables | no | For a board of more than one core: the kernel areas of each core from core 1. The board declares one entry for each `[[core]]` entry of its family. | SPH-MC-043 |

A `[[core]]` entry of a board has these keys:

| Key | Type | Meaning |
| --- | --- | --- |
| `index` | integer | The index of the core, from 1. |
| `kernel_code_base`, `kernel_code_size` | integer | The kernel code area of the core. |
| `kernel_data_base`, `kernel_data_size` | integer | The kernel data area of the core. |
| `architecture` | string | For a core whose architecture is not the architecture of core 0: the architecture layer of the core. It agrees with the instruction set and the floating-point ABI of that core of the family (SPH-PORT-067, SPH-PORT-068). |

No two kernel areas of a board overlap, and no kernel area overlaps a task area of the family.

The architecture layer agrees with the family:

| `architecture` | `instruction_set` | `float_abi` |
| --- | --- | --- |
| `armv7m` | `thumbv7m` | `soft` |
| `armv7m` | `thumbv7em` | `soft` |
| `armv7m-hf` | `thumbv7em` | `hard` |
| `armv8m` | `thumbv8m` | `soft` |
| `armv8m-hf` | `thumbv8m` | `hard` |
| `rv32` | `riscv32imac` | `soft` |
| `host` | `host` | `native` |

### `[[memory]]`

| Key | Type | Meaning |
| --- | --- | --- |
| `name` | string | The name of the area. |
| `base` | integer | The base address. |
| `size` | integer | The size in bytes. |

### `[[peripheral]]`

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `name` | string | The name that a manifest uses to give the peripheral to a task. | SPH-PORT-021 |
| `base` | integer | The base address. | SPH-PORT-021 |
| `size` | integer | The size in bytes. | SPH-PORT-021 |
| `irq` | integer | The interrupt number. A peripheral with no interrupt of its own has no `irq` key. | SPH-PORT-021 |
| `bus_master` | string | The kind of bus master in the peripheral: `engine` for a DMA engine that a DMA task serves to its clients, or that a driver task owns whole for its own buffers; `own` for a peripheral that moves its own data. | SPH-PORT-044, SPH-PORT-045, SPH-BLD-061 |
| `vbus_detect` | integer, 0 or 1 | For a USB peripheral: 1 when the board connects VBUS to the VBUS sensing input of the core, else 0. The chip layer refuses a USB peripheral without this key, and another peripheral with it. | SPH-BLD-022 |
| `read_only` | integer, 0 or 1 | 1 when the peripheral lies in a read-only area of the chip layer, such as a block of factory calibration values, else 0. The owner gets a region with read access and no write access. The kernel build fails when the value and the read-only areas of the chip layer do not agree. | SPH-BLD-059 |
| `card_detect_port` | string | For a card controller: the GPIO port of the card detect switch. | SPH-BLD-025 |
| `card_detect_pin` | integer, below the pin count of the port | For a card controller: the pin of the card detect switch. A board states `card_detect_port` and `card_detect_pin` together, or neither. | SPH-BLD-025 |
| `rings_core` | integer | For the doorbell of a core: the core that a write to the peripheral interrupts. A task of another core can own it. | SPH-MC-011 |
| `link_speed_mbps` | integer, 10 or 100 | For a network peripheral: the speed of the link. A board states `link_speed_mbps` and `link_duplex` together, or neither. The chip layer refuses a link that it cannot serve, and a link on another peripheral. The owner of the peripheral gets the link as the fields `<name>_link_speed_mbps` and `<name>_link_full_duplex` of its peripheral handles. | SPH-PORT-084, SPH-BLD-045 |
| `link_duplex` | string, `full` or `half` | For a network peripheral: the duplex of the link. | SPH-PORT-084, SPH-BLD-045 |

### `[[task_area]]`

A task memory area is memory of the product that one task owns, for example parameter pages in
flash that a safety task programs, or a record that the flash tool writes and a task reads
(SPH-PORT-111). The chip layer does not state the layout of a product, so the board states it. A
value that the chip manufacturer programs, such as calibration data, is at the same address on each
board of the chip, so it stays a read-only area of the chip layer (SPH-PORT-107). The board
declarations of the QEMU machines each state the read-only area `product_record`. A
manifest gives the area to a task of core 0 with a `[[peripheral]]` entry of the same name, and the
owner gets one device region over it, with no clock, no reset and no pin. Only core 0 owns hardware,
so a task of another core cannot own a task memory area. The kinds are the kinds of the
areas of the chip layer, and the build tool and the shim core apply the same rules to both
(SPH-BLD-062, SPH-SHIM-072).

| Key | Type | Meaning |
| --- | --- | --- |
| `name` | string | The name that a manifest uses to give the area to a task. No peripheral of the board has the same name. |
| `base` | integer | The base address. |
| `size` | integer | The size in bytes. |
| `safety` | integer, 0 or 1 | 1 when only a safety task may own the area, else 0. The default is 0. |
| `read_only` | integer, 0 or 1 | 1 when the owner reads the area and does not write it, else 0. The owner then gets a region with no write access. The default is 0. |

The build fails when an area lies outside each `[[memory]]` area of the board, shares a byte with
a kernel area, a task area of the family, a peripheral or another task memory area, or states a
kind other than 0 or 1. It also fails when two boards of the manifest state the area at another
base, size or kind, whether or not a task owns it, when the manifest gives an area with
`safety = 1` to a task that is not a safety task, and when it gives the area to a task of a core
other than core 0. The kernel build of each board holds the areas in `SOPHRON_BOARD_AREAS`, and the kernel
gives them to `ShimCore::boot` in `SOPHRON_BOOT_AREAS`. The shim core then refuses at boot a device
region of a task that breaks a kind of the board.

The area becomes one region of the memory protection unit, as a peripheral does, so its base and
its size need the shape that the region rules of the family can encode. On PMSAv7 the size is a
power of two of 32 bytes or more, and the base is a multiple of the size.

### `[[peripheral_pin]]`

A pin that connects a peripheral of the board to a signal (SPH-PORT-070). The chip layer holds the
signals of each peripheral, and accepts the pins of a peripheral only when each signal has exactly
one pin with an alternate function that can carry it (SPH-BLD-037).

| Key | Type | Meaning |
| --- | --- | --- |
| `peripheral` | string | The peripheral, as a `[[peripheral]]` entry of the board names it. |
| `port` | string | The GPIO port, as the chip layer names it, for example `gpiod`. |
| `pin` | integer, below the pin count of the port | The pin. |
| `function` | integer | The alternate function of the pin. |
| `output` | string | The output stage: `push-pull` or `open-drain`. |

Two entries that name one pin stop the build. Each board of a manifest states the same pins for each
peripheral that the manifest gives to a task.

### `[[spi_device]]`

| Key | Type | Meaning |
| --- | --- | --- |
| `name` | string | The name of the device. The generated constants of the device take this name. |
| `bus` | string | The SPI bus peripheral. |
| `select_port` | string | The GPIO port peripheral of the chip select. |
| `select_pin` | integer, below the pin count of the port | The pin of the chip select. |
| `mode` | integer, 0 to 3 | The clock mode. |
| `max_hz` | integer | The highest clock in hertz. |

Two SPI devices with one chip select stop the build (SPH-BLD-016).

### `[[i2c_device]]`

| Key | Type | Meaning |
| --- | --- | --- |
| `name` | string | The name of the device. The generated constants of the device take this name. |
| `bus` | string | The I2C bus peripheral. |
| `address` | integer, 0 to 0x7F | The 7-bit address. |

Two devices with one address on one I2C bus stop the build (SPH-BLD-016). The build tool reads the
device entries. The kernel executable reads none of them.

### `[[interrupt_line]]`

| Key | Type | Meaning |
| --- | --- | --- |
| `name` | string | The name that a manifest uses to give the line to a task. |
| `controller` | string | The shared controller, as the chip layer names it, for example `exti`. |
| `port` | string | The GPIO port of the pin, as the chip layer names it, for example `gpioe`. The port is not necessarily a peripheral that a task can own: the chip layer sets the pin as an input. |
| `pin` | integer, below the pin count of the port | The pin. |
| `edge` | string | The edge: `rising`, `falling` or `both`. |
| `irq` | integer | The interrupt of the line. |

### `[[output_pin]]`

| Key | Type | Meaning |
| --- | --- | --- |
| `name` | string | The name that a manifest uses to give the pin to a client: a Rust identifier of 1 to 16 bytes. |
| `port` | string | The GPIO port peripheral of the pin. |
| `pin` | integer, below the pin count of the port | The pin. |
| `level` | string | The initial level: `low` or `high`. |
| `output` | string | The output type: `push-pull` or `open-drain`. |

The task that owns the port drives the pin from its first start. A pin that no manifest entry gives
to a client keeps its initial level, for example the supply enable of a sensor. The build stops when:

- no task owns the port;
- two output pins have one name, or are on one pin of one port;
- the name is the name of a task, a cell, a peripheral, a buffer, a device or another field of the
  start code of the client;
- the name begins with the name of a peripheral and an underscore, the form of the fields that the
  build tool writes for a peripheral, for example `spi1_irq`;
- the pin is also a chip select, the pin of an interrupt line of the board, a controlled pin or a
  pin of a peripheral of a task. The check covers a line that no task owns.

The requirement is SPH-BLD-058.

### `[[interrupt_source]]`

An interrupt line of the processor can carry several events, for example the eight bits of a
doorbell. A board divides such a line into sources. A manifest gives each source to a task as an
interrupt, by its number, so each source has its own owner and its own mask. The shim core asks the
chip layer for the pending sources on each trap of the line (SPH-SHIM-048).

| Key | Type | Meaning |
| --- | --- | --- |
| `name` | string | The name of the source. |
| `line` | integer | The interrupt line of the processor that carries the source. |
| `bit` | integer, 0 to 31 | The bit of the source in the pending sources of the line. |
| `irq` | integer | The source number. It is not an interrupt line of the board. |

A manifest that gives a divided line itself to a task, two sources with one bit of one line, or a
source number that is a line, stops the build (SPH-BLD-035).

### `[[controlled_pin]]`

A controlled pin is a pin whose level can cause an effect outside the processor, for example a
servo output. The chip layer puts each controlled pin in its inactive state at reset and in the safe
state (SPH-PORT-054).

| Key | Type | Meaning |
| --- | --- | --- |
| `name` | string | The name of the pin, for the messages of the build. |
| `port` | string | The GPIO port, as the chip layer names it, for example `gpioe`. |
| `pin` | integer, below the pin count of the port | The pin. |
| `level` | string | The inactive level: `low` or `high`. |
| `pull` | string | The pull that holds the inactive level: `none`, `up` or `down`. |

### `safe_state_stops`

Each entry names a peripheral that the safe-state operation stops. The chip layer holds the list of
the peripherals that it can stop. The STM32H7 chip layer `stm32h7x3` can stop `tim1`, `fdcan1` and
`fdcan2`. The QEMU chip layers can stop no peripheral and have no controlled pin.

The kernel build of a board fails, with a message that names the pin or the peripheral, when
(SPH-BLD-031):

- the chip layer has no such port, pin, level or pull;
- two `[[controlled_pin]]` entries name one pin;
- the chip layer cannot stop a peripheral of `safe_state_stops`.

## Rules across the boards of a manifest

The boards that one manifest names agree on these facts:

- Each peripheral of the manifest is on each board, at the same base and with the same size
  (SPH-PORT-023).
- Each board declares the same SPI devices and I2C devices (SPH-PORT-028).
- Each board declares the same interrupt lines (SPH-BLD-021).
- The card detect switch of a card controller is the same on each board (SPH-BLD-025).

## Example

This example is a family `example-h7` and an extract of its board `example-h7x3`, with an STM32H743
or an STM32H753:

```toml
# boards/example-h7/example-h7.toml
instruction_set = "thumbv7em"
float_abi = "hard"
region_rules = "pmsav7"
task_regions = 8
dma_masters = ["dma1", "dma2", "mdma", "eth", "sdmmc1", "sdmmc2", "usb1", "usb2"]

[task_code]
base = 0x08020000
size = 0x000C0000

[task_data]
base = 0x24000000
size = 0x00080000
```

```toml
# boards/example-h7/example-h7x3.toml (extract)
family = "example-h7"
architecture = "armv7m-hf"
chip = "stm32h7x3"
mpu_regions = 16
safe_state_stops = ["tim1", "fdcan1", "fdcan2"]

[[memory]]
name = "axi-sram"
base = 0x24000000
size = 0x00080000

[kernel_code]
base = 0x08000000
size = 0x00020000

[kernel_data]
base = 0x20010000
size = 0x00010000

[[peripheral]]
name = "sdmmc1"
base = 0x52007000
size = 0x1000
irq = 49
bus_master = "own"

[[spi_device]]
name = "imu"
bus = "spi2"
select_port = "gpiod"
select_pin = 9
mode = 3
max_hz = 8000000

[[interrupt_line]]
name = "imu_ready"
controller = "exti"
port = "gpioe"
pin = 4
edge = "rising"
irq = 10

[[controlled_pin]]
name = "actuator1"
port = "gpioe"
pin = 9
level = "low"
pull = "down"
```

## Pin numbers

A pin is a pin of a GPIO port or bank, and the chip layer gives the number of pins of each:
16 for each port of the STM32H7, and 48 for the bank of the RP2350B. The build tool takes each pin
number, and the kernel build stops when a pin is at or above the count of its port (SPH-BLD-033).
