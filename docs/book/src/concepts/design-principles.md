<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Design principles

This page explains the principles that shape Sophron, and the reason for each. Each principle
removes a cost from the safety argument of a system that uses Sophron. The requirements in the
specification state the rules. This page states why the rules have that form.

## A static system

One manifest fixes the system at build time. It declares the tasks, their memory, their peers,
their interrupts, their peripherals and their budgets. Sophron gives no operation that creates a
task, allocates memory or grants a permission at run time (SPH-STK-001). The kernel, the cell
library and the system tasks use no heap (SPH-STK-002).

A static system has a fixed set of states that a reviewer can read before the system runs. Each
permission is a line of the manifest, so the review of the permissions is the review of one file. A
conflict, such as two owners of one peripheral, stops the build. It does not appear in service.

## A small trusted base

The kernel core is a pure state machine. One function, `Kernel::step`, takes the kernel state and
one event, and gives the next state and one outcome (SPH-KRN-001). It does no input or output, reads
no clock, and holds no code for an architecture. It has no `unsafe` code and no third-party
dependency.

A pure function builds for a host. Unit tests, fuzzing and the Kani model checker reach each kernel
decision without target hardware (SPH-STK-041). Only the shim needs target hardware for its
verification. The shim core holds the decisions of the shim, and the architecture layer and
the chip layer hold only register access.

Drivers, file systems and protocols are tasks outside the kernel. A QM driver task runs with the
same isolation as each other QM task. The size of the kernel does not change with the number of
drivers.

## Isolation by band

Each task is in one of three bands: safety, QM and unclaimed. Each task of a band has a higher
priority than each task of a lower band (SPH-STK-012). No Sophron operation makes a task wait for a
task of a lower band (SPH-STK-013). A task can send a request only to a task of higher priority. A
request from a safety task then goes only to a safety task.

The unclaimed band holds code about which nothing is claimed, for example a third-party operating
system (SPH-STK-052). It stays out of the QM band, so the claim of the QM band does not change.

The memory protection unit gives each task only its own memory, its cells and its peripherals
(SPH-STK-010). The kernel enforces a budget for each activation and for each period (SPH-STK-020).
A QM task then cannot change the memory of a safety task, and cannot take its processor time. The
integrity of a safety task does not depend on the QM code.

## Defined fault behaviour

At a fault of a QM task, the kernel stops that task only, and reports the fault to the supervisor
(SPH-STK-021). At a fault of a safety task, the kernel commands the safe state, and stops each task
(SPH-STK-022). Sophron gives no operation that restarts a safety task.

A safety task that faulted is in an unknown state. A restart could hide the defect, and repeat it.
The safe state is the one known response. The board declaration names the controlled pins and their
inactive levels, so the chip layer holds no code for one actuator.

## One task executable for each board family

A task holds no address of a board. Its start code gives it the handles of its peripherals, its
cells and its timer. The same task executable then runs on each board of a board family, and each
board has its own kernel executable (SPH-STK-046).

The evidence of an unchanged task executable stays valid. For a new board of the family, the
integrator builds and checks a new kernel executable, and needs no new task evidence.

## The same code on each platform

A function crate takes time as a parameter, and reads no clock. A device crate returns a wait to
its caller, and does not wait inside a function. Task code uses only the task interface, `Sys`
(SPH-STK-040). The same source then builds for the target and for the host port (SPH-STK-043).

The host port runs a system on macOS or Linux with the same kernel decisions as on the target. It
gives fast tests and a debugger. It gives no memory protection, and its timing is not evidence for
a target.

## No task code with `unsafe`

A task holds no `unsafe` code for its peripherals. The generated start code gives each task a
handle for each peripheral, bus device and pin that the manifest grants. The compiler then proves
the exclusive use of each resource inside one task. Between tasks, the manifest gives each resource
one owner, and other tasks reach it through requests.

## Simple code, one correct path

The Safety crates obey the
[Sophron High-Assurance Rust Coding Standard](../development/high-assurance-rust-standard.md). Safety
code holds no reachable panic, each loop has a bound, and each Safety crate declares its arithmetic
discipline. A decision has four conditions or fewer. The lint `hs-ha-lint` enforces each rule that a
syntax tree can show.

A function has one correct path, and fails fast when a precondition is false. A fallback path that
hides a fault is not permitted. Code with low complexity can cost less to review, to test to MC/DC,
and to prove.
