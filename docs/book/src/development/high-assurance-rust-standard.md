<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Sophron High-Assurance Rust Coding Standard

Status: Draft for review.

This standard adds rules to a set of base rules for Rust code that is part of a
functional-safety claim, or that a tool qualification depends on. It also
changes some base rules for that code.

The glossary of this book defines the terms of this standard, for example
WCET, MC/DC, SIL and DAL.

## 1. Base documents

These documents are the base. Every rule in them applies, except where
section 9 of this standard records a deviation.

- **The base rules** in the table below. The rules have the prefix `H-`, for
  example `H-EXPECT`. Each rule applies to all Rust code.
- **The general practices** in the table below. They have no prefix, and the
  standard cites them by name.
- **Rust API Guidelines** (`rust-lang.github.io/api-guidelines`).
- **The Rust tools.** Code passes `cargo clippy` at the default lints or
  higher, `cargo doc` and `cargo fmt` at the default settings.

| Base rule | Statement |
| --- | --- |
| `H-PANICS-SIGNAL-BUGS` | A panic signals a bug, not an expected failure. Code reports an expected failure as an error value. |
| `H-EXPECT` | Outside a test, code uses `.expect()` with a message, not `.unwrap()`. |
| `H-GOOD-ERRORS` | An error type is an enumeration when the caller acts on the variant, and an opaque report otherwise. |
| `H-CONTEXT` | An error carries the context that a reader needs to find the cause. |
| `H-CORRECT-INDEXING` | Direct indexing is permitted only where the index is in bounds by construction. |
| `H-ENCODE-INVARIANTS` | An invariant is encoded in a type, not in a comment. |
| `H-PREFER-PACKAGE-DEPS` | Code uses an existing package for a common need, in preference to its own implementation. |
| `H-TEST-NO-PREFIX` | The name of a test function does not start with `test_`. |
| `H-CRATE-PREFIX` | Each package name starts with `hs-`. A `[[bin]]` target can have another name. |
| `H-YAML-SERDE` | YAML uses `yaml_serde`. The crates `serde_yaml`, `serde_yml` and `serde_norway` are not used. |

| General practice | Statement |
| --- | --- |
| Global variables | Code holds no global mutable variable. |
| Dependency injection | A function gets the objects that it uses as parameters. It does not look them up. |
| Use YAML | Configuration that a person writes is YAML. |
| Early return | A function returns early from a guard at its start, or returns by case from the end of each branch. |

The rules of this standard have the prefix `HA-` and a name, for example
`HA-NO-MATCH`. Each rule gives:

- **Applies to**: the profiles that the rule applies to (section 2).
- **Enforcement**: the mechanism that checks the rule. "Review" means that no
  tool checks the rule. A Review rule goes on the merge request checklist.
- **Base rule**: the `H-` rule that the `HA-` rule changes, if there is one.
- **Rationale**: the reason for the rule, where the reason is not obvious.

## 2. Profiles

A profile is a property of a crate. Each crate declares one profile.

| Profile    | Use                                                                    |
| ---------- | ---------------------------------------------------------------------- |
| `Baseline` | Code that goes into no product executable: a host port, a demonstration. |
| `QM`       | Code that goes into a product executable but not into a safety function. |
| `Tool`     | A tool whose result a safety argument uses, for example a static analyser. |
| `Safety`   | Code that goes into a safety-related executable.                       |

The `Baseline` and `QM` profiles obey the base rules. The `QM` profile also
keeps its tests in separate files (HA-SEPARATE-TESTS).

The `Tool` profile takes the control-flow, structure and test rules of the
`Safety` profile. It does not take the resource rules, because a tool runs on
a host with an allocator and an operating system. A panic in a `Tool` crate
gives a non-zero exit status, and the tool reports a failure. That is a safe
result for a tool, so `Tool` crates keep the base panic rules.

The `Safety` profile is written for the most stringent integrity level that
the project targets: SIL 3 under IEC 61508, and DAL B under DO-178C. Code for a
lower level obeys the same profile. A project that targets a lower level can
record a project deviation from a rule (section 9.2). The standard does not
give a separate profile for each level, because a rule that is not in the
standard cannot be applied when a component moves to a higher level.

**HA-PROFILE: Declare the profile.**
Each crate shall declare its profile in its `Cargo.toml`:

```toml
[package.metadata.helsing]
profile = "safety"   # or "qm", "tool" or "baseline"
```

- Applies to: all. A crate with no declaration is a violation.
- Enforcement: the build-time lint (section 10) reads the declaration.
  A crate with the `Safety` or `Tool` profile shall run the lint. A
  repository test checks that each crate declares a profile.

## 3. Tools and configuration

**HA-LINT-POLICY: The lint policy is in the repository.**
The lint levels shall be in the `[workspace.lints]` and `[lints]` tables of
`Cargo.toml`. The lint settings, for example the thresholds of HA-SIZE, shall
be in `clippy.toml`. CI shall not set a lint level only on its command line.

- Applies to: all.
- Enforcement: Inspection.

**HA-WARNINGS-STOP: Warnings stop the merge.**
`cargo clippy --all-targets --all-features -- -D warnings`, `cargo fmt --check`
and `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` shall run on each merge
request, and a warning shall stop the merge.

- Applies to: all.
- Enforcement: CI job.
- Base rule: Tools. The base gives a choice between code-quality reports and
  `-D warnings`. This rule removes the choice. HA-TOOLCHAIN controls the risk
  that the base names.
- Rationale: an assessor reads the documentation as part of the code. One rule
  for all output is simpler to show than a rule for each kind.

**HA-TOOLCHAIN: Use the registered toolchain.**
The toolchain that builds and tests the code shall be the toolchain that the
tool register of the project names. The tool register shall state the release,
the commit hash and the host of the compiler. Each CI job that builds or tests
the code shall compare the output of `rustc -Vv` with the register, and a
difference shall stop the job. A toolchain change shall be its own merge
request.

- Applies to: Safety, Tool.
- Enforcement: CI job.
- Rationale: a pin in `rust-toolchain.toml` or in a Nix flake states the intent.
  It does not stop a CI image that has a different compiler. The comparison
  shows the compiler that ran, and it works the same for each way to supply the
  toolchain.

**HA-SCREEN-DEPS: Screen the dependencies.**
`cargo deny check` shall run on each merge request, with `deny.toml` in the
repository, and a violation shall stop the merge.

- Applies to: all.
- Enforcement: CI job.

**HA-QUALIFIED-DEPS: A safety crate has no unqualified dependency.**
A `Safety` crate shall depend only on `core`, on other `Safety` crates of the
same repository, and on crates that are qualified as pre-existing software
elements (IEC 61508-3 clause 7.4.2.12 and Annex D).

- Applies to: Safety.
- Enforcement: a repository test reads the declared profile of each
  dependency. A path dependency shall declare the `Safety` profile. A
  registry dependency shall be on the list of pre-existing software elements
  for `Safety` crates, which mirrors the pre-existing software register.

**HA-NO-PROC-MACRO: No procedural macros.**
`Safety` code shall not use a procedural macro, except the derive macros of
`core`.

- Applies to: Safety.
- Enforcement: HA-QUALIFIED-DEPS; build-time lint.
- Rationale: a procedural macro is a program that runs in the compiler and
  writes code that the reviewer does not see. It is a tool that needs
  qualification (IEC 61508-3 clause 7.4.4). The derive macros of `core` come
  with the compiler, which HA-TOOLCHAIN registers.
- Note: code that only a verification build compiles, under `cfg(test)`,
  `cfg(kani)` or `cfg(hax)`, goes into no executable. The rule does not apply
  to it, so a proof can use `kani::Arbitrary` or a `hax_lib` contract.

**HA-LOCK-FILE: Commit the lock file, and build with it.**
`Cargo.lock` shall be in the repository, also for a library. Each build and
test of the repository shall use `--locked`. A dependency of a `Safety` crate
that is not in the same repository shall have an exact version requirement
(`=x.y.z`) in `Cargo.toml`.

- Applies to: Safety, Tool.
- Enforcement: Inspection of the CI jobs and of `Cargo.toml`.
- Note: Cargo ignores the lock file of a library when another workspace
  depends on it. The lock file of a library fixes the versions of its own
  verification evidence. The lock file of the workspace that builds the
  executable fixes the versions in the executable.

## 4. Panics and errors

**HA-NO-PANIC: No reachable panic.**
`Safety` code shall contain no reachable panic. This includes `panic!`,
`assert!`, `assert_eq!`, `debug_assert!`, `unreachable!`, `todo!`,
`unimplemented!`, `.unwrap()`, `.expect()`, direct indexing, slicing,
arithmetic overflow and division by zero.

- Applies to: Safety.
- Enforcement: clippy (`panic`, `unwrap_used`, `expect_used`,
  `indexing_slicing`, `arithmetic_side_effects`, `todo`, `unimplemented`,
  `unreachable`) at `deny`; the build-time lint for the `assert` family.
- Base rule: `H-PANICS-SIGNAL-BUGS`, `H-EXPECT`, `H-CORRECT-INDEXING`.
  Section 9 records the deviation.
- Site allowance: where an index is in bounds by construction and the fallible
  form would add a branch that no input can reach, one expression may carry
  `#[allow(clippy::indexing_slicing, reason = "...")]`. The reason shall state
  the argument that bounds the index. A test or a proof harness shall cover the
  expression. A branch that no input can reach cannot get structural coverage,
  so the allowance is preferred to it.
- Rationale: a panic is not a fault response. It stops every function of the
  executable at a point that no designer chose. Each failure that the
  code can detect shall go to an error path that the design states and that a
  test executes. HA-PANIC-HANDLER covers a defect that the code cannot detect.

**HA-PANIC-EVIDENCE: Show panic freedom with evidence.**
The absence of reachable panics shall be shown by a proof harness, by a
link-time construction that fails the build when a panic is reachable, or by a
deductive proof. The lint settings of HA-NO-PANIC are not evidence.

- Applies to: Safety.
- Enforcement: Kani harness or proof, published as a verification record.

**HA-PANIC-HANDLER: The panic handler commands the safe state.**
A `Safety` executable shall provide a `#[panic_handler]` that commands the safe
state and does not return. The handler shall not allocate and shall not format.
A test on the target shall cause a panic and show that the safe state follows.

- Applies to: Safety.
- Enforcement: Inspection of the handler; the test.
- Rationale: HA-NO-PANIC and HA-PANIC-EVIDENCE remove each panic that the
  analysis finds. The handler is the response to a panic that the analysis did
  not find, for example a compiler defect.

**HA-ERRORS: Error types do not allocate.**
`Safety` code shall report a failure with an error type that needs no
allocator. Each failure that the caller handles in a different way shall have
a different value. An error type can be an enumeration, or a fixed-size
structure that holds context for diagnosis.

- Applies to: Safety.
- Enforcement: HA-QUALIFIED-DEPS and HA-NO-ALLOC remove `eyre` and `anyhow`;
  Review.
- Base rule: `H-GOOD-ERRORS`, `H-CONTEXT`.

## 5. Control flow for MC/DC analysis

Structural coverage is valid only when each decision in the source is a
decision in the instrumented executable. These targets apply:

- IEC 61508-3 Table B.2 rates 100 % branch coverage (row 7c) highly
  recommended at SIL 3 and SIL 4. It rates 100 % MC/DC (row 7d) recommended at
  SIL 1 to SIL 3, and highly recommended at SIL 4.
- DO-178C Table A-7 requires statement coverage at DAL A, B and C (objective
  7), decision coverage at DAL A and B (objective 6), and MC/DC at DAL A
  (objective 5). At DAL A it also requires the verification of code that the
  compiler adds and that cannot be traced to the source (objective 9).
- A DO-178C decision is each Boolean expression, also one that is not in a
  branch statement. Decision coverage is therefore not the same as branch
  coverage. HA-NAMED-CONDITIONS gives such expressions, for example
  `let both = a && b;`, and Table 1 shows that they have a record.

Table 1 shows what the LLVM instrumentation records for each construct. Some
constructs give no branch record. Their decisions are then not in the branch
coverage, the decision coverage or the MC/DC figure, and a high figure can hide
an outcome that no test executed. The rules in this section remove those
constructs. They are necessary for branch coverage at SIL 3 and for decision
coverage at DAL B. They are also necessary for MC/DC at SIL 4 and DAL A.

At DAL A, each construct that makes the compiler add a decision that the source
does not show also adds to the object-code verification of objective 9. A
`match` on a pattern, a `?`, a combinator from `core`, an `async` state machine,
a bounds check and an overflow check are such constructs. The rules of
sections 4 and 5 remove them from the source, so that the code that the
compiler adds stays small.

Table 1. LLVM coverage records for each construct (verified with
`nightly-2025-06-01` and `cargo llvm-cov --mcdc`).

| Construct                                   | Branch record | MC/DC record             |
| ------------------------------------------- | ------------- | ------------------------ |
| `if a { .. }`                               | Yes           | No (one condition)       |
| `if a && b { .. }`, `a \|\| b`              | Yes           | Yes                      |
| `let both = a && b; if both { .. }`         | Yes           | Yes, at the `let`        |
| `if let Some(v) = x { .. }`                 | Yes           | No (one condition)       |
| `let Some(v) = x else { return .. };`       | Yes           | No (one condition)       |
| `if let A(v) = e && ok { .. }`              | Yes           | Yes                      |
| `while i < n { .. }`                        | Yes           | No (one condition)       |
| `match e { .. }`                            | **No**        | **No**                   |
| `match (a, b) { (true, true) => .. }`       | **No**        | **No**                   |
| `x?`                                        | **No**        | **No**                   |
| `matches!(e, A \| B)`                       | **No**        | **No**                   |
| `x.map(..).unwrap_or(..)` and other combinators | **No**    | **No**                   |

A `match` shows only region counts. A region count shows an arm that no test
executed. It does not show which decision outcome the arm belongs to, and it
gives no condition obligation.

The Rust project removed the MC/DC instrumentation from the compiler in late
2025. The Rust project goal "Implement and Maintain MC/DC Coverage Support"
(2026) re-implements it for boolean expressions first. Its owner, AdaCore,
plans to tell customers to avoid pattern matching in the first offering.
Zaeske et al., "Toward Modified Condition/Decision Coverage of Rust" (Journal
of Aerospace Information Systems 22(10), 2025), shows that a pattern can hold
many conditions, and that MC/DC is not satisfied when a test only shows that
the pattern matched. That paper also treats `?` as a nested `match`.

The rules in this section stay until a coverage tool for the registered
toolchain records each decision of a pattern, and each condition of it for
MC/DC.

**HA-NO-MATCH: Do not use `match`.**
`Safety` and `Tool` code shall not contain a `match` expression. Use `if`,
`if let` or `let … else`.

- Applies to: Safety, Tool.
- Enforcement: build-time lint.
- Rationale: no tool for the registered toolchain records the decisions of a
  `match` (Table 1). Its outcomes are not in the branch coverage or the decision
  coverage. Without a record, the coverage of a `match` is a claim that no tool
  measured.
- Note: a `match` checks that it covers each variant. An `if let` chain does
  not. HA-LAST-ELSE controls this loss.

**HA-LAST-ELSE: The last branch of a variant chain is a failure path.**
When an `if let` chain discriminates the variants of an enumeration, the last
`else` shall return an error or command the safe state. It shall not take the
action of a valid variant. Each enumeration that a chain discriminates shall
have a test that executes each variant.

Recommended: write that test as an exhaustive `match` in the test file, with an
assertion against the production function in each arm. A new variant then
stops the test build until the test states the expected result, and the test
shows that the implementation handles that variant. Test code is not measured
for MC/DC, so HA-NO-MATCH does not apply to it.

- Applies to: Safety, Tool.
- Enforcement: Review; entry-point and branch coverage.

**HA-NO-TRY: Do not use `?`.**
`Safety` and `Tool` code shall not use the `?` operator. Use
`let Ok(value) = result else { return Err(..) };`.

- Applies to: Safety, Tool.
- Enforcement: build-time lint.
- Rationale: `?` is an early return, but the compiler lowers it to a `match`.
  The instrumentation gives it no branch record (Table 1), so no report shows
  whether a test executed the error path. The `let … else` form gives the same
  control flow with a branch record.

**HA-NO-CLOSURE: Do not use closures in Safety code.**
`Safety` code shall not contain a closure. Write a named function, and use a
`for` loop in place of an iterator adaptor.

- Applies to: Safety.
- Enforcement: build-time lint.
- Rationale: a closure that hides a decision can reach a deciding method by a
  path that no lint follows, for example through a variable or a generic
  parameter. When the rule bans each closure, it removes the path, and the
  lint needs no list of deciding methods. HA-NO-HIDDEN-DECISION gives the
  reason for the decisions.

**HA-NO-HIDDEN-DECISION: Do not give a closure or a function to a method that decides with it.**
`Safety` and `Tool` code shall not give a closure or a function to a method
that makes a decision with it. `Tool` code shall also not contain a closure
that makes a decision. This removes the combinators of `Option` and `Result`,
for example `map`, `and_then`, `is_some_and` and `unwrap_or_else`. It also
removes the iterator adaptors and the slice methods that decide with their
argument, for example `filter`, `find`, `any`, `position`, `retain`, `sort_by`
and `binary_search_by`. The rule applies to a named function in the same way
as to a closure: `x.is_some_and(is_safety)` is a violation. A closure or a
function that makes no decision, given to a method that makes no decision
with it, is permitted, for example `fold`, `for_each` or a `*_by_key` method.

- Applies to: Safety, Tool.
- Enforcement: build-time lint. A syntactic lint cannot see the type of
  the receiver or of the argument. It flags each closure that makes a
  decision, and each closure or path given as the last argument to a method
  with the name of a deciding method of `Option`, `Result`, `Iterator` or a
  slice. That includes `map`, which decides on an `Option` but not on an
  iterator (section 12). A type-aware lint (section 10) flags only the
  arguments that this rule names.
- Rationale: a combinator puts the decision in a generic function of `core`.
  The coverage record of that decision belongs to `core`, not to the code that
  calls it, so no report shows whether the tests of the calling code executed
  both outcomes. A named function hides the decision in the same way as a
  closure. Write the decision as `if let`, `let … else` or a `for` loop.

**HA-NO-ASYNC: Do not use `async`.**
`Safety` and `Tool` code shall not contain an `async` function, an `async`
block, an `async` closure or `.await`.

- Applies to: Safety, Tool.
- Enforcement: build-time lint.
- Rationale: the compiler changes an `async` body into a state machine. Each
  `.await` is a decision point in that state machine, and the source holds no
  decision for it. The order of execution depends on the executor. The stack
  and the WCET analysis cannot see a task boundary that the executor chooses.

**HA-NO-MATCHES-MACRO: Do not use `matches!`.**
`Safety` and `Tool` code shall not use `matches!`.

- Applies to: Safety, Tool.
- Enforcement: build-time lint.
- Rationale: `matches!` expands to a `match` (HA-NO-MATCH).

**HA-LOCAL-MACRO: A macro is local and necessary.**
`Safety` code shall use a `macro_rules!` macro only when a function, a generic
or a constant cannot do the same work. The macro shall be defined in the same
repository.

- Applies to: Safety.
- Enforcement: Review.
- Rationale: a reviewer reads the call, not the expansion. A function keeps
  each decision in the source that the coverage measures.

**HA-MACRO-EXPANSION: The rules apply to the expansion.**
Each rule of this standard applies to the code that a macro of the repository
expands to, and to the arguments of each macro call. A merge request that adds
or changes a macro in `Safety` or `Tool` code shall attach the expansion for
review.

- Applies to: Safety, Tool.
- Enforcement: build-time lint on the macro body and the call arguments;
  Review of the expansion.
- Rationale: HA-NO-MATCHES-MACRO applies this principle to one macro of
  `core`. A macro of the repository can expand to each construct that this
  standard forbids, for example `match`, `.unwrap()`, `as` or `unsafe`.
- Note: as for HA-NO-PROC-MACRO, the rule does not apply to code that only a
  verification build compiles.

**HA-NO-ASSERT: Do not use the `assert` family.**
`Safety` code shall not use `assert!`, `assert_eq!`, `assert_ne!`,
`debug_assert!`, `debug_assert_eq!` or `debug_assert_ne!`.

- Applies to: Safety.
- Enforcement: build-time lint.
- Rationale: each macro is a reachable panic (HA-NO-PANIC).

**HA-MAX-CONDITIONS: A decision has four conditions or fewer.**
A boolean expression shall combine four conditions or fewer with `&&` and
`||`. Give a name to an intermediate result when more conditions are
necessary.

- Applies to: Safety, Tool.
- Enforcement: build-time lint.
- Rationale: LLVM drops a decision with too many conditions from the
  instrumentation, and gives only a build warning.

**HA-SHORT-CIRCUIT: Use short-circuit operators.**
A boolean decision shall use `&&` and `||`. It shall not apply `&` or `|` to
`bool` values.

- Applies to: Safety, Tool.
- Enforcement: clippy `needless_bitwise_bool` at `deny`.

**HA-NAMED-CONDITIONS: Give names to conditions.**
Each condition of a decision with more than one condition shall be a named
`bool`. The decision shall combine the names in one flat expression.

- Applies to: Safety, Tool.
- Enforcement: Review; clippy `nonminimal_bool`.

**HA-PURE-CONDITIONS: Conditions have no side effects.**
A condition shall not change state and shall not do input or output. A cache
or a memo that fills inside a condition is a side effect. Compute the value
before the decision and give it a name (HA-NAMED-CONDITIONS).

- Applies to: Safety, Tool.
- Enforcement: Review.

**HA-INDEPENDENT-CONDITIONS: Conditions are independent.**
No condition of a decision shall imply another condition of the same decision.

- Applies to: Safety, Tool.
- Enforcement: Review. An MC/DC pair that no test can make shows a violation.

**HA-NO-COMBINATOR-LINTS: Turn off the lints that prefer combinators.**
The clippy lints that change explicit control flow into combinators shall be
`allow`: `option_if_let_else`, `manual_map`, `manual_filter`,
`manual_unwrap_or`, `manual_unwrap_or_default`, `map_unwrap_or`,
`single_match_else`, `collapsible_if`, `question_mark`, `manual_let_else`.

- Applies to: Safety, Tool.
- Enforcement: Inspection of the lint table.

**HA-BOUNDED-LOOP: Bound each loop.**
A `Safety` loop shall be a `for` loop over a range or over a fixed-size
collection. A `loop` or `while` shall have a comment on the line before it in
the form `// HA-ALLOW(HA-BOUNDED-LOOP): <argument for the bound>`. A task main
loop that waits in a system call on each iteration is a permitted case, and
its argument names the wait.

- Applies to: Safety.
- Enforcement: build-time lint.

**HA-BOUNDED-RECURSION: No unbounded recursion.**
`Safety` code shall not recurse, unless a recorded argument bounds the depth.

- Applies to: Safety.
- Enforcement: Review.

**HA-GUARD-RETURN: Early return only as a guard.**
A function shall return early only from a guard at its start
(`let … else`, or `if` with `return`), or from the end of each branch of one
`if` chain. This is the structure of the general practice "Early return".

- Applies to: Safety, Tool.
- Enforcement: Review.
- Rationale: guards at the start keep the main path at one level of nesting,
  and keep the cyclomatic complexity low. A return from the middle of a
  function makes the paths through it hard to count.

```rust
fn grant(request: &Request, table: &Table) -> Result<Grant, Refusal> {
    let Some(task) = table.task(request.task) else {
        return Err(Refusal::UnknownTask);
    };
    if !task.may_send(request.target) {
        return Err(Refusal::NotPermitted);
    }
    Ok(Grant::new(task, request.target))
}
```

## 6. Arithmetic, types and conversions

**HA-ARITHMETIC: Declare one arithmetic discipline.**
Each `Safety` crate shall state in its `Cargo.toml` which of these disciplines
it obeys:

```toml
[package.metadata.helsing]
profile = "safety"
arithmetic = "total"   # or "proven" or "trapped"
```

1. **Proven**: a proof shows that no overflow occurs, and overflow checks are
   off.
2. **Total**: each operation is `checked_*`, `saturating_*` or `wrapping_*`.
   clippy `arithmetic_side_effects` is at `deny`.
3. **Trapped**: overflow checks stay on in the shipped build. An overflow
   gives a panic, and the panic handler commands the safe state
   (HA-PANIC-HANDLER). A test shows the safe state for each operation that a
   test can make overflow.

- Applies to: Safety.
- Enforcement: build-time lint for the declaration; Review for the content.

**HA-NO-AS: No `as` conversion.**
`Safety` code shall not use `as` for a numeric conversion. Use `From`,
`TryFrom` or a named function.

- Applies to: Safety.
- Enforcement: clippy `as_conversions` and the `cast_*` lints at `deny`.

**HA-NO-FLOAT-EXACT: No floating point in an exact decision.**
A decision that a requirement states as exact shall not use floating point.

- Applies to: Safety.
- Enforcement: clippy `float_arithmetic` at `deny` in the crates that declare
  it.

**HA-TYPED-INVARIANTS: Encode invariants in types.**
`H-ENCODE-INVARIANTS` applies, and in addition: a design review shall record
each invariant that a type does not encode, and the check that replaces it.

- Applies to: Safety.
- Enforcement: Review.

## 7. Resources and concurrency

**HA-NO-ALLOC: No dynamic allocation.**
`Safety` code shall be `#![no_std]` and shall not use `alloc`.

- Applies to: Safety.
- Enforcement: `#![no_std]`; the absence of `alloc` in the dependency graph.

**HA-UNSAFE-BUDGET: No `unsafe` without a budget.**
A `Safety` crate shall have `#![forbid(unsafe_code)]`. Where hardware access
needs `unsafe`, the crate shall deny `unsafe_code`, and allow it at each site
with a `// SAFETY:` comment that states the invariant. The number of sites in
each crate is a budget that changes only by a merge request. The crate gives
the budget as `unsafe_budget` in `[package.metadata.helsing]`.

- Applies to: Safety.
- Enforcement: build-time lint, which counts each `unsafe` block, function,
  implementation, trait, extern block and `#[unsafe(...)]` attribute against the
  budget; clippy `undocumented_unsafe_blocks`.
- Note: the `// SAFETY:` comment is the justification. The `allow` attribute
  needs no second reason.

**HA-NO-DYN: No trait objects.**
`Safety` code shall not use `dyn`.

- Applies to: Safety.
- Enforcement: build-time lint.
- Rationale: dynamic dispatch hides the call graph from the stack and the WCET
  analysis.

**HA-DECLARED-SHARING: Shared state between tasks only through declared objects.**
State that two tasks share shall be in an object that the system
configuration declares, for example a cell, a ring or a message queue. Other
interior mutability shall not cross a task boundary.

- Applies to: Safety.
- Enforcement: a tool that compares the shared objects in the executable with
  the system configuration, where the platform gives one; Review otherwise.

**HA-NO-FMT: No `core::fmt` in a safety executable.**
`Safety` code shall not format text.

- Applies to: Safety.
- Enforcement: Review; a link-time symbol check where the target supports it.
- Rationale: `core::fmt` uses dynamic dispatch through `dyn fmt::Write` and
  recursive trait calls. It can panic, its execution time depends on the
  data, and it adds a large amount of code to the executable. A safety
  function does not need formatted text. Diagnostic logging, for example with
  `defmt`, belongs in a QM component.

## 8. Structure and testability

Whether a test can reach each decision depends on the structure of the code.
These rules make each decision reachable by a test without the hardware or the
operating system.

**HA-PURE-DECISIONS: Decisions are in pure functions.**
A `Safety` decision shall be made by a function that takes its inputs as
values and gives its result as a value. The function shall do no input or
output and shall not read a clock. A separate shell does the input and output.
Where the language permits it, the function should be a `const fn`.

- Applies to: Safety.
- Enforcement: Review; HA-TIME-PARAMETER to HA-DETERMINISTIC remove the usual
  violations.
- Rationale: the compiler checks that a `const fn` does no input or output and
  calls only other `const fn`. The compiler thus checks purity, and the
  reviewer does not need to.

**HA-TIME-PARAMETER: Time is a parameter.**
`Safety` code shall receive time as a parameter. It shall not read a clock.

- Applies to: Safety.
- Enforcement: Review; `no_std` removes `std::time`.

**HA-NO-GLOBAL-STATE: No global mutable state.**
`Safety` code shall not hold global mutable state, except the objects that the
system configuration declares. Generated code shall create these objects and
pass a handle to the task that uses them. A task shall not look up a global
object.

- Applies to: Safety.
- Enforcement: Review; clippy `declare_interior_mutable_const`.
- Base rule: the general practices "Global variables" and "Dependency
  injection".

**HA-DETERMINISTIC: Deterministic behaviour.**
The result of `Safety` and `Tool` code shall depend only on its inputs. It
shall not depend on hash iteration order, on randomness, or on thread timing.

- Applies to: Safety, Tool.
- Enforcement: clippy `disallowed_types` for `HashMap` and `HashSet`; Review.

**HA-SEPARATE-TESTS: Tests are in separate files.**
Test code shall not be in a file that holds implementation code. The unit
tests of module `foo` (file `src/foo.rs`) shall be in `src/foo/tests.rs`,
declared in `src/foo.rs` with `#[cfg(test)] mod tests;`. The proof harnesses
of module `foo` shall be in `src/foo/proofs.rs`, declared with
`#[cfg(kani)] mod proofs;`. For a crate root, the files are `src/tests.rs` and
`src/proofs.rs`. An integration test shall be in `tests/`.

- Applies to: Safety, Tool.
- Enforcement: build-time lint.
- Rationale: the size and complexity measurement then covers only the
  implementation, without a rule to find the test code in a file. A reviewer
  can see from the file list whether a change touched the implementation, the
  tests or both. The test module stays a child module, so it can test private
  items.

**HA-TRACED-TESTS: Each test identifies its requirement.**
Each test function shall identify the requirement that it verifies, in a form
that the traceability tool of the project reads.

- Applies to: Safety, Tool.
- Enforcement: the traceability tool reports a requirement that has no
  verification.

**HA-BOUNDARY-TESTS: Test the boundaries.**
For each bounded quantity in a requirement, a test shall use the minimum, the
maximum, and the first value outside the bound.

- Applies to: Safety, Tool.
- Enforcement: Review of the test against the requirement.

**HA-STRUCTURAL-COVERAGE: Structural coverage.**
The tests of a `Safety` crate shall execute each function (entry-point
coverage), each region (statement coverage), each branch, and each MC/DC pair.
A written justification shall record each item that a test cannot reach.

- Applies to: Safety. `Tool` crates: entry points, statements and branches.
- Enforcement: CI coverage job with a threshold.
- Rationale: IEC 61508-3 Table B.2 rates entry-point, statement and branch
  coverage highly recommended at SIL 3. MC/DC is recommended at SIL 3 and highly
  recommended at SIL 4. The standard requires it for each `Safety` crate, so
  that a component can move to a higher level without new tests. A project at a
  lower level can record a deviation (section 9.2). The note to Table B.2 asks
  for an explanation where 100 % cannot be reached, for example for defensive
  code.

**HA-SIZE: Limit the size and the complexity.**
A function shall have a cognitive complexity of 10 or less, a nesting depth of
4 or less, 60 lines or fewer and 5 parameters or fewer.

- Applies to: Safety, Tool.
- Enforcement: clippy `cognitive_complexity`, `excessive_nesting`,
  `too_many_lines`, `too_many_arguments` with these thresholds in
  `clippy.toml`.

**HA-NO-DEAD-CODE: No dead code.**
`Safety` code shall contain no code that no build of the product uses.

- Applies to: Safety.
- Enforcement: rustc `dead_code` and `unused` at `deny`; entry-point coverage.

## 9. Deviations

### 9.1 Deviations from the base documents

These rules of the base documents do not apply to the profiles named. Each
row gives the reason.

| Base rule                                   | Profiles      | Reason                                                                                                                                  |
| ------------------------------------------- | ------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `H-PANICS-SIGNAL-BUGS`                      | Safety        | A panic stops every function of the executable at a point that no designer chose. HA-NO-PANIC sends each detected failure to a stated error path, and HA-PANIC-HANDLER covers the rest. |
| `H-EXPECT`                                  | Safety        | `.expect()` and `.unwrap()` are both reachable panics. HA-NO-PANIC removes both.                                                        |
| `H-GOOD-ERRORS`, `H-CONTEXT`                | Safety        | `eyre` and `.context()` need an allocator. HA-ERRORS replaces them.                                                                     |
| `H-CORRECT-INDEXING` ("obviously correct")  | Safety        | "Obvious" is not evidence. HA-NO-PANIC removes direct indexing.                                                                         |
| Tools: "code-quality reports or `-D warnings`" | all        | HA-WARNINGS-STOP requires `-D warnings`. HA-TOOLCHAIN controls the risk of a tool update.                                               |
| `H-PREFER-PACKAGE-DEPS`                     | Safety        | HA-QUALIFIED-DEPS permits only qualified dependencies. The rule applies to the other crates.                                            |
| General practice: "Global variables"        | Safety        | Static allocation is mandatory (HA-NO-ALLOC). HA-NO-GLOBAL-STATE limits the statics to declared objects that generated code passes to tasks. |
| General practice: "Use YAML"                | all           | No change. Rust configuration uses the format that the tool needs. A safety manifest uses TOML, which needs no indentation rules.      |
| Rust idiom: unit tests in the same file     | Safety, Tool  | HA-SEPARATE-TESTS puts tests in separate files.                                                                                         |

### 9.2 Project deviations from this standard

A project can deviate from a rule of this standard. A project deviation
shall:

- name the rule and the crates that it applies to;
- give the integrity level of those crates, and show that the rule is not
  necessary for that level;
- state the replacement measure, if there is one;
- be approved by the safety manager of the project, and be recorded in the
  safety plan of the project.

A deviation at one site uses the `HA-ALLOW(<rule>): <argument>` comment, or an
`allow` attribute with a `reason`, where the rule permits it.

## 10. Machine checks

The rules marked "build-time lint" are checked by `hs-ha-lint`. Each
`Safety` and `Tool` crate calls it from `build.rs`:

```rust
fn main() -> std::process::ExitCode {
    hs_ha_lint::enforce()
}
```

The lint reads the profile and the arithmetic discipline from
`[package.metadata.helsing]`. `cargo build` then fails when a rule is broken,
and rust-analyzer shows the failure in the editor. The lint reads the
source with `syn`. It does not expand a macro, and it cannot see types.

A macro call argument that is an expression gets the full check. The lint
reads the tokens of each `macro_rules!` body, and of each other call
argument. In these tokens, it finds these constructs:

- `match` (HA-NO-MATCH) and the try operator `?` (HA-NO-TRY).
- `async` and `await` (HA-NO-ASYNC).
- `unsafe`, which counts against the budget (HA-UNSAFE-BUDGET).
- A call of `matches!` or of the `assert` family (HA-NO-MATCHES-MACRO,
  HA-NO-ASSERT).
- An attribute that names a procedural macro (HA-NO-PROC-MACRO).
- In `Safety` code: `dyn` (HA-NO-DYN), `loop` and `while`
  (HA-BOUNDED-LOOP), and the `|` that starts a closure (HA-NO-CLOSURE).

## 11. Relation to IEC 61508-3 and DO-178C

### IEC 61508-3

This table shows the IEC 61508-3:2010 techniques that this standard supplies,
with the rating at SIL 3 and SIL 4 (HR highly recommended, R recommended). Confirm the
ratings of Tables A.3, A.4 and A.9 against the
standard text before you cite them.

| Technique (IEC 61508-3:2010)                                   | SIL 3 | SIL 4 | Rules                                    |
| -------------------------------------------------------------- | ----- | ----- | ---------------------------------------- |
| Table A.3 row 2, strongly typed programming language            |       |       | Rust; HA-NO-AS                           |
| Table A.3 row 3, language subset                                |       |       | Sections 4 to 7                          |
| Table A.4 row 5, design and coding standards                    |       |       | This standard                            |
| Table B.1 row 1, coding standard to reduce the likelihood of errors | HR | HR    | This standard                            |
| Table B.1 row 2, no dynamic objects                             | HR    | HR    | HA-NO-ALLOC                              |
| Table B.1 row 3a, no dynamic variables                          | HR    | HR    | HA-NO-ALLOC; static configuration        |
| Table B.1 row 5, limited use of pointers                        | HR    | HR    | HA-UNSAFE-BUDGET                         |
| Table B.1 row 6, limited use of recursion                       | HR    | HR    | HA-BOUNDED-RECURSION                     |
| Table B.1 row 7, no unstructured control flow                   | HR    | HR    | Section 5                                |
| Table B.1 row 8, no automatic type conversion                   | HR    | HR    | HA-NO-AS                                 |
| Table B.9 row 1, software module size limit                     | HR    | HR    | HA-SIZE                                  |
| Table B.9 row 2, software complexity control                    | HR    | HR    | HA-SIZE; HA-MAX-CONDITIONS               |
| Table B.9 row 3, information hiding and encapsulation           | HR    | HR    | HA-TYPED-INVARIANTS; HA-NO-GLOBAL-STATE  |
| Table B.9 row 4, parameter number limit                         | R     | R     | HA-SIZE                                  |
| Table B.9 row 5, one entry and one exit                         | HR    | HR    | HA-GUARD-RETURN (deviation: guard returns are permitted) |
| Table B.2 row 1, boundary value analysis                        | HR    | HR    | HA-BOUNDARY-TESTS                        |
| Table B.2 rows 7a and 7b, entry-point and statement coverage    | HR    | HR    | HA-STRUCTURAL-COVERAGE                   |
| Table B.2 row 7c, branch coverage                               | HR    | HR    | HA-STRUCTURAL-COVERAGE; section 5        |
| Table B.2 row 7d, MC/DC coverage                                | R     | HR    | HA-STRUCTURAL-COVERAGE; section 5        |
| Table A.9 and Table B.8, static analysis                        |       |       | HA-WARNINGS-STOP, HA-SCREEN-DEPS, section 10 |
| Clause 7.4.2.12 and Annex D, pre-existing software              |       |       | HA-QUALIFIED-DEPS                        |
| Clause 7.4.4, tool selection and qualification                  |       |       | HA-TOOLCHAIN; HA-NO-PROC-MACRO; the tool register |

Table B.9 row 5 rates one entry and one exit highly recommended. HA-GUARD-RETURN
permits a return from a guard at the start of a function. That is a deviation,
and the project safety plan shall record its justification: a guard return
keeps the nesting and the complexity low (Table B.9 row 2), and Rust releases
each resource at each return, so no exit path leaks a resource.

### DO-178C

This table shows the DO-178C Table A-7 objectives that the rules support. The
objectives are process objectives: the rules make the coverage measurable, and
the verification process achieves it.

| DO-178C Table A-7 objective                                     | Applies at   | Rules                                    |
| --------------------------------------------------------------- | ------------ | ---------------------------------------- |
| 5: test coverage of software structure (MC/DC)                  | A            | HA-STRUCTURAL-COVERAGE; section 5        |
| 6: test coverage of software structure (decision coverage)      | A, B         | HA-STRUCTURAL-COVERAGE; section 5        |
| 7: test coverage of software structure (statement coverage)     | A, B, C      | HA-STRUCTURAL-COVERAGE                   |
| 9: verification of additional code that cannot be traced to the source | A     | Sections 4 and 5; HA-NO-ASYNC; HA-NO-DYN; HA-NO-PROC-MACRO; HA-MACRO-EXPANSION |

## 12. Known limits

- MC/DC instrumentation exists only in `-Z coverage-options=mcdc`, which only
  older nightly toolchains accept. The instrumented build is therefore not
  the shipped build. A qualified coverage tool for the shipped compiler is an
  open item.
- The build-time lint reads syntax. It cannot see types, so it applies
  HA-NO-HIDDEN-DECISION by method name. It flags a decision-free closure or
  function given to `Iterator::map`, because `Option::map` has the same name.
- For HA-NO-HIDDEN-DECISION, the lint sees only a callable that the code
  writes as the argument. It does not see a callable that reaches a deciding
  method through a generic parameter. In `Safety` code, HA-NO-CLOSURE removes
  the closures.
- An `if let` chain loses the exhaustiveness check of `match`. HA-LAST-ELSE
  and the coverage of each variant replace it.
- The build-time lint reads the tokens of a macro body, not the
  expansion. It finds a forbidden construct that the body or the call spells
  out. It does not find a construct that the expansion makes from fragments,
  for example a pattern that a metavariable completes. The review of the
  expansion (HA-MACRO-EXPANSION) covers this case.
- In the tokens of a macro body or of a call argument that is not an
  expression, the lint finds only the constructs that section 10 names.
  For the other rules, for example HA-NO-HIDDEN-DECISION and
  HA-MAX-CONDITIONS, only the review of the expansion (HA-MACRO-EXPANSION)
  finds a violation.
- The build-time lint finds a procedural macro only in an attribute or a
  derive list. It does not find a call of a function-like procedural macro,
  which looks like a call of a `macro_rules!` macro. It identifies a derive
  macro of `core` by its name, so it does not find a derive macro that a `use`
  imports under that name. HA-QUALIFIED-DEPS is the control for both cases.
- A file that only a verification build compiles gets the exemption of
  HA-NO-PROC-MACRO and HA-MACRO-EXPANSION only when it states the `cfg` itself,
  for example `#![cfg(hax)]` at its start. A `cfg` on the `mod` declaration of
  the file in its parent module does not reach the file.

