// @relation(SPH-PORT-001, SPH-PORT-002, SPH-PROC-001, SPH-PROC-003, SPH-PROC-005, SPH-HOST-008, SPH-PROC-020, SPH-STK-040, SPH-LIB-MSG-001, SPH-LIB-MSG-010, SPH-DBG-001, SPH-LIB-EXFAT-002, SPH-LIB-DEV-002, SPH-TGT-011, SPH-LIB-MSC-013, SPH-PORT-065, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests that the crates of this repository obey the rules that only an inspection of the
//! repository can check: the portability layers, the profile of each crate, and the separation
//! of tests from implementation.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_ha_lint::{Profile, check_crate, check_sources, read_declaration};
use std::fs;
use std::path::{Path, PathBuf};

/// The directory that holds the kernel, tool, target, driver and library crates.
const CRATE_DIRS: [&str; 1] = ["crates"];

/// The directories of a demonstration system. Their crates go into no product executable.
const DEMO_DIRS: [&str; 2] = ["demos", "target-image"];

/// The directories that the search for crates does not enter: build output, version control, and
/// the spikes and the fuzz crates, which are not workspace members.
const SKIPPED_DIRS: [&str; 6] = [
    "target",
    "build",
    "experiments",
    "fuzz",
    "node_modules",
    ".git",
];

/// The pre-existing software elements that a Safety crate may use (HA-QUALIFIED-DEPS). Each one
/// has an entry in the pre-existing software register.
const SAFETY_PRE_EXISTING: [&str; 1] = ["embedded-hal"];

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn repository_root() -> PathBuf {
    crates_dir().join("..")
}

/// Gives the directory of each crate at any depth below `dir`. A crate holds no other crate.
fn crate_dirs_below(dir: &Path) -> Vec<PathBuf> {
    if dir.join("Cargo.toml").is_file() {
        return vec![dir.to_path_buf()];
    }
    let mut dirs = Vec::new();
    for entry in fs::read_dir(dir).expect("crate directory") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            dirs.extend(crate_dirs_below(&path));
        }
    }
    dirs
}

/// Gives each directory named `name` in the repository tree, at any depth, so that a second
/// workspace in a subdirectory obeys the same rules.
fn dirs_named(name: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![repository_root()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("readable") {
            let path = entry.expect("entry").path();
            let file = path
                .file_name()
                .and_then(|file| file.to_str())
                .unwrap_or("");
            let hidden = file.starts_with('.');
            if !path.is_dir() || path.is_symlink() || hidden || SKIPPED_DIRS.contains(&file) {
                continue;
            }
            if file == name {
                found.push(path);
            } else {
                stack.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Gives the directory of each crate below `crates/`.
fn library_dirs() -> Vec<PathBuf> {
    CRATE_DIRS
        .iter()
        .flat_map(|dir| dirs_named(dir))
        .flat_map(|dir| crate_dirs_below(&dir))
        .collect()
}

/// Gives the directory of each crate at any depth below `dir`, with each crate inside another crate,
/// such as the task library of a demonstration system.
fn nested_crate_dirs_below(dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if dir.join("Cargo.toml").is_file() {
        dirs.push(dir.to_path_buf());
    }
    for entry in fs::read_dir(dir).expect("crate directory") {
        let path = entry.expect("entry").path();
        let file = path
            .file_name()
            .and_then(|file| file.to_str())
            .unwrap_or("");
        if path.is_dir() && !path.is_symlink() && !["src", "tests"].contains(&file) {
            dirs.extend(nested_crate_dirs_below(&path));
        }
    }
    dirs
}

/// Gives the directory of each crate of a demonstration system.
fn demonstration_dirs() -> Vec<PathBuf> {
    DEMO_DIRS
        .iter()
        .flat_map(|dir| dirs_named(dir))
        .flat_map(|dir| nested_crate_dirs_below(&dir))
        .collect()
}

/// Gives the directory of the crate `name` below `crates/`.
fn crate_dir(name: &str) -> PathBuf {
    for candidate in library_dirs() {
        if candidate.file_name().is_some_and(|file| file == name) {
            return candidate;
        }
    }
    panic!("no crate {name} under {CRATE_DIRS:?}")
}

fn manifest(name: &str) -> String {
    fs::read_to_string(crate_dir(name).join("Cargo.toml")).expect("read Cargo.toml")
}

/// Gives the folder name of each crate below `crates/`, in name order.
fn crate_names() -> Vec<String> {
    let mut names: Vec<String> = library_dirs()
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Gives the value of `key` in `[package.metadata.helsing]` of the crate in `dir`.
fn metadata_value(dir: &Path, key: &str) -> Option<toml::Value> {
    let text = fs::read_to_string(dir.join("Cargo.toml")).expect("read Cargo.toml");
    let value: toml::Table = text.parse().expect("Cargo.toml is TOML");
    value
        .get("package")?
        .get("metadata")?
        .get("helsing")?
        .get(key)
        .cloned()
}

/// Gives the declared profile of the crate in `dir`.
fn profile_of(dir: &Path) -> Option<Profile> {
    let text = fs::read_to_string(dir.join("Cargo.toml")).expect("read Cargo.toml");
    read_declaration(&text).expect("Cargo.toml is TOML").profile
}

/// Gives the name of each crate under `crates/` with `profile`.
fn crates_of(profile: Profile) -> Vec<String> {
    crate_names()
        .into_iter()
        .filter(|name| profile_of(&crate_dir(name)) == Some(profile))
        .collect()
}

/// Gives each dependency of a crate manifest with the directory of a path dependency.
fn dependencies(text: &str) -> Vec<(String, Option<String>)> {
    let value: toml::Table = text.parse().expect("Cargo.toml is TOML");
    let Some(table) = value.get("dependencies").and_then(|item| item.as_table()) else {
        return Vec::new();
    };
    table
        .iter()
        .map(|(name, item)| {
            let path = item
                .as_table()
                .and_then(|entry| entry.get("path"))
                .and_then(|path| path.as_str())
                .map(str::to_owned);
            (name.clone(), path)
        })
        .collect()
}

fn dependency_names(text: &str) -> Vec<String> {
    let value: toml::Table = text.parse().expect("Cargo.toml is TOML");
    let Some(dependencies) = value.get("dependencies").and_then(|item| item.as_table()) else {
        return Vec::new();
    };
    dependencies.keys().cloned().collect()
}

/// @relation(SPH-PROC-001, SPH-PROC-005, scope=function, role=Verifies)
#[test]
fn every_crate_declares_a_profile() {
    let mut dirs = library_dirs();
    dirs.extend(demonstration_dirs());
    for dir in dirs {
        assert!(
            profile_of(&dir).is_some(),
            "{} declares no profile",
            dir.display()
        );
    }
    for dir in demonstration_dirs() {
        assert_eq!(
            profile_of(&dir),
            Some(Profile::Baseline),
            "{} goes into no product executable",
            dir.display()
        );
    }
}

/// @relation(SPH-PROC-005, scope=function, role=Verifies)
#[test]
fn safety_crates_depend_only_on_safety_crates() {
    for name in crates_of(Profile::Safety) {
        let dir = crate_dir(&name);
        for (dependency, path) in dependencies(&manifest(&name)) {
            let Some(path) = path else {
                assert!(
                    SAFETY_PRE_EXISTING.contains(&dependency.as_str()),
                    "Safety crate {name} depends on {dependency}, which the register does not \
                     list for Safety crates (HA-QUALIFIED-DEPS)"
                );
                continue;
            };
            assert_eq!(
                profile_of(&dir.join(&path)),
                Some(Profile::Safety),
                "Safety crate {name} depends on {dependency}, which is not a Safety crate"
            );
        }
    }
}

/// @relation(SPH-PROC-001, scope=function, role=Verifies)
#[test]
fn every_safety_and_tool_crate_passes_the_checker() {
    for name in crate_names() {
        let report = check_crate(&crate_dir(&name)).expect("readable");
        assert!(
            report.violations.is_empty(),
            "{name}: {:?}",
            report.violations
        );
    }
}

/// @relation(SPH-PROC-002, scope=function, role=Verifies)
#[test]
fn every_safety_and_tool_crate_runs_the_checker_from_its_build_script() {
    let checked = crates_of(Profile::Safety)
        .into_iter()
        .chain(crates_of(Profile::Tool))
        .filter(|name| name != "ha-lint");
    for name in checked {
        let build = fs::read_to_string(crate_dir(&name).join("build.rs")).expect("build.rs");
        assert!(
            build.contains("hs_ha_lint::enforce("),
            "{name}/build.rs runs the checker"
        );
    }
}

/// @relation(SPH-PORT-001, SPH-PORT-002, SPH-STK-002, SPH-STK-040, scope=function, role=Verifies)
#[test]
fn portability_crate_has_no_dependency_and_safety_crates_are_no_std() {
    assert!(
        dependency_names(&manifest("port")).is_empty(),
        "the portability crate has none"
    );
    for name in crates_of(Profile::Safety) {
        let root = fs::read_to_string(crate_dir(&name).join("src/lib.rs")).expect("lib.rs");
        assert!(root.contains("no_std"), "{name} is no_std");
        assert!(
            !root.contains("extern crate alloc"),
            "{name} does not use alloc"
        );
    }
}

/// Gives the task library of each demonstration: the crate `tasks` of a demonstration system. The
/// cross recipe builds each one for the target.
fn task_libraries() -> Vec<PathBuf> {
    let libraries: Vec<PathBuf> = demonstration_dirs()
        .into_iter()
        .filter(|dir| dir.file_name().is_some_and(|file| file == "tasks"))
        .collect();
    assert!(!libraries.is_empty(), "no task library");
    libraries
}

/// @relation(SPH-STK-040, SPH-LIB-MSG-010, scope=function, role=Verifies)
#[test]
fn task_libraries_are_no_std_and_hold_no_host_device() {
    for dir in task_libraries() {
        let library = dir.display();
        let root = fs::read_to_string(dir.join("src/lib.rs")).expect("lib.rs");
        assert!(root.contains("no_std"), "{library} is no_std");
        assert!(
            !root.contains("extern crate alloc"),
            "{library} does not use alloc"
        );
        let text = fs::read_to_string(dir.join("Cargo.toml")).expect("read Cargo.toml");
        assert!(
            !dependency_names(&text).contains(&String::from("hs-sophron-host")),
            "{library} reaches a device only through a driver task, not through the host port"
        );
    }
}

/// The crates of the debug aids. No crate of the qualification surface depends on them.
const DEBUG_CRATES: [&str; 2] = ["hs-sophron-trace", "hs-sophron-gdb"];

/// @relation(SPH-DBG-001, scope=function, role=Verifies)
#[test]
fn no_safety_or_tool_crate_depends_on_a_debug_aid() {
    let mut qualified = crates_of(Profile::Safety);
    qualified.extend(crates_of(Profile::Tool));
    for name in qualified {
        let dependencies = dependency_names(&manifest(&name));
        for debug in DEBUG_CRATES {
            assert!(
                !dependencies.contains(&String::from(debug)),
                "{name} depends on the debug aid {debug}"
            );
        }
    }
}

/// @relation(SPH-PROC-003, scope=function, role=Verifies)
#[test]
fn no_source_file_holds_inline_tests() {
    let others = crates_of(Profile::Qm)
        .into_iter()
        .chain(crates_of(Profile::Baseline));
    for name in others {
        let report = check_sources(Profile::Tool, &crate_dir(&name)).expect("readable");
        let inline: Vec<_> = report
            .violations
            .iter()
            .filter(|violation| violation.rule.id == "HA-SEPARATE-TESTS")
            .collect();
        assert!(inline.is_empty(), "{name}: {inline:?}");
    }
}

/// @relation(SPH-HOST-008, scope=function, role=Verifies)
#[test]
fn host_port_states_that_it_gives_no_spatial_isolation() {
    let root = fs::read_to_string(crates_dir().join("host/src/lib.rs")).expect("lib.rs");
    assert!(root.contains("The host port gives no spatial isolation"));
}

/// @relation(SPH-LIB-MSG-001, scope=function, role=Verifies)
#[test]
fn messaging_crates_are_qm() {
    let messaging: Vec<PathBuf> = library_dirs()
        .into_iter()
        .filter(|dir| metadata_value(dir, "area") == Some(toml::Value::from("messaging")))
        .collect();
    assert!(!messaging.is_empty(), "no messaging crate");
    for dir in messaging {
        assert_eq!(
            profile_of(&dir),
            Some(Profile::Qm),
            "{} is QM, so no Safety crate can depend on it",
            dir.display()
        );
    }
}

/// @relation(SPH-PROC-020, scope=function, role=Verifies)
#[test]
fn every_recipe_builds_with_the_lock_file() {
    let justfile = fs::read_to_string(crates_dir().join("../justfile")).expect("justfile");
    // A command is an indented line of a recipe body. A recipe header names the recipes that it
    // depends on, and runs no command.
    for line in justfile
        .lines()
        .filter(|line| line.starts_with([' ', '\t']))
    {
        let builds = [
            "cargo build",
            "cargo test",
            "cargo clippy",
            "cargo doc",
            "kani --",
            " fuzz run ",
        ]
        .iter()
        .any(|command| line.contains(command));
        if builds {
            assert!(
                line.contains("--locked"),
                "recipe line without --locked: {line}"
            );
        }
    }
    // The recipe `kani` runs each harness through scripts/run_kani.py.
    let runner =
        fs::read_to_string(crates_dir().join("../scripts/run_kani.py")).expect("run_kani.py");
    let kani_runs: Vec<&str> = runner
        .lines()
        .filter(|line| line.contains(r#""kani""#) && line.contains(r#""--harness""#))
        .collect();
    assert!(!kani_runs.is_empty(), "run_kani.py runs Kani");
    for line in kani_runs {
        assert!(
            line.contains(r#""--locked""#),
            "Kani run of run_kani.py without --locked: {line}"
        );
    }
}

/// The patterns of a panic site in the storage crates (SPH-LIB-EXFAT-002).
const PANIC_SITES: [&str; 9] = [
    "panic!(",
    "unreachable!",
    "todo!",
    "unimplemented!",
    "assert!",
    "assert_eq!",
    "assert_ne!",
    ".unwrap()",
    ".expect(",
];

/// Gives each Rust implementation file under `dir`: not a `tests.rs`, a `proofs.rs` or a file
/// under a `tests` directory.
fn implementation_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("readable") {
            let path = entry.expect("entry").path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if ["tests", "tests.rs", "proofs.rs"].contains(&name) {
                continue;
            }
            let is_rust = path.extension().is_some_and(|extension| extension == "rs");
            if path.is_dir() {
                stack.push(path);
            } else if is_rust {
                files.push(path);
            }
        }
    }
    files
}

/// @relation(SPH-LIB-EXFAT-002, scope=function, role=Verifies)
#[test]
fn storage_crates_have_no_alloc_feature_and_no_panic_site() {
    let mut dirs: Vec<PathBuf> = ["exfat", "storage", "mcap", "usbd-msc"]
        .iter()
        .map(|name| crate_dir(name))
        .collect();
    dirs.extend(
        demonstration_dirs()
            .into_iter()
            .filter(|dir| dir.ends_with("recorder-parts")),
    );
    assert_eq!(dirs.len(), 5, "{dirs:?}");
    for dir in dirs {
        let name = dir.display();
        let text = fs::read_to_string(dir.join("Cargo.toml")).expect("read Cargo.toml");
        let value: toml::Table = text.parse().expect("Cargo.toml is TOML");
        let features = value.get("features").and_then(|item| item.as_table());
        let has_alloc = features.is_some_and(|table| table.contains_key("alloc"));
        assert!(!has_alloc, "{name} has no alloc feature");
        for path in implementation_files(&dir.join("src")) {
            let text = fs::read_to_string(&path).expect("source");
            // A comment holds no code, and a documentation example is a test.
            let code: Vec<&str> = text
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect();
            let joined = code.join("\n");
            for pattern in PANIC_SITES {
                assert!(
                    !joined.contains(pattern),
                    "{} holds `{pattern}`",
                    path.display()
                );
            }
        }
    }
}

/// @relation(SPH-LIB-DEV-002, scope=function, role=Verifies)
#[test]
fn every_driver_module_is_behind_a_feature_and_the_default_is_empty() {
    let mut dirs = library_dirs();
    dirs.extend(demonstration_dirs());
    let gated: Vec<PathBuf> = dirs
        .into_iter()
        .filter(|dir| {
            let text = fs::read_to_string(dir.join("Cargo.toml")).expect("read Cargo.toml");
            let value: toml::Table = text.parse().expect("Cargo.toml is TOML");
            value
                .get("features")
                .is_some_and(|features| features.get("all").is_some())
        })
        .collect();
    assert!(
        gated.iter().any(|dir| dir.ends_with("device-cores")),
        "{gated:?}"
    );
    for dir in gated {
        check_feature_gates(&dir);
    }
}

/// A crate with the feature `all` puts each module behind a feature. Checks that each module of the
/// crate in `dir` is behind a feature of its name, that the default
/// build holds no module, and that each dependency is optional.
fn check_feature_gates(dir: &Path) {
    let text = fs::read_to_string(dir.join("Cargo.toml")).expect("read Cargo.toml");
    let value: toml::Table = text.parse().expect("Cargo.toml is TOML");
    let features = value
        .get("features")
        .and_then(|item| item.as_table())
        .expect("features");
    let default = features
        .get("default")
        .and_then(|item| item.as_array())
        .expect("default");
    assert!(default.is_empty(), "the default build holds no module");
    let root = fs::read_to_string(dir.join("src/lib.rs")).expect("lib.rs");
    let lines: Vec<&str> = root.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        let Some(module) = line
            .strip_prefix("pub mod ")
            .and_then(|rest| rest.strip_suffix(';'))
        else {
            continue;
        };
        let gate = format!("#[cfg(feature = \"{module}\")]");
        assert_eq!(
            lines.get(index.wrapping_sub(1)).copied(),
            Some(gate.as_str()),
            "module {module}"
        );
        assert!(features.contains_key(module), "a feature named {module}");
    }
    let dependencies = value
        .get("dependencies")
        .and_then(|item| item.as_table())
        .expect("deps");
    for (name, spec) in dependencies {
        let optional = spec.get("optional").and_then(toml::Value::as_bool) == Some(true);
        assert!(optional, "dependency {name} is optional");
    }
}

/// Each entry of a task library implements the task trait, whose entry function is generic over the
/// task interface, so that the host port and a target run the same source; the cross recipe builds
/// each library for the target (SPH-TGT-011, SPH-PORT-093).
/// @relation(SPH-TGT-011, SPH-PORT-093, scope=function, role=Verifies)
#[test]
fn each_task_entry_of_a_task_library_implements_the_task_trait() {
    for dir in task_libraries() {
        let library = dir.display();
        let tasks = fs::read_to_string(dir.join("src/tasks.rs")).expect("tasks.rs");
        let entries = tasks.split("\nimpl Task for ").skip(1);
        let mut count = 0;
        for entry in entries {
            count += 1;
            let body = entry.split("\n}\n").next().expect("the impl block");
            let functions: Vec<&str> = body
                .lines()
                .filter(|line| line.starts_with("    fn "))
                .collect();
            assert_eq!(functions.len(), 1, "{library}: {body}");
            assert!(
                functions[0].starts_with("    fn run<S: Sys>("),
                "{library}: {body}"
            );
        }
        assert!(count > 0, "{library} holds task entries");
        let free = tasks
            .lines()
            .any(|line| line.starts_with("pub fn ") && line.contains("Timer<S>"));
        assert!(!free, "{library}: a task entry that is a free function");
    }
}

/// The text of a processor register or a processor instruction in Arm code: the System Control Space
/// and inline assembly. A chip layer reaches the processor through the processor operations of the
/// architecture layer.
const PROCESSOR_ACCESS: [&str; 4] = ["0xE000_E", "0xE000_F", "asm!", "naked_asm!"];
/// The TCM control registers of the Cortex-M7, CM7_ITCMCR and CM7_DTCMCR, which the memory
/// preparation of a chip layer may write (SPH-PORT-065).
const TCM_CONTROL: [&str; 2] = ["0XE000_EF90", "0XE000_EF94"];
/// The chip layers of a chip with a Cortex-M7 core, the only processor of the repository with TCM
/// control registers. A chip layer joins the list on purpose, in a reviewed change.
const CORTEX_M7_CHIPS: [&str; 2] = ["stm32h7x3", "s32k3"];

/// @relation(SPH-PORT-065, SPH-PORT-095, scope=function, role=Verifies)
#[test]
fn no_chip_layer_holds_a_processor_register_or_instruction() {
    let chips = crates_dir().join("targets/chip");
    let dirs = crate_dirs_below(&chips);
    assert!(!dirs.is_empty(), "no chip layer under {}", chips.display());
    for dir in dirs {
        for path in implementation_files(&dir.join("src")) {
            let text = fs::read_to_string(&path).expect("source");
            let code: Vec<&str> = text
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect();
            let joined = code.join("\n").to_uppercase();
            // The memory preparation runs before a stack exists, so it is the one assembly of a chip
            // layer, and the one place that may write the TCM control of the processor
            // (SPH-PORT-065, SPH-PORT-095), on a chip with a Cortex-M7 core. `tcm.rs` holds the value
            // that it writes, for a host test.
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            let is_preparation = name == "prepare.rs";
            let has_tcm = dir
                .file_name()
                .and_then(|chip| chip.to_str())
                .is_some_and(|chip| CORTEX_M7_CHIPS.contains(&chip));
            let checked = if has_tcm && (is_preparation || name == "tcm.rs") {
                TCM_CONTROL
                    .iter()
                    .fold(joined.clone(), |text, register| text.replace(register, ""))
            } else {
                joined.clone()
            };
            let refused = PROCESSOR_ACCESS
                .iter()
                .filter(|pattern| !(is_preparation && pattern.ends_with("asm!")));
            for pattern in refused {
                assert!(
                    !checked.contains(&pattern.to_uppercase()),
                    "{} holds `{pattern}`",
                    path.display()
                );
            }
        }
    }
}
