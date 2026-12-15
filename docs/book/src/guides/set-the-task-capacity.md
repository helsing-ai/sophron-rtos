<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Set the task capacity and the interrupt capacity

A Sophron build has a task capacity and an interrupt capacity: the largest number of tasks of a
system, and the largest number of interrupts of one core (SPH-KRN-087). Each is 32, 64 or 128, and
32 by default. This guide shows how to choose another capacity for a system that needs more tasks
or more interrupts.

## Know the cost

The kernel holds each set of tasks in a task mask with one bit for each task of the capacity, and
each set of interrupts in an interrupt mask. A larger capacity makes each mask wider:

- each mask operation can take more instructions, because a Cortex-M core has 32-bit registers;
- the kernel state, the image table and each task record can be larger;
- the fault query of the supervisor reads one part for each 32 tasks;
- the status block of the system monitor can need a larger region.

Choose the smallest capacity that holds the system. The bounded proofs and the deductive proofs of
the project run at the default capacity only (SPH-PROC-058), so at a larger capacity only the tests
give evidence, not the proofs.

## Set the capacity of the workspace

The capacity is part of the task interface, so the kernel, the tools and each task executable must
use the same value. Set it for the whole workspace in `.cargo/config.toml`:

```toml
[env]
SOPHRON_MAX_TASKS = "64"
SOPHRON_MAX_INTERRUPTS = "64"
```

A value that is not 32, 64 or 128 stops the build of `hs-sophron-task` with an error that names the
variable.

## Rebuild and check the system

1. Rebuild the system. Each crate that depends on the task interface builds again with the new
   capacity.
2. Run `just capacities` when you change the kernel or the tools. The recipe runs clippy and every
   test at the capacities 64 and 128. `just check` runs it, and `just check-quick` does not.

The kernel refuses to boot an image table whose capacities differ from its own, and commands the
safe state (SPH-KRN-088).
