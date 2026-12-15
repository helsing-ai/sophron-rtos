<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Summary

[Introduction](README.md)
[Support matrix](support-matrix.md)
[Verification scope](verification-scope.md)

# Getting started

- [Quick start](start/quick-start.md)
- [Beginner's guide](start/beginners-guide.md)

# About Sophron

- [What Sophron is](concepts/what-sophron-is.md)
- [Design principles](concepts/design-principles.md)
- [Inspiration and prior art](concepts/prior-art.md)
- [Security](concepts/security.md)
- [Licensing](concepts/licensing.md)

# Kernel features

- [Tasks and the manifest](kernel/tasks.md)
- [Bands, priorities and budgets](kernel/scheduling.md)
- [Notifications](kernel/notifications.md)
- [Requests and replies](kernel/ipc.md)
- [Cells and rings](kernel/cells-and-rings.md)
- [Timers and deadlines](kernel/timers.md)
- [Interrupts](kernel/interrupts.md)
- [Memory protection](kernel/memory-protection.md)
- [Faults, the supervisor and the watchdog](kernel/faults.md)
- [The health task and built-in tests](kernel/health.md)
- [Processor self-tests](kernel/self-test.md)
- [The safe state and controlled pins](kernel/safe-state.md)
- [The image check and the boot path](kernel/image-check.md)
- [The start-up tests](kernel/start-up-tests.md)
- [Low power](kernel/low-power.md)

# Supported targets

- [Targets and board families](targets/targets.md)
- [Porting to a new chip](targets/porting.md)

# Libraries

- [Libraries overview](libraries/overview.md)
- [Block devices and storage](libraries/storage.md)
- [Device protocol cores](libraries/device-cores.md)
- [USB](libraries/usb.md)
- [Messaging](libraries/messaging.md)
- [Update images](libraries/update-images.md)
- [Commands between cores](libraries/commands.md)

# Drivers

- [Peripheral drivers](drivers/overview.md)
- [USB controllers](drivers/usb-controllers.md)
- [The STM32H7 SDMMC driver](drivers/sdmmc.md)
- [The Ethernet MAC driver](drivers/ethernet.md)

# Demonstrations

- [Demonstrations](demos/demos.md)
    - [Recorder](explanation/recorder.md)

# Guides

- [Start a system in its own repository](guides/start-a-system-in-its-own-repository.md)
- [Add a board](guides/add-a-board.md)
- [Declare a plain type](guides/declare-a-plain-type.md)
- [Set the task capacity](guides/set-the-task-capacity.md)
- [Wait for events and deadlines](guides/wait-for-events-and-deadlines.md)
- [Debug tasks with gdb](guides/debug-tasks-with-gdb.md)
- [Connect the NUCLEO-H753ZI to Ethernet](guides/connect-the-nucleo-h753zi-to-ethernet.md)
- [Connect the FRDM-A-S32K358 to Ethernet](guides/connect-the-frdm-a-s32k358-to-ethernet.md)
- [Trace a run](guides/trace-a-run.md)
- [Measure the kernel on QEMU](guides/measure-the-kernel-on-qemu.md)

# Reference

- [The manifest](reference/manifest.md)
- [Board declarations](reference/boards.md)
- [The task interface](reference/task-interface.md)
- [API documentation](reference/api.md)
- [Glossary](reference/glossary.md)

# Development

- [Source code organisation](development/source-layout.md)
- [Sophron High-Assurance Rust Coding Standard](development/high-assurance-rust-standard.md)
- [Contributing](development/contributing.md)

# Releases and roadmap

- [Release notes](releases/release-notes.md)
- [Roadmap](releases/roadmap.md)
