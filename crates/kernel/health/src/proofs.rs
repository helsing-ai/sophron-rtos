// @relation(SPH-SUP-031, SPH-SUP-032, SPH-SUP-033, SPH-SUP-034, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the health decisions (HA-PANIC-EVIDENCE). Each harness gives a symbolic
//! entry to each of the 32 task indexes, symbolic policies, a symbolic sender, health word and
//! time.

use crate::{Entry, HealthRecord, PASS, Policies, RECORD_WORDS, Verdict, decide};
use hs_sophron_port::Plain;
use hs_sophron_task::{MAX_TASKS, TaskId, TaskIndex};

fn any_entry() -> Entry {
    Entry {
        word: kani::any(),
        generation: kani::any(),
        time_us: kani::any(),
        failures: kani::any(),
        reported: kani::any(),
    }
}

fn any_record() -> HealthRecord {
    let mut record = HealthRecord::EMPTY;
    for slot in record.entries.iter_mut() {
        *slot = any_entry();
    }
    record
}

/// For every policies, record, sender, health word and time, `decide` does not panic and obeys
/// the policy and the record rule (SPH-SUP-032, SPH-SUP-033). These properties hold:
///
/// - a sender outside the task table, or with no policy, changes nothing and is unlisted;
/// - the verdict is a fault exactly when the sender has the policy `fault` and the word is not a
///   pass; it is recorded exactly when the sender has only the policy `record` and the word is not
///   a pass;
/// - the entry of the sender holds the word, the generation of the sender and the time, and its
///   failure count rises by one, to at most `u32::MAX`, exactly for a failure;
/// - the entry of each other task stays the same.
///
/// (SPH-SUP-031, SPH-SUP-032, SPH-SUP-033, SPH-SUP-034)
/// @relation(SPH-SUP-031, SPH-SUP-032, SPH-SUP-033, SPH-SUP-034, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(33)]
fn decide_obeys_the_policy_and_the_record_rule() {
    let policies = Policies::from_declarations(kani::any(), kani::any());
    let record = any_record();
    let sender = TaskId {
        index: TaskIndex(kani::any()),
        generation: kani::any(),
    };
    let word: u16 = kani::any();
    let now_us: u64 = kani::any();
    let (next, verdict) = decide(&policies, &record, sender, word, now_us);

    let index = usize::from(sender.index.0);
    let bit = if index < MAX_TASKS { 1u32 << index } else { 0 };
    let fault = policies.fault & bit != 0;
    let listed = fault || policies.record & bit != 0;
    if !listed {
        assert_eq!(verdict, Verdict::Unlisted);
        assert_eq!(next, record);
        return;
    }
    let failure = word != PASS;
    assert_eq!(verdict == Verdict::Fault, fault && failure);
    assert_eq!(verdict == Verdict::Recorded, !fault && failure);
    assert_eq!(verdict == Verdict::Passed, !failure);

    let before = record.entries[index];
    let after = next.entries[index];
    assert_eq!(after.word, word);
    assert_eq!(after.generation, sender.generation);
    assert_eq!(after.time_us, now_us);
    assert!(after.reported);
    let expected = if failure {
        before.failures.saturating_add(1)
    } else {
        before.failures
    };
    assert_eq!(after.failures, expected);

    let other: usize = kani::any();
    kani::assume(other < MAX_TASKS && other != index);
    assert_eq!(next.entries[other], record.entries[other]);
}

/// For every record, the words of the record give the same record, so a reader of the cell reads
/// each field that the health task wrote (SPH-SUP-033).
/// @relation(SPH-SUP-033, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(33)]
fn the_record_round_trips_through_its_words() {
    let record = any_record();
    let words: [u32; RECORD_WORDS] = record.to_words();
    assert_eq!(HealthRecord::from_words(&words), record);
}
