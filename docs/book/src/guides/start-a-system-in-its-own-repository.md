<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Start a system in its own repository

This guide shows how to build a Sophron system in a repository of your own. The workspace of your
repository depends on the Sophron crates, and the repository holds no copy of the Sophron source
tree. You make a system for the host port first. Then you add a system for the QEMU machine
`mps2-an386`.

No Sophron crate is on a public registry. Cargo gets each Sophron crate from the Git repository of
Sophron, at a release tag. The examples use the release `2026.4.0`.

## Know what you get and what you need

At the end, your repository holds these files:

| Path | Contents |
| --- | --- |
| `Cargo.toml` | The workspace, the Sophron dependencies and the profiles. |
| `Cargo.lock`, `rust-toolchain.toml` | Copies of the files of the release. |
| `boards/` | Copies of the board declarations of the release. |
| `manifest.toml` | The manifest of the host system. |
| `tasks/` | The tasks of the host system, as a `no_std` library. |
| `app/` | The host executable, which runs the host system. |
| `qemu/` | The QEMU system: its manifest, its kernel executable and its task executables. |

You need these tools:

- `git`.
- `rustup`. The toolchain file of the release selects the Rust release.
- For the QEMU system, `qemu-system-arm` and `timeout`. `timeout` is part of GNU coreutils. On
  macOS, Homebrew installs it with the `coreutils` package.
- Optionally, `cargo-binutils`, to read the executables with `rust-nm`, `rust-size` and
  `rust-objdump`.

You need a knowledge of Cargo workspaces. The [beginner's guide](../start/beginners-guide.md)
explains the manifest and the entry type of a task.

## Get the release

You copy some files of the release into your repository. Clone the release next to the directory
of your repository:

```sh
git clone --depth 1 --branch 2026.4.0 https://github.com/helsing-ai/sophron-rtos sophron-2026.4.0
```

The git dependencies do not use this clone. The commands of this guide expect it at
`../sophron-2026.4.0`.

## Create the workspace

Make the repository:

```sh
mkdir my-system
cd my-system
git init
```

Write `Cargo.toml`:

```toml
[workspace]
resolver = "3"
members = ["app", "tasks"]

[workspace.package]
version = "0.1.0"
edition = "2024"
publish = false

[workspace.dependencies]
hs-sophron-build = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
hs-sophron-cell = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
hs-sophron-host = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
hs-sophron-supervisor = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
hs-sophron-task = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
```

Then do these steps:

1. Copy the toolchain file and the lock file of the release:

   ```sh
   cp ../sophron-2026.4.0/rust-toolchain.toml ../sophron-2026.4.0/Cargo.lock .
   ```

2. Install the toolchain that the file names:

   ```sh
   rustup toolchain install
   ```

3. Write `.gitignore`. The directory `tools/` holds the build tool that you install for the QEMU
   system.

   ```text
   /target
   /tools
   ```

These rules apply to the Sophron dependencies:

- Declare each Sophron crate in `[workspace.dependencies]`, with the same `git` URL and the same
  `tag`. Each package of the workspace then takes the crate with `workspace = true`.
- Cargo finds each crate in the Sophron repository by its package name, so you do not give its
  directory.
- Use one reference for all Sophron crates. Cargo makes one copy of the crates for each different
  reference, also for two references to the same commit, for example a short and a full commit
  hash. The types of one copy do not agree with the types of the other, and the build stops with
  errors like this one:

  ```text
  note: there are multiple different versions of crate `hs_sophron_task` in the dependency graph
  ```

The copied files have these functions:

- `rust-toolchain.toml` names the Rust release, the components and the targets of the release.
  Rustup reads the toolchain file of the directory in which you run Cargo. The toolchain file of a
  dependency has no effect.
- `Cargo.lock` pins each third-party crate at the version of the release. Without it, Cargo selects
  the highest compatible version of each crate, and your build differs from the build of the
  release. You build with `--locked`, so that Cargo refuses to change the lock file.

### Copy the profiles

Cargo applies only the profiles of the workspace root. The profiles of a dependency have no effect.
Copy each `[profile.*]` section of `../sophron-2026.4.0/Cargo.toml` to the end of your
`Cargo.toml`. These are the sections of the release, without their comments:

```toml
[profile.target-debug]
inherits = "dev"
opt-level = 1
debug = "limited"

[profile.dev.package.hs-sophron-register]
debug-assertions = false

[profile.release]
overflow-checks = true
debug = "limited"
strip = "none"
```

- The release profile enables the overflow checks.
- `hs-sophron-register` refuses to build with debug assertions. Without its section, a debug build
  for a target stops with an error that names the section.

### Choose git or path dependencies

Use the git dependencies of this guide for a build that you keep. Your `Cargo.lock` then records
the commit of the tag.

A path dependency on a local clone of Sophron also works, for example to try a change to a Sophron
crate. Give the directory of each crate in the clone:

```toml
hs-sophron-task = { path = "../sophron-2026.4.0/crates/kernel/task" }
```

[Source code organisation](../development/source-layout.md) gives the directory tree. Use one kind
of source for all Sophron crates. A mix of git and path dependencies gives two copies of the
crates, with the errors above. Your `Cargo.lock` does not record the commit of a path dependency.

## Copy the board declarations

Copy the declarations of the host family:

```sh
mkdir boards
cp -R ../sophron-2026.4.0/boards/host boards/
```

The build tool looks for a directory `boards` next to the manifest, then in each parent directory
of the manifest. It reads the board declarations from the first `boards` directory that it finds.
When it finds no `boards` directory, the build stops with this message:

```text
manifest.toml: [Syntax("../manifest.toml: no `boards` directory in a parent directory")]
```

The build tool refuses an unknown key in a board declaration. Thus a board declaration of one
release can fail in another release. Copy the board declarations again for each new release.

## Write the manifest

Write `manifest.toml`. The system has a supervisor, a safety task `counter` that publishes a count
in a cell, and a QM task `reader` that reads the cell:

```toml
supervisor = "supervisor"
fault_bit = 31
family = "host"
boards = ["posix"]

[[task]]
name = "supervisor"
entry = "tasks::Supervisor"
band = "safety"
priority = 0
budget_us = 200000
period_us = 200000
period_budget_us = 200000
stack_bytes = 8192

[[task]]
name = "counter"
entry = "tasks::Counter"
band = "safety"
priority = 1
budget_us = 200000
period_us = 200000
period_budget_us = 200000
stack_bytes = 8192

[[task]]
name = "reader"
entry = "tasks::Reader"
band = "qm"
priority = 2
budget_us = 200000
period_us = 200000
period_budget_us = 200000
stack_bytes = 8192
restart_times = 3
restart_within = "forever"

[[cell]]
name = "count"
value_type = "u64"
words = 2
writer = "counter"
readers = ["reader"]
```

`entry` is the path of the entry type in the module that holds the host start code. The host
executable imports the module `tasks` of the task crate into that module. [The
manifest](../reference/manifest.md) gives each key.

## Write the task crate

The task crate holds the entry type of each task. It uses only the task interface, so it needs no
standard library.

1. Write `tasks/Cargo.toml`:

   ```toml
   [package]
   name = "my-system-tasks"
   version.workspace = true
   edition.workspace = true
   publish.workspace = true

   [dependencies]
   hs-sophron-cell.workspace = true
   hs-sophron-supervisor.workspace = true
   hs-sophron-task.workspace = true

   [build-dependencies]
   hs-sophron-build.workspace = true
   ```

2. Write `tasks/build.rs`. The build script runs the build tool on the manifest, and writes the
   declarations: the task indices, the notification bits and the handle types.

   ```rust
   //! Writes the declarations of the manifest into `OUT_DIR`.
   #![allow(
       clippy::expect_used,
       clippy::panic,
       reason = "a build script stops the build with its message"
   )]

   use std::path::{Path, PathBuf};

   fn main() {
       println!("cargo::rerun-if-changed=../manifest.toml");
       println!("cargo::rerun-if-changed=../boards");
       let manifest = hs_sophron_build::Manifest::load(Path::new("../manifest.toml"))
           .unwrap_or_else(|errors| panic!("manifest.toml: {errors:?}"))
           .for_cargo_profile();
       let outputs = hs_sophron_build::generate(&manifest)
           .unwrap_or_else(|errors| panic!("manifest.toml: region plan: {errors:?}"));
       let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set"));
       std::fs::write(out_dir.join("declarations.rs"), outputs.declarations)
           .expect("write declarations");
   }
   ```

   `for_cargo_profile` selects the debug build or the release build of the manifest from the Cargo
   profile.

3. Write `tasks/src/lib.rs`:

   ```rust
   //! The tasks of the host system. They use only the task interface.
   #![no_std]

   /// The task indices, the notification bits and the handle types of the manifest.
   pub mod declarations {
       include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
   }

   pub mod tasks;
   ```

4. Write `tasks/src/tasks.rs`:

   ```rust
   //! The entry type of each task of the manifest.

   use crate::declarations::{CounterHandles, ReaderHandles, SupervisorHandles, ids};
   use hs_sophron_supervisor::Policy;
   use hs_sophron_task::{Start, Sys, Task, Timer};

   /// The supervisor: it applies the restart policy of the manifest.
   pub struct Supervisor;

   impl Task for Supervisor {
       type Handles = SupervisorHandles;

       fn run<S: Sys>(sys: &S, _start: Start, timer: Timer<S>, _handles: SupervisorHandles) {
           let policy = Policy::from_declarations(
               ids::FAULT_BITS,
               ids::TASK_COUNT,
               &ids::RESTART_TIMES,
               &ids::RESTART_WINDOWS_S,
           );
           hs_sophron_supervisor::run(sys, timer, &policy);
       }
   }

   /// The counter: it publishes a count in the cell `count` each 100 ms.
   pub struct Counter;

   impl Task for Counter {
       type Handles = CounterHandles;

       fn run<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, mut handles: CounterHandles) {
           let mut deadline = sys.now_us();
           let mut count: u64 = 0;
           loop {
               deadline += 100_000;
               timer.arm(deadline);
               sys.recv(timer.bit(), false);
               count += 1;
               handles.count_writer.publish(&count);
           }
       }
   }

   /// The reader: it reads the cell `count` each 100 ms and logs the value.
   pub struct Reader;

   impl Task for Reader {
       type Handles = ReaderHandles;

       fn run<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, handles: ReaderHandles) {
           let mut deadline = sys.now_us();
           loop {
               deadline += 100_000;
               timer.arm(deadline);
               sys.recv(timer.bit(), false);
               if let Some((count, _)) = handles.count_reader.read() {
                   sys.log("count", i64::try_from(count).unwrap_or(i64::MAX));
               }
           }
       }
   }
   ```

## Write the host executable

The host executable includes the host start code that the build tool generates, and runs the
system on the host port.

1. Write `app/Cargo.toml`:

   ```toml
   [package]
   name = "my-system"
   version.workspace = true
   edition.workspace = true
   publish.workspace = true

   [dependencies]
   my-system-tasks = { path = "../tasks" }
   hs-sophron-cell.workspace = true
   hs-sophron-host.workspace = true
   hs-sophron-task.workspace = true

   [build-dependencies]
   hs-sophron-build.workspace = true
   ```

   The start code names `hs_sophron_cell` and `hs_sophron_task`, so the package depends on them.

2. Write `app/build.rs`:

   ```rust
   //! Writes the host start code of the manifest into `OUT_DIR`.
   #![allow(
       clippy::expect_used,
       clippy::panic,
       reason = "a build script stops the build with its message"
   )]

   use std::path::{Path, PathBuf};

   fn main() {
       println!("cargo::rerun-if-changed=../manifest.toml");
       println!("cargo::rerun-if-changed=../boards");
       let manifest = hs_sophron_build::Manifest::load(Path::new("../manifest.toml"))
           .unwrap_or_else(|errors| panic!("manifest.toml: {errors:?}"))
           .for_cargo_profile();
       let outputs = hs_sophron_build::generate(&manifest)
           .unwrap_or_else(|errors| panic!("manifest.toml: region plan: {errors:?}"));
       let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set"));
       std::fs::write(out_dir.join("host_start.rs"), outputs.host_start).expect("write start code");
   }
   ```

3. Write `app/src/main.rs`:

   ```rust
   //! Runs the host system for two seconds and prints the diagnostic log.

   /// The host start code that the build tool generates from the manifest.
   #[allow(dead_code, reason = "generated start code for the whole manifest")]
   mod generated {
       use my_system_tasks::declarations::*;
       use my_system_tasks::tasks;
       include!(concat!(env!("OUT_DIR"), "/host_start.rs"));
   }

   use hs_sophron_host::{RunEnd, System};
   use std::process::ExitCode;
   use std::time::Duration;

   fn main() -> ExitCode {
       let system = System::new(&generated::SOPHRON_TABLE, generated::host_entries())
           .on_safe_state(|reason| eprintln!("SAFE STATE commanded: {reason:?}"));
       let report = system.run_for(Duration::from_secs(2));
       println!("run ended: {:?}", report.end);
       for record in &report.logs {
           println!("{} = {}", record.label, record.value);
       }
       if let RunEnd::SafeState(_) = report.end {
           return ExitCode::from(3);
       }
       ExitCode::SUCCESS
   }
   ```

   The start code names the handle types without a path, and each entry type by the path of the
   manifest. The module `generated` imports both.

## Build and run the host system

1. Fetch the dependencies:

   ```sh
   cargo fetch
   ```

   The command adds your packages and the Sophron crates to `Cargo.lock`. It removes the entries
   that your workspace does not use, and keeps the version of each other crate.

2. Build and run the system:

   ```sh
   cargo run --locked -p my-system
   ```

The program runs the system for 2 seconds, and prints the log of `reader`. Your last count may be
different:

```text
run ended: TimeLimit
count = 1
count = 2
count = 3
...
count = 19
```

Cargo also prints this warning until a package of the workspace uses `hs-sophron-register`. The
crates of a target use it. The warning has no effect on the build.

```text
warning: profile package spec `hs-sophron-register` in profile `dev` did not match any packages
```

Commit `Cargo.lock` with your source files.

## Use the lints of Sophron

Do this step only if you want to hold your code to the lints of Sophron. The lints of the Sophron
workspace apply to the code in that workspace. Your workspace does not inherit them. Cargo also
caps the lints of each git dependency, so the lints of the Sophron crates do not show in your
build.

1. Copy the tables `[workspace.lints.rust]` and `[workspace.lints.clippy]` of
   `../sophron-2026.4.0/Cargo.toml` into your `Cargo.toml`.
2. Copy the clippy configuration:

   ```sh
   cp ../sophron-2026.4.0/clippy.toml .
   ```

3. Add these lines to the `Cargo.toml` of each package:

   ```toml
   [lints]
   workspace = true
   ```

4. Run clippy:

   ```sh
   cargo clippy --locked --all-targets -- -D warnings
   ```

The code of this guide obeys the lints. The build scripts permit `clippy::expect_used` and
`clippy::panic`, because a build script stops the build with its message.

## Set the task capacity

Do this step only if the system needs more than 32 tasks. Set the capacity in `.cargo/config.toml`
of your repository:

```toml
[env]
SOPHRON_MAX_TASKS = "64"
```

Cargo gives the variable to the Sophron crates of the git dependencies too. [Set the task
capacity](set-the-task-capacity.md) gives the permitted values, their cost and the interrupt
capacity.

## Run a system on the QEMU MPS2 AN386

The host port runs each task as a thread of one process. A target runs a kernel executable and one
executable for each task, each in its own memory regions. This part adds a second system, in the
directory `qemu/`. The system runs on the QEMU machine `mps2-an386`, the board `qemu-an386` of the
family `mps-cmsdk`. It has these tasks:

- `supervisor` applies the restart policy.
- `console` owns UART0, and writes the bytes that the other tasks send to it.
- `hello` writes text through `console`, and ends.

### Add the package to the workspace

Copy the declarations of the family:

```sh
cp -R ../sophron-2026.4.0/boards/mps-cmsdk boards/
```

In `Cargo.toml`, add the package to the members:

```toml
members = ["app", "qemu", "tasks"]
```

Add these lines to `[workspace.dependencies]`:

```toml
hs-sophron-arch-armv7m = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
hs-sophron-chip-qemu-mps2 = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
hs-sophron-cmsdk-uart = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
hs-sophron-io = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
hs-sophron-shim-core = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
hs-sophron-task-rt = { git = "https://github.com/helsing-ai/sophron-rtos", tag = "2026.4.0" }
```

Write `qemu/Cargo.toml`:

```toml
[package]
name = "my-qemu"
version.workspace = true
edition.workspace = true
publish.workspace = true

[dependencies]
embedded-io = { version = "0.7", default-features = false }
hs-sophron-arch-armv7m.workspace = true
hs-sophron-cell.workspace = true
hs-sophron-chip-qemu-mps2.workspace = true
hs-sophron-cmsdk-uart = { workspace = true, features = ["task"] }
hs-sophron-io.workspace = true
hs-sophron-shim-core.workspace = true
hs-sophron-supervisor.workspace = true
hs-sophron-task.workspace = true
hs-sophron-task-rt.workspace = true

[build-dependencies]
hs-sophron-build.workspace = true

[[bin]]
name = "kernel-qemu-an386"
path = "src/kernel_an386.rs"
test = false
bench = false

[[bin]]
name = "supervisor"
path = "src/supervisor.rs"
test = false
bench = false

[[bin]]
name = "console"
path = "src/console.rs"
test = false
bench = false

[[bin]]
name = "hello"
path = "src/hello.rs"
test = false
bench = false
```

If you use the lints of Sophron, add the `[lints]` section to this file too.

The build tool sets the name of each executable. The kernel executable of a board is
`kernel-<board>`. Each task executable has the name of its task. The build script tells Cargo to
link each binary of these names with its own linker script. When a binary is missing, Cargo stops
the build with a message like this one:

```text
The package my-qemu v0.1.0 (...) does not have a bin target with the name `hello`.
```

### Write the manifest and the build script

1. Write `qemu/manifest.toml`:

   ```toml
   supervisor = "supervisor"
   fault_bit = 31
   family = "mps-cmsdk"
   boards = ["qemu-an386"]

   [[task]]
   name = "supervisor"
   entry = "crate::image::Supervisor"
   band = "safety"
   priority = 0
   budget_us = 50000
   period_us = 200000
   period_budget_us = 200000
   stack_bytes = 8192
   data_bytes = 1024

   [[task]]
   name = "console"
   entry = "crate::image::Console"
   band = "qm"
   priority = 1
   budget_us = 50000
   period_us = 200000
   period_budget_us = 200000
   stack_bytes = 2048
   data_bytes = 1024
   restart_times = 3
   restart_within_s = 10

   [[task]]
   name = "hello"
   entry = "crate::image::Hello"
   band = "qm"
   priority = 2
   budget_us = 50000
   period_us = 200000
   period_budget_us = 200000
   stack_bytes = 2048
   data_bytes = 1024
   restart_times = 2
   restart_within = "forever"
   sends_to = ["console"]

   [[peripheral]]
   name = "uart0"
   owner = "console"
   ```

   Each task executable holds its entry type in the module `image`. `[[peripheral]]` gives UART0
   of the board declaration to `console`. The build tool finds `boards/` in the parent directory
   of `qemu/`.

2. Write `qemu/build.rs`:

   ```rust
   //! Writes the image table, the kernel inputs and the inputs of each task image into `OUT_DIR`.
   #![allow(
       clippy::expect_used,
       clippy::panic,
       reason = "a build script stops the build with its message"
   )]

   use std::path::{Path, PathBuf};

   fn main() {
       println!("cargo::rerun-if-changed=manifest.toml");
       println!("cargo::rerun-if-changed=../boards");
       let manifest = hs_sophron_build::Manifest::load(Path::new("manifest.toml"))
           .unwrap_or_else(|errors| panic!("manifest.toml: {errors:?}"))
           .for_cargo_profile();
       let outputs = hs_sophron_build::generate(&manifest)
           .unwrap_or_else(|errors| panic!("manifest.toml: region plan: {errors:?}"));
       let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set"));
       std::fs::write(out_dir.join("sophron_generated.rs"), &outputs.rust)
           .expect("write start code");
       let target = std::env::var("TARGET").unwrap_or_default();
       if target.starts_with("thumbv") {
           hs_sophron_build::emit_task_images(&outputs, &out_dir).expect("write the image inputs");
       }
   }
   ```

   `sophron_generated.rs` holds the image table and the start code of the kernel. For an Arm
   target, `emit_task_images` writes the start code and the linker script of each executable, and
   gives Cargo the link arguments.

### Copy the kernel start-up code

The kernel executable holds the start-up code of the board: the reset handler, the trap handler,
the halt and the panic handler. Copy the start-up code of the QEMU demonstration system, and its
console task:

```sh
mkdir -p qemu/src
cp ../sophron-2026.4.0/demos/qemu/src/kernel_an386.rs qemu/src/
cp ../sophron-2026.4.0/demos/qemu/src/kernel_common.rs qemu/src/
cp ../sophron-2026.4.0/demos/qemu/src/console.rs qemu/src/
```

- `kernel_an386.rs` names the chip layer of the board, and includes `kernel_common.rs`.
- `kernel_common.rs` holds the start-up code that each board of the family shares.
- `console.rs` holds the console task.

The copied files keep their SPDX headers. They stay under the Apache License 2.0, with the
copyright holder Helsing GmbH. If you change a copied file, state the change in the file, as the
licence requires. The [licensing page](../concepts/licensing.md) gives the licence of Sophron.

### Write the task executables

Each task executable includes the declarations and its own start code, `start_<task>.rs`, from the
build output. Its entry type takes `TaskHandles`, which holds the handles of the cells and of the
peripherals of the task. On the host, the executable is an empty `main`, so that a build of the
whole workspace for the host succeeds.

1. Write `qemu/src/supervisor.rs`:

   ```rust
   //! Task `supervisor`: it applies the restart policy of the manifest.
   #![cfg_attr(target_os = "none", no_std)]
   #![cfg_attr(target_os = "none", no_main)]

   /// The task image. It exists for the target only.
   #[cfg(target_os = "none")]
   mod image {
       #[allow(dead_code, reason = "the declarations of the whole system; each task uses part")]
       mod declarations {
           include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
       }
       use declarations::*;
       include!(concat!(env!("OUT_DIR"), "/start_supervisor.rs"));

       use hs_sophron_supervisor::Policy;
       use hs_sophron_task::{Start, Sys, Task, Timer};

       /// The entry type of the supervisor.
       pub struct Supervisor;

       impl Task for Supervisor {
           type Handles = hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>;

           fn run<S: Sys>(sys: &S, _start: Start, timer: Timer<S>, _handles: Self::Handles) {
               let policy = Policy::from_declarations(
                   ids::FAULT_BITS,
                   ids::TASK_COUNT,
                   &ids::RESTART_TIMES,
                   &ids::RESTART_WINDOWS_S,
               );
               hs_sophron_supervisor::run(sys, timer, &policy);
           }
       }
   }

   /// On the host, the package builds, and the executable does nothing.
   #[cfg(not(target_os = "none"))]
   fn main() {}
   ```

2. Write `qemu/src/hello.rs`:

   ```rust
   //! Task `hello`: it writes two lines through the console task, and ends.
   #![cfg_attr(target_os = "none", no_std)]
   #![cfg_attr(target_os = "none", no_main)]

   /// The task image. It exists for the target only.
   #[cfg(target_os = "none")]
   mod image {
       #[allow(dead_code, reason = "the declarations of the whole system; each task uses part")]
       mod declarations {
           include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
       }
       use declarations::*;
       include!(concat!(env!("OUT_DIR"), "/start_hello.rs"));

       use embedded_io::Write;
       use hs_sophron_io::RemoteWriter;
       use hs_sophron_task::{Start, Sys, Task, Timer};

       /// The entry type of `hello`.
       pub struct Hello;

       impl Task for Hello {
           type Handles = hs_sophron_task_rt::TaskHandles<HelloHandles, HelloPeripherals>;

           fn run<S: Sys>(sys: &S, _start: Start, _timer: Timer<S>, _handles: Self::Handles) {
               let now = sys.now_us();
               let mut console = RemoteWriter::new(sys, ids::CONSOLE);
               let _ = console.write_all(b"hello: unprivileged task, no board address\n");
               if now < 1_000_000 {
                   let _ = console.write_all(b"hello: the time call returned\n");
               }
           }
       }
   }

   /// On the host, the package builds, and the executable does nothing.
   #[cfg(not(target_os = "none"))]
   fn main() {}
   ```

### Build and seal the images

1. Copy the lock file of the release again, and fetch the dependencies:

   ```sh
   cp ../sophron-2026.4.0/Cargo.lock .
   cargo fetch
   ```

   The first fetch removed the entries that the host system does not use. The copy gives the new
   crates the versions of the release.

2. Build the kernel executable and the task executables:

   ```sh
   cargo build --locked --release --target thumbv7em-none-eabihf -p my-qemu
   ```

   If you use the lints of Sophron, also run clippy for the target:

   ```sh
   cargo clippy --locked --release --target thumbv7em-none-eabihf -p my-qemu -- -D warnings
   ```

3. Install the build tool of the release into `tools/`:

   ```sh
   cargo install --git https://github.com/helsing-ai/sophron-rtos --tag 2026.4.0 \
     hs-sophron-build --locked --root tools
   ```

   `--locked` builds the tool with the lock file of the release. `cargo install` does not read the
   `.cargo/config.toml` of your repository. If you set a capacity there, give it on the command
   line too, for example `SOPHRON_MAX_TASKS=64 cargo install ...`. A build tool with another
   capacity refuses to seal the images. Its message holds
   `cannot seal the images: Some(Table(Parse(TooLong)))`.

4. Seal the images:

   ```sh
   images=target/thumbv7em-none-eabihf/release
   tools/bin/sophron-build seal $images/kernel-qemu-an386 \
     $images/supervisor $images/console $images/hello
   ```

The seal step writes the CRC of each image into the image table of the kernel executable. The
kernel checks the CRCs at boot. When the images are not sealed, the kernel enters the safe state at
boot. Seal the images again after each build. [The image check and the boot
path](../kernel/image-check.md) explains the check.

### Run the images

In the same shell, run the images on the emulator for 5 seconds:

```sh
timeout 5 qemu-system-arm -M mps2-an386 -nographic -monitor none \
  -icount shift=5,sleep=off -semihosting-config enable=on,target=native \
  -serial stdio -kernel $images/kernel-qemu-an386 \
  -device loader,file=$images/supervisor -device loader,file=$images/console \
  -device loader,file=$images/hello
```

The output holds these lines:

```text
sophron: kernel image
hello: unprivileged task, no board address
hello: the time call returned
hello: unprivileged task, no board address
hello: the time call returned
hello: unprivileged task, no board address
hello: the time call returned
qemu-system-arm: terminating on signal 15
```

- `-kernel` loads the kernel executable. Each `-device loader` loads one task executable.
- The kernel writes its line through semihosting. `-serial stdio` sends the output of UART0 to the
  terminal.
- With `-icount shift=5,sleep=off`, the emulator clock counts the executed instructions. The load
  of your computer then does not change the run.
- `hello` ends after its lines. The supervisor restarts it 2 times, as `restart_times` permits.
  Then the system idles, and `timeout` stops the emulator.

## Move to a new release

1. Clone the new release next to your repository.
2. In `[workspace.dependencies]`, change the tag of each Sophron crate to the new tag.
3. Copy `rust-toolchain.toml` and `Cargo.lock` of the new release again.
4. Run `rustup toolchain install`, then `cargo fetch`.
5. Copy each `boards/<family>/` directory that your systems use again.
6. Compare the `[profile.*]` sections of the new release with your sections, and copy each change.
   Do the same for the lint tables and `clippy.toml`, if you use them.
7. Compare the copied kernel start-up code and the console task with the files of the new release,
   for example with `diff`. Copy each change. If you changed a copied file, apply the change of the
   release to your file.
8. Install the build tool with the new tag, and seal the images again.

Read the [release notes](../releases/release-notes.md) of the new release for the changes to the
task interface, the manifest and the board declarations.
