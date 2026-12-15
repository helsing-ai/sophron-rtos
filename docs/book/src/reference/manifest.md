<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# The manifest

The manifest is the TOML file that states the configuration of one system. The build tool
`sophron-build` reads it and generates the image table, the Rust declarations, the linker script and
the region report (SPH-BLD-001).

The build tool refuses an unknown key in each table. It also refuses a manifest that breaks a rule
of SPH-BLD-002, and it gives one message for each defect.

## The TOML subset

Manifests use a strict, flat subset of TOML:

- comment lines, blank lines and a comment after a value;
- `key = value` with a bare key of `a-z`, `0-9` and `_`;
- a table header `[name]` and an array-of-tables header `[[name]]`, at the top level only;
- a basic string `"..."`, a decimal integer, a hexadecimal integer `0x...`, `true`, `false`, and an
  array of strings on one line.

The reader refuses dotted keys, quoted keys, inline tables, literal strings, multi-line strings,
floats, dates, a duplicate key and a duplicate table. For this reason the keys of a task are flat.

## Names

A name of a task, a cell, a peripheral, a DMA buffer or a block buffer is a Rust identifier of 1 to
16 bytes. It holds lower-case ASCII letters, digits and `_`, and it does not start with a digit.
Each name is unique in the manifest, across these kinds.

## Top-level keys

| Key | Type | Required | Meaning | Requirement |
| --- | --- | --- | --- | --- |
| `family` | string | yes | The board family. The build tool reads `boards/<family>/<family>.toml`. | SPH-PORT-020, SPH-PORT-022 |
| `boards` | array of strings | yes | The boards of the family that run the system. The build tool reads `boards/<family>/<board>.toml` for each. The array holds at least one board. | SPH-PORT-021, SPH-PORT-024 |
| `supervisor` | string | yes | The name of the supervisor task. It is a safety task. | SPH-BLD-002 |
| `fault_bit` | integer, 0 to 31 | yes | The notification bit that the kernel posts to the supervisor when a task faults. No interrupt uses this bit. | SPH-BLD-002 |
| `monitor` | string | no | The QM task that reads the status block of the system monitor. A host-port family cannot have a monitor task. | SPH-DBG-061 |
| `watchdog` | string | no | The task that runs the watch windows. It holds the grants `fault_report` and `task_state`. | SPH-BLD-024 |
| `health` | string | no | The health task, which takes the health reports of the tasks. It is a safety task. | SPH-BLD-050 |
| `[image]` | table | no | The identity of the image, for the image metadata record. | SPH-BLD-009 |
| `[network]` | table | no | The IPv4 address of the system, for the task that owns `eth`. | SPH-BLD-043 |
| `[[task]]` | array of tables | yes | The tasks. The system holds from 1 task up to the task capacity of the build, 32 by default. | SPH-BLD-001, SPH-KRN-087 |
| `[[cell]]` | array of tables | no | The cells and the rings. | SPH-BLD-001 |
| `[[irq]]` | array of tables | no | The interrupts that tasks own. The system holds no more interrupts than the interrupt capacity of the build, 32 by default. | SPH-BLD-001, SPH-KRN-087 |
| `[[peripheral]]` | array of tables | no | The peripherals that tasks own. | SPH-PORT-021 |
| `[[interrupt_line]]` | array of tables | no | The lines of a shared interrupt controller that tasks own. | SPH-BLD-021 |
| `[[output_pin]]` | array of tables | no | The client of an output pin of the board. | SPH-BLD-058 |
| `[[dma_buffer]]` | array of tables | no | The DMA buffers of the tasks. | SPH-BLD-018 |
| `[[block_client]]` | array of tables | no | The clients of a block driver task, each with a range of blocks. | SPH-BLD-029 |
| `[[block_buffer]]` | array of tables | no | The block buffers that a client shares with its block driver task. | SPH-BLD-030 |
| `[[core]]` | array of tables | no | The kernel instance of each core other than core 0, for a family of more than one core. | SPH-MC-004 |

## `[image]`

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `name` | string, 1 to 32 bytes | The image name. | SPH-BLD-009 |
| `version` | string, 1 to 32 bytes | The image version. | SPH-BLD-009 |
| `revision` | string | The source revision: a git commit as 40 hexadecimal digits. | SPH-BLD-009 |
| `security_version` | integer, 0 to 4 294 967 295 | The security version, which a rollback check compares with a minimum. Increase it in each release that corrects a vulnerability. | SPH-BLD-009, SPH-LIB-IMG-010 |

Each key is required. When the manifest holds `[image]`, each board name is 32 bytes or fewer. The
kernel image of each board then holds an image metadata record with these values, the board name
and the SHA-256 of the manifest text.

## `[network]`

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `address` | string | The IPv4 address with its prefix length, for example `"192.168.77.2/24"`. | SPH-BLD-043 |

The build tool refuses an address that is not a unicast host address of its prefix: an address in
0.0.0.0/8, 127.0.0.0/8 or 224.0.0.0/3, and the network address and the broadcast address of a prefix
of 30 bits or fewer. It refuses a `[network]` table when no task owns `eth`. The declarations then
hold `ids::NETWORK_ADDRESS`, the four bytes of the address, and `ids::NETWORK_PREFIX`, the prefix
length.

## `[[task]]`

The order of the `[[task]]` entries sets the priority and the task index of each task. The priority
of a task is the position of its entry among the `[[task]]` entries of its core, from 0. In a system
of one core, this is the position among all `[[task]]` entries. Priority 0 is the highest priority.

The `priority` key states the same number, so that a reader of the manifest sees the priority
without counting the entries. The build tool refuses a manifest in which the key and the position
differ (SPH-KRN-004, SPH-BLD-002).

Each safety task comes before each QM task of its core, and each QM task comes before each
unclaimed task of its core (SPH-KRN-004).

| Key | Type | Default | Meaning | Requirement |
| --- | --- | --- | --- | --- |
| `name` | string | | The task name. | SPH-BLD-002 |
| `entry` | string | | The full path of the type that implements the trait `Task`, for example `crate::tasks::Sensor`. The start code calls its function `run` with the task interface, the start kind, the timer handle and the generated handles of the task. | SPH-PORT-093, SPH-BLD-047 |
| `band` | `"safety"`, `"qm"` or `"unclaimed"` | | The band of the task. An unclaimed task is below each QM task, and owns no DMA buffer, no block buffer and no peripheral with a bus master. | SPH-BLD-002, SPH-BLD-048 |
| `priority` | integer | | The position of the entry among the `[[task]]` entries of its core, from 0. | SPH-KRN-004, SPH-BLD-002 |
| `budget_us` | integer | | The processor time of one activation, in microseconds. It is not zero and not more than `period_budget_us`. | SPH-KRN-054 |
| `period_us` | integer | | The period of the period budget, in microseconds. It is not zero. | SPH-KRN-052 |
| `period_budget_us` | integer | | The processor time that the task can use in one period, in microseconds. It is not zero and not more than `period_us`. | SPH-KRN-052, SPH-KRN-054 |
| `stack_bytes` | integer | | The stack size in bytes. It is not zero. | SPH-BLD-002 |
| `code_bytes` | integer | 16384 | The size of the code in bytes, for the region plan. | SPH-BLD-005 |
| `data_bytes` | integer | 0 | The size of the initialised and zero-initialised data in bytes. The data region holds this data and the stack. | SPH-BLD-005 |
| `code_base` | integer | none | The base of the code region, when the manifest pins it. | SPH-BLD-012 |
| `data_base` | integer | none | The base of the data region, when the manifest pins it. | SPH-BLD-012 |
| `restart_times` | integer, 0 to 8 | none | N of the restart policy: the most restarts in one window. A QM task states it. A safety task does not state it, because a safety fault stops the system. | SPH-SUP-003, SPH-SUP-004 |
| `restart_within_s` | integer, 1 to 86400 | none | T of the restart policy in seconds, for a finite window. | SPH-SUP-004 |
| `restart_within` | `"forever"` | none | An unbounded window. | SPH-SUP-004 |
| `sends_to` | array of strings | empty | The tasks that this task can send requests to. Each has a higher priority than this task. | SPH-BLD-002 |
| `posts_to` | array of strings | empty | The tasks that this task can post notifications to. A QM task does not post to a safety task. | SPH-BLD-002 |
| `grants` | array of strings | empty | The privileged calls of the task: `fault_report`, `task_state` and `self_test`. Only a safety task can state `self_test`. | SPH-BLD-023, SPH-KRN-080, SPH-KRN-081, SPH-BLD-052 |
| `debug_grants` | array of strings | empty | The privileged calls of the task in a debug build only. Only a safety task can state `self_test`. | SPH-BLD-023, SPH-BLD-052 |
| `watch_min_ds` | integer | none | The opening of the watch window after a check-in, in tenths of a second. | SPH-BLD-024 |
| `watch_max_ds` | integer | none | The closing of the watch window after a check-in, in tenths of a second. It is more than `watch_min_ds`. | SPH-BLD-024 |
| `sha256` | string | none | The SHA-256 of the loadable content of the task executable, as 64 hexadecimal digits. | SPH-BLD-001 |
| `core` | integer | 0 | The core that runs the task. It is a core of the family. | SPH-MC-002 |
| `health` | `"fault"` or `"record"` | none | The health policy of the task. With `fault`, a failure that the task reports to the health task is a fault of the task. With `record`, the health task only records it. | SPH-BLD-050, SPH-SUP-032 |
| `destructive_test_from` | array of strings | empty | The tasks that may ask this task for a test that changes the bus or the outputs of its peripheral. | SPH-BLD-051, SPH-SUP-035 |
| `secret` | boolean | false | True when the data region of the task, which holds its stack, `.data` and `.bss`, holds a secret, for example a key. The safe state sets each byte of the region to zero after the controlled pins are inactive. A cell has no `secret` key. | SPH-PORT-100 |

These rules apply to the restart policy of a QM task:

- `restart_times = 0` states no window.
- A value of `restart_times` above 0 states exactly one of `restart_within_s` and `restart_within`.

These rules apply to the watch windows:

- A task states both `watch_min_ds` and `watch_max_ds`, or neither.
- A manifest with a watch window names a `watchdog` task.
- A watched task other than the supervisor sends to the watchdog task. The supervisor posts to it.

These rules apply to the health policies:

- A manifest with a health policy names a `health` task.
- The health task is a safety task.
- A task with a health policy sends to the health task.
- When a task has the policy `fault`, the health task holds the grant `fault_report`.

The declarations then hold `ids::HEALTH_FAULT_TASKS` and `ids::HEALTH_RECORD_TASKS`, the task masks
of the two policies, for the health task.

These rules apply to `destructive_test_from`:

- Each listed task sends to the task that lists it.
- A safety task lists no QM task and no unclaimed task.

The declarations then hold `ids::DESTRUCTIVE_TEST_FROM_<NAME>` for each task that lists a sender,
where `<NAME>` is the task name in upper case. The task checks the sender of each request for a
destructive test against it.

Each task needs a free notification bit for its timer. The build tool gives the timer the lowest bit
that no interrupt of the task uses and that is not `fault_bit` (SPH-BLD-017).

## `[[cell]]`

A cell holds one value. A ring holds `slots` values.

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `name` | string | The name of the cell or the ring. | SPH-BLD-002 |
| `value_type` | string | The full path of the value type, for example `u64` or `crate::types::Reading`. | SPH-BLD-001 |
| `words` | integer | The size of the value in 32-bit words. It is not zero. | SPH-BLD-001 |
| `slots` | integer | The slot count of a ring: a power of two from 2 to 65536. A cell has no `slots` key. | SPH-BLD-002 |
| `base` | integer | The base of the cell region, when the manifest pins it. Each task that uses the cell holds this address. | SPH-BLD-012 |
| `writer` | string | The task that writes the value. | SPH-BLD-002 |
| `readers` | array of strings | The tasks that read the value. The writer is not a reader. No reader has a higher band than the writer. | SPH-BLD-002 |

## `[[irq]]`

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `irq` | integer | The interrupt number. Each number occurs one time. | SPH-BLD-002 |
| `owner` | string | The task that owns the interrupt. | SPH-BLD-002 |
| `bit` | integer, 0 to 30 | The notification bit that the kernel posts to the owner. It is not `fault_bit`. | SPH-BLD-002 |

## `[[peripheral]]`

The base, the size, the interrupt and the bus master of a peripheral come from the board
declarations. Each board of the manifest declares the peripheral at the same base and with the same
size (SPH-PORT-023).

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `name` | string | The peripheral, as the board declarations name it. | SPH-PORT-021 |
| `owner` | string | The task that owns the peripheral. | SPH-PORT-021 |
| `poll_us` | integer | The polling period in microseconds, for a driver that learns the end of an operation from its timer. It is not zero. A peripheral with `poll_us` does not have its interrupt in `[[irq]]`. | SPH-BLD-028 |

A device on an SPI bus or an I2C bus is part of the system when the manifest gives its bus to a task
(SPH-PORT-028). The chip select of an SPI device is a pin of a GPIO port that a task owns. The owner
of the bus sends to the owner of the port (SPH-BLD-016). The card detect port of a card controller
is not a peripheral of the manifest (SPH-BLD-025).

## `[[interrupt_line]]`

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `name` | string | The line, as the board declaration names it. | SPH-BLD-021 |
| `owner` | string | The task that owns the line. | SPH-BLD-021 |
| `bit` | integer | The notification bit of the line. | SPH-BLD-021 |

The interrupt of each line is also an `[[irq]]` entry, with the same owner and bit. Two lines of one
interrupt have one owner and one bit. The pin of a line is not the chip select of a device.

## `[[output_pin]]`

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `name` | string | The output pin, as the board declaration names it. | SPH-BLD-058 |
| `client` | string | The task that drives the pin through the task that owns its port. | SPH-BLD-058 |

The client may send to the task that owns the port. An output pin with no entry keeps the initial
level that the board declaration gives.

## `[[dma_buffer]]`

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `name` | string | The name of the buffer. | SPH-BLD-018 |
| `owner` | string | The task that owns the buffer. | SPH-BLD-018 |
| `bytes` | integer | The size in bytes. It is not zero. | SPH-BLD-018 |
| `master` | string | The bus master that reads or writes the buffer. The family declares it in `dma_masters`. When the master is a peripheral that moves its own data, the owner of the buffer is the owner of that peripheral. | SPH-BLD-018, SPH-PORT-045 |

## `[[block_client]]`

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `driver` | string | The block driver task. | SPH-BLD-029 |
| `client` | string | The client task. It sends to the driver. A safety client does not use a QM driver. | SPH-BLD-029 |
| `first_block` | integer | The first block of the range of the client on the device. | SPH-BLD-029 |
| `blocks` | integer | The number of blocks of the range. It is not zero. The ranges of the clients of one driver do not overlap. | SPH-BLD-029 |

The client addresses the blocks from 0. The driver adds `first_block`.

## `[[block_buffer]]`

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `name` | string | The name of the buffer. | SPH-BLD-030 |
| `driver` | string | The block driver task. | SPH-BLD-030 |
| `client` | string | The client task. It is a `[[block_client]]` of the driver, and it has the band of the driver. | SPH-BLD-030 |
| `blocks` | integer | The number of blocks of 512 bytes that the buffer holds. It is not zero. | SPH-BLD-030 |
| `master` | string | The bus master of the device that moves blocks into the buffer. The family declares it in `dma_masters`. Without this key, the driver copies the blocks. | SPH-BLD-030 |

## `[[core]]`

In a system of more than one core, each core from core 1 has its own kernel instance, with its own
image table part (SPH-MC-002). The supervisor of the top-level `supervisor` key is the supervisor of
core 0.

| Key | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `index` | integer | The index of the core, from 1. | SPH-MC-004 |
| `supervisor` | string | The supervisor of the kernel instance of the core: a safety task of that core. | SPH-MC-004 |

These rules apply to a system of more than one core:

- Each core that runs a task has a `[[core]]` entry, except core 0.
- The priority and the task index of a task are the position of its entry among the `[[task]]`
  entries of its core, from 0. The declarations give the indices of core N in module `coreN`.
- Each core holds from 1 task up to the task capacity, and no more interrupts than the interrupt
  capacity (SPH-KRN-087).
- No task sends or posts to a task of another core. A task rings another core through its doorbell:
  it owns the peripheral of the board whose `rings_core` is that core, and a task of that core owns
  the doorbell interrupt (SPH-MC-010, SPH-MC-011).
- A task of a core other than core 0 owns no other peripheral and no other interrupt (SPH-MC-003).
- A safety task of core 0 reads no cell that a task of another core writes.
- A cell that tasks of more than one core use is in the shared area of the family. Each other cell
  and the data of each task are in the task data area of the core of its tasks (SPH-MC-043).
- The monitor task, the watchdog task and the health task run on core 0.

## Example

The build tool accepts this manifest for the family `mps-cmsdk` of the repository:

```toml
family = "mps-cmsdk"
boards = ["qemu-an386"]
supervisor = "supervisor"
fault_bit = 31

[image]
name = "example"
version = "0.1.0"
revision = "0000000000000000000000000000000000000000"
security_version = 0

[[task]]
name = "supervisor"
entry = "crate::tasks::Supervisor"
band = "safety"
priority = 0
budget_us = 1000
period_us = 100000
period_budget_us = 10000
stack_bytes = 2048

[[task]]
name = "sensor"
entry = "crate::tasks::Sensor"
band = "safety"
priority = 1
budget_us = 200
period_us = 1000
period_budget_us = 400
stack_bytes = 2048

[[task]]
name = "console"
entry = "crate::tasks::Console"
band = "qm"
priority = 2
budget_us = 2000
period_us = 20000
period_budget_us = 4000
stack_bytes = 2048
restart_times = 3
restart_within_s = 60
sends_to = ["sensor"]

[[cell]]
name = "reading"
value_type = "u32"
words = 1
writer = "sensor"
readers = ["console"]

[[peripheral]]
name = "uart0"
owner = "console"
```

The QM task `console` reads the cell that the safety task `sensor` writes, and sends requests to the
task of higher priority. The region plan gives `console` a read-only region over the cell.

The manifests of the demonstrations are larger examples. `demos/qemu/manifest.toml` holds block
clients and a block buffer. `demos/basic/manifest.toml` holds safety and QM tasks, a restart policy and shared cells.
