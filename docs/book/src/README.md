<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Introduction

<p align="center"><img src="images/sophron-logo.svg" alt="The Sophron logo" width="200"></p>

Sophron is a real-time task executor for microcontrollers. It lets safety-related tasks and
quality-managed (QM) tasks share one processor with freedom from interference. The memory
protection unit isolates each task, and the kernel enforces a processor budget for each task. One
manifest fixes the system at build time: the tasks, their memory, their peers, their interrupts and
their budgets.

Sophron is under active development at Helsing.

Helsing keeps internal tools, documents and targets for Sophron. They are not part of this
open-source release. This release builds and passes its checks without them.

## Who this book is for

This book is for these readers:

- An application engineer who writes tasks for a Sophron system.
- An integrator who puts a Sophron system on a board and meets the application conditions of its
  safety claims.
- A platform engineer who ports Sophron to a new chip or a new architecture.
- A contributor who changes the kernel, the tools or the libraries.

To read the book, you need a knowledge of Rust and of microcontrollers. You do not need a knowledge
of IEC 61508.

## How the book is organised

The book follows the Diátaxis categories. Each part has one purpose.

| Part | Purpose |
| --- | --- |
| [Getting started](start/quick-start.md) | Tutorials. Run the demonstrations, then write a first task. |
| [About Sophron](concepts/what-sophron-is.md) | Explanation. What Sophron is, why it is so, and where its ideas come from. |
| [Kernel features](kernel/tasks.md) | Explanation. Each service that the kernel gives to a task. |
| [Support matrix](support-matrix.md) | Reference. The support level of each board, layer, driver, device core and demonstration. |
| [Supported targets](targets/targets.md) | Reference and how-to. The boards, the layers, and how to port to a new chip. |
| [Libraries](libraries/overview.md) | Explanation. The libraries that a task can use. |
| [Demonstrations](demos/demos.md) | Explanation. The demonstration systems. |
| [Guides](guides/add-a-board.md) | How-to guides for a task that a competent user does. |
| [Reference](reference/manifest.md) | The facts about the manifest, the board declarations and the task interface. |
| [Development](development/source-layout.md) | The rules of work for a contributor. |
| [Releases and roadmap](releases/release-notes.md) | What each release holds, and what is planned. |

Start with the [quick start](start/quick-start.md). Then do the
[beginner's guide](start/beginners-guide.md).

## Other documentation

The book does not hold the requirements. These sites hold the other documentation:

- [The specification](../): the requirements in StrictDoc, with the traceability from each
  requirement to the code and the tests.
- [The API documentation](../api/): the rustdoc output of each library crate.

The [API documentation](reference/api.md) page of the book lists each crate with a link to its
index.
