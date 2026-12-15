<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Verification scope

This page tells which verification method covers each crate below `crates/`, and which crates no
method covers. The recipe `just verification-scope` writes each table of the page from the source
(SPH-PROC-073), and the full check fails when a table differs from the source. The page states the
scope of each method. It does not give the result of a run.

The page does not list the demonstration systems, because they go into no product executable.

## Methods

Each method shows a different property of the code:

- **Host tests** run the code on the host, for the inputs that each test chooses. A test shows the
  behaviour for those inputs only. `just test` runs them, and the full check runs `just test`.
- **Kani bounded proofs.** Kani is a bounded model checker. A harness states a property, and Kani
  checks the property for each input that the harness permits. The harness sets the bounds: the
  size of each input, for example a configuration of up to three tasks, and the assumptions that
  limit each value. The property holds inside these bounds only. On each path, Kani also checks
  that the code does not panic and that no arithmetic operation overflows. The unwind bound of a
  harness limits the loop iterations, and Kani fails the proof when a path needs more.
- **F\* deductive proofs.** hax extracts the Rust code of a module to F\*, and F\* proves the
  module with the z3 solver. A deductive proof has no bound. F\* proves each `ensures` contract of a
  proved module, and that no function of the module panics. The proof is a proof of the extracted
  model. `just fstar` fails when the committed model is not the extraction of the code, and when a
  model assumes a fact instead of a proof (SPH-PROC-055). hax, F\* and z3 are trusted tools.
- **Fuzz targets.** A fuzz target gives arbitrary inputs to a decoder, and stops at a panic or at a
  check of the target that fails. A fuzz target finds defects. It proves nothing: an input that the
  fuzzer did not try can still cause a defect.
- **MC/DC measurement.** `just mcdc` measures the function, region, branch and MC/DC coverage of the
  host tests. It measures each crate that states `mcdc = true` in `[package.metadata.helsing]`. A
  coverage figure measures the tests. It is not a proof, and it does not show that a test checks
  the correct result.

The full check builds each fuzz target (SPH-PROC-037). A release runs each Kani harness and the F\*
proofs (SPH-PROC-014, SPH-PROC-015), and each fuzz target (SPH-PROC-036).

## Summary

The summary gives one row for each crate. A number is the count of the Kani harnesses, the proved
F\* modules or the fuzz targets of the crate. A dash shows that the method does not cover the
crate. **Profile** is the profile that the crate states in `[package.metadata.helsing]`.

<!-- verification-scope: summary -->
| Crate | Layer | Profile | Kani harnesses | F\* modules | Fuzz targets | MC/DC |
| --- | --- | --- | --- | --- | --- | --- |
| `kernel/cell` | Kernel | safety | 9 | 1 | — | ✓ |
| `kernel/health` | Kernel | safety | 2 | — | — | ✓ |
| `kernel/kernel` | Kernel | safety | 36 | 10 | 2 | ✓ |
| `kernel/port` | Kernel | safety | 9 | — | — | ✓ |
| `kernel/register` | Kernel | safety | — | — | — | ✓ |
| `kernel/shim-core` | Kernel | safety | 14 | 2 | — | ✓ |
| `kernel/supervisor` | Kernel | safety | 4 | 1 | 1 | ✓ |
| `kernel/table` | Kernel | safety | 3 | 1 | 3 | ✓ |
| `kernel/task` | Kernel | safety | 6 | 1 | 2 | ✓ |
| `kernel/task-rt` | Kernel | safety | 3 | — | — | ✓ |
| `kernel/watchdog` | Kernel | safety | 3 | 1 | — | ✓ |
| `targets/arch/armv7m` | Architecture layer | safety | 3 | — | — | ✓ |
| `targets/arch/armv8m` | Architecture layer | safety | 4 | — | — | ✓ |
| `targets/arch/rv32` | Architecture layer | safety | 3 | — | — | ✓ |
| `targets/chip/qemu-an524` | Chip layer | safety | — | — | — | ✓ |
| `targets/chip/qemu-mps2` | Chip layer | safety | — | — | — | ✓ |
| `targets/chip/rp2350` | Chip layer | safety | — | — | — | ✓ |
| `targets/chip/s32k3` | Chip layer | safety | 1 | — | — | ✓ |
| `targets/chip/stm32h7x3` | Chip layer | safety | 4 | — | — | ✓ |
| `targets/chip/stm32l4` | Chip layer | qm | — | — | — | — |
| `targets/chip/stm32u5` | Chip layer | safety | 5 | — | — | ✓ |
| `drivers/arm/cmsdk-uart` | Driver | qm | — | — | — | — |
| `drivers/arm/pl022-spi` | Driver | qm | — | — | — | — |
| `drivers/nxp/lpuart` | Driver | qm | — | — | — | — |
| `drivers/raspberrypi/rp2350-usb` | Driver | qm | — | — | — | — |
| `drivers/st/stm32-i2c` | Driver | safety | 5 | — | — | ✓ |
| `drivers/st/stm32h7-dma` | Driver | qm | — | — | — | — |
| `drivers/st/stm32h7-fdcan` | Driver | safety | 9 | — | — | ✓ |
| `drivers/st/stm32h7-gpio` | Driver | safety | — | — | — | ✓ |
| `drivers/st/stm32h7-iwdg` | Driver | safety | — | — | — | ✓ |
| `drivers/st/stm32h7-sdmmc` | Driver | qm | — | — | — | — |
| `drivers/st/stm32h7-spi` | Driver | safety | 4 | — | — | ✓ |
| `drivers/st/stm32l4-adc` | Driver | qm | — | — | — | — |
| `drivers/st/stm32l4-bxcan` | Driver | qm | — | — | — | — |
| `drivers/st/stm32l4-flash` | Driver | qm | — | — | — | — |
| `drivers/st/stm32l4-usart` | Driver | qm | — | — | — | — |
| `drivers/synopsys/dwc-eqos` | Driver | qm | — | — | — | — |
| `drivers/synopsys/dwc2-usb` | Driver | qm | — | — | — | — |
| `lib/block-device` | Library | qm | — | — | 1 | — |
| `lib/command` | Library | safety | 1 | — | — | ✓ |
| `lib/device-cores` | Library | qm | 151 | — | 1 | — |
| `lib/exfat` | Library | qm | 4 | — | 1 | — |
| `lib/io` | Library | qm | — | — | — | — |
| `lib/mcap` | Library | qm | — | — | — | — |
| `lib/nats` | Library | qm | — | — | 1 | — |
| `lib/net` | Library | qm | — | — | — | — |
| `lib/ota-format` | Library | qm | 2 | — | 1 | — |
| `lib/rtt` | Library | qm | — | — | — | — |
| `lib/safe-io` | Library | safety | 2 | — | — | ✓ |
| `lib/sd` | Library | qm | — | — | — | — |
| `lib/storage` | Library | qm | — | — | 1 | — |
| `lib/usb-device` | Library | qm | — | — | 1 | — |
| `lib/usbd-msc` | Library | qm | — | — | 1 | — |
| `lib/usbd-serial` | Library | baseline | — | — | — | — |
| `tools/build` | Tool | tool | — | — | — | — |
| `tools/gdb` | Tool | baseline | — | — | — | — |
| `tools/ha-lint` | Tool | tool | — | — | — | — |
| `tools/monitor` | Tool | qm | — | — | — | — |
| `tools/trace` | Tool | baseline | — | — | — | — |
| `host` | Host port | baseline | — | — | — | — |
<!-- end verification-scope -->

<!-- verification-scope: tests -->
Each crate below `crates/` has host tests, except these crates: `lib/usb-device`.
<!-- end verification-scope -->

## Kani bounded proofs

Each section gives the harnesses of one crate. **File** is the source file of the harness, below
`src/`. **Unwind** is the unwind bound that the harness states; a dash shows that it states none.
**Property** comes from the doc comment of the harness. A harness for a contract proves the
contract of one function, and can replace a function that it calls by the proved contract of that
function. `just kani` runs each harness, one at a time.

<!-- verification-scope: kani -->
### `kernel/cell`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `read_gives_the_result_of_each_ring_state` | `ring/proofs.rs` | 5 | For every push count, every slot sequence, every word, every cursor and every lost count, a read does not panic and gives the result that SPH-CELL-021 and SPH-CELL-022 state: `Empty` exactly when the cursor is the push count, with the cursor and the count unchanged; else the reader skips the pushes beyond the capacity and counts each one lost, one time, also over the retries of one read; `Value` exactly when the slot of the next push number holds the complete sequence of that number, and the value is the words of the slot; `Retry` for any other slot sequence, also the odd sequence of a push in progress. |
| `read_ends_within_the_attempt_bound` | `ring/proofs.rs` | 5 | For every ring state and every reader, the bounded retry loop of `read` ends after at most `MAX_READ_ATTEMPTS` attempts (SPH-CELL-022). The unwind bound is one more than the attempt count, and Kani checks that no path needs more. Each result is reachable. |
| `push_completes_the_slot_of_the_push_number` | `ring/proofs.rs` | 17 | For every ring state and every value, a push writes the value into the slot of the push number with the complete sequence of that number, increments the push count with a wrap, and does not change the other slot (SPH-CELL-020). |
| `stopped_push_is_never_read_and_the_restart_completes_it` | `ring/proofs.rs` | 5 | A writer stops in push number `number` after the first sequence store and any subset of the word stores, from every ring state. The same state holds during the first push of the restarted writer, before its last sequence store. For every reader (SPH-CELL-023): a read never gives the words of the slot of the stopped push, and counts no lost value for the stopped push; the push of the restarted writer has the push number of the stopped push, and a reader at that number then reads its value with no loss. |
| `next_read_counts_only_the_overwritten_pushes` | `ring/proofs.rs` | — | For every push count, cursor, lost count and capacity of 2 or more, the next read of a reader obeys SPH-CELL-021, also when the push count wrapped after the cursor: no position exactly when the reader has read each push; else the next push number is behind the push count by at least 1 and at most the capacity; a reader at most the capacity behind skips no push, so no loss is reported falsely; the lost count grows by the number of pushes skipped, and saturates. |
| `next_sequence_is_even_and_never_zero` | `seq/proofs.rs` | — | For every start sequence, `next_sequence` does not panic and gives an even sequence that is not 0. The publish count (half the sequence) is one more, modulo 2^31, than half the even sequence at or below the start, and a count of 0 skips to 1 (SPH-CELL-011, SPH-CELL-012). |
| `publish_from_any_sequence_is_odd_during_and_readable_after` | `seq/proofs.rs` | — | For every sequence that a publish finds, also the odd sequence of a publish that a stopped writer did not complete, the sequence during the publish is odd, so `classify` gives no value for a read that starts during it. The sequence after the publish gives its value to a read that does not overlap a publish (SPH-CELL-012). |
| `classify_gives_a_value_only_for_an_even_unchanged_non_zero_sequence` | `seq/proofs.rs` | — | For every sequence before and after a read, `classify` does not panic. It gives `Never` exactly when the sequence before is 0. It gives `Value` exactly when the sequence before is even, not 0 and equal to the sequence after, and the value is half the sequence. Else it gives `Overlap` (SPH-CELL-010). |
| `slot_read_is_complete_only_for_the_expected_even_sequence` | `seq/proofs.rs` | — | For every push number, the complete sequence of a ring slot is even. For every slot sequence before and after a read, a slot read is complete exactly when both sequences are the expected complete sequence, so an odd sequence of a push in progress is never complete (SPH-CELL-022). |

### `kernel/health`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `decide_obeys_the_policy_and_the_record_rule` | `proofs.rs` | 33 | For every policies, record, sender, health word and time, `decide` does not panic and obeys the policy and the record rule (SPH-SUP-032, SPH-SUP-033). These properties hold: a sender outside the task table, or with no policy, changes nothing and is unlisted; the verdict is a fault exactly when the sender has the policy `fault` and the word is not a pass; it is recorded exactly when the sender has only the policy `record` and the word is not a pass; the entry of the sender holds the word, the generation of the sender and the time, and its failure count rises by one, to at most `u32::MAX`, exactly for a failure; the entry of each other task stays the same. |
| `the_record_round_trips_through_its_words` | `proofs.rs` | 33 | For every record, the words of the record give the same record, so a reader of the cell reads each field that the health task wrote (SPH-SUP-033). |

### `kernel/kernel`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `step_keeps_the_invariant_and_obeys_the_outcome_contract` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `Kernel::step` keeps the invariant, and its outcome obeys the outcome contract of SPH-PROC-014. Each step phase is replaced by its proved contract. |
| `charge_running_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `charge_running` keeps the invariant, records the time of the event, and without a running task keeps the period use of each task (SPH-KRN-052). |
| `check_budget_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `check_budget` keeps the invariant. Without a running task it finds no overrun, and keeps the wait states and the halt reason. |
| `dispatch_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `dispatch` keeps the invariant. The boot event marks the kernel booted, masks each interrupt and keeps the device ID of the event (SPH-KRN-085). The dispatch keeps the wait states and the halt reason. |
| `decide_runs_a_runnable_task` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `decide` keeps the invariant. The outcome does not command the safe state, and runs a task exactly when a task is runnable and not throttled. That task is a runnable task of the configuration, and the kernel records it as running (SPH-KRN-010, SPH-KRN-053). |
| `update_periods_throttles_only_tasks_at_their_period_budget` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `update_periods` keeps the invariant, and throttles exactly the tasks of the configuration whose period use reaches their period budget (SPH-KRN-053). |
| `expire_timers_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `expire_timers` keeps the invariant, keeps each runnable task runnable and does not change the stopped tasks. |
| `expire_timer_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `expire_timer` keeps the invariant, keeps each runnable task runnable and does not change the stopped tasks. |
| `syscall_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `syscall` keeps the invariant. |
| `control_call_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `control_call` keeps the invariant. |
| `set_timer_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `set_timer` keeps the invariant. |
| `unmask_irq_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `unmask_irq` keeps the invariant. |
| `complete_makes_the_task_runnable` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `complete` keeps the invariant, makes the task runnable, keeps each runnable task runnable and stops no task. |
| `complete_receive_makes_the_task_runnable` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `complete_receive` keeps the invariant, makes the task runnable, keeps each runnable task runnable and stops no task. |
| `recv_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `recv` keeps the invariant. |
| `post_call_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `post_call` keeps the invariant. |
| `post_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `post` keeps the invariant, keeps each runnable task runnable and does not change the stopped tasks. |
| `send_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `send` keeps the invariant. |
| `deliver_request_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `deliver_request` keeps the invariant, makes the task runnable, keeps each runnable task runnable and stops no task. |
| `reply_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `reply` keeps the invariant. |
| `release_clients_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `release_clients` keeps the invariant, keeps each runnable task runnable and does not change the stopped tasks. |
| `fault_task_stops_or_halts` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `fault_task` keeps the invariant, and either halts the kernel or leaves the task stopped and not running. |
| `stop_task_stops_the_task` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `stop_task` keeps the invariant, leaves the task stopped and not running, and keeps each stopped task stopped. |
| `supervisor_call_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `supervisor_call` keeps the invariant. |
| `privileged_call_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `privileged_call` keeps the invariant. |
| `report_fault_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `report_fault` keeps the invariant. |
| `task_state_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `task_state` keeps the invariant. |
| `self_test_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any caller, `self_test` keeps the invariant. |
| `restart_keeps_the_invariant` | `proofs/contracts.rs` | 5 | For any kernel state that obeys the invariant and any arguments, `restart` keeps the invariant. |
| `the_invariant_is_satisfiable` | `proofs/contracts.rs` | 5 | The invariant, which each contract requires, holds on some kernel state. Without this, each contract proof could pass on an empty set of states. |
| `step_obeys_the_outcome_contract` | `proofs.rs` | 5 | For each configuration of up to three tasks that the validation accepts, the boot step and one further event of any kind do not panic, and each outcome obeys SPH-PROC-014. After the safe state, a further event gives the safe state again. |
| `validation_terminates_on_any_configuration` | `proofs.rs` | 5 | For each configuration of up to three tasks, the validation gives a result and does not panic. |
| `boot_is_safe_exactly_when_validation_refuses` | `proofs.rs` | 5 | For each configuration of up to three tasks, the validation either accepts it, and the boot outcome runs a task, or refuses it, and the boot outcome commands the safe state. |
| `device_id_call_gives_the_id_of_the_kernel` | `proofs.rs` | 5 | For any kernel state that obeys the invariant and any task of the configuration, a device ID call completes with the device ID that the kernel holds: the task becomes runnable with the ID as its result, with no grant. No task faults, and the kernel does not halt (SPH-KRN-083, SPH-KRN-084). |
| `boot_keeps_the_device_id` | `proofs.rs` | 5 | For each configuration that the validation accepts, the boot event keeps the device ID that it carries (SPH-KRN-085). |
| `restart_leaves_no_pending_notification_or_unmasked_interrupt` | `proofs.rs` | 5 | For any kernel state that obeys the invariant, a restart of a QM task by the supervisor leaves the task with no pending notification bit and with each interrupt that it owns masked. No notification of the earlier run reaches the new run through the kernel core (SPH-KRN-063, SPH-SHIM-055). |

### `kernel/port`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `u32_round_trips` | `proofs.rs` | — | `u32` round trips through its words. |
| `i32_round_trips` | `proofs.rs` | — | `i32` round trips through its words. |
| `u64_round_trips` | `proofs.rs` | — | `u64` round trips through its words, with the low word first. |
| `i64_round_trips` | `proofs.rs` | — | `i64` round trips through its words. |
| `bool_round_trips_and_every_word_is_valid` | `proofs.rs` | — | `bool` round trips through its words, and every word gives a value. |
| `f32_round_trips_bit_for_bit` | `proofs.rs` | — | `f32` round trips bit for bit, NaN payloads included, and every word gives a value. |
| `f64_round_trips_bit_for_bit` | `proofs.rs` | — | `f64` round trips bit for bit, NaN payloads included, and every word pair gives a value. |
| `array_round_trips` | `proofs.rs` | 17 | An array of one-word values round trips through its words. The unwind bound covers the byte comparison of the array, which loops once for each byte. |
| `structure_round_trips` | `proofs.rs` | 25 | A plain structure round trips through its words, and each word pattern gives a structure. The unwind bound covers the byte comparison of the structure. |

### `kernel/shim-core`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `contains_holds_exactly_the_bytes_of_the_region` | `check/proofs.rs` | — | For every region and buffer, `contains` does not panic. A buffer of zero bytes is held. A buffer of one or more bytes is held exactly when each of its bytes is inside the region and neither range wraps. Any byte of a held buffer is inside the region (SPH-SHIM-010). |
| `in_regions_grants_only_a_non_shared_region_with_the_access` | `check/proofs.rs` | 4 | For every list of up to three regions, every buffer and every access mask, `in_regions` does not panic. A buffer of one or more bytes is granted exactly when one region of the list has each bit of the access, has no shared attribute, and holds each byte of the buffer (SPH-SHIM-010, SPH-SHIM-026). |
| `start_point_is_aligned_and_inside_the_data_region` | `check/proofs.rs` | — | For every code region, data region, stack size and frame size, `start_point` does not panic. A start point exists exactly when the code region grants execute access, the data region grants write access, the stack fits in the data region and holds the frame, and the top of the stack is a multiple of 8 with no wrap. A start point has the entry at the base of the code region, and a stack from the base of the data region that ends inside it (SPH-SHIM-006). |
| `an_area_holds_exactly_the_regions_inside_it` | `check/proofs.rs` | — | For every area and every region, the check does not panic, and the area holds the region exactly when each byte of the region is inside the area (SPH-SHIM-072). |
| `an_area_overlaps_exactly_the_ranges_that_share_a_byte` | `check/proofs.rs` | — | For every area and every range, the check does not panic, and the two share a byte exactly when some address is inside both (SPH-SHIM-072). |
| `a_region_is_permitted_only_inside_an_area_of_its_kind` | `check/proofs.rs` | 3 | For every region, every band and every two areas of each kind of the chip layer and of the board, the check does not panic, and permits the region exactly when it may reach an area that holds it. A region that is not a device region needs a task memory area. A device region needs an area of any kind of the chip layer or of the board, and is refused when it shares a byte with an area of a safety task of either and the task is not a safety task, or with a read-only area of either and it grants write access, whatever other area holds it. One rule serves both sets of areas (SPH-SHIM-072, SPH-PORT-111). The harnesses above prove what `area_holds` and `area_overlaps` mean. The loops of the check go over slices, so the harness bounds them at two areas and one exit. |
| `a_double_flash_error_continues_only_in_the_data_of_the_task` | `check/proofs.rs` | 3 | For every address, every two regions of the running task and every two image areas, the decision does not panic, and lets the task continue exactly when a region holds the byte at the address and no image area holds it. A report with no address never continues (SPH-SHIM-081). The loops go over slices, so the harness bounds them at two entries. |
| `a_fault_interrupt_never_reaches_the_kernel_core` | `fault/proofs.rs` | 5 | For every list of fault interrupts, alarm and records: when the boot accepts them, no record, no line of a source and not the alarm is a fault interrupt, so a trap of a fault interrupt never reaches the kernel core and a trap of a record never reaches the chip layer; and an interrupt is a fault interrupt exactly when the list holds it (SPH-SHIM-063, SPH-SHIM-064). |
| `a_memory_with_no_fault_passes_and_ends_in_zero` | `march/proofs.rs` | 5 | For every content of a memory with no fault, the test passes and each word then holds zero. |
| `each_stuck_at_fault_fails_at_its_word` | `march/proofs.rs` | 4 | For every content and every stuck-at fault of one bit of one word, the test fails at that word. |
| `the_two_passes_cover_each_address_once` | `ram/proofs.rs` | — | For every RAM, window and address, the parts do not panic, each part is inside the RAM, and the address is in exactly one part of the two passes when it is in the RAM: in a part of the first pass when it is outside the window, and in a part of the second pass when it is inside. |
| `delivery_respects_the_masks_and_the_line` | `sources/proofs.rs` | 5 | For every table, line, pending word, mask and held word: the delivery does not panic, gives no masked record, gives each record at most once with no record held at the same time, keeps each record that was held, and gives or holds only a record of a source of the line. |
| `release_follows_the_masks` | `sources/proofs.rs` | — | The unmask releases exactly the held records that the new masks do not mask. |
| `clear_holds_no_record_of_the_task_and_loses_none_of_another` | `sources/proofs.rs` | 5 | For every table, line, pending word, owned records and held word: a clear holds no record of the task, keeps each held record of another task, and holds a new record only for a source of the line that the read raised (SPH-SHIM-055). |

### `kernel/supervisor`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `decide_obeys_the_restart_rule` | `proofs.rs` | 34 | For any fault record, history, policy and time: a task restarts only when it faulted, is inside the task count, and fewer than N of its restarts fall in the last T seconds; each faulted task inside the task count gets exactly one of restart, defer and abandon; a deferred task has a due time after the current time; and the current time never goes back (SPH-SUP-003, SPH-SUP-005). |
| `restarts_never_exceed_n_in_any_window` | `proofs.rs` | 12 | For any policy of one task and any sequence of decisions at times that do not go back: the task never restarts more than N times in any window of T seconds, and never more than N times in all with an unbounded window (SPH-SUP-003, SPH-SUP-004). |
| `verdict_counts_the_window_without_saturation` | `proofs.rs` | 10 | For any policy, any ordered history and any time, also the times near the end of the clock: a restart is permitted only when fewer than N of the restarts are less than T + 1 seconds before the current time, counted without saturation. A deferred restart is due after the current time, and its due time permits it (SPH-SUP-003). |
| `a_restart_keeps_the_last_restarts_in_order` | `proofs.rs` | 10 | For any ordered restarts and any time not earlier than the last restart: the history after a restart holds the last N restarts in order, ends with the new restart, and counts it in the total (SPH-SUP-003, SPH-SUP-004). |

### `kernel/table`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `parse_and_accessors_never_panic` | `proofs.rs` | 3 | `Table::parse` does not panic on any input of up to `MAX_BYTES` bytes, and the record accessors of a parsed table do not panic for any index. |
| `the_crc_lookup_is_eight_bitwise_steps` | `proofs.rs` | 9 | One lookup of the CRC-32C table equals eight steps of the bitwise definition of SPH-BLD-049, for each state and each byte. So the CRC of the table is the CRC of the bitwise definition for each input. |
| `dma_reader_stays_inside_the_list` | `proofs.rs` | 50 | `dma_count` and `dma_entry` do not panic on any input of up to `MAX_DMA_BYTES` bytes and any index. An entry exists exactly for an index below the count of a well-formed list, and its name is 1 to 16 bytes of the field (SPH-BLD-042). |

### `kernel/task`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `permits_exactly_the_listed_senders` | `senders/proofs.rs` | — | For every list and sender, `permits` does not panic, and it permits a sender exactly when the sender is inside the task table and its bit is set in the list (SPH-SUP-035). |
| `decode_call_is_total` | `words/proofs.rs` | — | For every 8 call words, `decode_call` gives a result and does not panic. A send or a reply that decodes has the lengths of its buffers, so the call and its buffers cannot disagree. A receive that accepts requests has an inbox of at least `MAX_PAYLOAD` bytes (SPH-SHIM-015). |
| `decode_return_is_total` | `words/proofs.rs` | 33 | For every 8 result words, `decode_return` gives a result and does not panic. The unwind bound of 33 covers the loop over the 32 tasks of a fault record. |
| `call_round_trips` | `words/proofs.rs` | — | For every call and buffers that agree with each other, the decode of the encode gives the same call and buffers. The one exception is a receive that accepts requests with an inbox of fewer than `MAX_PAYLOAD` bytes: the decode refuses it (SPH-SHIM-015). |
| `decoded_call_round_trips` | `words/proofs.rs` | — | For every 8 call words that decode, the encode of the decoded call decodes to the same call: the decode keeps no information that the encode loses. |
| `return_round_trips` | `words/proofs.rs` | 33 | For every system call result, the decode of the encode gives the same result. |

### `kernel/task-rt`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `word_address_is_an_aligned_word_inside_the_buffer` | `dma/proofs.rs` | — | For every buffer and offset: `word_address` does not panic, and gives an address exactly when the word lies in the buffer, the offset is a multiple of 4, and the address does not wrap. The address is the base plus the offset (SPH-TGT-012). |
| `split_gives_two_adjacent_parts_of_the_buffer` | `dma/proofs.rs` | — | For every buffer and offset: `split_at` does not panic. It divides the buffer exactly when the offset is a multiple of 4 and not above the length. The two parts keep the index, touch, and together hold the bytes of the buffer; otherwise the buffer comes back unchanged (SPH-TGT-012). |
| `address_is_inside_the_region_and_aligned` | `region/proofs.rs` | — | For every base, size, offset and width, a byte or a word: `address` does not panic, and gives an address exactly when the register lies in the region, is aligned to its width, and the address does not wrap. The address is the base plus the offset (SPH-PORT-041, SPH-PORT-042). |

### `kernel/watchdog`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `check_in_obeys_the_window_rule` | `proofs.rs` | 33 | For every watch, state, task index, generation and time, `check_in` does not panic, and: a task index outside the task table is unwatched and changes nothing; a check-in is early exactly when the task has a window, the anchor holds the same generation and a time, and the time is before the window opens; `failed` never clears, and it becomes true only for an early check-in of a safety task; an unwatched task changes nothing; the anchor of each other task stays the same. |
| `tick_obeys_the_window_rule` | `proofs.rs` | 33 | For every watch with up to `WATCHED` watched tasks, every state, task statuses and time, `tick` does not panic, and for each task: the late bit is set exactly when the task has a window, runs in the generation of its anchor, and the window closed at or before the time; a stopped task is never late and has no window after the check; `failed` never clears, and it becomes true only when a safety task is late. |
| `tick_gives_the_earliest_close` | `proofs.rs` | 33 | For every watch with up to `WATCHED` watched tasks, every state, task statuses and time, the `next_us` of `tick` is the earliest time at which an open window closes, and `None` when no window is open. A stopped task and a late task have no open window. The watchdog task thus wakes before each window closes (SPH-SUP-022, SPH-SUP-023). |

### `targets/arch/armv7m`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `encoding_covers_exactly_the_record` | `proofs.rs` | — | For every region record and slot, the encoding does not panic. An encoded region covers exactly the record: the RBAR base is the record base, the size field gives the record size, and the region is enabled. A record without execute access is never executable. |
| `read_back_accepts_only_the_written_registers` | `proofs.rs` | — | For every region record, slot and policy, the comparison does not panic, accepts the registers that the layer writes as the processor reads them back (RBAR without VALID), and refuses each other RASR value. |
| `the_trap_of_a_task_fault_is_never_privileged_by_mistake` | `proofs.rs` | — | For every exception number, debug event word and imprecise state, the trap decision does not panic. An imprecise BusFault turns each trap that is not a privileged fault or the non-maskable interrupt into a memory access fault of the task; with the non-maskable interrupt it gives a privileged fault, and it changes no privileged fault. A DebugMonitor exception is a task fault only for a breakpoint and no other debug event (SPH-SHIM-070). |

### `targets/arch/armv8m`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `encoding_covers_exactly_the_record` | `proofs.rs` | — | For every region record, the encoding does not panic. An encoded region covers exactly the record: the RBAR base is the record base, the RLAR limit is the last 32-byte granule of the record, and the region is enabled. A record without execute access is never executable, and a record without write access gives no write. |
| `read_back_accepts_only_the_written_registers` | `proofs.rs` | — | For every region record and every pair of register values, the comparison does not panic, and it accepts exactly the registers that the layer writes. |
| `the_trap_of_a_task_fault_is_never_privileged_by_mistake` | `proofs.rs` | — | For every exception number, debug event word and imprecise state, the trap decision does not panic. An imprecise BusFault turns each trap that is not a privileged fault or the non-maskable interrupt into a memory access fault of the task; with the non-maskable interrupt it gives a privileged fault, and it changes no privileged fault. A DebugMonitor exception is a task fault only for a breakpoint and no other debug event (SPH-SHIM-070). |
| `the_cache_policy_changes_only_the_attribute_of_task_code` | `proofs.rs` | — | For every region record, the write-through policy changes only the attribute index of a region that is normal memory, executable and not writable, and gives it index 2; each other bit of RBAR and RLAR, and each other region, keeps the encoding with no policy. The read-back accepts exactly the registers that the layer writes with the policy (SPH-ARCH-V8M-019, SPH-SHIM-059). |

### `targets/arch/rv32`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `encoding_covers_exactly_the_record` | `proofs.rs` | — | For every region record and each bit order, the encoding does not panic. An encoded region describes exactly the record, and grants no access that the record does not grant. |
| `a_trap_from_machine_mode_is_privileged` | `proofs.rs` | — | For every mcause and mstatus, a trap from machine mode is never given to the shim core as a task trap, and a trap from user mode is a system call only for an `ecall` from user mode. |
| `read_back_accepts_only_the_encoded_region` | `proofs.rs` | — | For one region record and every register value, the comparison does not panic, and it accepts the registers only when slot 0 holds the encoding of the record above its granule bits. |

### `targets/chip/s32k3`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `the_s32k3_crc_writes_cover_each_byte_of_a_flash_range_once` | `crc_unit/proofs.rs` | — | For each range of the program flash, the writes cover each byte of the range once, the byte writes are fewer than four at each end, and the first word write reads an aligned word (SPH-CHIP-S32K3-029). |

### `targets/chip/stm32h7x3`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `the_crc_writes_cover_each_byte_of_a_flash_range_once` | `crc_unit/proofs.rs` | — | For each range of the flash, the writes cover each byte of the range once, the byte writes are fewer than four at each end, and the first word write reads an aligned word (SPH-CHIP-H7-045). |
| `the_restore_writes_the_held_pins_and_keeps_the_others` | `proofs.rs` | 33 | For any recorded state, current state and set of held pins, the restore takes each field of a held pin from the recorded state and each field of another pin from the current state, and keeps the output data register (SPH-CHIP-H7-014). |
| `the_level_word_changes_only_the_held_pins` | `proofs.rs` | — | The set-reset word names only held pins, sets the pins whose recorded level is high and resets the others (SPH-CHIP-H7-014). |
| `a_controlled_pin_is_a_pin_of_the_chip` | `proofs.rs` | 8 | The decision of a controlled pin and of a safe-state stop never panics, and gives a pin only on a port of the chip, GPIOA to GPIOK, with a number from 0 to 15 (SPH-BLD-031, SPH-CHIP-H7-002). |

### `targets/chip/stm32u5`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `the_crc_writes_cover_each_byte_of_a_flash_range_once` | `crc_unit/proofs.rs` | — | For each range of the flash, the writes cover each byte of the range once, the byte writes are fewer than four at each end, and the first word write reads an aligned word (SPH-CHIP-U5-025). |
| `the_restore_writes_the_held_pins_and_keeps_the_others` | `proofs.rs` | 33 | For any recorded state, current state and set of held pins, the restore takes each field of a held pin from the recorded state and each field of another pin from the current state, and keeps the output data register (SPH-CHIP-U5-016). |
| `the_level_word_changes_only_the_held_pins` | `proofs.rs` | — | The set-reset word names only held pins, sets the pins whose recorded level is high and resets the others (SPH-CHIP-U5-016). |
| `a_controlled_pin_is_a_pin_of_the_chip` | `proofs.rs` | 8 | The decision of a controlled pin and of a safe-state stop never panics, and gives a pin only on a port of the chip, GPIOA to GPIOI, with a number from 0 to 15 (SPH-BLD-031, SPH-CHIP-U5-004). |
| `no_block_outside_the_task_data_is_unprivileged` | `proofs.rs` | 33 | For any task data area and any super-block of any SRAM, a block whose privilege bit is clear lies entirely in the area, so no byte outside the task data becomes unprivileged (SPH-CHIP-U5-008). |

### `drivers/st/stm32-i2c`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `segment_start_is_total` | `proofs.rs` | — | For each address up to 0x7F, direction, length up to 255 and last flag: no panic, NBYTES is the length, the address is at its place, START is set, and AUTOEND is set exactly for the last segment (SPH-DRV-STM32H7-020). |
| `timing_register_is_total` | `proofs.rs` | — | For each timing: the register value exists exactly when each four-bit field fits, and then each field is at its place (SPH-DRV-STM32H7-019). |
| `write_read_obeys_the_transaction_contract` | `proofs.rs` | 26 | A register write and a read of two bytes: two segments with a repeated start, for any address, byte values and status sequence. The properties are those of `check_transaction`: no panic; the status reads stay within the bound; a refused address gives no bus activity; each start holds the address and AUTOEND is on the last segment only; the first byte of a write segment is in TXDR before its start; after an error each read byte is zero and the last writes are the reset, with PE high only after PE read back low. |
| `joined_write_obeys_the_transaction_contract` | `proofs.rs` | 26 | A write of two bytes in two operations, which join into one segment, for any address, byte values and status sequence. The properties are those of `check_transaction`. |
| `address_probe_obeys_the_transaction_contract` | `proofs.rs` | 26 | An empty write, which probes the address, for any address and status sequence. The properties are those of `check_transaction`. |

### `drivers/st/stm32h7-fdcan`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `the_clocks_of_a_bit_divide_the_kernel_clock_exactly` | `proofs.rs` | — | For each kernel clock and bit rate: the division of the kernel clock by the bit rate does not panic, and gives no kernel clocks of a bit for a bit rate of zero. The host tests show the quotient (SPH-DRV-STM32H7-036). |
| `nominal_timing_is_exact_and_fits` | `proofs.rs` | 19 | For a bit of each number of kernel clocks and each sample point: no panic; a nominal timing has 8 to 25 time quanta, its kernel clocks are the clocks of the bit, and its register value exists with the jump width below phase segment 2. With `the_clocks_of_a_bit_divide_the_kernel_clock_exactly`, a nominal timing gives the bit rate exactly (SPH-DRV-STM32H7-036, SPH-DRV-STM32H7-037). |
| `nbtp_is_total` | `proofs.rs` | — | For each timing: NBTP exists exactly when each field fits and the jump width is below phase segment 2, and each field is at its place (SPH-DRV-STM32H7-037). |
| `the_layout_stays_in_its_range` | `proofs.rs` | — | For each range, number of filters and FIFO sizes: no panic, and a plan exists only when each section is inside the range and the message RAM (SPH-DRV-STM32H7-038). |
| `start_obeys_its_contract` | `proofs.rs` | 49 | `start` with any register values read: no panic; the reads stay within the bound; no protected write before CCE was read as 1 after INIT; no write to the message RAM outside the range; EFBI, DAR and CSR stay 0; and after an error the last write takes the node off the bus (SPH-DRV-STM32H7-039, SPH-DRV-STM32H7-048, SPH-DRV-STM32H7-051 to SPH-DRV-STM32H7-053). |
| `transmit_obeys_its_contract` | `proofs.rs` | 20 | `transmit` of a classic frame of 3 bytes with any register values read: no panic; the reads stay within the bound; a write to TXBAR happens only with CCCR.INIT read as 0, and sets one bit below the Tx FIFO size; the element is inside the range (SPH-DRV-STM32H7-044, SPH-DRV-STM32H7-046). |
| `receive_obeys_its_contract` | `proofs.rs` | 65 | `receive` with any register and message RAM values read: no panic; the reads stay within the bound; the acknowledge index is inside the FIFO; a frame of the classic instance is a classic frame of at most 8 bytes, and each byte after its length is zero (SPH-DRV-STM32H7-045, SPH-DRV-STM32H7-047, SPH-DRV-STM32H7-056). |
| `self_test_obeys_its_contract` | `proofs.rs` | 65 | `self_test` of a classic frame of 2 bytes with any register values read: no panic; the reads stay within the bound; the last CCCR write leaves TEST and MON at 0; and after an error other than a result of the test the last write takes the node off the bus (SPH-DRV-STM32H7-053). |
| `fd_frames_have_the_lengths_of_the_code` | `proofs.rs` | 66 | For each length up to 64: a CAN FD frame exists exactly for the lengths of the data length code, and its bytes after the length are zero (SPH-DRV-STM32H7-046, SPH-DRV-STM32H7-047). |

### `drivers/st/stm32h7-spi`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `cfg_values_are_total` | `proofs.rs` | 9 | For each mode and divider: no panic, CRCSIZE is 00111, CRCEN is 0, the word size is 8 bits, and MASTER and SSM are set (SPH-DRV-STM32H7-006, SPH-DRV-STM32H7-014). |
| `transfer_obeys_the_operation_contract` | `proofs.rs` | 26 | A transfer of two bytes, for each configuration, written byte and status sequence: no panic, and the properties of `check_operation`. |
| `transfer_in_place_obeys_the_operation_contract` | `proofs.rs` | 26 | A transfer in place of two bytes: the properties of `check_operation`. |
| `flush_obeys_the_operation_contract` | `proofs.rs` | 26 | A flush: the properties of `check_operation` with no byte. |

### `lib/command`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `the_check_accepts_only_the_closed_set` | `proofs.rs` | — | For every record and limits: the check does not panic; an accepted record has the check word of its fields; an accepted task argument names a task of the safety core; and an accepted restart names a restartable task. |

### `lib/device-cores`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `adxl345_decode_no_panic_and_finite` | `adxl345/proofs.rs` | — | The decode never panics for any six bytes, and each axis is finite. |
| `adxl345_decode_is_bounded` | `adxl345/proofs.rs` | — | Each decoded axis stays inside the range of an `i16` count times the scale. |
| `adxl345_decode_keeps_sign` | `adxl345/proofs.rs` | — | The decode keeps the sign of the count: a set top bit of an axis gives a negative value. |
| `adxl345_saturation_mask_names_each_limit` | `adxl345/proofs.rs` | — | The saturation mask names the X axis exactly when its count is a limit of the 13-bit format, and sets no bit above Z. |
| `adxl345_self_test_judgement_no_panic` | `adxl345/proofs.rs` | — | The self-test judgement never panics for any two averages. |
| `adxl345_range_check_no_panic` | `adxl345/proofs.rs` | — | The range check never panics for any six bytes, and it accepts only counts of 13 bits. |
| `ak09918c_decode_no_panic` | `ak09918c/proofs.rs` | — | Decoding six bytes never panics for any bytes and any ST2 value. |
| `ak09918c_decode_rejects_the_overflow_bit` | `ak09918c/proofs.rs` | — | A sample with the overflow bit set never gives a value. A sample with the bit clear gives a value if and only if each count is inside the format and at no limit of it. |
| `ak09918c_decode_gives_finite_bounded_values` | `ak09918c/proofs.rs` | — | A decoded axis is finite and inside the measuring range of the part. |
| `ak09918c_identity_byte_matches_only_the_pair` | `ak09918c/proofs.rs` | — | The identity byte equals the expected value only when both bytes match. |
| `ak09918c_self_test_judgement_no_panic` | `ak09918c/proofs.rs` | — | The self-test judgement never panics for any bytes. |
| `ak09918c_range_check_no_panic` | `ak09918c/proofs.rs` | — | The range check never panics, and accepts exactly the counts in range. |
| `auav_decode_no_panic` | `auav/proofs.rs` | — | The decode of a data read never panics, and each count is a 24-bit value. |
| `auav_classify_accepts_only_the_good_status` | `auav/proofs.rs` | — | A status byte is ready only when it is the good status of the channel, and busy only when it is the good status with bit 5 set. Each other byte is a fault that keeps the byte. |
| `auav_coefficients_take_each_word_of_table_2` | `auav/proofs.rs` | — | The assembly of the coefficients never panics, and each coefficient comes from its words and bytes of table 2: A to D each from a high and a low word, TC50H and TC50L from the high and the low byte of the ninth word, and Es from the low byte of the tenth word. |
| `auav_saturation_mask_names_each_limit` | `auav/proofs.rs` | — | The saturation mask names the pressure exactly when its count is 0 or 0xFFFFFF, and the temperature exactly when its count is 0 or 0xFFFFFF. |
| `auav_check_accepts_only_bounded_values` | `auav/proofs.rs` | — | The range check never panics, and a sample that passes has a finite temperature and a pressure inside the limits of its channel. |
| `auav_convert_no_panic` | `auav/proofs.rs` | — | The conversion of a data read never panics for any counts and any coefficients. |
| `bmm150_unpack_in_range` | `bmm150/proofs.rs` | — | Unpacking the data registers never panics, and each value stays inside its bit width. |
| `bmm150_trim_refuses_a_zero_divisor` | `bmm150/proofs.rs` | — | Unpacking the trim registers never panics, and gives a trim only when no divisor is zero. |
| `bmm150_check_raw_refuses_overflow_and_zero_rhall` | `bmm150/proofs.rs` | — | A raw sample with an overflow code, the overflow flag or a zero RHALL never passes the check. |
| `bmm150_check_field_accepts_only_bounded_values` | `bmm150/proofs.rs` | — | The field check never panics, and a value that passes is finite and inside the range. |
| `bmm150_self_test_judgement_needs_each_axis` | `bmm150/proofs.rs` | — | The self-test judgement never panics, and passes only when the result bit of each axis is set. |
| `bmm350_decode_no_panic` | `bmm350/proofs.rs` | — | `decode` never panics for any data block, and each channel is inside the 24-bit range. |
| `bmm350_saturation_mask_names_each_limit` | `bmm350/proofs.rs` | — | The format check accepts a channel exactly when it is inside the 21-bit range, and the saturation mask names X exactly when its count is a limit of that range, and sets no bit above bit 3. |
| `bmp388_parse_trimming_matches_the_layout` | `bmp388/proofs.rs` | — | The trimming parse never panics for any 21 bytes, and each 16-bit coefficient is its two bytes, least significant byte first, with the sign of data sheet table 23. |
| `bmp388_scale_is_finite` | `bmp388/proofs.rs` | — | Every scaled coefficient is finite for any 21 bytes, so the compensation never starts from infinity or NaN. |
| `bmp388_trimming_crc_no_panic` | `bmp388/proofs.rs` | 22 | The trimming CRC never panics for any 21 bytes. |
| `bmp388_decode_raw_in_range` | `bmp388/proofs.rs` | — | The raw counts are 24-bit for any six data bytes. |
| `bmp388_range_check_no_panic` | `bmp388/proofs.rs` | — | The range check never panics for any pair of values, and accepts no value that is not finite. |
| `clocksync_map_no_panic` | `clocksync/proofs.rs` | — | Applying the map never panics, whatever the anchor, rate and timestamp. |
| `clocksync_observe_no_panic` | `clocksync/proofs.rs` | 3 | Folding an arbitrary companion timestamp never panics. |
| `clocksync_inertial_observe_no_panic` | `clocksync/proofs.rs` | 3 | The same, at the inertial preset. A separate harness because the bounds are the arithmetic: this config's rate, drift and slew ceilings are two orders above the companion's, and they multiply elapsed time in the envelope, the slew allowance and the fit clamp. Panic-freedom at one set of magnitudes is not panic-freedom at the other. |
| `crsf_unpack_channels_no_panic` | `crsf/proofs.rs` | — | The 11-bit channel unpack never indexes out of bounds for any 22-byte payload — the worst-case read is index 21 (< RC_PAYLOAD_BYTES), the non-obvious bound the bit arithmetic must satisfy. Covers `ticks_to_us` transitively (no overflow). |
| `crsf_decode_no_panic` | `crsf/proofs.rs` | — | `decode` never panics on a full-length frame body: the split, the CRC loop, the frame-type match, the length checks, and the RC-channel unpack are all in-bounds. A 24-byte body is the RC_CHANNELS_PACKED length (type + 22 + crc), so this drives the unpack path too. A fixed length keeps every loop constant-bounded (CBMC cannot bound the streaming `push`, whose `decode(&buf[2..total])` slice length is data-dependent). |
| `crsf_build_fits_and_states_its_length` | `crsf/proofs.rs` | — | The envelope never overruns its buffer and states its own length correctly, for any payload the builders can hand it. The length byte is what a receiver resynchronises on, so a frame that disagrees with it desynchronises the link rather than being dropped. The longest payload the set produces is used, which is the case that would overrun if any of the arithmetic were off by one. |
| `crsf_scaled_frames_fit` | `crsf/proofs.rs` | — | The scaled builders never panic and always fit, for any input including the non-finite ones. This is the property the saturating casts exist to give: an estimate that has diverged, a fix that is nonsense, or a pack reporting an impossible voltage reaches the display as an extreme rather than halting the board or wrapping into a plausible value of the wrong sign. |
| `crsf_wrap_360_is_in_range` | `crsf/proofs.rs` | — | A folded track is a heading: in range for any input, non-finite included, so the unsigned centidegree field never receives something that saturates to a bearing the vehicle is not on. |
| `dps310_unpack_no_panic` | `dps310/proofs.rs` | — | The coefficient unpacking never panics for any 18 bytes. |
| `dps310_unpack_in_range` | `dps310/proofs.rs` | — | Each unpacked coefficient is inside the range of its bit width. |
| `dps310_decode_raw_in_range` | `dps310/proofs.rs` | — | The 24-bit sign extension never panics and stays in range for any six result bytes. |
| `dps310_sign_extend_12_matches_definition` | `dps310/proofs.rs` | — | The sign extension keeps the value of a non-negative field and subtracts 2^BITS from a field with its sign bit set. |
| `dps310_scale_factor_is_positive` | `dps310/proofs.rs` | — | Every oversampling rate has a positive finite scale factor, so the division in the compensation never produces infinity. |
| `dps310_saturation_mask_names_each_limit` | `dps310/proofs.rs` | — | The saturation mask names the pressure exactly when its raw count is a limit of the 24-bit format, and sets no bit above the temperature. |
| `dps310_range_check_no_panic` | `dps310/proofs.rs` | — | The range check never panics for any pair of values, and accepts no value that is not finite. |
| `dronecan_gnss_scalar_no_panic` | `dronecan/messages/proofs.rs` | 9 | The Fix2 bit reader is total: for any payload, bit offset, and width within its documented bound, a read that runs past the end of the payload yields `None` rather than indexing out of bounds, and no shift or accumulation overflows. This is the property the declared-covariance-length path depends on — a corrupt length must not become an out-of-bounds read. |
| `dronecan_id_parse_no_panic` | `dronecan/proofs.rs` | — | Both identifier parsers are total (never panic) for any 29-bit-or-wider u32. |
| `dronecan_message_id_roundtrip` | `dronecan/proofs.rs` | — | Message-identifier round-trip: encoding in-range fields then parsing recovers them. |
| `dronecan_service_id_roundtrip` | `dronecan/proofs.rs` | — | Service-identifier round-trip. |
| `dronecan_ingest_no_panic` | `dronecan/proofs.rs` | 9 | The reassembler never panics / never writes out of its fixed buffer over a sequence of arbitrary frames (each a 29-bit id and 0..=8 data bytes). |
| `dronecan_encode_esc_no_panic` | `dronecan/proofs.rs` | — | The ESC RawCommand packer never panics / never writes past `out` for any setpoints, and reports a byte count within the output buffer. |
| `dronecan_node_getset_request_no_panic` | `dronecan/proofs.rs` | 17 | The GetSet request decoder of a node is total: for any payload of up to 16 bytes it gives a request or `None`, and does not index out of bounds or overflow. |
| `dronecan_node_restart_and_update_requests_no_panic` | `dronecan/proofs.rs` | 9 | The RestartNode and BeginFirmwareUpdate request decoders of a node are total for any payload of up to 8 bytes. |
| `hmc5883l_decode_no_panic` | `hmc5883l/proofs.rs` | — | Decoding six bytes never panics for any bytes at the default gain. |
| `hmc5883l_decode_rejects_saturation` | `hmc5883l/proofs.rs` | — | An axis at a format limit or at the overflow value never gives a sample. |
| `hmc5883l_range_check_no_panic` | `hmc5883l/proofs.rs` | — | The range check never panics, and a count outside the register range never gives a sample. |
| `hmc5883l_decode_gives_finite_values_only` | `hmc5883l/proofs.rs` | — | Decoding at each gain of the part never panics and never gives a value that is not finite. The scale is always the counts per gauss of a gain, so the proof ranges over each gain. |
| `hmc5883l_identity_byte_matches_only_h43` | `hmc5883l/proofs.rs` | — | The identity byte equals the expected value only when all three bytes match. |
| `hts221_calibration_has_distinct_points` | `hts221/proofs.rs` | — | The calibration read never panics, and gives a calibration only when its two output counts of each quantity differ. |
| `hts221_decode_is_finite_and_clipped` | `hts221/proofs.rs` | — | With a calibration of distinct points, the decode never panics, gives a finite temperature, and gives a humidity from 0 to 100 %rH. |
| `hts221_saturation_names_exactly_the_limit_counts` | `hts221/proofs.rs` | — | A channel is saturated exactly when its count is at a limit of the 16-bit format. |
| `i2c_scan_insert_holds_only_seven_bit_addresses` | `i2c_scan/proofs.rs` | — | A set holds an address after its insert exactly when the address is a 7-bit address, and the insert of a value above 0x7F changes nothing. |
| `i2c_scan_compare_of_one_address` | `i2c_scan/proofs.rs` | — | The comparison of one found address with one declared address: the address is missing exactly when it is declared and not found, unexpected exactly when it is found and not declared, and the two agree exactly when both are the same 7-bit address. |
| `icm42670p_convert_no_panic_and_in_range` | `icm42670p/proofs.rs` | — | Converting the data of any 20-byte packet never panics, and each value is finite and inside the full scale of the 20-bit format: ±16 g and ±2000 dps. |
| `icm42670p_raw20_in_range` | `icm42670p/proofs.rs` | — | The 20-bit assembly never panics and gives a value in the 20-bit two's-complement range. |
| `icm42670p_temperature_no_panic_and_in_range` | `icm42670p/proofs.rs` | — | The temperature of any packet is finite and inside the range of the 16-bit field: -231 °C to 281 °C. |
| `icm42670p_parse_fifo_packet_no_panic` | `icm42670p/proofs.rs` | — | Parsing any 20-byte packet never panics. It gives `None` exactly when the header marks an empty FIFO, and a packet only when the header marks a full packet 4: bit 7 clear, and bits 6, 5 and 4 set. |
| `icm42670p_check_range_no_panic` | `icm42670p/proofs.rs` | — | The range check never panics for any packet. A packet that it accepts has each axis strictly inside the limits of its format and a temperature count inside the counts of -40 °C to 85 °C. The proof keeps to the integer counts: the harnesses of `convert` and `temperature_c` prove that each value is finite. |
| `icm42670p_watermark_registers_exact` | `icm42670p/proofs.rs` | — | The watermark registers hold the watermark in packets for each accepted watermark, and the function refuses each other watermark. |
| `icm42670p_validate_packet_no_panic` | `icm42670p/proofs.rs` | — | The integrity check of one packet never panics on a fresh checker, and a packet that it accepts also parses. |
| `icm42670p_check_timestamp_exact` | `icm42670p/proofs.rs` | — | The timestamp check accepts a step from any previous timestamp exactly when the forward step, modulo 2^16, is at most `MAX_TIMESTAMP_DELTA`. It stores the timestamp only when it accepts it. |
| `icm42688p_convert_no_panic_and_in_range` | `icm42688p/proofs.rs` | — | Converting the data of any 20-byte packet of any part never panics, and each value is finite and inside the full scale of the part in the 20-bit format: ±16 g and ±2000 dps, or ±32 g and ±4000 dps on the IIM-42653. |
| `icm42688p_raw20_in_range` | `icm42688p/proofs.rs` | — | The 20-bit assembly never panics and gives a value in the 20-bit two's-complement range. |
| `icm42688p_parse_fifo_packet_no_panic` | `icm42688p/proofs.rs` | — | Parsing any 20-byte packet of any part never panics. It gives no packet exactly when the header marks an empty FIFO (bit 7), and it gives a packet only when the header marks sensor data (bit 6 or bit 5 set). |
| `icm42688p_check_range_no_panic` | `icm42688p/proofs.rs` | — | The range check never panics for any packet, and a packet that it accepts decodes, for any part, to finite values strictly inside the full scale of the part. |
| `icm42688p_saturation_mask_names_each_end` | `icm42688p/proofs.rs` | — | The saturation mask names accel X exactly when its 20-bit value is an end of the valid range, and sets no bit above gyro Z. |
| `icm42688p_watermark_registers_exact` | `icm42688p/proofs.rs` | — | The watermark registers hold the threshold in bytes for each accepted watermark, and the function refuses each other watermark. |
| `icm42688p_validate_packet_no_panic` | `icm42688p/proofs.rs` | — | The integrity check of one packet of any part never panics on a fresh checker, and a packet that it accepts also parses. |
| `icm42688p_identify_exact` | `icm42688p/proofs.rs` | — | `identify` never panics, and gives a part only when the caller accepts it and its WHO_AM_I value is the value read. The WHO_AM_I values of the parts differ, so each value gives at most one part. |
| `icm42688p_afsr_off_keeps_the_low_bits` | `icm42688p/proofs.rs` | — | For any value of INTF_CONFIG1, `afsr_off` gives bits 7:6 = 0b01, which turns AFSR off, and keeps bits 5:0 as the part gave them. |
| `icm45686_parse_fifo_packet_no_panic` | `icm45686/proofs.rs` | — | Parsing any sixteen bytes never panics. It accepts a packet exactly when the header is the accel, gyro and timestamp header and each axis is strictly inside the valid range, and an accepted packet decodes to finite values inside ±32 g and ±4000 dps. |
| `icm45686_saturation_mask_names_each_limit` | `icm45686/proofs.rs` | — | The saturation mask names the accel X axis exactly when its count is an end of the valid range, names the gyro X axis at bit 3, and sets no bit above bit 5. |
| `icp10125_crc8_no_panic` | `icp10125/proofs.rs` | — | The CRC-8 of any two bytes is computed without a panic. |
| `icp10125_check_word_accepts_only_matching_crc` | `icp10125/proofs.rs` | — | A word passes the check exactly when its CRC byte is the CRC-8 of its data bytes. |
| `icp10125_unpack_otp_no_panic` | `icp10125/proofs.rs` | — | The OTP unpacking never panics for any four words. |
| `icp10125_decode_measurement_no_panic` | `icp10125/proofs.rs` | — | The measurement decode never panics, and the pressure count has at most 24 bits. |
| `icp10125_in_range_no_panic` | `icp10125/proofs.rs` | — | The range check never panics, for any pressure and any temperature, including NaN. |
| `icp201xx_convert_no_panic` | `icp201xx/proofs.rs` | — | Decoding any packet never panics, each count is inside the 20-bit format, and the sign of the pressure count is bit 3 of its third byte. |
| `icp201xx_accepted_packet_is_in_range` | `icp201xx/proofs.rs` | — | A packet that the check accepts is inside the range of the part, and no channel of it is saturated. |
| `icp201xx_saturation_mask_names_each_limit` | `icp201xx/proofs.rs` | — | The saturation mask names the pressure exactly when its count is a limit of the format, and sets no bit above bit 1. |
| `iis2mdc_decode_is_finite` | `iis2mdc/proofs.rs` | — | The decode never panics for any result block, and gives finite values within the format. |
| `iis2mdc_saturation_names_exactly_the_limit_counts` | `iis2mdc/proofs.rs` | — | An axis is saturated exactly when its count is at a limit of the 16-bit format. |
| `ilps22qs_decode_no_panic` | `ilps22qs/proofs.rs` | — | The decode never panics for any five result bytes. |
| `ilps22qs_decode_in_range` | `ilps22qs/proofs.rs` | — | The decoded values are finite and inside the range of the counts: 24-bit pressure at 4096 counts per hectopascal, 16-bit temperature at 100 counts per degree. |
| `ilps22qs_pressure_sign_follows_bit_23` | `ilps22qs/proofs.rs` | — | The sign of the pressure follows bit 23 of the count. |
| `ilps22qs_saturation_mask_names_each_limit` | `ilps22qs/proofs.rs` | — | The saturation mask names the pressure exactly when its 24-bit count is at a limit of the format, and the temperature exactly when its 16-bit count is at a limit of the format. |
| `ilps22qs_data_ready_needs_both_bits` | `ilps22qs/proofs.rs` | — | The status byte reports data ready only when both bits are set. |
| `ilps22qs_range_check_no_panic` | `ilps22qs/proofs.rs` | — | The range check never panics for any pair of values. |
| `ilps22qs_range_check_accepts_only_finite_in_range` | `ilps22qs/proofs.rs` | — | The range check accepts only finite values inside the range of the counts. |
| `ina2xx_extract_no_panic` | `ina2xx/proofs.rs` | — | The extraction of a register never panics for any format and any raw value: each shift and each mask works on a fixed-width integer. |
| `ina2xx_extract_is_within_the_width_of_the_format` | `ina2xx/proofs.rs` | — | The value of a register stays inside the range of its width: a 12-bit value in 12 bits, a 20-bit value in 20 bits, and an unsigned value in its unsigned width. |
| `ina2xx_device_id_match_is_the_die_id` | `ina2xx/proofs.rs` | — | A device ID is the identity of a part when the die ID in bits 15 to 4 equals the part number, for any revision in bits 3 to 0. The INA237 has no device ID register and accepts none. |
| `ina2xx_part_tables_are_total_and_consistent` | `ina2xx/proofs.rs` | — | Each part gives its table without a panic, and a part that matches a device ID has a device ID register to read it from. |
| `ina2xx_saturation_mask_has_two_bits` | `ina2xx/proofs.rs` | — | The saturation mask never panics for any calibration and any raw sample, and sets only the bits of the voltage and the current. |
| `ina2xx_check_range_no_panic` | `ina2xx/proofs.rs` | — | The range check never panics for any calibration and any raw sample: each compare works on fixed-width integers, and the absolute value is taken in 64 bits. |
| `ism330dhcx_decode_is_finite` | `ism330dhcx/proofs.rs` | — | The decode never panics for any result block, and gives finite values within the full scale of the counts. |
| `ism330dhcx_saturation_names_exactly_the_limit_counts` | `ism330dhcx/proofs.rs` | — | A channel is saturated exactly when its count is at a limit of the 16-bit format. |
| `ism330dhcx_range_holds_each_rate_inside_the_full_scale` | `ism330dhcx/proofs.rs` | — | The range check accepts a rate only inside ±2000 dps. |
| `ism330dhcx_data_ready_needs_both_bits` | `ism330dhcx/proofs.rs` | — | The status byte reports a sample only when both new-data bits are set. |
| `lps22hh_decode_is_finite_and_signed` | `lps22hh/proofs.rs` | — | The decode never panics, gives finite values, and the pressure count keeps the sign of bit 23. |
| `lps22hh_saturation_and_range_are_apart` | `lps22hh/proofs.rs` | — | A channel is saturated exactly when its count is at a limit of its format, and a value in range is never saturated. |
| `decode_object_never_panics` | `mcp2518fd/proofs.rs` | 73 | The decode of a receive object never panics for any header and any 64 data bytes, and a frame that it gives has the length that its data length code gives. |
| `length_of_is_total` | `mcp2518fd/proofs.rs` | 17 | The map from a data length code to a length is total: each byte gives a length of the CAN FD table, and a classic frame has at most 8 bytes. |
| `dlc_of_and_length_of_agree` | `mcp2518fd/proofs.rs` | 17 | Each length that has a data length code maps back to itself. |
| `instruction_round_trips` | `mcp2518fd/proofs.rs` | — | The instruction header gives back each command and each 12-bit address. |
| `bit_timing_round_trips` | `mcp2518fd/proofs.rs` | — | A bit timing that encodes into C1NBTCFG or C1DBTCFG decodes back to itself, and its arithmetic never panics. |
| `error_state_follows_trec` | `mcp2518fd/proofs.rs` | — | The error state is Configuration exactly when OPMOD reports Configuration mode. In each other mode it is bus-off exactly when TXBO is 1 or TEC is 255, and error active only when no passive bit is set. |
| `object_address_stays_in_the_ram` | `mcp2518fd/proofs.rs` | — | An object address that the user address gives lies wholly in the RAM. |
| `mode_bits_round_trip` | `mcp2518fd/proofs.rs` | — | The mode bits round-trip for each mode. |
| `classic_object_round_trips` | `mcp2518fd/proofs.rs` | 73 | A classic frame with any identifier and any 8 bytes survives the encode of its transmit object and the decode of the object. |
| `written_values_lie_inside_their_masks` | `mcp2518fd/proofs.rs` | 13 | For each plan, the read-back list never panics, and each expected value lies inside its compare mask. A register that holds the written value then always passes the read-back and the health check, whatever the bits that the controller changes by itself. |
| `crc16_never_panics_and_composes` | `mcp2518fd/proofs.rs` | 9 | The SPI CRC never panics for any input of up to 8 bytes, and an update over two parts gives the CRC of the whole. |
| `crc16_matches_the_check_value` | `mcp2518fd/proofs.rs` | 10 | The SPI CRC gives the check value 0xAEE7 of CRC-16 with the polynomial 0x8005, the start value 0xFFFF, no reflection and no final XOR. |
| `crc_header_counts_the_transfer` | `mcp2518fd/proofs.rs` | — | The header of a CRC instruction never panics, and its length field gives back the bytes of the transfer: bytes for a register and 4-byte words for the RAM. |
| `mmc5616wa_assemble_raw_stays_in_twenty_bits` | `mmc5616wa/proofs.rs` | — | The 20-bit assembly stays in range for any bytes. |
| `mmc5616wa_centred_counts_stay_in_range` | `mmc5616wa/proofs.rs` | — | The signed count stays between minus and plus the midpoint for any 20-bit value. |
| `mmc5616wa_decode_is_finite_and_in_range` | `mmc5616wa/proofs.rs` | — | Decoding nine bytes never panics, and each axis is finite and inside the range of the part. |
| `mmc5616wa_decode_temperature_is_in_range` | `mmc5616wa/proofs.rs` | — | The temperature conversion is inside the range of the register. |
| `mmc5616wa_saturation_mask_names_each_limit` | `mmc5616wa/proofs.rs` | — | The saturation mask names the X axis exactly when its raw value is 0 or the highest value of the format, and sets no bit above Z. |
| `mmc5616wa_bandwidth_value_never_resets` | `mmc5616wa/proofs.rs` | — | The bandwidth register value fits the two bandwidth bits and leaves the reset bit clear. |
| `mmc5616wa_range_check_never_panics` | `mmc5616wa/proofs.rs` | — | The range check never panics for any sample, and a sample that it accepts is finite and inside the range. |
| `ms4525do_decode_no_panic` | `ms4525do/proofs.rs` | — | The decode never panics for any four bytes, any output type and any range. |
| `ms4525do_status_is_one_of_four_values` | `ms4525do/proofs.rs` | — | The status is the two top bits of the first byte, and it is one of four values. |
| `ms4525do_stale_or_fault_is_never_fresh` | `ms4525do/proofs.rs` | — | A status other than 0 never gives a sample. |
| `ms4525do_temperature_in_range` | `ms4525do/proofs.rs` | — | The temperature count is 11 bits, so the temperature stays in range. |
| `ms4525do_saturation_mask_names_each_limit` | `ms4525do/proofs.rs` | — | The saturation mask names the pressure exactly when its count is 0 or 16383, and the temperature exactly when its count is 0 or 2047. |
| `ms4525do_range_check_no_panic` | `ms4525do/proofs.rs` | — | The range check never panics for any four bytes, any output type and any range. |
| `resolve_gives_the_highest_common_ability` | `phy/proofs.rs` | — | For each pair of advertisements, the resolved link is an ability of both ends, and no ability of both ends is higher (IEEE 802.3, annex 28B.3). |
| `qmc5883l_decode_no_panic` | `qmc5883l/proofs.rs` | — | Decoding six bytes never panics for any bytes. |
| `qmc5883l_decode_rejects_saturation` | `qmc5883l/proofs.rs` | — | An axis at a limit of the format never gives a sample, and any other input does. |
| `qmc5883l_decode_gives_finite_values_only` | `qmc5883l/proofs.rs` | — | Decoding any bytes never panics, and a sample that it gives holds finite values only. |
| `rm3100_unpack_in_range` | `rm3100/proofs.rs` | — | Unpacking the result registers never panics, and each count is inside the 24-bit format. |
| `rm3100_decode_accepts_only_bounded_values` | `rm3100/proofs.rs` | — | The decode never panics. A sample that it gives is finite and inside ±800 µT on each axis, and a count at a limit of the format never gives a sample. |
| `rm3100_saturation_mask_names_each_axis` | `rm3100/proofs.rs` | — | The saturation mask names exactly the axes whose count is at a limit of the 24-bit format. |
| `rm3100_handshake_check_follows_the_layout` | `rm3100/proofs.rs` | — | HSHAKE passes only with bit 7 clear, bit 3 set, bit 2 clear, and DRC1 and DRC0 set. |
| `rm3100_self_test_judgement_needs_each_axis` | `rm3100/proofs.rs` | — | The self-test judgement passes only with STE set and the OK bit of each axis set. |
| `sdm15_decoder_push_keeps_its_invariant` | `sdm15/proofs.rs` | — | A decoder in any state that holds the invariant, with any content of its buffer, takes one byte of any value with no panic, holds the invariant after it, and gives only a frame with a payload of at most 34 bytes. The new decoder holds the invariant, so by induction this holds for each stream of bytes, at each length of payload up to 34 bytes. |
| `sdm15_decoder_refuses_a_long_length` | `sdm15/proofs.rs` | — | The decoder never gives a frame whose length byte is above the buffer: a header and any length byte above 34 give no frame and count one refused length. |
| `sdm15_scan_sample_only_from_its_frame` | `sdm15/proofs.rs` | — | A scan sample comes only from the command 0x60 with four payload bytes, for any frame of up to 34 bytes. |
| `sdm15_messages_no_panic` | `sdm15/proofs.rs` | — | The device information and the self-test result never panic for any frame of up to 34 bytes. |
| `sdm15_distance_inside_the_ranging_distance` | `sdm15/proofs.rs` | — | The conversion to metres never panics, and a distance that it gives is finite and inside the ranging distance of the part. |

### `lib/exfat`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `boot_sector_validation_never_panics` | `proofs.rs` | 9 | Validating a boot sector cannot panic, whatever the 512 bytes say. |
| `boot_sector_decode_never_panics` | `proofs.rs` | 9 | Decoding a boot sector cannot panic either, including for the sectors that pass validation — the two are separate functions and the second is where the arithmetic is. |
| `directory_entry_decode_never_panics` | `proofs.rs` | — | Every 32-byte directory entry decodes without panicking, whichever of the entry types it claims to be. |
| `entry_type_treats_every_not_in_use_byte_as_free` | `proofs.rs` | — | The entry-type dispatch is total: every byte maps to something, and anything with the in-use bit clear is free. |

### `lib/ota-format`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `ota_decode_manifest_no_panic` | `proofs.rs` | — | `decode_manifest` never panics on any byte buffer and only returns `Some` when the magic matches (it length- and magic-checks before indexing). |
| `ota_manifest_roundtrip` | `proofs.rs` | — | Encoding a total length then decoding it recovers the length exactly. |

### `lib/safe-io`

| Harness | File | Unwind | Property |
| --- | --- | --- | --- |
| `decide_drives_only_a_granted_pin` | `proofs.rs` | 4 | For any grants, sender, operation and payload of up to three bytes: no panic, and the server drives a pin exactly when the operation is a known one, the payload names a port of the server and a pin of that port, and a grant gives that pin to the sender. It then drives that pin to the level of the operation, and replies with `CODE_DONE` (SPH-PORT-040). |
| `the_chip_select_frames_the_transaction` | `proofs.rs` | 3 | For any reply of the GPIO driver and any result of the bus: no panic; an operation reaches the bus only after the chip select went low; when the chip select does not go low, no operation reaches the bus and the error is a chip select fault; when it went low, a request to drive it high follows, also after a bus error; the transaction succeeds only when each part succeeded (SPH-PORT-081, SPH-PORT-082). |
<!-- end verification-scope -->

## F\* deductive proofs

`scripts/prove-fstar.sh` holds the list of the extracted code and of the proved modules. hax also
extracts modules that F\* does not prove, because a proved module uses their types. The table gives
the proved modules only, with each function of the module that has an `ensures` contract. A proved
module with no contract is proved free of panics.

<!-- verification-scope: fstar -->
| Crate | F\* module | Functions with an `ensures` contract |
| --- | --- | --- |
| `kernel/cell` | `Hs_sophron_cell.Seq` | `begin_sequence`, `next_sequence`, `classify`, `complete_sequence`, `begin_push_sequence`, `overwritten`, `position` |
| `kernel/kernel` | `Hs_sophron_kernel.Bundle` | — |
| `kernel/kernel` | `Hs_sophron_kernel.Config` | `Config::task`, `Config::task_mask`, `Config::validate`, `Config::find_error`, `Config::find_task_error`, `Config::task_error`, `Config::check_task`, `mask_below` |
| `kernel/kernel` | `Hs_sophron_kernel.Control` | `Kernel::syscall`, `Kernel::control_call`, `Kernel::complete`, `Kernel::complete_receive`, `Kernel::recv`, `Kernel::post_call`, `Kernel::post`, `Kernel::set_timer`, `Kernel::expire_timers`, `Kernel::expire_timer`, `Kernel::interrupt`, `Kernel::unmask_irq`, `Kernel::mask_owned_irqs` |
| `kernel/kernel` | `Hs_sophron_kernel.Event` | — |
| `kernel/kernel` | `Hs_sophron_kernel.Fault` | `Kernel::fault_task`, `Kernel::stop_task`, `Kernel::stop_move`, `Kernel::privileged_call`, `Kernel::report_fault`, `Kernel::task_state`, `Kernel::self_test`, `Kernel::supervisor_call`, `Kernel::restart`, `without` |
| `kernel/kernel` | `Hs_sophron_kernel.Ipc` | `Kernel::send`, `Kernel::deliver_request`, `Kernel::reply`, `Kernel::release_clients` |
| `kernel/kernel` | `Hs_sophron_kernel.Kernel` | `Kernel::boot_from`, `Kernel::step`, `Kernel::halt`, `Kernel::task`, `Kernel::set_task`, `Kernel::highest`, `Kernel::charge_running`, `Kernel::check_budget`, `Kernel::dispatch`, `Kernel::boot`, `Kernel::decide` |
| `kernel/kernel` | `Hs_sophron_kernel.Period` | `current_start`, `Kernel::charge_period`, `Kernel::set_period`, `Kernel::update_periods` |
| `kernel/kernel` | `Hs_sophron_kernel.Spec` | — |
| `kernel/kernel` | `Hs_sophron_kernel.State` | `Waits::clear`, `Waits::add` |
| `kernel/shim-core` | `Hs_sophron_shim_core.Check` | `contains`, `in_regions` |
| `kernel/shim-core` | `Hs_sophron_shim_core.Sources` | `deliver` |
| `kernel/supervisor` | `Hs_sophron_supervisor` | `decide` |
| `kernel/table` | `Hs_sophron_table.Read` | `task_at`, `irq_at`, `region_at`, `parse_table`, `find_task_defect`, `task_defect`, `read_u8`, `read_array`, `read_u16`, `read_u32`, `read_irq`, `read_region` |
| `kernel/task` | `Hs_sophron_task.Capacity` | — |
| `kernel/watchdog` | `Hs_sophron_watchdog` | `set_anchor`, `check_in`, `tick`, `tick_task`, `with_late`, `earliest` |
<!-- end verification-scope -->

## Fuzz targets

**What it fuzzes** comes from the doc comment of the target. A target uses a crate when its source
names the library of the crate, also when it names only a type or a constant of the crate. A target
also runs code of the crates that a named crate calls. `just fuzz` runs one target.

<!-- verification-scope: fuzz -->
| Target | What it fuzzes | Crates that it uses |
| --- | --- | --- |
| `kernel_steps` | Fuzzes the kernel step function with a valid image table and an arbitrary event sequence. | `kernel/kernel`, `kernel/table`, `kernel/task` |
| `kernel_table_bytes` | Fuzzes `Kernel::load` and the boot step with arbitrary table bytes. | `kernel/kernel`, `kernel/table` |
| `table_parse` | Fuzzes `Table::parse` with arbitrary bytes. | `kernel/table` |
| `nats_receive` | Fuzzes `Client::receive` with arbitrary server bytes cut at arbitrary points. | `lib/nats` |
| `supervisor_decide` | Fuzzes the restart policy with arbitrary fault records, policies and times, and with a sequence of decisions that feeds the history back as the supervisor task does. | `kernel/supervisor`, `kernel/task` |
| `exfat_volume` | Mount and read an arbitrary volume (SPH-LIB-EXFAT-005). | `lib/block-device`, `lib/exfat`, `lib/storage` |
| `ota_receive` | Fuzzes the update image: the image trailer and metadata decoders, and the signature check of a whole image. | `lib/ota-format` |
| `device_frames` | Fuzzes the protocol cores that take bytes from a radio or a bus: the CRSF parser and the DroneCAN transfer reassembly with the request decoders of a DroneCAN node. | `lib/device-cores` |
| `usb_msc_commands` | Fuzzes the bulk-only transport of the USB mass storage class with arbitrary OUT packets from the host. | `lib/usbd-msc` |
| `usb_control` | Fuzzes the USB device stack through its poll function, with a bus that gives arbitrary SETUP and OUT packets on endpoint 0. | `lib/usb-device` |
<!-- end verification-scope -->

## MC/DC measurement

`just mcdc` measures the host tests of these crates:

<!-- verification-scope: mcdc -->
- `kernel/cell`
- `kernel/health`
- `kernel/kernel`
- `kernel/port`
- `kernel/register`
- `kernel/shim-core`
- `kernel/supervisor`
- `kernel/table`
- `kernel/task`
- `kernel/task-rt`
- `kernel/watchdog`
- `targets/arch/armv7m`
- `targets/arch/armv8m`
- `targets/arch/rv32`
- `targets/chip/qemu-an524`
- `targets/chip/qemu-mps2`
- `targets/chip/rp2350`
- `targets/chip/s32k3`
- `targets/chip/stm32h7x3`
- `targets/chip/stm32u5`
- `drivers/st/stm32-i2c`
- `drivers/st/stm32h7-fdcan`
- `drivers/st/stm32h7-gpio`
- `drivers/st/stm32h7-iwdg`
- `drivers/st/stm32h7-spi`
- `lib/command`
- `lib/safe-io`
<!-- end verification-scope -->

## Device cores

A library of device cores holds one module for each device, behind a feature of the crate. A
harness covers the device core whose module holds the harness. A fuzz target covers the device core
whose module it names. The summary gives the F\* proofs and the MC/DC measurement for the whole
crate.

<!-- verification-scope: device-cores -->
| Device core | Crate | What it is | Kani harnesses | Fuzz targets |
| --- | --- | --- | --- | --- |
| `adxl345` | `lib/device-cores` | Analog Devices ADXL345 | 6 | — |
| `ak09918c` | `lib/device-cores` | AKM AK09918C | 6 | — |
| `auav` | `lib/device-cores` | Amphenol All Sensors AUAV | 6 | — |
| `bmm150` | `lib/device-cores` | Bosch BMM150 | 5 | — |
| `bmm350` | `lib/device-cores` | Bosch BMM350 | 2 | — |
| `bmp388` | `lib/device-cores` | Bosch BMP388, BMP390 | 5 | — |
| `clocksync` | `lib/device-cores` | Alignment of a remote clock to the local clock | 3 | — |
| `crsf` | `lib/device-cores` | CRSF | 5 | `device_frames` |
| `dps310` | `lib/device-cores` | Infineon DPS310 | 7 | — |
| `dronecan` | `lib/device-cores` | DroneCAN (UAVCAN v0) | 8 | `device_frames` |
| `dronecan_node` | `lib/device-cores` | The node side of DroneCAN: node status, air data, magnetic field and range out; node information, parameter, restart and firmware update services | — | `device_frames` |
| `fde` | `lib/device-cores` | AES-256-XTS encryption of a block device | — | — |
| `hmc5883l` | `lib/device-cores` | Honeywell HMC5883L | 5 | — |
| `hts221` | `lib/device-cores` | ST HTS221 | 3 | — |
| `i2c_scan` | `lib/device-cores` | Scan of an I2C bus for bring-up, compared with the declared devices | 2 | — |
| `icm42670p` | `lib/device-cores` | TDK ICM-42670-P | 8 | — |
| `icm42688p` | `lib/device-cores` | TDK ICM-42688-P, IIM-42652, IIM-42653 | 9 | — |
| `icm45686` | `lib/device-cores` | TDK ICM-45686 | 2 | — |
| `icp10125` | `lib/device-cores` | TDK ICP-10125 | 5 | — |
| `icp201xx` | `lib/device-cores` | TDK ICP-201xx | 3 | — |
| `iis2mdc` | `lib/device-cores` | ST IIS2MDC | 2 | — |
| `ilps22qs` | `lib/device-cores` | ST ILPS22QS | 7 | — |
| `ina2xx` | `lib/device-cores` | TI INA226, INA228, INA237, INA238 | 6 | — |
| `ism330dhcx` | `lib/device-cores` | ST ISM330DHCX | 4 | — |
| `lps22hh` | `lib/device-cores` | ST LPS22HH | 2 | — |
| `mcp2518fd` | `lib/device-cores` | Microchip MCP2518FD | 13 | — |
| `mmc5616wa` | `lib/device-cores` | MEMSIC MMC5616WA | 7 | — |
| `ms4525do` | `lib/device-cores` | TE MS4525DO | 6 | — |
| `phy` | `lib/device-cores` | Microchip LAN8742A | 1 | — |
| `qmc5883l` | `lib/device-cores` | QST QMC5883L | 3 | — |
| `rm3100` | `lib/device-cores` | PNI RM3100 | 5 | — |
| `sdm15` | `lib/device-cores` | YDLIDAR SDM15 | 5 | — |
| `synth` | `lib/device-cores` | Synthesis of DroneCAN broadcasts and faults for the bench; never in a flight build | — | — |
<!-- end verification-scope -->

## Crates and device cores that no method covers

These crates and device cores have no Kani harness, no proved F\* module, no fuzz target and no
MC/DC measurement. Of the methods of this page, only the host tests can cover them.

<!-- verification-scope: gaps -->
| Crate or device core | Layer | Profile |
| --- | --- | --- |
| `targets/chip/stm32l4` | Chip layer | qm |
| `drivers/arm/cmsdk-uart` | Driver | qm |
| `drivers/arm/pl022-spi` | Driver | qm |
| `drivers/nxp/lpuart` | Driver | qm |
| `drivers/raspberrypi/rp2350-usb` | Driver | qm |
| `drivers/st/stm32h7-dma` | Driver | qm |
| `drivers/st/stm32h7-sdmmc` | Driver | qm |
| `drivers/st/stm32l4-adc` | Driver | qm |
| `drivers/st/stm32l4-bxcan` | Driver | qm |
| `drivers/st/stm32l4-flash` | Driver | qm |
| `drivers/st/stm32l4-usart` | Driver | qm |
| `drivers/synopsys/dwc-eqos` | Driver | qm |
| `drivers/synopsys/dwc2-usb` | Driver | qm |
| `lib/io` | Library | qm |
| `lib/mcap` | Library | qm |
| `lib/net` | Library | qm |
| `lib/rtt` | Library | qm |
| `lib/sd` | Library | qm |
| `lib/usbd-serial` | Library | baseline |
| `tools/build` | Tool | tool |
| `tools/gdb` | Tool | baseline |
| `tools/ha-lint` | Tool | tool |
| `tools/monitor` | Tool | qm |
| `tools/trace` | Tool | baseline |
| `host` | Host port | baseline |
| `fde` of `lib/device-cores` | Device core | qm |
| `synth` of `lib/device-cores` | Device core | qm |
<!-- end verification-scope -->
