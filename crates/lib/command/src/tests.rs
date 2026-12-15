// @relation(SPH-LIB-CMD-001, SPH-LIB-CMD-002, SPH-MC-012, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;
use hs_sophron_cell::{Ring, RingRead};
use hs_sophron_port::{Plain, words_of};

/// Six tasks; tasks 1, 2 and 5 are restartable QM tasks.
const LIMITS: Limits = Limits {
    task_count: 6,
    restartable: 0b10_0110,
};

/// @relation(SPH-LIB-CMD-001, scope=function, role=Verifies)
#[test]
fn each_record_is_four_words_and_survives_its_words() {
    assert_eq!(words_of::<CommandRecord, 4>(), 4);
    assert_eq!(words_of::<ReplyRecord, 4>(), 4);
    let record = CommandRecord::new(7, CODE_TASK_STATE, 3);
    assert_eq!(CommandRecord::from_words(&record.to_words()), record);
}

/// @relation(SPH-LIB-CMD-002, scope=function, role=Verifies)
#[test]
fn each_command_of_the_closed_set_is_accepted() {
    let accepted = |code, argument| check(&CommandRecord::new(1, code, argument), &LIMITS);
    assert_eq!(accepted(CODE_PING, 0), Ok(Command::Ping));
    assert_eq!(accepted(CODE_UPTIME, 0), Ok(Command::Uptime));
    assert_eq!(accepted(CODE_TASK_STATE, 0), Ok(Command::TaskState(0)));
    assert_eq!(accepted(CODE_TASK_STATE, 5), Ok(Command::TaskState(5)));
    assert_eq!(accepted(CODE_RESTART, 2), Ok(Command::Restart(2)));
}

/// @relation(SPH-LIB-CMD-002, scope=function, role=Verifies)
#[test]
fn a_record_that_was_changed_after_its_check_word_is_refused() {
    let mut record = CommandRecord::new(9, CODE_RESTART, 1);
    record.argument = 0;
    assert_eq!(check(&record, &LIMITS), Err(Refusal::Check));
    assert_eq!(
        check(&CommandRecord::default(), &LIMITS),
        Err(Refusal::Check),
        "a ring slot of zero words is no command"
    );
}

/// @relation(SPH-LIB-CMD-002, scope=function, role=Verifies)
#[test]
fn an_unknown_code_and_an_argument_out_of_range_are_refused() {
    let refused_with = |code, argument| check(&CommandRecord::new(1, code, argument), &LIMITS);
    assert_eq!(refused_with(0, 0), Err(Refusal::UnknownCode));
    assert_eq!(refused_with(99, 0), Err(Refusal::UnknownCode));
    assert_eq!(refused_with(CODE_PING, 1), Err(Refusal::Argument));
    assert_eq!(refused_with(CODE_UPTIME, 1), Err(Refusal::Argument));
    assert_eq!(refused_with(CODE_TASK_STATE, 6), Err(Refusal::Argument));
    assert_eq!(refused_with(CODE_TASK_STATE, 256), Err(Refusal::Argument));
    assert_eq!(refused_with(CODE_RESTART, 6), Err(Refusal::Argument));
}

/// @relation(SPH-LIB-CMD-002, scope=function, role=Verifies)
#[test]
fn a_restart_of_a_task_that_is_not_a_restartable_qm_task_is_forbidden() {
    for task in [0, 3, 4] {
        assert_eq!(
            check(&CommandRecord::new(1, CODE_RESTART, task), &LIMITS),
            Err(Refusal::Forbidden),
            "task {task}"
        );
    }
}

/// @relation(SPH-LIB-CMD-001, scope=function, role=Verifies)
#[test]
fn a_refusal_reply_repeats_the_sequence_and_gives_the_reason() {
    let record = CommandRecord::new(42, CODE_RESTART, 0);
    let reply = refused(&record, Refusal::Forbidden);
    assert_eq!(reply.sequence, 42);
    assert_eq!(reply.result, 4);
    let codes = [
        Refusal::Check.code(),
        Refusal::UnknownCode.code(),
        Refusal::Argument.code(),
        Refusal::Forbidden.code(),
    ];
    assert_eq!(codes, [1, 2, 3, 4]);
    assert!(!codes.contains(&RESULT_DONE));
}

/// One field of a command record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Sequence,
    Code,
    Argument,
    Check,
}

/// Gives `record` with `field` changed by `bit`, and the other fields as they were.
fn with_changed(record: CommandRecord, field: Field, bit: u32) -> CommandRecord {
    let mut changed = record;
    match field {
        Field::Sequence => changed.sequence ^= bit,
        Field::Code => changed.code ^= bit,
        Field::Argument => changed.argument ^= bit,
        Field::Check => changed.check ^= bit,
    }
    changed
}

/// The server acts only on a record that `check` accepts, so `check` reads each field of each
/// entry: a change of one bit of one field of an accepted record, which a writer on the other core
/// can make, gives a refusal (SPH-MC-012).
/// @relation(SPH-MC-012, SPH-LIB-CMD-002, scope=function, role=Verifies)
#[test]
fn a_change_of_any_one_field_of_an_accepted_record_is_refused() {
    let accepted = [
        CommandRecord::new(0, CODE_PING, 0),
        CommandRecord::new(u32::MAX, CODE_UPTIME, 0),
        CommandRecord::new(7, CODE_TASK_STATE, 5),
        CommandRecord::new(8, CODE_RESTART, 2),
    ];
    let fields = [Field::Sequence, Field::Code, Field::Argument, Field::Check];
    for record in accepted {
        assert!(check(&record, &LIMITS).is_ok(), "{record:?} is accepted");
        for field in fields {
            for shift in 0..32 {
                let changed = with_changed(record, field, 1 << shift);
                let result = check(&changed, &LIMITS);
                assert!(
                    result.is_err(),
                    "{field:?} bit {shift} of {record:?} gives {result:?}"
                );
            }
        }
    }
}

/// What a server does with one read of the ring: nothing when the ring holds no new entry, else
/// the result of the check of the entry. The server acts only on `Ok`.
fn serve_one(
    reader: &mut hs_sophron_cell::RingReader<'_, CommandRecord, 4, 4>,
) -> Option<Result<Command, Refusal>> {
    let read = reader.read();
    match read {
        RingRead::Value(record) => Some(check(&record, &LIMITS)),
        RingRead::Empty | RingRead::Retry => None,
    }
}

/// The server reads the ring of the other core without blocking: a read of a ring that holds no new
/// entry returns at once with no entry, and each entry that the other core wrote reaches the check
/// before the server acts on it (SPH-MC-012).
/// @relation(SPH-MC-012, scope=function, role=Verifies)
#[test]
fn the_server_reads_the_ring_without_blocking_and_checks_each_entry() {
    let ring: Ring<CommandRecord, 4, 4> = Ring::new();
    let mut writer = ring.writer();
    let mut reader = ring.reader();
    assert_eq!(serve_one(&mut reader), None, "an empty ring gives no entry");
    let mut forged = CommandRecord::new(3, CODE_RESTART, 0);
    forged.argument = 1;
    let entries = [
        CommandRecord::new(1, CODE_PING, 0),
        forged,
        CommandRecord::new(4, CODE_RESTART, 3),
        CommandRecord::default(),
    ];
    for entry in &entries {
        writer.push(entry);
    }
    let results: Vec<_> = (0..entries.len()).map(|_| serve_one(&mut reader)).collect();
    assert_eq!(
        results,
        [
            Some(Ok(Command::Ping)),
            Some(Err(Refusal::Check)),
            Some(Err(Refusal::Forbidden)),
            Some(Err(Refusal::Check)),
        ],
        "each entry is checked, and only the first is acted on"
    );
    assert_eq!(
        serve_one(&mut reader),
        None,
        "the read after the last entry returns at once"
    );
}
