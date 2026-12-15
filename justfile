# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Sophron command surface. CI runs the same recipes.

likec4_version := "1.59.2"
strictdoc_version := "0.30.3"
reuse_version := "6.2.0"
# strictdoc leaves tree-sitter unpinned. A newer ABI segfaults the Rust source parser.
tree_sitter_version := "0.25.2"
# rustc removed -Z coverage-options=mcdc after nightly-2025-08-08 (rust-lang/rust#144999). This pin
# is the last nightly that accepts it; do not move it later. Re-run `just mcdc` before a change of
# the pin.
mcdc_nightly := "nightly-2025-08-08"
# cargo-fuzz needs a nightly for the sanitizer flags. It uses the MC/DC pin, so that the
# repository needs one nightly only.
fuzz_nightly := mcdc_nightly
fuzz_targets := "kernel_steps kernel_table_bytes table_parse nats_receive supervisor_decide exfat_volume ota_receive device_frames usb_msc_commands usb_control"
# The crate lists come from [package.metadata.helsing] of each Cargo.toml (scripts/crate-tables.sh):
# the profile, and the flags `kani`, `mcdc` and `metrics`. A new crate states them there, and no list
# here changes.
# The hax revision that extracts the Rust code to F*, and the F* proof libraries of the same
# revision. Bump the extraction and the libraries together.
hax_rev := "57d450e1b5d33fb472ce54aacf4e04228a27e3a4"

# The support level of each crate comes from its metadata (scripts/check_support.py, SPH-PROC-042).
# A workspace cargo run excludes each crate of level 0 and 1. The recipe `level1` checks each crate
# of level 1 on its own, and names the crate that fails. No recipe builds a crate of level 0; it stays a workspace member, so that the layer check and the lock file keep it.
below_level2 := `python3 scripts/check_support.py --exclude`
level1_crates := `python3 scripts/check_support.py --names 1`
below_level2_paths := `python3 scripts/check_support.py --paths 0,1`
safety_crates := `./scripts/crate-tables.sh --list safety`
tool_crates := `./scripts/crate-tables.sh --list tool`
measured_crates := `./scripts/crate-tables.sh --list metrics`
coverage_packages := `./scripts/crate-tables.sh --packages mcdc | sed -E 's/([^ ]+)/-p \1/g'`

default:
    @just --list

# The recipes of the internal material, when it exists. Their paths are relative to this directory.
import? 'internal/justfile'

# Compare the compiler that runs with the compiler in the tool register (HA-TOOLCHAIN).
[group('build')]
toolchain:
    python3 scripts/test_record.py --python scripts scripts/tests
    python3 scripts/check_toolchain.py

# The recipe `lint-target` runs clippy on the code of each target (SPH-PROC-006).
# Format check, clippy with warnings denied, and rustdoc with warnings denied (HA-WARNINGS-STOP).
[group('build')]
lint: && lint-target
    cargo fmt --check
    cargo clippy --locked --workspace {{below_level2}} --all-targets -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace {{below_level2}}

# The host run of `lint` does not compile the code of a target. The script names each crate, triple,
# profile and feature variant.
# Clippy with warnings denied on each demonstration and system crate for its target (SPH-PROC-006).
[group('build')]
lint-target:
    ./scripts/lint-target.sh

# Run every test, and write the result of each test as JUnit XML into build/test-results. cargo-nextest
# runs the tests, and scripts/test_record.py adds the documentation tests.
[group('build')]
test:
    python3 scripts/test_record.py workspace --workspace {{below_level2}} --exclude hs-sophron-demo-s32k3
    # The S32K3 and NUCLEO-H753ZI demonstrations give their task binaries the same names. One cargo
    # run that builds both writes each such file twice, so the S32K3 demonstration runs alone.
    python3 scripts/test_record.py demo-s32k3 -p hs-sophron-demo-s32k3 --tests
    # Each module of the driver crate is behind a feature (SPH-LIB-DEV-002); the tests run with all.
    python3 scripts/test_record.py device-cores -p hs-sophron-device-cores --features all
    python3 scripts/test_record.py ota-format -p hs-sophron-ota-format --features sign
    # The system monitor of a debug build is behind a feature of the shim core (SPH-DBG-060).
    python3 scripts/test_record.py shim-core-monitor -p hs-sophron-shim-core --features monitor

# Run clippy, every test and the cross build of the kernel crates at each task capacity and interrupt
# capacity above the default (SPH-KRN-087, SPH-PROC-058). `lint`, `test` and `cross` cover the
# default capacity. Each capacity has its own target directory, so that the builds of the default do
# not rebuild.
[group('build')]
capacities:
    #!/usr/bin/env bash
    set -euo pipefail
    for capacity in 64 128; do
      export SOPHRON_MAX_TASKS=$capacity SOPHRON_MAX_INTERRUPTS=$capacity
      export CARGO_TARGET_DIR="target/capacity-$capacity"
      cargo clippy --locked -q --workspace {{below_level2}} --exclude hs-sophron-demo-s32k3 --all-targets -- -D warnings
      python3 scripts/test_record.py "capacity-$capacity" --workspace {{below_level2}} --exclude hs-sophron-demo-s32k3
      cargo build --locked -q --target thumbv7em-none-eabihf -p hs-sophron-kernel -p hs-sophron-shim-core -p hs-sophron-arch-armv7m -p hs-sophron-chip-stm32h7x3 -p hs-sophron-chip-s32k3 -p hs-sophron-supervisor -p hs-sophron-watchdog -p hs-sophron-health
      cargo build --locked -q --target thumbv8m.main-none-eabi -p hs-sophron-kernel -p hs-sophron-shim-core -p hs-sophron-arch-armv8m -p hs-sophron-chip-qemu-an524
      cargo build --locked -q --target thumbv8m.main-none-eabihf -p hs-sophron-kernel -p hs-sophron-shim-core -p hs-sophron-arch-armv8m -p hs-sophron-chip-stm32u5
    done

# Run the coding-standard checker on each Safety and Tool crate, with the allowances listed.
# The build scripts run the same check; this recipe prints the report (SPH-PROC-002).
[group('build')]
ha-lint:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --locked -q -p hs-ha-lint
    # A crate below level 2 is not in the report. The build script of a level 1 crate runs the same
    # check when the recipe `level1` builds it.
    crates=()
    for crate in {{safety_crates}} {{tool_crates}}; do
      [[ " {{below_level2_paths}} " == *" $crate "* ]] || crates+=("$crate")
    done
    ./target/debug/ha-lint check "${crates[@]}"

# Refuse a public file with no licence or no copyright holder, and a source file with no SPDX
# header (SPH-PROC-056). reuse reads the files outside internal/.
[group('build')]
licences:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 scripts/apply_spdx.py --check
    tree=$(mktemp -d)
    trap 'rm -rf "$tree"' EXIT
    git ls-files | grep -v '^internal/' | rsync -a --files-from=- . "$tree"
    (cd "$tree" && git init -q && git add -A && uvx --from "reuse[charset-normalizer]=={{reuse_version}}" reuse lint)

# Screen the dependencies for advisories, licences, bans and sources (HA-SCREEN-DEPS).
[group('build')]
supply-chain:
    cargo deny check advisories licenses bans sources

# Build the cross targets to show that the Safety crates and the QM crates of the targets are no_std and
# build for the MCU, for ARMv7-M and for ARMv8-M.
[group('build')]
cross:
    cargo build --locked --target thumbv8m.main-none-eabi -p hs-sophron-port -p hs-sophron-task -p hs-sophron-table -p hs-sophron-cell -p hs-sophron-kernel -p hs-sophron-supervisor -p hs-sophron-shim-core -p hs-sophron-task-rt -p hs-sophron-arch-armv8m -p hs-sophron-chip-qemu-an524 -p hs-sophron-io -p hs-sophron-demo-tasks
    cargo build --locked --target thumbv7em-none-eabihf -p hs-sophron-chip-s32k3 -p hs-sophron-rtt
    cargo build --locked --target thumbv8m.main-none-eabihf -p hs-sophron-arch-armv8m -p hs-sophron-chip-stm32u5
    cargo build --locked --target thumbv7em-none-eabihf -p hs-sophron-port -p hs-sophron-task -p hs-sophron-table -p hs-sophron-cell -p hs-sophron-kernel -p hs-sophron-supervisor -p hs-sophron-shim-core -p hs-sophron-task-rt -p hs-sophron-arch-armv7m -p hs-sophron-chip-qemu-mps2 -p hs-sophron-chip-stm32h7x3 -p hs-sophron-stm32h7-spi -p hs-sophron-stm32-i2c -p hs-sophron-stm32h7-dma -p hs-sophron-sd -p hs-sophron-stm32h7-sdmmc -p hs-sophron-usbd-msc -p hs-sophron-stm32h7-iwdg -p hs-sophron-stm32h7-gpio -p hs-sophron-watchdog -p hs-sophron-health -p hs-sophron-nats -p hs-sophron-demo-tasks -p hs-sophron-demo-recorder-tasks

# Check each crate of support level 1: clippy, the tests, and the cross build of the LPUART driver. A
# failure names the crate and fails the check (SPH-PROC-042).
[group('build')]
level1:
    #!/usr/bin/env bash
    set -euo pipefail
    for crate in {{level1_crates}}; do
      ./scripts/run-level1.sh "$crate" cargo clippy --locked -q -p "$crate" --all-targets -- -D warnings
      ./scripts/run-level1.sh "$crate" cargo test --locked -q -p "$crate"
    done
    ./scripts/run-level1.sh hs-sophron-lpuart cargo build --locked -q --target thumbv7em-none-eabihf -p hs-sophron-lpuart --features task

# Show that each architecture layer refuses a target of the floating-point ABI that it does not
# hold, so that no kernel links a layer with the wrong context layout (SPH-ARCH-ARM-001).
[group('build')]
layer-abi:
    ./scripts/check-layer-abi.sh

# Show that the register crate refuses a build with debug assertions, which add a pointer check that
# can call the panic handler to each register access (SPH-PORT-097).
[group('build')]
register-guard:
    ./scripts/check-register-guard.sh

# Show that the storage crates do not allocate and contain no panic site (SPH-LIB-EXFAT-002). A card is
# untrusted input, and a Sophron system has no heap. The grep covers assertions and unwraps too: an
# assertion on a value read off a card stops the task as a panic does. It scans the implementation
# files only; the tests (`tests.rs`, `tests/`) and the proofs (`proofs.rs`) may assert.
[group('build')]
storage-guard:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --locked -q --release --target thumbv7em-none-eabihf -p hs-sophron-exfat -p hs-sophron-storage -p hs-sophron-mcap -p hs-sophron-recorder -p hs-sophron-usbd-msc
    for crate in hs_sophron_exfat hs_sophron_storage hs_sophron_mcap hs_sophron_recorder hs_sophron_usbd_msc; do
      rlib=$(ls -t target/thumbv7em-none-eabihf/release/deps/lib${crate}-*.rlib | head -1)
      n=$(rust-nm --undefined-only "$rlib" | grep -cE '__rust_(alloc|dealloc|realloc)' || true)
      if [ "$n" != "0" ]; then echo "ERROR: $crate references the allocator ($n symbols)"; exit 1; fi
      echo "$crate references no allocator"
    done
    implementation=$(find crates/lib/exfat/src crates/lib/storage/src crates/lib/mcap/src demos/recorder-parts/src crates/lib/usbd-msc/src -name '*.rs' -not -name tests.rs -not -name proofs.rs -not -path '*/tests/*')
    # A comment holds no code, and a documentation example is a test.
    if grep -n 'todo!\|unimplemented!\|panic!(\|unreachable!\|assert!\|assert_eq!\|assert_ne!\|\.unwrap()\|\.expect(' $implementation | grep -v '^[^:]*:[0-9]*:[[:space:]]*//'; then
      echo "ERROR: a panic site is in the storage crates"; exit 1
    fi
    echo "the storage crates hold no panic site"

# Build the device-cores crate with no feature, and with each feature on its own, for the target
# (SPH-LIB-DEV-002). A module that needs another module without a feature for it fails here.
[group('build')]
driver-features:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo clippy --locked -q -p hs-sophron-device-cores --target thumbv7em-none-eabihf -- -D warnings
    for feature in clocksync crsf dronecan dronecan_node fde synth health sensor icm45686 bmm150 bmm350 icp201xx phy icm42688p icm42670p icp10125 dps310 bmp388 ilps22qs ak09918c mmc5616wa hmc5883l qmc5883l rm3100 ms4525do auav sdm15 ina2xx adxl345 mcp2518fd; do
      cargo clippy --locked -q -p hs-sophron-device-cores --target thumbv7em-none-eabihf --no-default-features --features "$feature" -- -D warnings
      echo "device-cores builds with only $feature"
    done
    test -z "$(cargo tree --locked -p hs-sophron-device-cores -e normal --prefix none | tail -n +2)"
    echo "device-cores has no dependency in its default build"

# Run the build tool two times on each manifest and compare the outputs (SPH-PROC-022).
[group('build')]
reproducible:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --locked -q -p hs-sophron-build
    for manifest in demos/basic/manifest.toml target-image/manifest.toml crates/tools/build/tests/manifests/valid.toml; do
      first="$(mktemp -d)"; second="$(mktemp -d)"
      ./target/debug/sophron-build "$manifest" "$first"
      ./target/debug/sophron-build "$manifest" "$second"
      diff -r "$first" "$second"
      echo "reproducible: $manifest"
    done

# Run every check that does not need a nightly toolchain.
[group('build')]
check: check-code check-arch

# Each check of `check` except the architecture model. It runs in three parts, and CI runs each part
# in a job of its own, at the same time.
[group('build')]
check-code: check-build check-systems check-docs

# The part of `check-code` that lints, tests and builds the crates, at each capacity. Its last step
# writes build/test-results/checks-check-build.xml, which names each check; just stops at a failed
# check, so the file exists only when each check passed. The other parts write their file in the same
# way.
[group('build')]
check-build: check-quick-build capacities
    python3 scripts/test_record.py --checks check-build

# The part of `check-code` that builds, checks and runs each demonstration system, on the host, in
# QEMU and for each board, and the internal material.
[group('build')]
check-systems: demos-quick demos internal-check internal-systems-check
    python3 scripts/test_record.py --checks check-systems

# The part of `check-code` that builds the book and exports the requirements.
[group('build')]
check-docs: book docs
    python3 scripts/test_record.py --checks check-docs

# The checks of `check-code` that need no emulator, no build at another capacity and no export of the
# documentation: the check of the inner loop, after each change (SPH-PROC-064). CI runs the full
# check on each change; this recipe does not replace it.
[group('build')]
check-quick: check-quick-build demos-quick internal-check book

# The checks of `check-quick` that lint, test and build the crates at the default capacity.
[group('build')]
check-quick-build: toolchain crate-tables-check fstar-trust layers support-levels licences support-matrix-check verification-scope-check sbom fuzz-build lint test level1 ha-lint supply-chain cross layer-abi register-guard storage-guard driver-features reproducible debug-images

# Validate the architecture model, and build its site with a check of each view. CI runs the script
# in the architecture job, because LikeC4 needs Node and no tool of the other checks.
[group('docs')]
check-arch base="/":
    ./scripts/check-arch.sh "{{base}}"

# Run the checks of the internal material when internal/ exists.
[group('build')]
internal-check:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -f internal/justfile ]; then just internal-checks; fi

# Run the emulator checks of the internal material when internal/ exists.
[group('build')]
internal-systems-check:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -f internal/justfile ]; then just perf-qemu-check; fi

# Run every demonstration.
[group('demo')]
demos: demos-quick demo-qemu demo-model-task gdb-proxy

# Run each demonstration that needs no emulator: the host systems, and the images of each board
# (SPH-PROC-064).
[group('demo')]
demos-quick: demo-basic demo-safety-fault demo-recorder demo-nucleo-h753zi demo-b-u585i-iot02a demo-b-u585i-iot02a-i2c demo-s32k3 demos-level1

# Build and check each demonstration system of support level 1. A failure names the system and fails
# the check (SPH-PROC-042).
[group('demo')]
demos-level1:
    ./scripts/run-level1.sh demo-rp2350 ./scripts/check-rp2350-images.sh
    ./scripts/run-level1.sh demo-rp2350-compound ./scripts/check-rp2350-compound-images.sh
    ./scripts/run-level1.sh demo-nucleo-h753zi-can ./scripts/check-nucleo-h753zi-can-images.sh
    ./scripts/run-level1.sh demo-nucleo-l433rc-p ./scripts/check-nucleo-l433rc-p-images.sh

# Build the demonstration system of the FRDM-A-S32K358, and run the internal hook on its images
# (DEMO-S32K3-001). The check recipe has no board, so it does not run it.
[group('demo')]
demo-s32k3:
    ./scripts/check-s32k3-images.sh

# Build the QEMU demonstration system once for each family, then run the same task images on each
# machine of the family with its own kernel image (DEMO-QEMU-001, DEMO-QEMU-002, SPH-PORT-024). Each run
# checks the task faults of the faults task, and a second build checks the safe state after a fault
# of a safety task. Each run has a time limit and writes its output to target/qemu.
[group('demo')]
demo-qemu seconds="8":
    cargo build --locked -q --release --target thumbv7em-none-eabihf -p hs-sophron-demo-qemu
    cargo build --locked -q --release --target thumbv8m.main-none-eabi -p hs-sophron-demo-qemu-v8
    # The debug kernel of ARMv8-M, so that the register access check sees the debug profile of each
    # Arm architecture (SPH-PORT-097).
    cargo build --locked -q --profile target-debug --target thumbv8m.main-none-eabi -p hs-sophron-demo-qemu-v8 --bin kernel-qemu-an524
    just seal-qemu target/thumbv7em-none-eabihf/release target/thumbv8m.main-none-eabi/release
    ./scripts/check-qemu-images.sh
    ./scripts/run-qemu.sh mps2-an386 {{seconds}}
    ./scripts/run-qemu.sh mps2-an500 {{seconds}}
    ./scripts/run-qemu.sh mps3-an524 {{seconds}}
    # A pattern in the tested RAM before the reset, as an earlier run leaves it: no word keeps it
    # (SPH-PORT-086).
    python3 scripts/check_qemu_ram_clear.py mps2-an386 target/thumbv7em-none-eabihf/release
    python3 scripts/check_qemu_ram_clear.py mps2-an500 target/thumbv7em-none-eabihf/release
    python3 scripts/check_qemu_ram_clear.py mps3-an524 target/thumbv8m.main-none-eabi/release
    # A kernel image on a machine that its chip layer does not serve stops in the safe state
    # (SPH-PORT-099). mps2-an385 has a Cortex-M3, so the script runs a build of the same kernel for
    # the Cortex-M3 there; it has its own target directory.
    cargo build --locked -q --release --target thumbv7em-none-eabihf -p hs-sophron-demo-qemu --bin kernel-qemu-an386 --target-dir target/identity-m3 --config 'target.thumbv7em-none-eabihf.rustflags=["-C", "target-cpu=cortex-m3"]'
    ./scripts/check-qemu-identity.sh target/identity-m3/thumbv7em-none-eabihf/release
    # The same system with a supervisor that faults: the safe state of each board. The build has
    # its own target directory, so that the images of the checks above stay as they are.
    cargo build --locked -q --release --target thumbv7em-none-eabihf -p hs-sophron-demo-qemu --features safety-fault --target-dir target/safety
    cargo build --locked -q --release --target thumbv8m.main-none-eabi -p hs-sophron-demo-qemu-v8 --features safety-fault --target-dir target/safety
    just seal-qemu target/safety/thumbv7em-none-eabihf/release target/safety/thumbv8m.main-none-eabi/release
    ./scripts/run-qemu-safety.sh mps2-an386 {{seconds}} target/safety/thumbv7em-none-eabihf/release
    ./scripts/run-qemu-safety.sh mps2-an500 {{seconds}} target/safety/thumbv7em-none-eabihf/release
    ./scripts/run-qemu-safety.sh mps3-an524 {{seconds}} target/safety/thumbv8m.main-none-eabi/release

# Write the image CRCs into the kernel of each QEMU machine of the demonstration system (SPH-BLD-049):
# `v7` and `v8` are the directories of the ARMv7-M and the ARMv8-M images.
[group('demo')]
seal-qemu v7 v8:
    ./scripts/seal-images.sh {{v7}} kernel-qemu-an386 supervisor console hello faults disk writer reader record
    ./scripts/seal-images.sh {{v7}} kernel-qemu-an500 supervisor console hello faults disk writer reader record
    ./scripts/seal-images.sh {{v8}} kernel-qemu-an524 supervisor console hello faults disk writer reader record

# Run the scenario system of DEMO-QEMU-006 two times on each QEMU machine, and write the instruction
# count of each kernel path, the stack use and the section sizes into build/perf-qemu/report.md
# (SPH-PERF-001 to SPH-PERF-011). Each count is a number of instructions on the named machine, not a
# time.
[group('verification')]
perf-qemu:
    python3 scripts/perf_qemu.py
# Build the system in which a task runs a C++ model behind a C interface, run the internal hook on
# its images, and run it on QEMU mps2-an386. The run shows the closed loop, and that the kernel
# contains a wild write and an endless loop in the C++ code (DEMO-QEMU-003). It needs clang++ with
# the Arm back end; `CXX` selects another compiler.
[group('demo')]
demo-model-task:
    ./scripts/run-qemu-model.sh

# Build the demonstration system of the RP2350-PiZero, run the internal hook on the images of each
# core, and show that the boot block is in the boot area (DEMO-RP2350-001, DEMO-RP2350-007). The
# check recipe has no board, so it does not run it.
[group('demo')]
demo-rp2350:
    ./scripts/check-rp2350-images.sh

# Build the compound USB demonstration of the RP2350-PiZero, and run the internal hook on the
# images of each core (DEMO-RP2350-008). The check recipe has no board, so it does not run it.
[group('demo')]
demo-rp2350-compound:
    ./scripts/check-rp2350-compound-images.sh

# Build the compound USB demonstration with core 1 on RISC-V, run the internal hook on the images
# of each core, and check the RV32 images of core 1 (DEMO-RP2350-009, SPH-ARCH-RV32-001,
# SPH-ARCH-RV32-011, SPH-ARCH-RV32-012). The system is at support level 0, so the check recipe does
# not run it.
[group('demo')]
demo-rp2350-hybrid:
    ./scripts/check-rp2350-hybrid-images.sh

# Flash the compound USB demonstration through a J-Link, read a file from the drive while a serial
# session runs, and check the answers of both cores (DEMO-RP2350-008). `variant=shell-fault` flashes
# the build whose shell faults at each tenth line. `variant=hybrid` and `variant=hybrid-shell-fault`
# run core 1 on RISC-V (DEMO-RP2350-009). It needs macOS, uv, the USB connector J2, and an unlocked
# screen: macOS ejects a new drive while the screen is locked.
[group('demo')]
bench-rp2350-compound variant="":
    ./scripts/bench-rp2350-compound.sh {{variant}}

# Flash the demonstration system of the RP2350-PiZero through a J-Link, run it, and read the console, the
# memory protection unit, the fault status, the safe-state word, each controlled pin and the state of
# core 1 (DEMO-RP2350-002, DEMO-RP2350-003, DEMO-RP2350-007). `variant=safety-fault` flashes the build
# whose supervisor faults; `variant=core1-write` flashes the build whose kernel of core 1 writes the
# memory of core 0. `variant=hybrid-core1-write` is that build with core 1 on RISC-V (DEMO-RP2350-009).
[group('demo')]
bench-rp2350 seconds="5" variant="":
    ./scripts/bench-rp2350.sh {{seconds}} {{variant}}

# Flash the demonstration system of the RP2350-PiZero, write a file to the TF card through its USB
# drive, mount the drive again and compare the file (DEMO-RP2350-006). It needs macOS, a J-Link on the
# SWD pads and the USB connector J2 on the host.
[group('demo')]
bench-rp2350-usb megabytes="4":
    ./scripts/bench-rp2350-usb.sh {{megabytes}}

# Build the demonstration system of the NUCLEO-H753ZI in the release and the debug profile, and with
# the supervisor that faults, run the internal hook on each build, and write each set of images as
# one HEX file into target/nucleo-h753zi (DEMO-NUCLEO-H7-001). The check recipe has no board, so it
# does not run the images.
[group('demo')]
demo-nucleo-h753zi:
    ./scripts/check-nucleo-h753zi-images.sh

# Flash the demonstration system of the NUCLEO-H753ZI through its on-board ST-LINK with probe-rs, read
# the console on the virtual COM port, the controlled pin PE1 and the clock before the first task,
# the rate of TIM2, and PE1 in the safe state (DEMO-NUCLEO-H7-002 to DEMO-NUCLEO-H7-004). `serial` is
# the serial number of the ST-LINK, which selects the probe and the serial port. It needs probe-rs,
# arm-none-eabi-gdb and uv.
[group('demo')]
bench-nucleo-h753zi serial seconds="8":
    ./scripts/bench-nucleo-h753zi.sh {{serial}} {{seconds}}

# Build the demonstration system of the NUCLEO-L433RC-P in the release and the debug profile, and
# with the supervisor that faults, run the internal hook on each build, and write each set of images
# as one HEX file into target/nucleo-l433rc-p (DEMO-NUCLEO-L4-001). The check recipe has no board,
# so it does not run the images.
[group('demo')]
demo-nucleo-l433rc-p:
    ./scripts/check-nucleo-l433rc-p-images.sh

# Flash the demonstration system of the NUCLEO-L433RC-P through its on-board ST-LINK/V2-1, and read
# the console on the virtual COM port, the controlled pin PB13 before the first task and in the safe
# state, the clocks, the rate of TIM2, and the console after the sleep-mode clock enables were cleared
# (DEMO-NUCLEO-L4-002 to DEMO-NUCLEO-L4-005). `serial` is the serial number of the ST-LINK, which
# selects the probe and the serial port. `host` names the machine, reached by SSH, that holds the
# probe; with no host, the probe is on this machine. The machine of the probe needs probe-rs, python3
# and uv.
[group('demo')]
bench-nucleo-l433rc-p serial seconds="8" host="":
    ./scripts/bench-nucleo-l433rc-p.sh {{serial}} {{seconds}} {{host}}

# Build the CAN self-test system of the NUCLEO-H753ZI, run the internal hook on its images, and
# write them as one HEX file into target/nucleo-h753zi (DEMO-NUCLEO-H7-014). The system has support
# level 1, so `demos-level1` runs it (SPH-PROC-042).
[group('demo')]
demo-nucleo-h753zi-can:
    ./scripts/check-nucleo-h753zi-can-images.sh

# Flash the CAN self-test system of the NUCLEO-H753ZI and check each line of the CAN task on the
# console: the internal loopback of a classic frame and of a CAN FD frame of 64 bytes with bit rate
# switching, a frame that no filter accepts, and the error counters (DEMO-NUCLEO-H7-015). `serial` is
# the serial number of the ST-LINK. It needs probe-rs and uv, and no CAN transceiver.
[group('demo')]
bench-nucleo-h753zi-can serial seconds="6":
    ./scripts/bench-nucleo-h753zi-can.sh {{serial}} {{seconds}}

# Flash the demonstration system of the NUCLEO-H753ZI, read the link line of the network task on the
# console, and send 20 ICMP echo requests and 100 UDP datagrams to port 7 of 192.168.77.2 through
# the host interface `interface`, which has 192.168.77.1/24 (DEMO-NUCLEO-H7-013). `serial` is the
# serial number of the ST-LINK. It needs probe-rs, uv and python3.
[group('demo')]
bench-nucleo-h753zi-eth serial interface:
    ./scripts/bench-nucleo-h753zi-eth.sh {{serial}} {{interface}}

# Build the demonstration system of the B-U585I-IOT02A in the release and the debug profile, and with
# the supervisor that faults, run the internal hook on each build, and write each build as one HEX
# file into target/b-u585i-iot02a (DEMO-U5-IOT-001). The check recipe has no board, so it does not
# run the images.
[group('demo')]
demo-b-u585i-iot02a:
    ./scripts/check-b-u585i-iot02a-images.sh

# Flash the demonstration system of the B-U585I-IOT02A through its on-board STLINK-V3E, and read the
# option bytes, the console on the virtual COM port with the readings of the sensors, the controlled
# pin PH6 before the first task and in the safe state, the clocks, the rate of TIM2 and the Secure
# configuration (DEMO-U5-IOT-002 to DEMO-U5-IOT-006, DEMO-U5-IOT-008). `serial` is the serial number of the STLINK-V3E, which selects the probe and the
# serial port. `host` names the machine, reached by SSH, that holds the probe; with no host, the
# probe is on this machine. The machine of the probe needs probe-rs, python3 and uv.
[group('demo')]
bench-b-u585i-iot02a serial seconds="20" host="":
    ./scripts/bench-b-u585i-iot02a.sh {{serial}} {{seconds}} {{host}}

# Build the I2C bring-up system of the B-U585I-IOT02A, run the internal hook on it, and write it as
# one HEX file into target/b-u585i-iot02a (DEMO-U5-IOT-009).
[group('demo')]
demo-b-u585i-iot02a-i2c:
    ./scripts/check-b-u585i-iot02a-i2c-images.sh

# Flash the I2C bring-up system of the B-U585I-IOT02A, read the scan of I2C2 on the console, and fail
# when a device of the board declaration did not acknowledge (DEMO-U5-IOT-009). The arguments are
# those of bench-b-u585i-iot02a.
[group('demo')]
bench-b-u585i-iot02a-i2c serial seconds="5" host="":
    ./scripts/bench-b-u585i-iot02a-i2c.sh {{serial}} {{seconds}} {{host}}

# Flash the demonstration system of the FRDM-A-S32K358 as one image through its on-board PEmicro
# probe, and read the RTT console of the console task, the memory protection unit, the fault status,
# the controlled pins, the safe-state word and the rate of STM_0, and start the board again after a
# power cycle of the bench hub (DEMO-S32K3-002 to DEMO-S32K3-006, DEMO-S32K3-014, DEMO-S32K3-015).
# `probe` is the serial number of the PEmicro probe. `host` names the machine, reached by SSH, that
# holds the probe; with no host, the probe is on this machine. The machine of the probe needs
# python3, `pegdbserver_console` and `bench-power-cycle`.
[group('demo')]
bench-s32k3 probe seconds="8" host="":
    ./scripts/bench-s32k3.sh {{probe}} {{seconds}} {{host}}

# Flash the demonstration system of the FRDM-A-S32K358 through its on-board PEmicro probe, read the
# start line and the link line of the network task on the RTT console, and send 20 ICMP echo requests
# and 100 UDP datagrams to port 7 of the address of the manifest through the interface `interface`,
# which has 192.168.77.1/24 (DEMO-S32K3-013). The arguments `probe` and `host` are those of
# bench-s32k3; the interface is on the machine of the probe.
[group('demo')]
bench-s32k3-eth probe interface host="":
    ./scripts/bench-s32k3-eth.sh {{probe}} {{interface}} {{host}}

# Build the basic demonstration system and run it on the host port.
[group('demo')]
demo-basic seconds="3":
    cargo build --locked -q -p hs-sophron-demo
    ./target/debug/sophron-demo {{seconds}}

# Write the flashed images of the QEMU system without debug sections, into target/flash, and show
# that each loads the same bytes as its copy with debug information (SPH-DBG-031). A debugger
# loads the copy in target/thumbv7em-none-eabihf/release.
[group('build')]
debug-images:
    cargo build --locked -q --release --target thumbv7em-none-eabihf -p hs-sophron-demo-qemu
    ./scripts/debug-images.sh kernel-qemu-an386 kernel-qemu-an500 supervisor console hello faults

# Run gdb through the debug proxy against the QEMU system, and check that it shows each task as a
# named thread (SPH-DBG-040). It needs arm-none-eabi-gdb.
[group('demo')]
gdb-proxy:
    cargo build --locked -q --release --target thumbv7em-none-eabihf -p hs-sophron-demo-qemu
    cargo build --locked -q -p hs-sophron-gdb
    ./scripts/seal-images.sh target/thumbv7em-none-eabihf/release kernel-qemu-an386 supervisor console hello faults disk writer reader record
    ./scripts/gdb-proxy-qemu.sh

# Run the recorder demonstration: a sensor, a recorder of JSON in MCAP on exFAT, and a block
# driver task over an encrypted file of the host (DEMO-HOST-005). It writes the scheduler trace to
# build/recorder-trace.json; open it in the Perfetto user interface.
[group('demo')]
demo-recorder:
    cargo build --locked -q -p hs-sophron-demo-recorder
    mkdir -p build
    ./target/debug/sophron-recorder --trace build/recorder-trace.json
    @echo "volume: build/recorder-volume.img  trace: build/recorder-trace.json"

# Start the QEMU system on a machine with the debug proxy, and gdb with a breakpoint on each task
# fault (SPH-DBG-040). At each fault gdb prints the task and the kind, selects the thread of the
# faulting task, and shows where it was (scripts/gdb-faults.gdb).
[group('demo')]
gdb-faults machine="mps2-an386":
    #!/usr/bin/env bash
    set -euo pipefail
    target=thumbv7em-none-eabihf
    package=hs-sophron-demo-qemu
    if [ "{{machine}}" = "mps3-an524" ]; then target=thumbv8m.main-none-eabi; package=hs-sophron-demo-qemu-v8; fi
    cargo build --locked -q --release --target "$target" -p "$package"
    cargo build --locked -q -p hs-sophron-gdb
    images="target/$target/release"
    kernel="$images/kernel-qemu-$(echo {{machine}} | cut -d- -f2)"
    ./scripts/seal-images.sh "$images" "$(basename "$kernel")" supervisor console hello faults disk writer reader record
    qemu-system-arm -M {{machine}} -nographic -monitor none \
      -semihosting-config enable=on,target=native -serial file:target/qemu/gdb-faults-uart0.log \
      -kernel "$kernel" \
      -device "loader,file=$images/supervisor" -device "loader,file=$images/console" \
      -device "loader,file=$images/hello" -device "loader,file=$images/faults" \
      -device "loader,file=$images/disk" -device "loader,file=$images/writer" \
      -device "loader,file=$images/reader" -device "loader,file=$images/record" \
      -gdb tcp:127.0.0.1:3340 -S > target/qemu/gdb-faults-console.log 2>&1 &
    qemu=$!
    sleep 1
    ./target/debug/sophron-gdb "$kernel" 127.0.0.1:3340 127.0.0.1:3341 > target/qemu/gdb-faults-proxy.log 2>&1 &
    proxy=$!
    trap 'kill $qemu $proxy 2>/dev/null || true' EXIT
    sleep 1
    fault_task=$(rust-nm "$kernel" | awk '/10fault_task/ {print $1}')
    arm-none-eabi-gdb -q -ex 'set confirm off' -ex "set \$sophron_fault_task = 0x$fault_task" \
      -ex "file $kernel" \
      -ex "add-symbol-file $images/supervisor" -ex "add-symbol-file $images/console" \
      -ex "add-symbol-file $images/hello" -ex "add-symbol-file $images/faults" \
      -ex "target extended-remote 127.0.0.1:3341" \
      -x scripts/gdb-faults.gdb \
      -ex continue

# Run the basic demonstration with a scheduler trace, and write it as a Chrome JSON trace. Open the
# file in the Perfetto user interface (https://ui.perfetto.dev) (SPH-DBG-020).
[group('demo')]
demo-trace seconds="2":
    cargo build --locked -q -p hs-sophron-demo
    mkdir -p build
    ./target/debug/sophron-demo {{seconds}} --trace build/demo-trace.json
    @echo "trace: build/demo-trace.json"

# Run the demonstration with a deliberate safety fault. The run ends in the safe state (exit 3).
[group('demo')]
demo-safety-fault:
    cargo build --locked -q -p hs-sophron-demo
    ./target/debug/sophron-demo 3 --safety-fault || test $? -eq 3

# Measure entry-point, region, branch and MC/DC coverage of the Safety crates (SPH-PROC-011), and
# write the Cobertura report that CI gives to the merge request (SPH-PROC-063). The pinned
# cargo-llvm-cov comes from scripts/install-llvm-cov.sh. The internal hook `coverage` can write the
# reports of more crates as target/coverage-*.json and target/cobertura-*.xml, and the summary reads
# each report.
[group('verification')]
mcdc:
    #!/usr/bin/env bash
    set -euo pipefail
    rustup toolchain install {{mcdc_nightly}} --component llvm-tools-preview
    ./scripts/install-llvm-cov.sh
    export PATH="$PWD/target/tools/bin:$PATH"
    rm -f target/coverage-*.json target/cobertura-*.xml
    cargo +{{mcdc_nightly}} llvm-cov clean --workspace
    cargo +{{mcdc_nightly}} llvm-cov --locked --no-report --mcdc {{coverage_packages}}
    cargo +{{mcdc_nightly}} llvm-cov report --mcdc --json --output-path target/coverage.json {{coverage_packages}}
    cargo +{{mcdc_nightly}} llvm-cov report --mcdc --html --output-dir target/coverage-html {{coverage_packages}}
    cargo +{{mcdc_nightly}} llvm-cov report --cobertura --output-path target/cobertura.xml {{coverage_packages}}
    ./scripts/internal-hook.sh coverage {{mcdc_nightly}}
    shopt -s nullglob
    python3 scripts/coverage_summary.py target/coverage.json target/coverage-*.json

# Run one fuzz target for a number of seconds (nightly, libFuzzer). The fuzz crate is outside the
# workspace. The corpus and the crash artefacts stay under fuzz/, which git ignores. The crates
# under test forbid `unsafe`, so no sanitizer is necessary (`-s none`). The AddressSanitizer
# runtime of this nightly also stops at start-up on macOS 26. The release profile of the fuzz
# crate keeps the overflow checks.
[group('verification')]
fuzz target="kernel_steps" seconds="60":
    rustup toolchain install {{fuzz_nightly}}
    cd fuzz && cargo +{{fuzz_nightly}} --locked fuzz run {{target}} -O -s none -- -max_total_time={{seconds}} -print_final_stats=1

# Run each fuzz target for a number of seconds.
[group('verification')]
fuzz-all seconds="60":
    for target in {{fuzz_targets}}; do just fuzz "$target" {{seconds}}; done

# Build each fuzz target on the stable toolchain, with the lock file of the fuzz crate unchanged, so
# that a change of an interface that a target uses fails the full check (SPH-PROC-037).
[group('verification')]
fuzz-build:
    ./scripts/fuzz-build.sh

# Write volumes that the formatter produced into the corpus of the exfat_volume target, so that the
# fuzzer mutates structures that already parse.
[group('verification')]
fuzz-seed:
    cargo test --locked -q -p hs-sophron-storage seed_the_fuzz_corpus -- --ignored

# The proofs take longer than `just check`, so a release runs them.
# Run each bounded proof and the deductive proof of the restart policy (SPH-PROC-014, SPH-PROC-015).
[group('verification')]
prove: kani fstar

# A release runs the full check, each proof and each fuzz target, and fails on a crash.
# Run each check of a release: the full check, each proof, and each fuzz target for `seconds` (SPH-PROC-036).
[group('verification')]
release seconds="300": check prove
    just fuzz-all {{seconds}}

# A crate states `kani` in its metadata, and the features of its proofs in `[package.metadata.kani]`.
# Prove the Kani harnesses of `crate` (a directory below crates/, or every crate when empty) whose
# name is `harness` (every harness when empty). Each harness runs on its own, with a limit of
# `limit` seconds (SPH-PROC-014, HA-PANIC-EVIDENCE). One CBMC process runs at a time: a parallel
# run needs one CBMC memory peak for each harness at the same time.
[group('verification')]
kani crate="" harness="" limit="600":
    python3 scripts/run_kani.py "{{crate}}" "{{harness}}" --limit {{limit}}

# Prove each Kani harness of the kernel crate, one after the other.
[group('verification')]
kani-kernel: (kani "crates/kernel/kernel")

# Extract the restart policy, the task types and the cell and ring decisions to F* with hax
# (SPH-PROC-015, SPH-PROC-016). scripts/prove-fstar.sh holds the list of the extracted code. The
# model is committed; run this after a change of extracted code, and review the diff.
[group('verification')]
hax-extract:
    ./scripts/prove-fstar.sh extract {{hax_rev}}

# Prove the restart policy and the cell and ring decisions with F* and z3 (SPH-PROC-015,
# SPH-PROC-016). The recipe fails when the committed F* model is not the extraction of the code;
# run hax-extract, review the diff, and commit it.
[group('verification')]
fstar:
    ./scripts/prove-fstar.sh prove {{hax_rev}}
# Report the size and complexity of each crate, with test code excluded (SPH-PROC-012).
[group('verification')]
metrics:
    cargo build --locked -q -p hs-ha-lint
    mkdir -p build
    ./target/debug/ha-lint metrics {{measured_crates}} > build/metrics.tsv
    python3 scripts/metrics_summary.py build/metrics.tsv

# Export the requirements and the source traceability to build/strictdoc.
[group('docs')]
docs:
    rm -rf build/strictdoc
    uvx --with "tree-sitter=={{tree_sitter_version}}" --from "strictdoc=={{strictdoc_version}}" \
        strictdoc export . --config strictdoc_config.py --output-dir build/strictdoc

# Write the crate tables of the book from the metadata of each crate.
[group('docs')]
crate-tables:
    ./scripts/crate-tables.sh

# Write the support matrix of the book, and of the internal pages, from the support level of each
# component (SPH-PROC-047).
[group('docs')]
support-matrix:
    python3 scripts/support_matrix.py

# Write the tables of the verification scope page of the book from the Kani harnesses, the F* proof
# list, the fuzz targets and the crate metadata (SPH-PROC-073).
[group('docs')]
verification-scope:
    python3 scripts/verification_scope.py

# Fail when a committed F* model assumes a fact instead of proving it (SPH-PROC-055).
[group('verification')]
fstar-trust:
    python3 scripts/check_fstar_trust.py

# Fail when a support matrix differs from the support level of each component (SPH-PROC-047).
[group('docs')]
support-matrix-check:
    python3 scripts/support_matrix.py --check

# Fail when a table of the verification scope page differs from the source (SPH-PROC-073).
[group('docs')]
verification-scope-check:
    python3 scripts/verification_scope.py --check

# Fail when a crate table of the book differs from the crate metadata, or a crate lacks a key.
[group('docs')]
crate-tables-check:
    ./scripts/crate-tables.sh --check

# Fail when a crate leaves its layer: no layer, the wrong folder, or a dependency that the layer table
# does not permit (SPH-PROC-033).
[group('build')]
layers:
    python3 scripts/check_layers.py

# Fail when a target component states no support level or a level above a part that it runs on
# (SPH-PROC-040, SPH-PROC-041). The internal workspace runs the same check in `internal-checks`.
[group('build')]
support-levels:
    python3 scripts/check_support.py

# Write the software bill of materials of the target executables to build/sbom.spdx.json, in SPDX
# 3.0.1 (SPH-PROC-034). The time is the time of the last commit, in UTC.
[group('build')]
sbom:
    TZ=UTC python3 scripts/sbom.py build/sbom.spdx.json

# Build the Sophron book with mdBook into build/book. mdBook comes from nixpkgs, so the local build
# and CI use one version; the build fails on a missing page or a broken link of the summary.
[group('docs')]
book:
    nix shell nixpkgs#mdbook -c mdbook build docs/book

# Serve the book on port 4000, and rebuild it on each change.
[group('docs')]
book-serve:
    nix shell nixpkgs#mdbook -c mdbook serve docs/book --port 4000 --open

# Build the API documentation of each crate into target/doc, with warnings denied.
[group('docs')]
api-docs:
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace

# Build the documentation site into public: an index page at the root, the specification under
# spec/, the book under book/, the API documentation under api/ and the architecture under
# architecture/. The base is the URL
# path of the site, so that the links of the architecture site resolve.
[group('docs')]
site base="/":
    rm -rf public
    just site-docs
    just check-arch "{{base}}"

# The index page, the specification, the book and the API documentation of the site, into public.
[group('docs')]
site-docs: docs api-docs
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p public
    cp docs/site/index.html docs/book/src/images/sophron-logo.svg public/
    rm -rf public/spec
    cp -R build/strictdoc/html public/spec
    nix shell nixpkgs#mdbook -c mdbook build docs/book --dest-dir "$PWD/public/book"
    rm -rf public/api
    mv target/doc public/api

# Open the architecture model in the LikeC4 editor.
[group('docs')]
arch:
    npx -y likec4@{{likec4_version}} start architecture
