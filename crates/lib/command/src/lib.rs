// @relation(SPH-LIB-CMD-001, SPH-LIB-CMD-002, SPH-MC-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Command and reply records between cores, and the total check of a command on the safety core.
//!
//! A task on another core writes a [`CommandRecord`] into a ring that a server on the safety core
//! reads. The other core can write each byte of the ring (SPH-MC-013), so the server acts on a record
//! only when [`check`] accepts it, and [`check`] gives a closed set of commands (SPH-LIB-CMD-002).
//! Neither record holds text, so the server parses nothing (SPH-LIB-CMD-001).
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]

hs_sophron_port::plain_struct! {
    /// A command from another core: four words (SPH-LIB-CMD-001).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub struct CommandRecord {
        /// The sequence number, which the reply repeats.
        pub sequence: u32,
        /// The command code: one of the `CODE_` constants.
        pub code: u32,
        /// The argument of the command.
        pub argument: u32,
        /// The check word over the other fields: see [`check_word`].
        pub check: u32,
    }
}

hs_sophron_port::plain_struct! {
    /// The reply of the server to a command: four words (SPH-LIB-CMD-001).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub struct ReplyRecord {
        /// The sequence number of the command.
        pub sequence: u32,
        /// The result: [`RESULT_DONE`], or the code of a [`Refusal`].
        pub result: u32,
        /// The first value of the reply.
        pub first: u32,
        /// The second value of the reply.
        pub second: u32,
    }
}

/// Command code: answer with no values.
pub const CODE_PING: u32 = 1;
/// Command code: answer with the time of the safety core in microseconds, low word first.
pub const CODE_UPTIME: u32 = 2;
/// Command code: answer with the state of the task of the argument.
pub const CODE_TASK_STATE: u32 = 3;
/// Command code: restart the QM task of the argument.
pub const CODE_RESTART: u32 = 4;

/// The result of a command that the server carried out.
pub const RESULT_DONE: u32 = 0;

/// The constant of the check word, so that a record of zero words does not pass the check.
const CHECK_CONSTANT: u32 = 0x4e4d_4344;

/// The facts of the safety core that the check reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The number of tasks of the safety core.
    pub task_count: u8,
    /// Bit `n` set: task `n` of the safety core is a QM task that a command may restart.
    pub restartable: u32,
}

/// A command that the check accepted (SPH-LIB-CMD-002).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Answer with no values.
    Ping,
    /// Answer with the time of the safety core.
    Uptime,
    /// Answer with the state of the task.
    TaskState(u8),
    /// Restart the QM task.
    Restart(u8),
}

/// The reason why the check refused a record (SPH-LIB-CMD-002).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The check word does not match the other fields: a record that the writer did not complete,
    /// or a forged one.
    Check,
    /// The command code is not in the closed set.
    UnknownCode,
    /// The argument is outside the range of its command.
    Argument,
    /// The command would restart a task that is not a restartable QM task of the safety core.
    Forbidden,
}

impl Refusal {
    /// The result code of the refusal in a reply: 1 to 4.
    pub const fn code(self) -> u32 {
        if let Refusal::Check = self {
            return 1;
        }
        if let Refusal::UnknownCode = self {
            return 2;
        }
        if let Refusal::Argument = self {
            return 3;
        }
        4
    }
}

/// Gives the check word of the fields of a command (SPH-LIB-CMD-001).
pub const fn check_word(sequence: u32, code: u32, argument: u32) -> u32 {
    sequence.rotate_left(7) ^ code.rotate_left(19) ^ argument ^ CHECK_CONSTANT
}

impl CommandRecord {
    /// Gives the record of a command, with its check word. The sender on the other core builds each
    /// record with this function.
    pub const fn new(sequence: u32, code: u32, argument: u32) -> CommandRecord {
        CommandRecord {
            sequence,
            code,
            argument,
            check: check_word(sequence, code, argument),
        }
    }
}

/// Gives the task index of an argument, or `None` for an argument that names no task of `limits`.
fn task_of(argument: u32, limits: &Limits) -> Option<u8> {
    let Ok(task) = u8::try_from(argument) else {
        return None;
    };
    if task >= limits.task_count {
        return None;
    }
    Some(task)
}

/// Classifies a command record as one command of the closed set, or as refused with the reason
/// (SPH-LIB-CMD-002). The function is total: it gives a result for each record.
pub fn check(record: &CommandRecord, limits: &Limits) -> Result<Command, Refusal> {
    if record.check != check_word(record.sequence, record.code, record.argument) {
        return Err(Refusal::Check);
    }
    let no_argument = record.argument == 0;
    if record.code == CODE_PING {
        return if no_argument {
            Ok(Command::Ping)
        } else {
            Err(Refusal::Argument)
        };
    }
    if record.code == CODE_UPTIME {
        return if no_argument {
            Ok(Command::Uptime)
        } else {
            Err(Refusal::Argument)
        };
    }
    if record.code == CODE_TASK_STATE {
        let Some(task) = task_of(record.argument, limits) else {
            return Err(Refusal::Argument);
        };
        return Ok(Command::TaskState(task));
    }
    if record.code == CODE_RESTART {
        let Some(task) = task_of(record.argument, limits) else {
            return Err(Refusal::Argument);
        };
        let restartable = 1_u32.checked_shl(u32::from(task)).unwrap_or(0) & limits.restartable;
        if restartable == 0 {
            return Err(Refusal::Forbidden);
        }
        return Ok(Command::Restart(task));
    }
    Err(Refusal::UnknownCode)
}

/// Gives the reply record of a refusal.
pub const fn refused(record: &CommandRecord, refusal: Refusal) -> ReplyRecord {
    ReplyRecord {
        sequence: record.sequence,
        result: refusal.code(),
        first: 0,
        second: 0,
    }
}

#[cfg(test)]
mod tests;

#[cfg(kani)]
mod proofs;
