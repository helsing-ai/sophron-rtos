<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Commands between cores

The crate `hs-sophron-command` lets a task on another core ask a server on the safety core to do a
small set of things. The requirements are `SPH-LIB-CMD` in
`docs/requirements/libraries/95-command.sdoc`. The crate has the `safety` profile, because the
server runs it on the safety core.

## Why the records have fixed fields

The other core can write each byte of the memory that both cores share (SPH-MC-013). A server that
parses text from that memory would run a parser on input that the other core controls. The records
therefore hold only fixed words, and the server checks each word with one comparison
(SPH-LIB-CMD-001).

| Record | Words |
| --- | --- |
| `CommandRecord` | `sequence`, `code`, `argument`, `check` |
| `ReplyRecord` | `sequence`, `result`, `first`, `second` |

Both records are plain types of four words, so a ring of the manifest holds them with
`value_type = "hs_sophron_command::CommandRecord"` and `words = 4`.

## The check

`check` classifies a record as one `Command` of a closed set, or refuses it with a `Refusal`
(SPH-LIB-CMD-002). The function is total, and a Kani proof shows that it accepts nothing outside the
set.

| Code | Command | Argument | Refused when |
| --- | --- | --- | --- |
| `CODE_PING` | `Ping` | 0 | the argument is not 0 |
| `CODE_UPTIME` | `Uptime` | 0 | the argument is not 0 |
| `CODE_TASK_STATE` | `TaskState(task)` | a task of the safety core | the task does not exist |
| `CODE_RESTART` | `Restart(task)` | a task of the safety core | the task does not exist, or is not in `Limits::restartable` |

A record whose `check` word does not match its other fields is refused first. A ring slot that holds
only zero words is refused, so a slot that no writer completed is no command.

The kernel restarts only a QM task, and only on a call of the supervisor (SPH-KRN-063). The server
therefore passes an accepted `Restart` to the supervisor, and states in `Limits::restartable` only the
QM tasks that a command may restart.

## Use

The sender on the other core builds each record with `CommandRecord::new`, which computes the check
word. The server reads the ring without blocking, calls `check` on each record, carries out an
accepted command, and pushes a `ReplyRecord` with `RESULT_DONE`. For a refused record it pushes the
reply that `refused` gives, and counts the refusal.
