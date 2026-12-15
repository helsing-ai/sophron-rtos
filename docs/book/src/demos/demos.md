<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Demonstrations

A demonstration is one complete Sophron system on one host or board. It shows a property of
Sophron in a running system. A demonstration is not a product: each demonstration crate has the
`baseline` profile, and goes into no product executable.

The author of a demonstration system can keep its reusable parts in a crate of its own, next to the
system, with the suffix `-parts`. Such a crate holds pure policy: no task, no manifest and no bus
type. The recorder parts in `demos/recorder-parts` are an example
([the recorder demonstration](../explanation/recorder.md)).

The requirements of the demonstrations are in `docs/requirements/demos/`. The prefix `DEMO-HOST`
covers the systems on the host port. The prefix `DEMO-RP2350` covers the systems on the
RP2350-PiZero. The prefix `DEMO-NUCLEO-H7` covers the system on the NUCLEO-H753ZI, and the prefix
`DEMO-NUCLEO-L4` covers the system on the NUCLEO-L433RC-P.

The recipe `just demos` runs each demonstration that needs no board. The check recipe runs it too.

## Summary

| System | Directory | Target | Recipe |
| --- | --- | --- | --- |
| Basic | `demos/basic` | host port, family `host` | `just demo-basic`, `just demo-safety-fault`, `just demo-trace` |
| Recorder | `demos/recorder` | host port, family `host` | `just demo-recorder` |
| QEMU ARMv7-M | `demos/qemu` | QEMU `mps2-an386` and `mps2-an500`, family `mps-cmsdk`, `thumbv7em-none-eabihf` | `just demo-qemu`, `just gdb-proxy`, `just gdb-faults` |
| QEMU model task | `demos/model-task` | QEMU `mps2-an386`, family `mps-cmsdk`, `thumbv7em-none-eabihf` | `just demo-model-task` |
| QEMU ARMv8-M | `demos/qemu-v8` | QEMU `mps3-an524`, family `mps3-sse200`, `thumbv8m.main-none-eabi` | `just demo-qemu`, `just gdb-faults mps3-an524` |
| QEMU scenario | `demos/qemu-perf`, `demos/qemu-perf-v8` | QEMU `mps2-an386`, `mps2-an500` and `mps3-an524` | `just perf-qemu` |
| RP2350 | `demos/rp2350` | Waveshare RP2350-PiZero, family `rp2350-arm`, `thumbv8m.main-none-eabi` | `just demo-rp2350`, `just bench-rp2350`, `just bench-rp2350-usb` |
| RP2350 compound USB | `demos/rp2350-compound` | Waveshare RP2350-PiZero, family `rp2350-arm`, `thumbv8m.main-none-eabi` | `just demo-rp2350-compound`, `just bench-rp2350-compound` |
| NUCLEO-H753ZI | `demos/nucleo-h753zi` | ST NUCLEO-H753ZI, family `nucleo-h7`, `thumbv7em-none-eabihf` | `just demo-nucleo-h753zi`, `just bench-nucleo-h753zi`, `just bench-nucleo-h753zi-eth` |
| NUCLEO-L433RC-P | `demos/nucleo-l433rc-p` | ST NUCLEO-L433RC-P, family `nucleo-l4`, `thumbv7em-none-eabihf` | `just demo-nucleo-l433rc-p`, `just bench-nucleo-l433rc-p` |
| B-U585I-IOT02A | `demos/b-u585i-iot02a` | ST B-U585I-IOT02A, family `disco-u5`, `thumbv8m.main-none-eabihf` | `just demo-b-u585i-iot02a`, `just bench-b-u585i-iot02a`, `just demo-b-u585i-iot02a-i2c`, `just bench-b-u585i-iot02a-i2c` |
| RP2350 hybrid | `demos/rp2350-hybrid` | Waveshare RP2350-PiZero, family `rp2350-hybrid`, `thumbv8m.main-none-eabi` and `riscv32imac-unknown-none-elf` | `just demo-rp2350-hybrid`, `just bench-rp2350-compound hybrid`, `just bench-rp2350 5 hybrid` |

## Basic

The basic system shows the kernel features on the host port. The safety band holds the supervisor and a
sensor loop of 1 ms that also serves requests. It also holds a monitor of 5 ms that reads the
sensor cell. The
QM band holds a client that reads the cell and sends requests to the sensor. It also holds a task
that overruns its budget on every fourth activation.

- `just demo-basic` runs the system and prints a summary of the diagnostic log.
- `just demo-safety-fault` makes the monitor fault after 500 ms. The run ends in the safe state,
  with exit status 3.
- `just demo-trace` writes the scheduler trace to `build/demo-trace.json`, for the Perfetto user
  interface (SPH-DBG-020).

## Recorder

The recorder system writes the samples of a sensor as JSON messages of an MCAP recording, into an
exFAT file on an encrypted volume (DEMO-HOST-005). A block driver task owns the volume and serves it
to its block clients. `just demo-recorder` writes the volume to `build/recorder-volume.img` and the
scheduler trace to `build/recorder-trace.json`. [The recorder demonstration](../explanation/recorder.md)
explains the system.

## QEMU

The QEMU systems show one set of task executables on each board of a family, each board with its
own kernel executable (DEMO-QEMU-001, DEMO-QEMU-002, SPH-PORT-024). The tasks are the same on both
systems:

- `supervisor`: the supervisor.
- `console`: owns UART0 and serves writes to the other tasks.
- `hello`: reads the time, writes two lines through the console task, and ends.
- `faults`: commits one fault in each start. It reads the next fault from the restarts cell.
- `disk`: owns a RAM disk and serves it to its block clients, each on its own range
  (SPH-PORT-036).
- `writer`: a block client of the disk task with a shared block buffer (SPH-PORT-053).
- `reader`: a block client of the disk task with no shared buffer.

`just demo-qemu` builds both systems and runs each machine for a time limit. A second build makes
the supervisor fault, and shows the safe state of each board. The output goes to `target/qemu`. The
recipe needs `qemu-system-arm`. The emulator clock counts the executed instructions, so a busy host
gives the same output as an idle host (DEMO-QEMU-004).

The faults task recurses on purpose to commit a stack fault (DEMO-QEMU-005).

`just gdb-proxy` runs gdb through the debug proxy, and checks that gdb shows each task as a named
thread (SPH-DBG-040). `just gdb-faults` stops gdb at each task fault. Both recipes need
`arm-none-eabi-gdb`.

## QEMU model task

The model task system shows a task that runs C++ code with the class shape of Simulink Embedded
Coder output (DEMO-QEMU-003). The model `airspeed_ctrl` is a small airspeed controller of a light
electric aircraft: a PI law with a drag feed-forward, at 100 Hz. These tasks make up the system:

- `supervisor`: the supervisor.
- `console`: owns UART0 and serves writes to the other tasks.
- `controller`: the Rust shell of the C++ model. It calls the model through the C interface in
  `integration/model_task.h`.
- `plant`: holds the clock, sends the sensed airspeed to the controller, and integrates a
  point-mass model of the airspeed with the thrust in the reply.

The controller commits a wild write and then an endless loop in its C++ code. The kernel faults the
task each time, and restarts it. The plant continues the loop with the last thrust, and the
airspeed reaches the command.

`just demo-model-task` builds the system and runs the machine with a time limit. The output goes to
`target/qemu`. The recipe needs `qemu-system-arm` and `clang++`
with the Arm back end.

The directory holds no generated code. These parts have the shape of Embedded Coder output, so that
a generated model can replace them:

- `model/rtwtypes.h` holds the base types.
- `model/airspeed_ctrl.h` and `model/airspeed_ctrl.cpp` hold the model class, with its external
  inputs and outputs, its `initialize` and `step` functions, and an exported parameter.
- `integration/model_task.cpp` builds the model with placement new in static storage, and gives the
  C interface.

To use a generated model, put its files in `model/`, name them in `SOURCES` in `build.rs`, and
change `integration/model_task.cpp`. Keep the C interface. The code must meet the conditions on
foreign code in a task (SPH-AC-040 to SPH-AC-045), with no static constructors and no unwind table.

The controller has a budget of 10 ms on QEMU. QEMU gives no real time, so this budget is not a
measurement. Set a budget for hardware from a measurement on that hardware.

## NUCLEO-H753ZI

The NUCLEO-H753ZI system runs on the ST NUCLEO-H753ZI. It holds the supervisor, the hello and faults
tasks of the QEMU system, and these tasks:

- `console`: owns USART3, the virtual COM port of the on-board ST-LINK, and serves writes to the
  other tasks.
- `blink`: owns GPIOB and toggles the green LED LD1. It drives the red LED LD3 to the level of
  the user button B1 (DEMO-NUCLEO-H7-005).
- `button`: owns GPIOC and the interrupt line of B1 on PC13. When the line has had no edge for
  20 ms, it reads PC13, writes the level into the `b1` cell and posts the blink task. The console
  shows `button: B1 pressed` for each press (DEMO-NUCLEO-H7-006).
- `net`: owns the Ethernet MAC, its interrupt and one DMA buffer (DEMO-NUCLEO-H7-007). It brings
  up the LAN8742A PHY with the link of the board, 100BASE-TX full duplex, only, and runs smoltcp
  with the MAC address from the device ID and the address 192.168.77.2/24 of the manifest
  (DEMO-NUCLEO-H7-008, DEMO-NUCLEO-H7-012). It answers each ICMP echo request, and sends each UDP
  datagram to port 7 back to its sender (DEMO-NUCLEO-H7-009, DEMO-NUCLEO-H7-010). The console shows
  the address that the task uses, the PHY part and each change of the link (DEMO-NUCLEO-H7-011).
  The task image `demos/net/task.rs` is the same on the FRDM-A-S32K358.

The yellow LED LD2 is the controlled pin of the board. It is dark from reset and in the safe state.

`just demo-nucleo-h753zi` builds the system in the release and the debug profile, and with a
supervisor that faults, and writes each set of images as one HEX file into `target/nucleo-h753zi`
(DEMO-NUCLEO-H7-001).

`just bench-nucleo-h753zi <serial>` runs the system on the board through the on-board ST-LINK with
`probe-rs` (DEMO-NUCLEO-H7-002 to DEMO-NUCLEO-H7-004). The serial number of the ST-LINK selects the
probe and the serial port, so the recipe touches no other probe on the host. The recipe:

- reads the console on the virtual COM port, and fails when a task or a restart of the faults task is
  missing;
- stops the processor at the first trap of the kernel, before the first task runs, and reads PE1
  and the clock registers;
- measures the rate of TIM2 against the host clock;
- reads PC13 and PB14 with B1 released, and fails when LD3 is not an output at the low level;
- flashes the build whose supervisor faults, and reads PE1 and the call stack in the safe state.

The recipe needs `probe-rs`, `arm-none-eabi-gdb` and `uv`. It flashes the release build at the end.

`just bench-nucleo-h753zi-eth <serial> <interface>` checks the network task through a host interface
on a direct link to the RJ45 connector of the board (DEMO-NUCLEO-H7-013). The interface must have
the address 192.168.77.1/24; [Connect the NUCLEO-H753ZI to Ethernet](../guides/connect-the-nucleo-h753zi-to-ethernet.md)
gives the command. The recipe flashes the system, reads the link line on the console, and sends 20
ICMP echo requests and 100 UDP datagrams of 1 to 1472 bytes to port 7. It fails when a reply is
missing or differs.

Only a person at the board can press B1. To see each press on the console, run:

```
uv run --no-project --with pyserial python scripts/nucleo_console.py <serial> 60 "button: B1 pressed"
```

## NUCLEO-L433RC-P

The NUCLEO-L433RC-P system runs on the ST NUCLEO-L433RC-P, with the STM32L4 chip layer. The board
has no HSE crystal, so the chip layer runs the PLL from the HSI16 (SPH-CHIP-L4-036). The system holds
the supervisor of the QEMU system, and these tasks:

- `console`: owns USART2, which the board connects to the virtual COM port of the on-board
  ST-LINK/V2-1 on PA2 and PA3, and serves writes to the other tasks.
- `button`: owns GPIOC and polls the user button B1 on PC13 each 10 ms, because the chip layer gives
  no line of EXTI to a task. The console shows `button: B1 pressed` for each press.
- `faults`: in each start, waits 1 s on the clock and writes outside its regions. The supervisor
  restarts it, at most eight times. Each restart follows an idle period of the kernel, so the
  restarts show that the alarm fires after the idle context waited in WFI.

The green LED LD4 is the controlled pin of the board. It is dark from reset and in the safe state. No
task owns GPIOA, so the switch of the external SMPS on PA7 stays open.

`just demo-nucleo-l433rc-p` builds the system in the release and the debug profile, and with a
supervisor that faults, and writes each set of images as one HEX file into
`target/nucleo-l433rc-p` (DEMO-NUCLEO-L4-001). The faults task of this system does not recurse.

`just bench-nucleo-l433rc-p <serial> [seconds] [host]` runs the system on the board through the
on-board ST-LINK with `probe-rs` (DEMO-NUCLEO-L4-002 to DEMO-NUCLEO-L4-005). The serial number of
the ST-LINK selects the probe and the serial port. With `host`, the checks run over SSH on that
machine. That machine needs `probe-rs`, `python3` and `uv`. The recipe:

- reads the console on the virtual COM port, and fails when a start line or a restart of the faults
  task is missing;
- halts the chip at its reset vector, writes 0 to each sleep-mode clock enable register of RCC, and
  fails when the console then shows fewer than three restarts of the faults task in 8 s;
- stops the processor at the first trap of the kernel, before the first task runs, and reads PB13;
- reads the clock registers, and measures the rate of TIM2 against the host clock;
- flashes the build whose supervisor faults, and reads PB13 and the program counter in the safe
  state.

It flashes the release build at the end.

## B-U585I-IOT02A

The demonstration system of the ST B-U585I-IOT02A runs in Secure state with TrustZone enabled
(DEMO-U5-IOT-001). Its tasks:

- the supervisor and the faults task of the QEMU demonstration;
- the health task, which takes the health word of the sensor task and commands the safe state when
  the sensor task fails;
- the sensor task, a safety task, which owns I2C2 at 400 kHz and the data-ready lines of the
  ISM330DHCX, the IIS2MDC and the LPS22HH. It configures the four parts on the bus and runs the
  self-test of the ISM330DHCX and of the IIS2MDC. It reads each part on an edge of its line, and on
  its timer when the line is quiet; it reads the HTS221 on its timer. It writes the latest sample and
  the counts of each part to a cell, and reports its health one time each second (DEMO-U5-IOT-007);
- the blink task, a safety task, which owns GPIOE, toggles the blue LED LD2 each 500 ms and writes the
  count of its periods to a cell;
- the console task, which owns USART1, the virtual COM port of the STLINK-V3E. It writes the lines of
  the other tasks, and one time each second the values of the cells and of the health record;
- the float task, which writes a known value to each of s0 to s31, makes the system call that waits
  for its timer while the other tasks run, and compares each register. The console shows one line
  for each of its ten rounds (DEMO-U5-IOT-005).

The red LED LD6 on PH6 is the controlled pin of the board. It is dark from reset and in the safe
state.

The console shows one line for each part, with its sample count, its count of saturated samples and
its latest values in SI units:

```text
imu: n 2012 sat 0 acc 0.00 -10.06 1.09 gyr 0.00 -0.01 0.00
mag: n 1817 sat 0 field -18.75 -7.05 5.70
baro: n 446 sat 0 pa 102508.94 c 35.72
hum: n 9 sat 0 rh 23.11 c 35.51
health: sensors word 0x0000 failures 0 reported 1
blink: periods 40
```

`just demo-b-u585i-iot02a` builds the system in the release and the debug profile, and with a
supervisor that faults, and writes each set of images as one HEX file into `target/b-u585i-iot02a`
(DEMO-U5-IOT-001).

`just bench-b-u585i-iot02a <serial> [seconds] [host]` runs the system on the board through the
on-board STLINK-V3E (DEMO-U5-IOT-002 to DEMO-U5-IOT-006, DEMO-U5-IOT-008). The serial number of the
STLINK-V3E selects the probe and the serial port. With `host`, the recipe copies the images and the
script of the checks to that machine by SSH, and runs the checks there. `seconds` is the time that
it reads the console, 20 s by default. The recipe:

- reads FLASH_OPTR, and stops when TZEN is 0 or RDP is not level 0;
- reads the console, and fails when a task line, a fault of the faults task or a round of the float
  task is missing, or when a round reports a register that differs;
- fails when the console shows no sample of a part, a sample outside the range of its part, a health
  word other than a pass, or a part with a data-ready line read at less than 80 % of its rate;
- stops the processor at the first trap of the kernel, before the first task runs, and reads PH6;
- reads the clock registers and the Secure configuration after the first task, and measures the rate
  of TIM2 against the host clock;
- flashes the build whose supervisor faults, and reads PH6 and the program counter in the safe state.

The machine of the probe needs `probe-rs`, `python3` and `uv`. The recipe flashes the release build
at the end.

### I2C bring-up

The bring-up system of `demos/b-u585i-iot02a-i2c` holds the supervisor, the console task and a scan
task that owns I2C2 (DEMO-U5-IOT-009). The scan task reads one byte from each 7-bit address that is
not reserved, one time at its start. It writes a console line for each address that acknowledged,
and a line for each difference from the I2C devices of the board declaration. No product image holds
the scan task.

- `just demo-b-u585i-iot02a-i2c` builds the system.
- `just bench-b-u585i-iot02a-i2c <serial> [seconds] [host]` runs the system on the board, and fails
  when a device of the board declaration did not acknowledge. The recipe gives a warning for a
  device that the board declaration does not name.

## S32K3

`just demo-s32k3` builds the demonstration system of the FRDM-A-S32K358 (DEMO-S32K3-001).

The system holds the supervisor, the hello and faults tasks of the QEMU system, the console task of
the RP2350 system, and the network task of the NUCLEO-H753ZI system. The console task writes each
line into an RTT buffer in its own data region, and owns no peripheral (DEMO-S32K3-006). The network
task owns the GMAC as `eth`, interrupt 224 and one DMA buffer (DEMO-S32K3-007). It brings up the
KSZ8091 PHY with the link of the board, 100BASE-TX full duplex, and runs smoltcp with the address
192.168.77.3/24 of the manifest (DEMO-S32K3-008 to DEMO-S32K3-012).

`just bench-s32k3 <probe> [<seconds>] [<host>]` runs the system on the board through its on-board
PEmicro probe (DEMO-S32K3-002 to DEMO-S32K3-006, DEMO-S32K3-014, DEMO-S32K3-015). `<probe>` is the serial number of
the probe, as `pegdbserver_console -showhardware` lists it. `<host>` names the machine, reached by
SSH, that holds the probe. That machine needs `pegdbserver_console`, python3 and no Rust toolchain.
It also needs `bench-power-cycle`, a command of your bench that cycles the power of the board through
`sudo`.
The recipe needs no serial port. It:

- writes the kernel and the task images as one S-record file with the programmer of the PEmicro
  server, and reads the RTT buffer of the console task for each task line in order;
- halts the core after the run, and reads the MPU, the fault status, each controlled pin and the
  safe-state word;
- reads ERM_0, and fails on a non-correctable memory error of a channel that the chip layer enables;
- measures the rate of STM_0 against the host clock, with the core halted;
- flashes the build whose supervisor faults, and reads each controlled pin and the safe-state word;
- flashes the release build, cycles the power of the bench hub, attaches with no reset, and reads
  the console, ERM_0 and the safe-state word. The cycle also cuts the power of each other board on
  the hub. A reset through the PEmicro server does not show an error in a memory that no reset
  initialises. Only a power cycle shows such an error.

`scripts/pemicro_session.py` runs the debug commands of a recipe through the PEmicro server. It
programs the whole file with the programmer of the server, because a gdb `load` through the server
leaves some ranges of the image unwritten.

`just bench-s32k3-eth <probe> <interface> [<host>]` checks the network task through an interface on
the network of the RJ45 connector J7 of the board (DEMO-S32K3-013). The interface is on the machine
of the probe, and must have the address 192.168.77.1/24;
[Connect the FRDM-A-S32K358 to Ethernet](../guides/connect-the-frdm-a-s32k358-to-ethernet.md) gives
the command. One session flashes and starts the system, and reads the start line and the link line
on the RTT console. The machine of the probe then sends one ICMP echo request, which gives the board
the address of the host, and does not check its reply. It then sends 20 ICMP echo requests and 100
UDP datagrams of 1 to 1472 bytes to port 7. A session that attaches with no reset then reads the console after
the traffic and the registers of the GMAC. The recipe fails when a reply is missing or differs.

## RP2350

The RP2350 system runs on core 0 of the Waveshare RP2350-PiZero. It holds the supervisor, the hello
and faults tasks of the QEMU system, and these tasks:

- `console`: writes each line into an RTT buffer in its own data region, which a debugger reads
  (`hs-sophron-rtt`).
- `card`: starts the TF card in SPI mode on SPI1, reads block 0, and serves the blocks of the card
  to the USB task (DEMO-RP2350-004).
- `usb`: owns the USB controller, and presents the card to the host as a USB drive with the test
  product 0x0002 of the vendor 0x1209 of pid.codes (DEMO-RP2350-005). The blocks move through a
  buffer that the two tasks share.
- `server`: wakes on the doorbell of core 1, reads each new entry of the `results` ring in SRAM8,
  checks it, and reports the counts of good, bad and lost entries (DEMO-RP2350-007).

Core 1 runs a kernel of its own, in the domain that core 0 sets before it starts core 1. It holds
these tasks:

- `warden`: the supervisor of core 1, with the restart policy of the tasks of core 1.
- `compute`: pushes one entry into the `results` ring each 100 ms, and rings the doorbell of core 0.

- `just demo-rp2350` builds the system (DEMO-RP2350-001, DEMO-RP2350-007). It needs no board.
- `just bench-rp2350` flashes the system through a SEGGER J-Link on the SWD pads, and reads the
  console, the memory protection unit, the fault status, the safe-state word and each controlled
  pin (DEMO-RP2350-002, DEMO-RP2350-003). It then reads core 1: the power-on state machine,
  ACCESSCTRL, the fault status and the safe-state word of core 1 (DEMO-RP2350-007).
- `just bench-rp2350 5 core1-write` flashes the build whose kernel of core 1 writes a word of
  core 0. Core 1 takes a BusFault and enters its own safe state, and the word does not change.
- `just bench-rp2350 5 safety-fault` flashes the build whose supervisor faults. The safe state of
  core 0 holds core 1 in reset.
- `just bench-rp2350-usb` flashes the system, writes a file of random bytes to the card through the
  USB drive, mounts the drive again, and compares the file (DEMO-RP2350-006). It reports the write
  rate and the read rate. It needs macOS and the USB connector J2 on the host.

## RP2350 compound USB device

This system shows a realistic division of work between the two Arm cores of the RP2350
(DEMO-RP2350-008). The host sees one compound USB device with a drive and a serial port.

Core 0 owns the hardware and the decisions:

- `card`: serves the blocks of the TF card, as in the system of the USB drive.
- `usb`: owns the USB controller and serves both functions. The drive reads and writes the card
  through `card`. The serial port only moves bytes: the bytes of the host go to core 1, and the text
  of core 1 goes to the host.
- `server`: reads each command record of core 1, and acts on it only when the check of the commands
  library accepts it (SPH-LIB-CMD-002). It replies to each record, counts the refusals, and writes a
  log record each second and for each command.
- `supervisor`: the restart policy, and the restart of a QM task when the server asks for it.

Core 1 owns no hardware, and does the work that needs no peripheral:

- `shell`: echoes and edits the lines of the host, answers `help` and `stats` itself, and turns each
  other command into a command record for the server.
- `logfmt`: formats the log records of core 0 as text for the host.
- `warden`: the supervisor of core 1.

The cores share six rings in SRAM8. Each receiving task owns its own source of the doorbell of its
core (SPH-PORT-066): `usb` and `server` own sources 64 and 65 of core 0, and `shell` owns source 64
of core 1. The chip layer of core 0 sets SRAM8 to zero before it starts core 1, so the rings do not
keep the state of the last run (SPH-CHIP-RP2350-018).

- `just demo-rp2350-compound` builds the system. It needs no board.
- `just bench-rp2350-compound` flashes the system, mounts the drive and reads its files while it runs
  a serial session. It shows that the shell of core 1 answers, that the server of core 0 replies to
  `ping`, `uptime` and `state 3`, that it refuses `restart 0` (the supervisor, a safety task) and an
  unknown code, and that the log text of core 0 arrives.
- `just bench-rp2350-compound shell-fault` flashes the build whose shell faults at each tenth line.
  The warden restarts the shell, and the drive, the serial port and core 0 keep running.


The system `demos/rp2350-hybrid` is a variant of this system with core 1 on the Hazard3 RISC-V core
(DEMO-RP2350-009). The tasks of core 0 do not change.

- `just demo-rp2350-hybrid` builds the variant. The script `scripts/check_rv32_images.py` checks
  the instruction set, the idle context and the first configuration of the images of core 1
  (SPH-ARCH-RV32-001, SPH-ARCH-RV32-011, SPH-ARCH-RV32-012). It needs no board.
- `just bench-rp2350-compound hybrid` runs the bench checks of the compound system on the
  variant. It also reads from ARCHSEL_STATUS that core 1 runs RISC-V.
- `just bench-rp2350 5 hybrid` flashes the variant and reads core 1 through its RISC-V debug port.
