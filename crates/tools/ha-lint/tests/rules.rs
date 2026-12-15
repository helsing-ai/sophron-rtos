// @relation(SPH-PROC-002, SPH-PROC-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the source rules of the coding-standard checker.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_ha_lint::{Profile, check_source};

/// Gives the identifiers of the rules that a source breaks, without permitted sites.
fn violated(profile: Profile, source: &str) -> Vec<&'static str> {
    let findings = check_source(profile, source).expect("fixture is valid Rust");
    findings
        .iter()
        .filter(|finding| !finding.allowed)
        .map(|finding| finding.rule.id)
        .collect()
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn match_is_a_violation() {
    let source = "fn f(x: Option<u8>) -> u8 { match x { Some(v) => v, None => 0 } }";
    assert_eq!(violated(Profile::Safety, source), ["HA-NO-MATCH"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn if_let_and_let_else_are_permitted() {
    let source = "fn f(x: Option<u8>) -> u8 { let Some(v) = x else { return 0 }; \
                  if let 3 = v { 1 } else { v } }";
    assert!(violated(Profile::Safety, source).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn question_mark_is_a_violation() {
    let source = "fn f(x: Option<u8>) -> Option<u8> { let v = x?; Some(v) }";
    assert_eq!(violated(Profile::Tool, source), ["HA-NO-TRY"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn closure_given_to_a_combinator_is_a_violation() {
    let source = "fn f(x: Option<u8>) -> Option<u8> { x.map(|v| v + 1) }";
    assert_eq!(violated(Profile::Tool, source), ["HA-NO-HIDDEN-DECISION"]);
    let path_call = "fn f(x: Option<u8>) -> u8 { Option::unwrap_or_else(x, || 0) }";
    assert_eq!(
        violated(Profile::Tool, path_call),
        ["HA-NO-HIDDEN-DECISION"]
    );
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn closure_with_a_decision_is_a_violation_wherever_it_goes() {
    let source = "fn f(v: &[u8]) -> u8 { v.iter().fold(0, |s, x| if *x > 3 { s } else { x + s }) }";
    assert_eq!(violated(Profile::Tool, source), ["HA-NO-HIDDEN-DECISION"]);
    let let_else = "fn f() { let g = |x: Option<u8>| { let Some(v) = x else { return 0 }; v }; }";
    assert_eq!(violated(Profile::Tool, let_else), ["HA-NO-HIDDEN-DECISION"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn decision_free_closure_to_a_non_deciding_method_is_permitted() {
    let source = "fn f(v: &[u8]) -> u8 { v.iter().fold(0, |s, x| s ^ x) }";
    assert!(violated(Profile::Tool, source).is_empty());
    let for_each = "fn f(v: &mut [u8]) { v.iter_mut().for_each(|x| *x = 0); }";
    assert!(violated(Profile::Tool, for_each).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn every_closure_is_a_violation_in_safety() {
    let plain = "fn f(v: &[u8]) -> u8 { v.iter().fold(0, |s, x| s ^ x) }";
    let deciding = "fn f(x: Option<u8>) -> Option<u8> { x.map(|v| if v > 1 { v } else { 0 }) }";
    assert_eq!(violated(Profile::Safety, plain), ["HA-NO-CLOSURE"]);
    assert_eq!(violated(Profile::Safety, deciding), ["HA-NO-CLOSURE"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn closure_given_to_a_deciding_slice_method_is_a_violation() {
    let source = "fn f(v: &mut Vec<u8>) { v.retain(|x| *x > 1); v.sort_by(|a, b| a.cmp(b)); }";
    let chunks = "fn f(v: &[u8]) -> usize { v.partition_point(|x| *x < 3) }";
    assert_eq!(
        violated(Profile::Tool, source),
        ["HA-NO-HIDDEN-DECISION", "HA-NO-HIDDEN-DECISION"]
    );
    assert_eq!(violated(Profile::Tool, chunks), ["HA-NO-HIDDEN-DECISION"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn function_given_to_a_deciding_method_is_a_violation() {
    let method = "fn f(x: Option<u8>) -> bool { x.is_some_and(is_even) }";
    let path = "fn f(x: Option<u8>) -> u8 { x.unwrap_or_else(Default::default) }";
    let iterator = "fn f(v: &[u8]) -> usize { v.iter().filter(is_odd).count() }";
    assert_eq!(violated(Profile::Tool, method), ["HA-NO-HIDDEN-DECISION"]);
    assert_eq!(violated(Profile::Safety, path), ["HA-NO-HIDDEN-DECISION"]);
    assert_eq!(violated(Profile::Tool, iterator), ["HA-NO-HIDDEN-DECISION"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn value_argument_of_a_deciding_method_is_permitted() {
    let source = "fn f(x: Option<u8>, d: u8) -> u8 { x.unwrap_or(d) }";
    let constant =
        "const DEFAULT: u8 = 1;\nfn f(x: Option<u8>) -> u8 { x.map_or(DEFAULT, u8::from) }";
    let non_deciding = "fn f(v: &[u8]) -> u8 { v.iter().fold(0, combine) }";
    assert!(violated(Profile::Tool, source).is_empty());
    assert_eq!(violated(Profile::Tool, constant), ["HA-NO-HIDDEN-DECISION"]);
    assert!(violated(Profile::Tool, non_deciding).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn async_is_a_violation() {
    let function = "async fn f() {}";
    let block = "fn f() { let _ = async { 1 }; }";
    let await_expr = "async fn f(g: impl core::future::Future<Output = u8>) -> u8 { g.await }";
    assert_eq!(violated(Profile::Tool, function), ["HA-NO-ASYNC"]);
    assert_eq!(violated(Profile::Safety, block), ["HA-NO-ASYNC"]);
    assert_eq!(
        violated(Profile::Tool, await_expr),
        ["HA-NO-ASYNC", "HA-NO-ASYNC"]
    );
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn matches_macro_is_a_violation_in_both_profiles() {
    let source = "fn f(x: u8) -> bool { matches!(x, 1 | 2) }";
    assert_eq!(violated(Profile::Tool, source), ["HA-NO-MATCHES-MACRO"]);
    assert_eq!(violated(Profile::Safety, source), ["HA-NO-MATCHES-MACRO"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn assert_is_a_violation_only_in_safety() {
    let source = "fn f(x: u8) { assert!(x > 1); debug_assert_eq!(x, 2); }";
    assert_eq!(
        violated(Profile::Safety, source),
        ["HA-NO-ASSERT", "HA-NO-ASSERT"]
    );
    assert!(violated(Profile::Tool, source).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn four_conditions_are_permitted_and_five_are_not() {
    let four = "fn f(a: bool, b: bool, c: bool, d: bool) -> bool { a && b || (c && d) }";
    let five =
        "fn f(a: bool, b: bool, c: bool, d: bool, e: bool) -> bool { a && b || (c && d) || e }";
    assert!(violated(Profile::Safety, four).is_empty());
    assert_eq!(violated(Profile::Safety, five), ["HA-MAX-CONDITIONS"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn a_call_argument_starts_a_new_decision() {
    let source = "fn g(x: bool) -> bool { x }\n\
                  fn f(a: bool, b: bool, c: bool) -> bool { a && b && g(a && b && c) }";
    assert!(violated(Profile::Safety, source).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn unbounded_loop_needs_an_allowance_with_an_argument() {
    let bare = "fn f() {\n    loop {}\n}";
    let allowed =
        "fn f() {\n    // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in recv\n    loop {}\n}";
    let empty_argument = "fn f() {\n    // HA-ALLOW(HA-BOUNDED-LOOP):\n    loop {}\n}";
    let wrong_rule = "fn f() {\n    // HA-ALLOW(HA-NO-MATCH): not a loop rule\n    loop {}\n}";
    assert_eq!(violated(Profile::Safety, bare), ["HA-BOUNDED-LOOP"]);
    assert!(violated(Profile::Safety, allowed).is_empty());
    assert_eq!(
        violated(Profile::Safety, empty_argument),
        ["HA-BOUNDED-LOOP"]
    );
    assert_eq!(violated(Profile::Safety, wrong_rule), ["HA-BOUNDED-LOOP"]);
    assert!(violated(Profile::Tool, bare).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn for_over_a_range_is_permitted() {
    let source = "fn f() -> u8 { let mut s = 0u8; for i in 0..4u8 { s = s.wrapping_add(i); } s }";
    assert!(violated(Profile::Safety, source).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn trait_object_is_a_violation_only_in_safety() {
    let source = "fn f(x: &dyn core::fmt::Debug) {}";
    assert_eq!(violated(Profile::Safety, source), ["HA-NO-DYN"]);
    assert!(violated(Profile::Tool, source).is_empty());
}

/// @relation(SPH-PROC-003, scope=function, role=Verifies)
#[test]
fn inline_test_module_is_a_violation() {
    let source = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}";
    assert_eq!(violated(Profile::Tool, source), ["HA-SEPARATE-TESTS"]);
}

/// @relation(SPH-PROC-003, scope=function, role=Verifies)
#[test]
fn separate_test_module_file_is_permitted() {
    let tests = "#[cfg(test)]\nmod tests;";
    let proofs = "#[cfg(kani)]\nmod proofs;";
    assert!(violated(Profile::Safety, tests).is_empty());
    assert!(violated(Profile::Safety, proofs).is_empty());
}

/// @relation(SPH-PROC-003, scope=function, role=Verifies)
#[test]
fn verification_module_with_a_path_or_another_name_is_a_violation() {
    let with_path = "#[cfg(test)]\n#[path = \"tests/foo.rs\"]\nmod tests;";
    let other_name = "#[cfg(test)]\nmod checks;";
    assert_eq!(violated(Profile::Safety, with_path), ["HA-SEPARATE-TESTS"]);
    assert_eq!(violated(Profile::Tool, other_name), ["HA-SEPARATE-TESTS"]);
}

/// @relation(SPH-PROC-003, scope=function, role=Verifies)
#[test]
fn inline_test_function_is_a_violation() {
    let source = "#[test]\nfn t() {}";
    assert_eq!(violated(Profile::Tool, source), ["HA-SEPARATE-TESTS"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn finding_reports_the_line() {
    let source = "fn f(x: u8) -> u8 {\n    match x {\n        _ => 0,\n    }\n}";
    let findings = check_source(Profile::Safety, source).expect("fixture is valid Rust");
    let lines: Vec<usize> = findings.iter().map(|finding| finding.line).collect();
    assert_eq!(lines, [2]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn invalid_rust_is_an_error() {
    assert!(check_source(Profile::Safety, "fn {").is_err());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn procedural_macro_is_a_violation_only_in_safety() {
    let derive = "#[derive(Clone, serde::Serialize)]\nstruct S;";
    let attribute = "#[tokio::main]\nfn main() {}";
    let conditional = "#[cfg_attr(feature = \"log\", derive(defmt::Format))]\nstruct S;";
    assert_eq!(violated(Profile::Safety, derive), ["HA-NO-PROC-MACRO"]);
    assert_eq!(violated(Profile::Safety, attribute), ["HA-NO-PROC-MACRO"]);
    assert_eq!(violated(Profile::Safety, conditional), ["HA-NO-PROC-MACRO"]);
    assert!(violated(Profile::Tool, derive).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn core_derives_and_compiler_attributes_are_permitted() {
    let source = "#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]\n\
                  #[repr(C)]\n#[must_use]\nstruct S;\n\
                  #[inline(never)]\n#[rustfmt::skip]\n#[allow(dead_code, reason = \"fixture\")]\nfn f() {}";
    assert!(violated(Profile::Safety, source).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn procedural_macro_in_verification_code_is_permitted() {
    let derive = "#[cfg_attr(kani, derive(kani::Arbitrary))]\nstruct S;";
    let contract = "#[cfg(hax)]\n#[hax_lib::fstar::after(\"lemma\")]\nfn f() {}";
    let invariant = "fn f() { for i in 0..4u8 {\n    #[cfg(hax)]\n    \
                     hax_lib::loop_invariant!(|i: u8| i < 4);\n} }";
    assert!(violated(Profile::Safety, derive).is_empty());
    assert!(violated(Profile::Safety, contract).is_empty());
    assert!(violated(Profile::Safety, invariant).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn verification_cfg_covers_only_its_own_item() {
    let source = "#[cfg(hax)]\nfn f() {}\n#[tokio::main]\nfn main() {}";
    assert_eq!(violated(Profile::Safety, source), ["HA-NO-PROC-MACRO"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn forbidden_construct_in_a_macro_body_is_a_violation() {
    let matching = "macro_rules! m { ($x:expr) => { match $x { _ => 0 } }; }";
    let trying = "macro_rules! m { ($x:expr) => { $x? }; }";
    let closure = "macro_rules! m { ($x:expr) => { let g = |v: u8| v; g($x) }; }";
    let looping = "macro_rules! m { () => { loop {} }; }";
    let nested = "macro_rules! m { ($x:expr) => { matches!($x, 1) }; }";
    assert_eq!(violated(Profile::Tool, matching), ["HA-NO-MATCH"]);
    assert_eq!(violated(Profile::Tool, trying), ["HA-NO-TRY"]);
    assert_eq!(violated(Profile::Safety, closure), ["HA-NO-CLOSURE"]);
    assert_eq!(violated(Profile::Safety, looping), ["HA-BOUNDED-LOOP"]);
    assert_eq!(violated(Profile::Tool, nested), ["HA-NO-MATCHES-MACRO"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn macro_matcher_syntax_is_permitted() {
    let source = "macro_rules! m {\n    ($($x:ident),+ $(,)?) => { 0 $( + $x )+ };\n    \
                  ($a:expr) => { $a | 1 };\n}";
    assert!(violated(Profile::Safety, source).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn forbidden_construct_in_a_macro_argument_is_a_violation() {
    let expression = "fn f(x: Option<u8>) -> u8 { m!(match x { _ => 0 }) }";
    let tokens = "fn f() { m!(item => if let Some(v) = x? {}) }";
    let closure = "fn f() -> u8 { m!(1, |v: u8| v) }";
    assert_eq!(violated(Profile::Tool, expression), ["HA-NO-MATCH"]);
    assert_eq!(violated(Profile::Tool, tokens), ["HA-NO-TRY"]);
    assert_eq!(violated(Profile::Safety, closure), ["HA-NO-CLOSURE"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn builtin_and_tool_attributes_are_permitted() {
    let source = "#![warn(missing_docs)]\n#![recursion_limit = \"64\"]\n\
                  unsafe extern \"C\" {\n    #[link_name = \"g\"]\n    fn f();\n}\n\
                  #[rustfmt::skip::macros(m)]\n#[no_implicit_prelude]\nmod a {}";
    assert!(violated(Profile::Safety, source).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn verification_cfg_on_a_parameter_covers_only_the_parameter() {
    let parameter = "fn f(#[cfg(test)] p: u8, x: Option<u8>) -> u8 { m!(x?) }";
    let generic = "struct W<#[cfg(test)] T>(u8);\n#[tokio::main]\nfn main() {}";
    let operand =
        "fn f(a: bool, x: Option<u8>) -> u8 { let _ = (#[cfg(test)] (a) && a, m!(x?)); 0 }";
    assert_eq!(violated(Profile::Tool, parameter), ["HA-NO-TRY"]);
    assert_eq!(violated(Profile::Safety, parameter), ["HA-NO-TRY"]);
    assert_eq!(violated(Profile::Safety, generic), ["HA-NO-PROC-MACRO"]);
    assert_eq!(violated(Profile::Safety, operand), ["HA-NO-TRY"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn procedural_macro_in_macro_tokens_is_a_violation() {
    let call =
        "plain_struct! {\n    #[derive(serde::Serialize)]\n    pub struct X { pub a: u32 }\n}";
    let body = "macro_rules! m { () => { #[tokio::main] fn main() {} }; }";
    let inner = "macro_rules! m { () => { mod a { #![foo::bar] } }; }";
    assert_eq!(violated(Profile::Safety, call), ["HA-NO-PROC-MACRO"]);
    assert_eq!(violated(Profile::Safety, body), ["HA-NO-PROC-MACRO"]);
    assert_eq!(violated(Profile::Safety, inner), ["HA-NO-PROC-MACRO"]);
    assert!(violated(Profile::Tool, call).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn compiler_attribute_in_macro_tokens_is_permitted() {
    let call = "plain_struct! {\n    /// A record.\n    #[derive(Clone, Copy)]\n    \
                pub struct X { pub a: u32 }\n}";
    let matcher = "macro_rules! m {\n    ($(#[$meta:meta])* $name:ident) => \
                   { $(#[$meta])* struct $name; };\n}";
    assert!(violated(Profile::Safety, call).is_empty());
    assert!(violated(Profile::Safety, matcher).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn nested_cfg_attr_is_checked() {
    let nested =
        "#[cfg_attr(feature = \"log\", cfg_attr(all(), derive(defmt::Format)))]\nstruct S;";
    let verification = "#[cfg_attr(feature = \"log\", cfg_attr(kani, derive(kani::Arbitrary)))]\n\
                        struct S;";
    assert_eq!(violated(Profile::Safety, nested), ["HA-NO-PROC-MACRO"]);
    assert!(violated(Profile::Safety, verification).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn relaxed_bound_in_macro_tokens_is_permitted() {
    let body = "macro_rules! m { ($t:ty) => { impl<T: ?Sized> Tr for $t where T: ?Sized {} }; }";
    assert!(violated(Profile::Safety, body).is_empty());
    let trying = "macro_rules! m { ($x:expr) => { ($x)? + f(1)? + 2? }; }";
    assert_eq!(
        violated(Profile::Tool, trying),
        ["HA-NO-TRY", "HA-NO-TRY", "HA-NO-TRY"]
    );
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn closure_in_macro_tokens_is_found_in_each_position() {
    let positions = [
        "m!(Foo { h: |x| x })",
        "m!(A => |x| x)",
        "m!(&|x| x)",
        "m!(g(|| 0))",
        "m!(a | |x| x)",
        "m!(a || |x| x)",
    ];
    for position in positions {
        let source = format!("fn f() {{ {position}; }}");
        assert_eq!(
            violated(Profile::Safety, &source),
            ["HA-NO-CLOSURE"],
            "{position}"
        );
    }
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn bitwise_and_logical_or_in_macro_tokens_are_permitted() {
    let operators = [
        "m!(x => a | b)",
        "m!(x => a || b)",
        "m!(x => if let 1 | 2 = a {})",
        "m!(x => Some(_) | None)",
        "m!(x => f(a) | 1)",
    ];
    for operator in operators {
        let source = format!("fn f() {{ {operator}; }}");
        assert!(violated(Profile::Safety, &source).is_empty(), "{operator}");
    }
    let after_try = "fn f() { m!(x => a? | b); }";
    assert_eq!(violated(Profile::Safety, after_try), ["HA-NO-TRY"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn not_equal_in_macro_tokens_is_not_a_macro_call() {
    let body = "macro_rules! m { ($x:expr) => { if matches != 0 && assert != $x {} }; }";
    assert!(violated(Profile::Safety, body).is_empty());
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn closure_with_a_generic_parameter_type_is_one_finding() {
    let argument = "fn f() -> u8 { m!(1, |x: Foo<u8>| x) }";
    let body = "macro_rules! m { () => { let g = |x: Foo<u8>| x; }; }";
    assert_eq!(violated(Profile::Safety, argument), ["HA-NO-CLOSURE"]);
    assert_eq!(violated(Profile::Safety, body), ["HA-NO-CLOSURE"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn logical_or_and_empty_closures_in_macro_tokens_are_read_by_position() {
    let logical = "macro_rules! m { ($a:expr, $b:expr) => { $a || $b }; }";
    let empty = "macro_rules! m { () => { let g = || 1; let h = | | 2; }; }";
    let after_or = "macro_rules! m { ($a:expr) => { $a | |x: u8| x }; }";
    assert!(violated(Profile::Safety, logical).is_empty());
    assert_eq!(
        violated(Profile::Safety, empty),
        ["HA-NO-CLOSURE", "HA-NO-CLOSURE"]
    );
    assert_eq!(violated(Profile::Safety, after_or), ["HA-NO-CLOSURE"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn verification_cfg_covers_its_node_wherever_it_is_among_the_attributes() {
    let after = "#[hax_lib::requires(x > 0)]\n#[cfg(hax)]\nfn lemma(x: u8) {}";
    let field = "struct S {\n    #[kani::stub]\n    #[cfg(kani)]\n    f: u8,\n}";
    assert!(violated(Profile::Safety, after).is_empty());
    assert!(violated(Profile::Safety, field).is_empty());
}
