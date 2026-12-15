// @relation(SPH-PROC-001, SPH-PROC-002, SPH-PROC-003, SPH-PROC-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Checks every source file of a crate, and the declarations of its manifest and its root.

use crate::profile::{Declaration, Profile, read_declaration};
use crate::rules::{self, Rule};
use crate::source::scan_source;
use crate::visitor::{Finding, UnsafeSite};
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// A rule violation at one place in a crate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The rule that the code breaks.
    pub rule: Rule,
    /// The file, relative to the crate directory.
    pub file: PathBuf,
    /// The 1-based line, or 0 for a rule on the whole crate.
    pub line: usize,
}

impl fmt::Display for Violation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}: {}: {}",
            self.file.display(),
            self.line,
            self.rule.id,
            self.rule.summary
        )
    }
}

/// The result of a crate check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Each violation that no allowance permits.
    pub violations: Vec<Violation>,
    /// Each site that an `HA-ALLOW` comment permits.
    pub allowances: Vec<Violation>,
    /// The number of `unsafe` sites (HA-UNSAFE-BUDGET).
    pub unsafe_sites: usize,
}

/// A failure to read or parse the crate.
#[derive(Debug)]
pub enum CheckError {
    /// A file or directory could not be read.
    Read {
        /// The path that could not be read.
        path: PathBuf,
        /// The cause.
        source: std::io::Error,
    },
    /// A file is not valid Rust.
    Parse {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: syn::Error,
    },
    /// The crate manifest is not TOML.
    Manifest {
        /// The manifest.
        path: PathBuf,
        /// The parser message.
        message: String,
    },
    /// The crate has neither `src/lib.rs` nor `src/main.rs`.
    NoRoot,
}

impl fmt::Display for CheckError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let CheckError::Read { path, source } = self {
            return write!(formatter, "read {}: {source}", path.display());
        }
        if let CheckError::Parse { path, source } = self {
            return write!(formatter, "parse {}: {source}", path.display());
        }
        if let CheckError::Manifest { path, message } = self {
            return write!(formatter, "manifest {}: {message}", path.display());
        }
        formatter.write_str("the crate has neither src/lib.rs nor src/main.rs")
    }
}

/// Checks the crate in `crate_dir` against the profile that its `Cargo.toml` declares
/// (HA-PROFILE). A crate that declares no checked profile gives one `HA-PROFILE` violation, because
/// only a `Safety` or `Tool` crate runs the checker.
///
/// # Errors
///
/// Gives an error when a file cannot be read or parsed, or the crate has no root file.
pub fn check_crate(crate_dir: &Path) -> Result<Report, CheckError> {
    let manifest_path = crate_dir.join("Cargo.toml");
    let manifest = read_source(&manifest_path);
    let Ok(manifest) = manifest else {
        return Err(error_of(manifest));
    };
    let declaration = read_declaration(&manifest);
    let Ok(declaration) = declaration else {
        return Err(manifest_error(declaration, &manifest_path));
    };
    let Some(profile) = declaration.profile else {
        let mut report = Report::default();
        push_crate_violation(&mut report, Path::new("Cargo.toml"), rules::DECLARE_PROFILE);
        return Ok(report);
    };
    if profile == Profile::Baseline {
        return Ok(Report::default());
    }
    if profile == Profile::Qm {
        return check_test_placement(crate_dir);
    }
    let report = check_sources(profile, crate_dir);
    let Ok(mut report) = report else {
        return report;
    };
    let root = find_root(&crate_dir.join("src"));
    let Some(root) = root else {
        return Err(CheckError::NoRoot);
    };
    let root_checked = check_root(profile, &declaration, crate_dir, &root, &mut report);
    let Ok(()) = root_checked else {
        return Err(error_of(root_checked));
    };
    Ok(report)
}

/// Checks each source file under `src/` of the crate in `crate_dir` against the source rules of
/// `profile`. It does not read the crate manifest.
///
/// Verification files are not checked against the implementation rules: each `tests.rs` and
/// `proofs.rs`, and each file under a `tests` or a `proofs` directory (HA-SEPARATE-TESTS).
///
/// # Errors
///
/// Gives an error when a file cannot be read or parsed.
pub fn check_sources(profile: Profile, crate_dir: &Path) -> Result<Report, CheckError> {
    let source_dir = crate_dir.join("src");
    let mut files = Vec::new();
    let collected = collect_rust_files(&source_dir, &mut files);
    let Ok(()) = collected else {
        return Err(read_error(collected, &source_dir));
    };
    files.sort();
    let mut report = Report::default();
    for file in &files {
        let checked = check_file(profile, crate_dir, file, &mut report);
        let Ok(()) = checked else {
            return Err(error_of(checked));
        };
    }
    Ok(report)
}

/// Checks a QM crate: only the placement of its tests (HA-SEPARATE-TESTS). The other source rules
/// are those of the base rules of the standard, which the workspace lints apply.
fn check_test_placement(crate_dir: &Path) -> Result<Report, CheckError> {
    let report = check_sources(Profile::Tool, crate_dir);
    let Ok(report) = report else {
        return report;
    };
    let mut placement = Report::default();
    for violation in report.violations {
        if violation.rule.id == rules::SEPARATE_TESTS.id {
            placement.violations.push(violation);
        }
    }
    Ok(placement)
}

/// Gives the error of a failed result.
fn error_of<T>(result: Result<T, CheckError>) -> CheckError {
    let Err(error) = result else {
        return CheckError::NoRoot;
    };
    error
}

/// Gives the error of a failed input or output.
fn io_error_of<T>(result: std::io::Result<T>) -> std::io::Error {
    let Err(error) = result else {
        return std::io::Error::other("no error");
    };
    error
}

fn manifest_error(result: Result<Declaration, String>, path: &Path) -> CheckError {
    let Err(message) = result else {
        return CheckError::NoRoot;
    };
    CheckError::Manifest {
        path: path.to_path_buf(),
        message,
    }
}

fn read_error<T>(result: std::io::Result<T>, path: &Path) -> CheckError {
    let Err(source) = result else {
        return CheckError::NoRoot;
    };
    CheckError::Read {
        path: path.to_path_buf(),
        source,
    }
}

fn collect_rust_files(dir: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let entries = fs::read_dir(dir);
    let Ok(entries) = entries else {
        return Err(io_error_of(entries));
    };
    for entry in entries {
        let Ok(entry) = entry else {
            return Err(io_error_of(entry));
        };
        let path = entry.path();
        let is_verification = is_verification_path(&path);
        if is_verification {
            continue;
        }
        if path.is_dir() {
            let nested = collect_rust_files(&path, files);
            let Ok(()) = nested else {
                return nested;
            };
            continue;
        }
        let is_rust = path.extension() == Some(OsStr::new("rs"));
        if is_rust {
            files.push(path);
        }
    }
    Ok(())
}

/// Tells whether a path holds verification code: a `tests.rs` or `proofs.rs` file, or a `tests` or
/// `proofs` directory (HA-SEPARATE-TESTS).
pub(crate) fn is_verification_path(path: &Path) -> bool {
    let stem = path.file_stem();
    let is_tests = stem == Some(OsStr::new("tests"));
    let is_proofs = stem == Some(OsStr::new("proofs"));
    let is_rust_file = path.extension() == Some(OsStr::new("rs"));
    let is_dir = path.extension().is_none();
    let named = is_tests || is_proofs;
    let kind_matches = is_rust_file || is_dir;
    named && kind_matches
}

fn relative(crate_dir: &Path, file: &Path) -> PathBuf {
    let Ok(stripped) = file.strip_prefix(crate_dir) else {
        return file.to_path_buf();
    };
    stripped.to_path_buf()
}

fn read_source(file: &Path) -> Result<String, CheckError> {
    let text = fs::read_to_string(file);
    let Ok(text) = text else {
        return Err(read_error(text, file));
    };
    Ok(text)
}

fn check_file(
    profile: Profile,
    crate_dir: &Path,
    file: &Path,
    report: &mut Report,
) -> Result<(), CheckError> {
    let text = read_source(file);
    let Ok(text) = text else {
        return Err(error_of(text));
    };
    let scanned = scan_source(profile, &text);
    let Ok((findings, sites)) = scanned else {
        return Err(parse_error(scanned, file));
    };
    let file = relative(crate_dir, file);
    for finding in findings {
        push_finding(report, &file, finding);
    }
    for site in sites {
        push_unsafe_site(report, &file, site);
    }
    Ok(())
}

/// Counts an `unsafe` site, and records it as a violation when no `// SAFETY:` comment justifies
/// it (HA-UNSAFE-BUDGET).
fn push_unsafe_site(report: &mut Report, file: &Path, site: UnsafeSite) {
    report.unsafe_sites = report.unsafe_sites.saturating_add(1);
    if site.justified {
        return;
    }
    report.violations.push(Violation {
        rule: rules::UNSAFE_BUDGET,
        file: file.to_path_buf(),
        line: site.line,
    });
}

type Scanned = (Vec<Finding>, Vec<UnsafeSite>);

fn parse_error(result: Result<Scanned, syn::Error>, path: &Path) -> CheckError {
    let Err(source) = result else {
        return CheckError::NoRoot;
    };
    CheckError::Parse {
        path: path.to_path_buf(),
        source,
    }
}

fn push_finding(report: &mut Report, file: &Path, finding: Finding) {
    let violation = Violation {
        rule: finding.rule,
        file: file.to_path_buf(),
        line: finding.line,
    };
    if finding.allowed {
        report.allowances.push(violation);
        return;
    }
    report.violations.push(violation);
}

fn find_root(source_dir: &Path) -> Option<PathBuf> {
    let library = source_dir.join("lib.rs");
    if library.is_file() {
        return Some(library);
    }
    let binary = source_dir.join("main.rs");
    if binary.is_file() {
        return Some(binary);
    }
    None
}

/// Checks the declarations of a Safety crate (HA-ARITHMETIC, HA-UNSAFE-BUDGET).
fn check_root(
    profile: Profile,
    declaration: &Declaration,
    crate_dir: &Path,
    root: &Path,
    report: &mut Report,
) -> Result<(), CheckError> {
    let is_safety = profile == Profile::Safety;
    if !is_safety {
        return Ok(());
    }
    let mut arithmetic_valid = false;
    if let Some(arithmetic) = &declaration.arithmetic {
        arithmetic_valid = is_arithmetic_discipline(arithmetic);
    }
    if !arithmetic_valid {
        push_crate_violation(
            report,
            Path::new("Cargo.toml"),
            rules::ARITHMETIC_DISCIPLINE,
        );
    }
    let text = read_source(root);
    let Ok(text) = text else {
        return Err(error_of(text));
    };
    let root_file = relative(crate_dir, root);
    let within_budget = obeys_unsafe_budget(declaration, &text, report.unsafe_sites);
    if !within_budget {
        push_crate_violation(report, &root_file, rules::UNSAFE_BUDGET);
    }
    Ok(())
}

/// Tells whether a Safety crate obeys HA-UNSAFE-BUDGET. A crate without a budget forbids `unsafe`
/// code and holds no `unsafe` site. A crate with a budget denies `unsafe` code, so that each site
/// needs an `allow`, and holds exactly the number of sites that the budget gives.
fn obeys_unsafe_budget(declaration: &Declaration, root_text: &str, sites: usize) -> bool {
    if !declaration.has_unsafe_budget {
        let forbids = root_text.contains("#![forbid(unsafe_code)]");
        return forbids && sites == 0;
    }
    let denies = root_text.contains("#![deny(unsafe_code)]");
    let counted = declaration.unsafe_budget == Some(sites);
    denies && counted
}

fn is_arithmetic_discipline(value: &str) -> bool {
    let proven = value == "proven";
    let total = value == "total";
    let trapped = value == "trapped";
    proven || total || trapped
}

fn push_crate_violation(report: &mut Report, file: &Path, rule: Rule) {
    report.violations.push(Violation {
        rule,
        file: file.to_path_buf(),
        line: 0,
    });
}
