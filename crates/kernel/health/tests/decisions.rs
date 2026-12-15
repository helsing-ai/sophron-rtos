// @relation(SPH-SUP-031, SPH-SUP-032, SPH-SUP-033, SPH-SUP-034, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the health decisions: the health word, the policy and the record.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_health::{
    ENTRY_WORDS, Entry, HealthRecord, PASS, Policies, Policy, RECORD_WORDS, Verdict, decide,
    is_pass, record_report, verdict_of,
};
use hs_sophron_port::Plain;
use hs_sophron_task::{MAX_TASKS, TaskId, TaskIndex};

const FAULTING: TaskIndex = TaskIndex(1);
const RECORDING: TaskIndex = TaskIndex(2);
const UNLISTED: TaskIndex = TaskIndex(3);

/// Task 1 has the policy `fault`, task 2 the policy `record`, and task 3 none.
fn policies() -> Policies {
    Policies::from_declarations(1 << 1, 1 << 2)
}

fn sender(index: TaskIndex, generation: u16) -> TaskId {
    TaskId { index, generation }
}

/// @relation(SPH-SUP-031, scope=function, role=Verifies)
#[test]
fn zero_is_a_pass_and_each_other_word_is_a_failure() {
    assert!(is_pass(PASS));
    assert!(is_pass(0));
    for word in [1, 2, 0x7FFF, 0x8000, u16::MAX] {
        assert!(!is_pass(word), "{word}");
    }
}

/// @relation(SPH-SUP-032, scope=function, role=Verifies)
#[test]
fn the_policy_of_a_task_comes_from_the_declarations() {
    let policies = policies();
    assert_eq!(policies.of(FAULTING), Some(Policy::Fault));
    assert_eq!(policies.of(RECORDING), Some(Policy::Record));
    assert_eq!(policies.of(UNLISTED), None);
    assert_eq!(policies.of(TaskIndex(31)), None, "the last index");
    assert_eq!(policies.of(TaskIndex(32)), None, "outside the task table");
    let both = Policies::from_declarations(1 << 4, 1 << 4);
    assert_eq!(both.of(TaskIndex(4)), Some(Policy::Fault));
}

/// An exhaustive match on the verdict, with an assertion against the production function in each
/// arm (HA-LAST-ELSE). A new verdict stops the build of this test until it states the result.
/// @relation(SPH-SUP-032, scope=function, role=Verifies)
#[test]
fn a_failure_is_a_fault_only_for_the_policy_fault() {
    for verdict in [
        Verdict::Passed,
        Verdict::Recorded,
        Verdict::Fault,
        Verdict::Unlisted,
    ] {
        match verdict {
            Verdict::Passed => {
                assert_eq!(verdict_of(Policy::Fault, PASS), verdict);
                assert_eq!(verdict_of(Policy::Record, PASS), verdict);
            }
            Verdict::Recorded => assert_eq!(verdict_of(Policy::Record, 7), verdict),
            Verdict::Fault => assert_eq!(verdict_of(Policy::Fault, 7), verdict),
            Verdict::Unlisted => {
                let (record, found) =
                    decide(&policies(), &HealthRecord::EMPTY, sender(UNLISTED, 0), 7, 1);
                assert_eq!(found, verdict);
                assert_eq!(record, HealthRecord::EMPTY, "the record does not change");
            }
        }
    }
}

/// @relation(SPH-SUP-032, SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn a_failure_of_a_task_with_the_policy_fault_is_a_fault_and_is_recorded() {
    let (record, verdict) = decide(
        &policies(),
        &HealthRecord::EMPTY,
        sender(FAULTING, 3),
        0x42,
        1_000,
    );
    assert_eq!(verdict, Verdict::Fault);
    assert_eq!(
        record.entry(FAULTING),
        Entry {
            word: 0x42,
            generation: 3,
            time_us: 1_000,
            failures: 1,
            reported: true,
        }
    );
}

/// @relation(SPH-SUP-032, SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn a_failure_of_a_task_with_the_policy_record_is_only_recorded() {
    let (record, verdict) = decide(
        &policies(),
        &HealthRecord::EMPTY,
        sender(RECORDING, 0),
        9,
        500,
    );
    assert_eq!(verdict, Verdict::Recorded);
    assert_eq!(record.entry(RECORDING).failures, 1);
    assert_eq!(record.entry(RECORDING).word, 9);
}

/// @relation(SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn the_record_holds_the_last_word_its_time_the_generation_and_the_failures() {
    let mut record = HealthRecord::EMPTY;
    let reports = [(0, 7, 100), (0, PASS, 200), (1, 8, 300), (1, PASS, 400)];
    for (generation, word, now_us) in reports {
        record = record_report(&record, sender(RECORDING, generation), word, now_us);
    }
    assert_eq!(
        record.entry(RECORDING),
        Entry {
            word: PASS,
            generation: 1,
            time_us: 400,
            failures: 2,
            reported: true,
        },
        "a pass keeps the count; a restart keeps the count"
    );
    for (index, entry) in record.entries.iter().enumerate() {
        if index != RECORDING.as_usize() {
            assert_eq!(*entry, Entry::NONE, "task {index} did not report");
        }
    }
}

/// @relation(SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn the_failure_count_stops_at_its_maximum() {
    let mut record = HealthRecord::EMPTY;
    record.entries[RECORDING.as_usize()].failures = u32::MAX - 1;
    record = record_report(&record, sender(RECORDING, 0), 1, 1);
    assert_eq!(record.entry(RECORDING).failures, u32::MAX);
    record = record_report(&record, sender(RECORDING, 0), 1, 2);
    assert_eq!(record.entry(RECORDING).failures, u32::MAX);
}

/// @relation(SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn a_sender_outside_the_task_table_changes_no_entry() {
    let outside = TaskIndex(u8::try_from(MAX_TASKS).unwrap_or(u8::MAX));
    let record = record_report(&HealthRecord::EMPTY, sender(outside, 0), 1, 1);
    assert_eq!(record, HealthRecord::EMPTY);
    assert_eq!(HealthRecord::EMPTY.entry(TaskIndex(255)), Entry::NONE);
}

/// @relation(SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn the_record_round_trips_through_the_words_of_its_cell() {
    let mut record = HealthRecord::EMPTY;
    for index in 0..MAX_TASKS {
        let task = TaskIndex(u8::try_from(index).unwrap());
        let generation = u16::try_from(index).unwrap() * 500 + 7;
        let word = u16::MAX - u16::try_from(index).unwrap();
        record = record_report(
            &record,
            sender(task, generation),
            word,
            u64::MAX - 5 * u64::try_from(index).unwrap(),
        );
    }
    let words = record.to_words();
    assert_eq!(words.len(), RECORD_WORDS);
    assert_eq!(HealthRecord::from_words(&words), record);
    // Entry 2 holds words 10 to 14: the health word and the generation, the time, the failures and
    // the reported flag.
    let entry = record.entry(TaskIndex(2));
    let first = 2 * ENTRY_WORDS;
    assert_eq!(
        words[first],
        u32::from(entry.word) | (u32::from(entry.generation) << 16)
    );
    assert_eq!(words[first + 3], entry.failures);
    assert_eq!(words[first + 4], 1);
}

/// @relation(SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn each_word_pattern_gives_a_record() {
    let words = [u32::MAX; RECORD_WORDS];
    let record = HealthRecord::from_words(&words);
    let entry = record.entry(TaskIndex(31));
    assert_eq!(
        (entry.word, entry.generation, entry.failures, entry.reported),
        (u16::MAX, u16::MAX, u32::MAX, true)
    );
    assert_eq!(entry.time_us, u64::MAX);
}
