// @relation(SPH-PROC-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The machine-checkable rules of the standard.

/// One rule of the standard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// The rule name, for example `HA-NO-MATCH`.
    pub id: &'static str,
    /// What the rule forbids or requires.
    pub summary: &'static str,
}

/// The crate declares its profile.
pub const DECLARE_PROFILE: Rule = Rule {
    id: "HA-PROFILE",
    summary: "`[package.metadata.helsing] profile` shall be \"safety\", \"qm\", \"tool\" or \"baseline\"",
};
/// No `match`.
pub const NO_MATCH: Rule = Rule {
    id: "HA-NO-MATCH",
    summary: "`match` hides decisions from MC/DC instrumentation; use `if let` or `let ... else`",
};
/// No `?`.
pub const NO_TRY: Rule = Rule {
    id: "HA-NO-TRY",
    summary: "`?` is a branch with no coverage record; use `let Ok(v) = r else { return ... }`",
};
/// No closure or function that hides a decision.
pub const NO_HIDDEN_DECISION: Rule = Rule {
    id: "HA-NO-HIDDEN-DECISION",
    summary: "a closure that makes a decision, or a closure or function given to a method that decides with it",
};
/// No closure in Safety code.
pub const NO_CLOSURE: Rule = Rule {
    id: "HA-NO-CLOSURE",
    summary: "Safety code shall not contain a closure; write a named function and a `for` loop",
};
/// No `async`.
pub const NO_ASYNC: Rule = Rule {
    id: "HA-NO-ASYNC",
    summary: "`async` and `.await` put decisions in a state machine that the source does not show",
};
/// No `matches!`.
pub const NO_MATCHES_MACRO: Rule = Rule {
    id: "HA-NO-MATCHES-MACRO",
    summary: "`matches!` expands to a `match`",
};
/// No procedural macro in Safety code.
pub const NO_PROC_MACRO: Rule = Rule {
    id: "HA-NO-PROC-MACRO",
    summary: "Safety code shall not use a procedural macro, except the derive macros of `core`",
};
/// No `assert` family in Safety code.
pub const NO_ASSERT: Rule = Rule {
    id: "HA-NO-ASSERT",
    summary: "the `assert` family is a reachable panic",
};
/// Four conditions or fewer.
pub const MAX_CONDITIONS: Rule = Rule {
    id: "HA-MAX-CONDITIONS",
    summary: "a decision shall combine four conditions or fewer",
};
/// Bounded loops.
pub const BOUNDED_LOOP: Rule = Rule {
    id: "HA-BOUNDED-LOOP",
    summary: "`loop` and `while` need a recorded bound: `// HA-ALLOW(HA-BOUNDED-LOOP): <bound>`",
};
/// Declared arithmetic discipline.
pub const ARITHMETIC_DISCIPLINE: Rule = Rule {
    id: "HA-ARITHMETIC",
    summary: "a Safety crate shall declare `[package.metadata.helsing] arithmetic` as \"proven\", \"total\" or \"trapped\"",
};
/// No `unsafe` outside a budget.
pub const UNSAFE_BUDGET: Rule = Rule {
    id: "HA-UNSAFE-BUDGET",
    summary: "a Safety crate shall forbid `unsafe` code, or deny it and hold exactly the `unsafe_budget` sites, each with a `// SAFETY:` comment",
};
/// No trait objects.
pub const NO_DYN: Rule = Rule {
    id: "HA-NO-DYN",
    summary: "`dyn` hides the call graph from stack and WCET analysis",
};
/// Tests in separate files.
pub const SEPARATE_TESTS: Rule = Rule {
    id: "HA-SEPARATE-TESTS",
    summary: "test code shall be in `<module>/tests.rs`, `<module>/proofs.rs` or `tests/`, declared without `#[path]`",
};
