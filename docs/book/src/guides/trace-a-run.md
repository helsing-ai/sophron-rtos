<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Trace a run of the host port

This guide shows how to record the scheduler trace of a demonstration on the host port, and how to
open it in the Perfetto user interface.

## Record a trace

Run the recipe:

```sh
just demo-trace
```

The recipe runs the basic demonstration for two seconds and writes `build/demo-trace.json`.

To trace a different system, give the `--trace <file>` option to its executable. For the recorder
demonstration:

```sh
cargo build --locked -p hs-sophron-demo-recorder
./target/debug/sophron-recorder --trace build/recorder-trace.json
```

In a system of your own, request a trace with `System::with_trace`, and write the trace from the
run report with `hs_sophron_trace::write`.

## Open the trace

1. Open <https://ui.perfetto.dev> in a browser.
2. Select **Open trace file**, and select the JSON file.

Perfetto reads the file in the browser. The file does not leave the computer.

## Read the trace

- Each task has a track with its name from the manifest. The `idle` track shows the time in which
  no task runs.
- A `run` slice is one interval in which the task runs.
- An instant event marks each fault, each restart and each interrupt. The diagnostic log events of
  a task are instant events on its track, with the value in their arguments.
- An arrow goes from a task that sends or posts to the task that runs next because of it.

The host port charges wall-clock time, and the host operating system can deschedule a task thread.
A slice on the host is therefore not a measure of the execution time on a target.
