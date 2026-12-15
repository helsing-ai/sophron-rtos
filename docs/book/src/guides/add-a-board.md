<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Add a board

A board is one piece of hardware that runs a Sophron system. This guide shows how to add a board to
an existing board family, and how to add a new family when no family fits.

A task executable is built for a board family, not for a board. Each board of the family runs the
same task executables. Each board has its own kernel executable.

## Choose the family

A board can join a family when each of these conditions is true:

- The board executes the instruction set of the family.
- The architecture layer of the board agrees with the floating-point ABI of the family. A core
  without a floating-point unit cannot join a hard-float family.
- The task code area and the task data area of the family are memory of the board.
- The kernel areas of the board do not overlap the task areas of the family.
- The memory protection unit of the board has at least the number of regions that the family gives
  a task.

The family files are in `boards/<family>/<family>.toml`. Read the task areas and the region count
there.

If no family fits, add a family. A family with small task areas and few regions can serve more boards.
A family with large task areas can serve fewer boards, with more capacity for each task.

## Add a family

Make the directory `boards/<family>/` and write `boards/<family>/<family>.toml`:

```toml
instruction_set = "thumbv7em"
float_abi = "hard"
region_rules = "pmsav7"
task_regions = 8

[task_code]
base = 0x00040000
size = 0x00040000

[task_data]
base = 0x20010000
size = 0x00010000
```

Each value is stated in the file. A declaration does not include or extend another declaration.

`float_abi` is `soft`, `hard`, or `native` for the host port. It must agree with the Rust target of
the task executables. Use `hard` with `thumbv7em-none-eabihf` and `thumbv8m.main-none-eabihf`. Use
`soft` with `thumbv7m-none-eabi`, `thumbv7em-none-eabi` and `thumbv8m.main-none-eabi`.

## Write the board declaration

Write `boards/<family>/<board>.toml`:

```toml
family = "mps-cmsdk"
architecture = "armv7m-hf"
chip = "qemu-mps2"
mpu_regions = 16

[[memory]]
name = "ssram1"
base = 0x00000000
size = 0x00400000

[[memory]]
name = "ssram23"
base = 0x20000000
size = 0x00400000

[kernel_code]
base = 0x00000000
size = 0x00040000

[kernel_data]
base = 0x20000000
size = 0x00010000

[[peripheral]]
name = "uart0"
base = 0x40004000
size = 0x1000
irq = 0
```

- `family` is the name of the directory.
- `architecture` names the architecture layer of the processor core. It must agree with the
  instruction set and the floating-point ABI of the family:

  | Architecture layer | Instruction set | Floating-point ABI | Crate |
  | --- | --- | --- | --- |
  | `armv7m` | `thumbv7m` or `thumbv7em` | `soft` | none |
  | `armv7m-hf` | `thumbv7em` | `hard` | `crates/targets/arch/armv7m` |
  | `armv8m` | `thumbv8m` | `soft` | `crates/targets/arch/armv8m` |
  | `armv8m-hf` | `thumbv8m` | `hard` | none |
  | `host` | `host` | `native` | `crates/host` |

  A layer with no crate is a valid declaration, but no kernel executable can link it.
- `chip` names the chip layer. One chip layer serves each board with the same peripheral platform,
  for example two boards with the same microcontroller.
- `[[memory]]` gives each memory area of the board.
- `[kernel_code]` and `[kernel_data]` give the memory of the kernel executable. The kernel stack is
  at the top of `[kernel_data]`.
- `[[peripheral]]` gives each peripheral that a task can own, with the name that a manifest uses.
  Omit `irq` for a peripheral with no interrupt of its own, for example a GPIO port. A USB
  peripheral states `vbus_detect = 1` when the board connects VBUS to the VBUS sensing input of the
  core, and `vbus_detect = 0` when it does not. The build stops when a USB peripheral does not state
  it, and when another peripheral states it. With `vbus_detect = 1` the chip layer reserves the
  sensing pin, so no chip select or interrupt line can use it.
- `[[spi_device]]` gives each device on an SPI bus: `name`, `bus`, the chip select as
  `select_port` and `select_pin`, the clock `mode` and the highest clock `max_hz`.
- `[[i2c_device]]` gives each device on an I2C bus: `name`, `bus` and the 7-bit `address`.
- `[[interrupt_line]]` gives each line of a shared interrupt controller that a task can own:
  `name`, the `controller`, the `port` and `pin` of the input, the `edge` (`rising`, `falling` or
  `both`) and the `irq` of the line. The chip layer sets the line at reset, and clears its pending
  state when the interrupt arrives. The task that owns the line needs no access to the controller.
  A manifest gives the line to a task with an `[[interrupt_line]]` entry, and states its interrupt in
  an `[[irq]]` entry with the same owner and bit.

The build tool gives the task that owns the bus one handle for each of its devices. It gives the
task that owns the chip-select port a pin grant that names the bus owner as the client of that pin.
The kernel executable does not read the device entries. The build stops when two devices have one
chip select, when two devices on one I2C bus have one address, or when a chip select is a pin of a
peripheral of a task.

```toml
[[spi_device]]
name = "imu"
bus = "spi2"
select_port = "gpiod"
select_pin = 9
mode = 3
max_hz = 8000000

[[i2c_device]]
name = "magnetometer"
bus = "i2c2"
address = 0x14
```

The build tool refuses an unknown key. A misspelt key is an error, not a default.

## Add a chip layer

Do this step only when no chip layer serves the peripheral platform of the board. A chip layer is a
crate `crates/targets/chip/<platform>` that gives the time base, the alarm and the safe state to the shim
core. Use `crates/targets/chip/qemu-mps2` as the example. Add the crate to the crate lists of the
`justfile` and to the Safety crate list of the coding-standard lint tests.

A chip layer also gives the type `TaskPeripheral` and the constant function `task_peripheral`.
The function gives the description of each peripheral that a task of the board can own, by its
name in the board declaration, and `None` for each other name. The description holds what the chip
layer enables before the first task starts: the clock and the pins of the peripheral. Use
`crates/targets/chip/stm32h7x3` as the example of a chip with clocks and pins.

## Add the kernel binary

Each system package holds one kernel binary for each board. Add the binary to the `Cargo.toml` of
the system package:

```toml
[[bin]]
name = "kernel-<board>"
path = "src/kernel_<board>.rs"
test = false
bench = false
```

Write `src/kernel_<board>.rs`. It names the chip layer, includes the board file of the build output,
and includes the kernel code that each board shares:

```rust
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

#[cfg(target_os = "none")]
use hs_sophron_chip_qemu_mps2 as chip;

#[cfg(target_os = "none")]
mod board {
    use super::chip;
    include!(concat!(env!("OUT_DIR"), "/board_<board>.rs"));
    const _: (&[chip::ControlledPin], &[chip::Stop]) =
        (SOPHRON_CONTROLLED_PINS, SOPHRON_SAFE_STATE_STOPS);
}

include!("kernel_common.rs");
```

The kernel code includes `task_peripherals.rs` from the build output. That file gives the constant
`SOPHRON_TASK_PERIPHERALS`, with the result of `chip::task_peripheral` for each peripheral that the
manifest gives to a task. The kernel passes the constant to the chip layer before the first task
starts. When the chip layer does not support a peripheral, the build stops with this message:

```text
the chip layer does not support peripheral `usart3`
```

Add the peripheral to the chip layer, or remove it from the manifest.

The board file checks that the kernel binary links the chip layer of the board declaration
(SPH-BLD-034), and that the chip layer supports the controlled pins and the safe-state stops of the
board (SPH-BLD-031). The build fails when a board of the manifest has no kernel binary, or when the
binary links another chip layer than the board declaration names.

## Add the board to a system

Add the board name to `boards` in the manifest of the system:

```toml
family = "mps-cmsdk"
boards = ["qemu-an386", "qemu-an500"]
```

Each peripheral that the manifest gives to a task must be at the same base, with the same size, on
each board of the manifest. If the base differs on the new board, give the board its own manifest,
or let a driver task serve the peripheral to the tasks.

If the bench has no serial port for the board, use the console task of `demos/rp2350/src/console.rs`.
It writes into an RTT buffer in its own data region (`hs-sophron-rtt`), and owns no peripheral. Give
the task a `data_bytes` of 4096 or more. Read the buffer through the debug port:

1. Get the address and the size of `_SEGGER_RTT` with `rust-nm -S` on the console executable.
2. Save that memory with the probe, for example with the command `save` of
   `scripts/pemicro_session.py`.
3. Read the bytes from the read offset to the write offset of the up-buffer. `scripts/s32k3_console.py`
   does this.

When the probe initialises the RAM at each connection with a reset, as the PEmicro server does on
the S32K3, read the buffer in the debug session that started the system.

## Check the result

Build the system for the target and seal the image CRCs into the kernel executable:

```sh
cargo build --release --target thumbv7em-none-eabihf -p <system package>
images=target/thumbv7em-none-eabihf/release
./scripts/seal-images.sh $images kernel-<board> <task>...
```

The build stops if the board declaration does not agree with its family.
