<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Source code organisation

This page gives the directory tree of the Sophron repository, and the rule that states where a new
file goes.

## 1. The rule: libraries and demonstrations

The specification separates the requirements into sets (SPH-OV-002). The code follows the same
separation:

| Set | UID root | Code | Contents |
| --- | --- | --- | --- |
| RTOS | `SPH-*` | `crates/kernel/`, `crates/tools/`, `crates/host/` | The kernel, the cell library, the portability contract, the supervisor, the shim core, the build tool, the host port and the debug aids. |
| Target layers | `SPH-ARCH-*`, `SPH-CHIP-*` | `crates/targets/` | The architecture layers and the chip layers. |
| Peripheral drivers | `SPH-DRV-*` | `crates/drivers/<vendor>/` | The driver of one peripheral design. |
| Libraries | `SPH-LIB-<area>` | `crates/lib/` | Generic libraries that a Sophron system can use. A library holds no code or value that is specific to one product. |
| Demonstrations | `DEMO-<system>` | `demos/` | One demonstration system on one host or board, and the reusable parts of a demonstration in a `*-parts` crate. |

These dependency rules apply:

- A requirement of the RTOS specification does not depend on a library or a demonstration
  requirement.
- A library holds no code or value that is specific to one product. Code that holds the policy of
  one system goes into a `*-parts` crate under `demos/`, not into a library.
- A demonstration can use each other set. No other set depends on a demonstration.
- A chip layer does not depend on an architecture layer, so that one chip layer serves a chip
  with cores of two architectures.

Each crate states its layer in `[package.metadata.helsing]`. `just layers` refuses a crate in the
folder of another layer, and a dependency that the layer table of SPH-PROC-033 does not permit.

## 2. The tree

```text
.
├── crates/
│   ├── kernel/      the kernel core, the task interface, the shim core and the task runtime
│   ├── tools/       the build tool and the debug aids
│   ├── host/        the host port
│   ├── lib/         the libraries
│   ├── drivers/     the peripheral drivers, one directory for each vendor
│   └── targets/     the architecture layers (arch/) and the chip layers (chip/)
├── demos/           demonstration systems and their parts crates
├── boards/          board family and board declarations
├── target-image/    the target check image of the build tool
├── docs/
│   ├── book/        this book (mdBook)
│   └── requirements/  StrictDoc requirements and the grammar
├── architecture/    the architecture model in LikeC4
├── proofs/          the F* build of the extracted models
├── fuzz/            libFuzzer targets, outside the workspace
├── scripts/         scripts that the recipes call, and their tests
├── justfile         the command surface
├── Cargo.toml       the workspace and the lint policy
└── rust-toolchain.toml  the pinned compiler
```

## 3. What goes where

### 3.1 `crates/`

Each directory below a layer folder holds one crate. The package name has the prefix `hs-sophron-`.
The layer folders hold these crates:

| Folder | Layer | Crates |
| --- | --- | --- |
| `crates/kernel/` | `kernel` | The kernel core, the image table, the task interface, the cells, the portability crate, the supervisor, the watchdog task, the health task, the shim core and the task runtime. |
| `crates/tools/` | `tool` | The build tool, the coding-standard lint, the debug proxy, the trace converter and the system monitor. |
| `crates/host/` | `host` | The host port. |
| `crates/lib/` | `library` | Storage, the device protocol cores, USB classes, messaging and the update image format. |
| `crates/drivers/<vendor>/` | `driver` | The drivers of one peripheral design, for example `st/stm32h7-spi` or `synopsys/dwc2-usb`. |
| `crates/targets/arch/` | `arch` | The architecture layers, for example `armv7m`. |
| `crates/targets/chip/` | `chip` | The chip layers, for example `stm32h7x3`. |

Each crate declares its layer and its profile in `[package.metadata.helsing]` of its `Cargo.toml`
(SPH-PROC-005, SPH-PROC-033). Each crate of the layers `arch`, `chip`, `driver`, `host` and
`demonstration` also states `support`, its support level from 0 to 3 (SPH-PROC-040). A task crate of
a demonstration states the level of its system. A library of device cores states a table with one
level for each device feature, for example `support = { icm45686 = 2, crsf = 2 }`, and states the
class (`sensor`, `protocol`, `controller` or `feature`), the part, the kind and the transport of each device
in `[package.metadata.helsing.devices.NAME]` (SPH-PROC-048). A controller states its management interface, `SPI`, `I2C` or `MDIO`, as its transport. A component can state `support_target`,
the level that Helsing aims for. A crate that only a check uses, such as `target-image`, states
`fixture = true` and no level. The full check builds no crate of level 0. A failure of a crate of
level 1, 2 or 3 fails the full check (SPH-PROC-042).

### 3.2 `demos/`

Each directory holds one demonstration system. A system directory holds these files:

- `manifest.toml`: the system manifest.
- `build.rs`: the build script that runs the build tool on the manifest.
- `src/`: the system and its start code.
- `tasks/`: a `no_std` crate with the tasks, when the tasks are shared between systems.

A directory with the suffix `-parts` holds the reusable parts of a demonstration system: pure
policy, with no task, no manifest and no bus type. Its requirements are in `docs/requirements/demos/`.

The demonstration crates have the `baseline` profile. They go into no product executable.

### 3.3 `boards/`

Each directory is one board family. The family file states the instruction set, the floating-point
ABI, the region rules of the memory protection unit and the memory areas of the tasks. Each board
file states the memory, the kernel areas, the peripherals, the bus devices and the controlled pins
of one board. A task image runs on
each board of its family.

### 3.4 `target-image/`

The target check image is a `thumbv7em` ELF file that the generated linker script links. It shows
the chain of the build tool and the linker on a real ELF file.

### 3.5 `docs/`

- `docs/book/`: this book. Each page is a Diátaxis document.
- `docs/requirements/`: the requirements in StrictDoc format. The RTOS documents are at the top
  level. The libraries and the demonstrations each have a subdirectory.

### 3.6 Verification

- `fuzz/`: the fuzz crate. It is not a member of the workspace, because `cargo-fuzz` needs a
  nightly toolchain.
- `proofs/fstar/`: the build of the F\* proofs. The extracted models are committed under
  `crates/kernel/<crate>/proofs/fstar/extraction`.
- The unit tests and the Kani harnesses of a module are in its `tests.rs` and `proofs.rs` files.
  The integration tests of a crate are in its `tests/` directory.

### 3.7 `architecture/` and `scripts/`

`architecture/` holds the LikeC4 model of the elements and their relations. `scripts/` holds the
scripts that the `justfile` recipes call. `scripts/tests/` holds the tests of those scripts.
