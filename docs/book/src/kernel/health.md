<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# The health task and built-in tests

A task that owns a peripheral can test it: at its start, in each period, or on a request. The
optional health task collects the result of each test in one record. It also makes a failed test a
fault of the task that reported it, so that the fault policy of the band applies (SPH-STK-055). The
crate `hs-sophron-health` holds the health task.

## The health word

A task reports the result of its tests as a health word of 16 bits (SPH-SUP-031):

- 0 is a pass.
- Each other value is a failure. The task defines the codes.

A code is an enumeration of the task. It does not hold data that the task received. A task that
continues with a reduced function reports a pass, and publishes the detail in a cell of its own.

## Reports

A task reports with an empty request to the health task. The operation code of the request is the
health word (SPH-SUP-030):

```rust
let _ = sys.send(ids::HEALTH, word, &[], &mut []);
```

The health task replies at once. It takes the task and its generation from the sender identity of
the request, which the kernel gives. A task can therefore report only its own health. A task has at
most one request open, so it cannot flood the health task.

The reply code is `CODE_DONE` for a report. It is `CODE_NO_POLICY` for a task that has no health
policy, and `CODE_BAD_REQUEST` for a request with a payload. The record does not change for these
two codes.

A task that owns a peripheral runs its start-up test, reports the result, and then checks in with
the watchdog task. The first watch window of the task is then the deadline of the test.

## Policies

The manifest gives each task that reports its health one policy (SPH-SUP-032, SPH-BLD-050):

| Policy | A failure |
| --- | --- |
| `fault` | The health task replies, publishes the record, and then reports a fault of the task with the fault report (SPH-KRN-080). The supervisor restarts a QM task. For a safety task, the kernel commands the safe state (SPH-KRN-062). |
| `record` | The health task only records the failure. |

A threshold or a debounce is a decision of the reporting task, which knows its hardware. The health
task has no third policy.

The health task does not watch for a missing report. The watchdog task watches the liveness of each
task, and the health task can have a watch window of its own.

## The health record

The health task publishes one cell with the type `HealthRecord`. It holds one `Entry` for each task
index (SPH-SUP-033):

| Field | Meaning |
| --- | --- |
| `word` | The last health word. |
| `generation` | The generation of the task at the last report. |
| `time_us` | The time of the last report, in microseconds. |
| `failures` | The number of failures that the task reported, over each of its generations. The count stops at `u32::MAX`. |
| `reported` | True after the first report of the task. |

The cell has 160 words, the value of `RECORD_WORDS`. A log or telemetry task reads the record
through the cell grant of the manifest.

## Decisions as pure functions

`decide` takes the policies, the record, the sender, the health word and the time, and gives the
record after the report and a verdict (SPH-SUP-034). It makes no system call. `run` is the task
loop: it makes the system calls and publishes the record. Kani harnesses prove the decisions for
each input.

## A system with a health task

1. Name the health task at the top level of the manifest with `health`. It is a safety task.
2. Give the health task the grant `fault_report` when a task has the policy `fault`.
3. Give each reporting task a policy with `health = "fault"` or `health = "record"`.
4. Let each reporting task send to the health task, with `sends_to`.
5. Declare a cell of type `hs_sophron_health::HealthRecord` with 160 words, with the health task as
   its writer.

The build tool gives the health task the constants `ids::HEALTH_FAULT_TASKS` and
`ids::HEALTH_RECORD_TASKS`. The entry of the health task gives them to `Policies::from_declarations`,
and calls `run` with the writer of the record cell.

The priority of the health task is above each task that reports to it, because a task sends only to
a higher priority. A system with no health task works with no change.

## Destructive tests

A test that changes the bus or the outputs of a peripheral stops the normal function of the
peripheral.
An example is an external loopback test of a CAN controller. The owning task runs such a test only
on a request of a task that the manifest lists for it in `destructive_test_from` (SPH-SUP-035,
SPH-BLD-051).

The build tool gives the owning task the list as the constant `ids::DESTRUCTIVE_TEST_FROM_<NAME>`, of
type `DestructiveTestSenders`. The owning task calls `permits` with the sender of the request before
it runs the test, and refuses each other sender. The build tool refuses a QM or an unclaimed sender
for a safety owner, and a sender that may not send to the owner.

The integrator decides when a destructive test is safe, for example through a maintenance task that
the system starts only on the ground.

## Processor self-tests

A safety task with the grant `self_test` tests the privileged parts of the processor with the
self-test call, and reports each failed step to the health task. The page
[Processor self-tests](self-test.md) describes the call.
