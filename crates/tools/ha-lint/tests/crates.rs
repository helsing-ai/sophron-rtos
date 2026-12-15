// @relation(SPH-PROC-001, SPH-PROC-002, SPH-PROC-012, SPH-PROC-004, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the crate-level checks and of the measurement.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_ha_lint::{check_crate, measure_crate};
use std::fs;
use std::path::{Path, PathBuf};

/// Creates a crate directory under the target directory with the given files.
fn make_crate(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("file has a parent")).expect("create dir");
        fs::write(&path, text).expect("write fixture");
    }
    root
}

fn violated_rules(crate_dir: &Path) -> Vec<&'static str> {
    let report = check_crate(crate_dir).expect("crate is readable");
    report
        .violations
        .iter()
        .map(|violation| violation.rule.id)
        .collect()
}

const SAFETY_MANIFEST: &str = "[package]\nname = \"fixture\"\n\n[package.metadata.helsing]\nprofile = \"safety\"\narithmetic = \"total\"\n";
const TOOL_MANIFEST: &str =
    "[package]\nname = \"fixture\"\n\n[package.metadata.helsing]\nprofile = \"tool\"\n";
const SAFETY_ROOT: &str = "//! A crate.\n#![forbid(unsafe_code)]\n";

/// @relation(SPH-PROC-001, scope=function, role=Verifies)
#[test]
fn complete_safety_crate_passes() {
    let dir = make_crate(
        "complete_safety_root",
        &[("Cargo.toml", SAFETY_MANIFEST), ("src/lib.rs", SAFETY_ROOT)],
    );
    assert!(violated_rules(&dir).is_empty());
}

/// @relation(SPH-PROC-001, scope=function, role=Verifies)
#[test]
fn crate_without_a_profile_is_a_violation() {
    let dir = make_crate(
        "missing_profile",
        &[
            ("Cargo.toml", "[package]\nname = \"fixture\"\n"),
            ("src/lib.rs", "//! A crate.\n"),
        ],
    );
    assert_eq!(violated_rules(&dir), ["HA-PROFILE"]);
}

/// @relation(SPH-PROC-001, scope=function, role=Verifies)
#[test]
fn missing_safety_declarations_are_violations() {
    let manifest =
        "[package]\nname = \"fixture\"\n\n[package.metadata.helsing]\nprofile = \"safety\"\n";
    let dir = make_crate(
        "missing_declarations",
        &[("Cargo.toml", manifest), ("src/lib.rs", "//! A crate.\n")],
    );
    assert_eq!(violated_rules(&dir), ["HA-ARITHMETIC", "HA-UNSAFE-BUDGET"]);
}

/// @relation(SPH-PROC-001, scope=function, role=Verifies)
#[test]
fn profile_selects_the_rules() {
    let source = "//! A crate.\n#![forbid(unsafe_code)]\nfn f() {\n    loop {}\n}\n";
    let tool = make_crate(
        "tool_profile",
        &[("Cargo.toml", TOOL_MANIFEST), ("src/lib.rs", source)],
    );
    let safety = make_crate(
        "safety_profile",
        &[("Cargo.toml", SAFETY_MANIFEST), ("src/lib.rs", source)],
    );
    assert!(violated_rules(&tool).is_empty());
    assert_eq!(violated_rules(&safety), ["HA-BOUNDED-LOOP"]);
}

/// @relation(SPH-PROC-001, scope=function, role=Verifies)
#[test]
fn unknown_arithmetic_discipline_is_a_violation() {
    let manifest = SAFETY_MANIFEST.replace("total", "hopeful");
    let dir = make_crate(
        "unknown_arithmetic",
        &[("Cargo.toml", &manifest), ("src/lib.rs", SAFETY_ROOT)],
    );
    assert_eq!(violated_rules(&dir), ["HA-ARITHMETIC"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn manifest_that_is_not_toml_is_an_error() {
    let dir = make_crate(
        "bad_manifest",
        &[("Cargo.toml", "[package"), ("src/lib.rs", SAFETY_ROOT)],
    );
    assert!(check_crate(&dir).is_err());
}

/// @relation(SPH-PROC-003, scope=function, role=Verifies)
#[test]
fn verification_files_are_not_checked_as_implementation() {
    let root =
        format!("{SAFETY_ROOT}mod foo;\n#[cfg(test)]\nmod tests;\n#[cfg(kani)]\nmod proofs;\n");
    let forbidden = "fn f(x: u8) -> u8 { assert!(x > 0); match x { _ => 0 } }";
    let dir = make_crate(
        "verification_files_skipped",
        &[
            ("Cargo.toml", SAFETY_MANIFEST),
            ("src/lib.rs", &root),
            ("src/tests.rs", forbidden),
            ("src/proofs.rs", forbidden),
            ("src/foo.rs", "#[cfg(test)]\nmod tests;\n"),
            ("src/foo/tests.rs", forbidden),
            ("src/foo/proofs/deep.rs", forbidden),
        ],
    );
    assert!(violated_rules(&dir).is_empty());
}

/// @relation(SPH-PROC-003, scope=function, role=Verifies)
#[test]
fn inline_proof_harness_is_a_violation() {
    let root = format!("{SAFETY_ROOT}#[kani::proof]\nfn harness() {{}}\n");
    let dir = make_crate(
        "inline_proof_harness",
        &[("Cargo.toml", SAFETY_MANIFEST), ("src/lib.rs", &root)],
    );
    assert_eq!(violated_rules(&dir), ["HA-SEPARATE-TESTS"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn violation_in_a_nested_module_is_found() {
    let dir = make_crate(
        "nested_module",
        &[
            ("Cargo.toml", SAFETY_MANIFEST),
            ("src/lib.rs", SAFETY_ROOT),
            (
                "src/inner/deep.rs",
                "fn f(x: u8) -> u8 { match x { _ => 0 } }",
            ),
        ],
    );
    assert_eq!(violated_rules(&dir), ["HA-NO-MATCH"]);
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn crate_without_root_is_an_error() {
    let dir = make_crate(
        "no_root",
        &[("Cargo.toml", TOOL_MANIFEST), ("src/other.rs", "")],
    );
    assert!(check_crate(&dir).is_err());
}

/// @relation(SPH-PROC-012, scope=function, role=Verifies)
#[test]
fn metrics_separate_implementation_and_test_lines() {
    let implementation = "//! Doc.\n\nfn f(a: bool, b: bool) -> u8 {\n    if a && b {\n        return 1;\n    }\n    0\n}\n";
    let dir = make_crate(
        "metrics",
        &[
            ("src/lib.rs", implementation),
            ("src/tests.rs", "fn t() {}\n"),
            ("src/proofs.rs", "fn p() {}\n"),
            ("tests/it.rs", "fn u() {}\n// comment\n"),
        ],
    );
    let metrics = measure_crate(&dir).expect("crate is measurable");
    assert_eq!(metrics.implementation_lines, 6);
    assert_eq!(metrics.test_lines, 3);
    let [function] = metrics.functions.as_slice() else {
        panic!("one function expected, got {:?}", metrics.functions);
    };
    assert_eq!(function.name, "f");
    assert_eq!(function.code_lines, 6);
    assert_eq!(function.cyclomatic, 3);
    assert_eq!(function.cognitive, 2);
    assert_eq!(function.decisions, 1);
}

/// @relation(SPH-PROC-012, scope=function, role=Verifies)
#[test]
fn metrics_count_each_decision_once() {
    let implementation = "//! Doc.\n\nfn f(a: bool, b: bool, c: Option<u8>) -> Option<u8> {\n    let both = a && b;\n    if a || b {\n        return None;\n    } else if both {\n        return Some(1);\n    }\n    let Some(d) = c else {\n        return None;\n    };\n    for _ in 0..d {}\n    while a && !b {}\n    let e = match d {\n        0 => 1,\n        _ => 2,\n    };\n    Some(c? + e)\n}\n";
    let dir = make_crate("decisions", &[("src/lib.rs", implementation)]);
    let metrics = measure_crate(&dir).expect("crate is measurable");
    match metrics.functions.as_slice() {
        // The assignment, the if, the else if, the let-else, the for, the while, the match and
        // the `?`. The `||` of the if and the `&&` of the while are part of their decisions.
        [function] => assert_eq!(function.decisions, 8),
        other => panic!("one function expected, got {other:?}"),
    }
}

/// @relation(SPH-PROC-012, scope=function, role=Verifies)
#[test]
fn metrics_count_a_file_that_only_a_proof_build_compiles_as_verification() {
    let dir = make_crate(
        "proof_only",
        &[
            (
                "src/lib.rs",
                "//! Doc.\n\nfn f(a: bool) -> u8 {\n    if a {\n        return 1;\n    }\n    0\n}\n",
            ),
            (
                "src/spec.rs",
                "//! Doc.\n#![cfg(hax)]\n\nfn holds(a: bool) -> bool {\n    a && !a\n}\n",
            ),
        ],
    );
    let metrics = measure_crate(&dir).expect("crate is measurable");
    match metrics.functions.as_slice() {
        [function] => assert_eq!(function.name, "f"),
        other => panic!("only the implementation function expected, got {other:?}"),
    }
    assert_eq!(metrics.implementation_lines, 6);
    assert_eq!(metrics.test_lines, 4);
}

const BUDGET_MANIFEST: &str = "[package]\nname = \"fixture\"\n\n[package.metadata.helsing]\nprofile = \"safety\"\narithmetic = \"total\"\nunsafe_budget = 2\n";
const BUDGET_ROOT: &str = "//! A crate.\n#![deny(unsafe_code)]\nmod hw;\n";
const TWO_SITES: &str = "//! Hardware.\n\n/// Reads a register.\npub fn read(address: usize) -> u32 {\n    // SAFETY: the address is a device register that the caller owns.\n    #[allow(unsafe_code)]\n    unsafe {\n        core::ptr::read_volatile(address as *const u32)\n    }\n}\n\n// SAFETY: the symbol is the reset entry; nothing else defines it.\n#[unsafe(no_mangle)]\npub extern \"C\" fn reset() {}\n";

/// @relation(SPH-PROC-004, scope=function, role=Verifies)
#[test]
fn unsafe_sites_within_the_budget_pass() {
    let dir = make_crate(
        "unsafe_budget_met",
        &[
            ("Cargo.toml", BUDGET_MANIFEST),
            ("src/lib.rs", BUDGET_ROOT),
            ("src/hw.rs", TWO_SITES),
        ],
    );
    assert!(
        violated_rules(&dir).is_empty(),
        "{:?}",
        violated_rules(&dir)
    );
}

/// @relation(SPH-PROC-004, scope=function, role=Verifies)
#[test]
fn unsafe_site_count_other_than_the_budget_is_a_violation() {
    let manifest = BUDGET_MANIFEST.replace("unsafe_budget = 2", "unsafe_budget = 3");
    let dir = make_crate(
        "unsafe_budget_differs",
        &[
            ("Cargo.toml", &manifest),
            ("src/lib.rs", BUDGET_ROOT),
            ("src/hw.rs", TWO_SITES),
        ],
    );
    assert_eq!(violated_rules(&dir), ["HA-UNSAFE-BUDGET"]);
}

/// @relation(SPH-PROC-004, scope=function, role=Verifies)
#[test]
fn unsafe_site_without_a_safety_comment_is_a_violation() {
    let uncommented = TWO_SITES.replace(
        "    // SAFETY: the address is a device register that the caller owns.\n",
        "",
    );
    let dir = make_crate(
        "unsafe_without_comment",
        &[
            ("Cargo.toml", BUDGET_MANIFEST),
            ("src/lib.rs", BUDGET_ROOT),
            ("src/hw.rs", &uncommented),
        ],
    );
    assert_eq!(violated_rules(&dir), ["HA-UNSAFE-BUDGET"]);
}

/// @relation(SPH-PROC-004, scope=function, role=Verifies)
#[test]
fn crate_with_a_budget_shall_deny_unsafe_code() {
    let dir = make_crate(
        "unsafe_budget_not_denied",
        &[
            ("Cargo.toml", BUDGET_MANIFEST),
            ("src/lib.rs", "//! A crate.\nmod hw;\n"),
            ("src/hw.rs", TWO_SITES),
        ],
    );
    assert_eq!(violated_rules(&dir), ["HA-UNSAFE-BUDGET"]);
}

/// @relation(SPH-PROC-004, scope=function, role=Verifies)
#[test]
fn unsafe_in_a_crate_without_a_budget_is_a_violation() {
    let dir = make_crate(
        "unsafe_without_budget",
        &[
            ("Cargo.toml", SAFETY_MANIFEST),
            (
                "src/lib.rs",
                "//! A crate.\n#![forbid(unsafe_code)]\nmod hw;\n",
            ),
            ("src/hw.rs", TWO_SITES),
        ],
    );
    assert_eq!(violated_rules(&dir), ["HA-UNSAFE-BUDGET"]);
}

/// @relation(SPH-PROC-004, scope=function, role=Verifies)
#[test]
fn safety_comment_may_continue_on_more_lines() {
    let long = TWO_SITES.replace(
        "    // SAFETY: the address is a device register that the caller owns.\n",
        "    // SAFETY: the address is a device register\n    // that the caller owns.\n",
    );
    let dir = make_crate(
        "unsafe_long_comment",
        &[
            ("Cargo.toml", BUDGET_MANIFEST),
            ("src/lib.rs", BUDGET_ROOT),
            ("src/hw.rs", &long),
        ],
    );
    assert!(
        violated_rules(&dir).is_empty(),
        "{:?}",
        violated_rules(&dir)
    );
}

/// @relation(SPH-PROC-004, scope=function, role=Verifies)
#[test]
fn ordinary_comment_does_not_justify_an_unsafe_site() {
    let plain = TWO_SITES.replace(
        "    // SAFETY: the address is a device register that the caller owns.\n",
        "    // Reads the register.\n",
    );
    let dir = make_crate(
        "unsafe_plain_comment",
        &[
            ("Cargo.toml", BUDGET_MANIFEST),
            ("src/lib.rs", BUDGET_ROOT),
            ("src/hw.rs", &plain),
        ],
    );
    assert_eq!(violated_rules(&dir), ["HA-UNSAFE-BUDGET"]);
}

/// @relation(SPH-PROC-004, scope=function, role=Verifies)
#[test]
fn unsafe_in_a_macro_body_counts_against_the_budget() {
    let in_macro = "//! Hardware.\n\nmacro_rules! read {\n    ($address:expr) => {\n        \
                    // SAFETY: the address is a device register that the caller owns.\n        \
                    unsafe { core::ptr::read_volatile($address) }\n    };\n}\n";
    let manifest = BUDGET_MANIFEST.replace("unsafe_budget = 2", "unsafe_budget = 1");
    let dir = make_crate(
        "unsafe_in_macro_body",
        &[
            ("Cargo.toml", &manifest),
            ("src/lib.rs", BUDGET_ROOT),
            ("src/hw.rs", in_macro),
        ],
    );
    let report = check_crate(&dir).expect("crate is readable");
    assert_eq!(
        report.unsafe_sites, 1,
        "the macro body holds one unsafe site"
    );
    assert!(report.violations.is_empty(), "{:?}", report.violations);
}

/// @relation(SPH-PROC-004, scope=function, role=Verifies)
#[test]
fn unsafe_in_a_macro_of_verification_code_counts_against_the_budget() {
    let in_proof = "//! Hardware.\n\n#[cfg(kani)]\nfn harness() {\n    m!(\n        \
                    // SAFETY: the proof reads a value that it owns.\n        \
                    unsafe { core::ptr::read_volatile(&0u32) }\n    );\n}\n";
    let manifest = BUDGET_MANIFEST.replace("unsafe_budget = 2", "unsafe_budget = 1");
    let dir = make_crate(
        "unsafe_in_verification_macro",
        &[
            ("Cargo.toml", &manifest),
            ("src/lib.rs", BUDGET_ROOT),
            ("src/hw.rs", in_proof),
        ],
    );
    let report = check_crate(&dir).expect("crate is readable");
    assert_eq!(
        report.unsafe_sites, 1,
        "the unsafe block in the macro argument counts"
    );
    assert!(report.violations.is_empty(), "{:?}", report.violations);
}
