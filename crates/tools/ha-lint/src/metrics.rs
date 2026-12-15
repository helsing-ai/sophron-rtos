// @relation(SPH-PROC-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Size and complexity measurement of implementation code (SPH-PROC-012).
//!
//! Cyclomatic complexity counts one for the function and one for each `if`, `while`, `for`,
//! `loop`, `&&`, `||`, `let ... else`, `?` and each `match` arm after the first. Cognitive
//! complexity follows the published definition in outline: one for each break in the linear flow,
//! plus the nesting depth at that break.
//!
//! A decision is a point where the control flow takes one of two or more paths, or a sequence of
//! `&&` and `||` outside the condition of an `if` or a `while`. The count is one for each `if`,
//! `else if`, `while`, `for`, `match`, `let ... else` and `?`, and for each such sequence. LLVM
//! records MC/DC for the same sequences, so the count is the number of decisions that the tests
//! must take both ways.

use crate::scan::{CheckError, is_verification_path};
use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};
use syn::{BinOp, Expr};

/// The measurement of one function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionMetrics {
    /// The function name, with its impl type where there is one.
    pub name: String,
    /// The file, relative to the crate directory.
    pub file: PathBuf,
    /// The 1-based line of the signature.
    pub line: usize,
    /// Lines that hold code, without blank lines and comment lines.
    pub code_lines: usize,
    /// Cyclomatic complexity.
    pub cyclomatic: usize,
    /// Cognitive complexity.
    pub cognitive: usize,
    /// Decisions.
    pub decisions: usize,
}

/// The measurement of one crate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrateMetrics {
    /// Code lines of implementation files.
    pub implementation_lines: usize,
    /// Code lines of verification files: `tests.rs`, `proofs.rs`, files under `tests/` or
    /// `proofs/`, and files that only a proof build compiles (`#![cfg(hax)]`).
    pub test_lines: usize,
    /// Each implementation function.
    pub functions: Vec<FunctionMetrics>,
}

/// Measures the crate in `crate_dir`.
///
/// # Errors
///
/// Gives an error when a file cannot be read or parsed.
pub fn measure_crate(crate_dir: &Path) -> Result<CrateMetrics, CheckError> {
    let mut implementation = Vec::new();
    let mut tests = Vec::new();
    let walked = walk(
        &crate_dir.join("src"),
        false,
        &mut implementation,
        &mut tests,
    );
    let Ok(()) = walked else {
        return Err(walked_error(walked, crate_dir));
    };
    let test_dir = crate_dir.join("tests");
    if test_dir.is_dir() {
        let walked = walk(&test_dir, true, &mut implementation, &mut tests);
        let Ok(()) = walked else {
            return Err(walked_error(walked, crate_dir));
        };
    }
    implementation.sort();
    let mut metrics = CrateMetrics::default();
    for file in &tests {
        let text = read(file);
        let Ok(text) = text else {
            return Err(error_of(text));
        };
        metrics.test_lines = metrics.test_lines.saturating_add(count_code_lines(&text));
    }
    for file in &implementation {
        let measured = measure_file(crate_dir, file, &mut metrics);
        let Ok(()) = measured else {
            return Err(error_of(measured));
        };
    }
    Ok(metrics)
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

fn walked_error<T>(result: std::io::Result<T>, path: &Path) -> CheckError {
    let Err(source) = result else {
        return CheckError::NoRoot;
    };
    CheckError::Read {
        path: path.to_path_buf(),
        source,
    }
}

fn walk(
    dir: &Path,
    in_tests: bool,
    implementation: &mut Vec<PathBuf>,
    tests: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    let entries = fs::read_dir(dir);
    let Ok(entries) = entries else {
        return Err(io_error_of(entries));
    };
    for entry in entries {
        let Ok(entry) = entry else {
            return Err(io_error_of(entry));
        };
        let path = entry.path();
        let nested_in_tests = in_tests || is_verification_path(&path);
        if path.is_dir() {
            let nested = walk(&path, nested_in_tests, implementation, tests);
            let Ok(()) = nested else {
                return nested;
            };
            continue;
        }
        let is_rust = path.extension() == Some(std::ffi::OsStr::new("rs"));
        if !is_rust {
            continue;
        }
        if nested_in_tests {
            tests.push(path);
            continue;
        }
        implementation.push(path);
    }
    Ok(())
}

fn read(file: &Path) -> Result<String, CheckError> {
    let text = fs::read_to_string(file);
    let Ok(text) = text else {
        return Err(walked_error(text, file));
    };
    Ok(text)
}

fn measure_file(
    crate_dir: &Path,
    file: &Path,
    metrics: &mut CrateMetrics,
) -> Result<(), CheckError> {
    let text = read(file);
    let Ok(text) = text else {
        return Err(error_of(text));
    };
    let parsed = syn::parse_file(&text);
    let Ok(parsed) = parsed else {
        return Err(parse_error(parsed, file));
    };
    // A file that only a proof build compiles, for example the F* properties that only hax
    // extracts, goes into no executable, so it counts as verification code.
    if is_proof_only(&parsed.attrs) {
        metrics.test_lines = metrics.test_lines.saturating_add(count_code_lines(&text));
        return Ok(());
    }
    metrics.implementation_lines = metrics
        .implementation_lines
        .saturating_add(count_code_lines(&text));
    let relative = file.strip_prefix(crate_dir).unwrap_or(file).to_path_buf();
    let mut collector = FunctionCollector {
        lines: text.lines().collect(),
        file: relative,
        impl_type: None,
        functions: Vec::new(),
    };
    collector.visit_file(&parsed);
    metrics.functions.append(&mut collector.functions);
    Ok(())
}

/// Tells whether the inner attributes of a file hold `#![cfg(hax)]`, `#![cfg(kani)]` or
/// `#![cfg(test)]`.
fn is_proof_only(attributes: &[syn::Attribute]) -> bool {
    for attribute in attributes {
        if !attribute.path().is_ident("cfg") {
            continue;
        }
        let Ok(argument) = attribute.parse_args::<syn::Ident>() else {
            continue;
        };
        let proof = argument == "hax" || argument == "kani" || argument == "test";
        if proof {
            return true;
        }
    }
    false
}

fn parse_error(result: Result<syn::File, syn::Error>, path: &Path) -> CheckError {
    let Err(source) = result else {
        return CheckError::NoRoot;
    };
    CheckError::Parse {
        path: path.to_path_buf(),
        source,
    }
}

/// Tells whether a line holds code: not blank, and not only a comment.
fn is_code_line(line: &str) -> bool {
    let trimmed = line.trim();
    let blank = trimmed.is_empty();
    let comment = trimmed.starts_with("//");
    !blank && !comment
}

/// Counts the lines of a text that hold code.
pub fn count_code_lines(text: &str) -> usize {
    let mut count: usize = 0;
    for line in text.lines() {
        if is_code_line(line) {
            count = count.saturating_add(1);
        }
    }
    count
}

struct FunctionCollector<'source> {
    lines: Vec<&'source str>,
    file: PathBuf,
    impl_type: Option<String>,
    functions: Vec<FunctionMetrics>,
}

impl FunctionCollector<'_> {
    fn record(&mut self, ident: &syn::Ident, block: &syn::Block) {
        let start = ident.span().start().line;
        let end = block.brace_token.span.close().end().line;
        let mut code_lines: usize = 0;
        for index in start.saturating_sub(1)..end {
            let Some(line) = self.lines.get(index) else {
                continue;
            };
            if is_code_line(line) {
                code_lines = code_lines.saturating_add(1);
            }
        }
        let mut complexity = Complexity::default();
        complexity.visit_block(block);
        let name = if let Some(impl_type) = &self.impl_type {
            format!("{impl_type}::{ident}")
        } else {
            ident.to_string()
        };
        self.functions.push(FunctionMetrics {
            name,
            file: self.file.clone(),
            line: start,
            code_lines,
            cyclomatic: complexity.cyclomatic.saturating_add(1),
            cognitive: complexity.cognitive,
            decisions: complexity.decisions,
        });
    }
}

impl<'ast> Visit<'ast> for FunctionCollector<'_> {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.record(&node.sig.ident, &node.block);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let saved = self.impl_type.take();
        if let syn::Type::Path(path) = node.self_ty.as_ref() {
            if let Some(last) = path.path.segments.last() {
                self.impl_type = Some(last.ident.to_string());
            }
        }
        visit::visit_item_impl(self, node);
        self.impl_type = saved;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.record(&node.sig.ident, &node.block);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        let Some(block) = &node.default else {
            return;
        };
        self.record(&node.sig.ident, block);
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        let is_verification = crate::visitor::has_verification_cfg(&node.attrs);
        if is_verification {
            return;
        }
        visit::visit_item_mod(self, node);
    }
}

#[derive(Default)]
struct Complexity {
    cyclomatic: usize,
    cognitive: usize,
    decisions: usize,
    nesting: usize,
    inside_logical: bool,
    in_condition: bool,
}

impl Complexity {
    fn add_branch(&mut self) {
        self.cyclomatic = self.cyclomatic.saturating_add(1);
    }

    fn add_structure(&mut self) {
        self.cognitive = self
            .cognitive
            .saturating_add(1)
            .saturating_add(self.nesting);
    }

    fn add_flat(&mut self) {
        self.cognitive = self.cognitive.saturating_add(1);
    }

    fn add_decision(&mut self) {
        self.decisions = self.decisions.saturating_add(1);
    }

    /// Visits the condition of an `if` or a `while`. A sequence of `&&` and `||` there is part of
    /// the decision of the `if` or the `while`, not a decision of its own.
    fn visit_condition(&mut self, condition: &Expr) {
        let saved = self.in_condition;
        self.in_condition = true;
        self.visit_expr(condition);
        self.in_condition = saved;
    }
}

fn is_logical(op: &BinOp) -> bool {
    if let BinOp::And(_) = op {
        return true;
    }
    if let BinOp::Or(_) = op {
        return true;
    }
    false
}

impl<'ast> Visit<'ast> for Complexity {
    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        self.add_branch();
        self.add_structure();
        self.add_decision();
        self.visit_condition(&node.cond);
        self.nesting = self.nesting.saturating_add(1);
        self.visit_block(&node.then_branch);
        self.nesting = self.nesting.saturating_sub(1);
        let Some((_, else_branch)) = &node.else_branch else {
            return;
        };
        if let Expr::If(else_if) = else_branch.as_ref() {
            self.cyclomatic = self.cyclomatic.saturating_add(1);
            self.add_flat();
            self.add_decision();
            self.visit_condition(&else_if.cond);
            self.nesting = self.nesting.saturating_add(1);
            self.visit_block(&else_if.then_branch);
            self.nesting = self.nesting.saturating_sub(1);
            if let Some((_, rest)) = &else_if.else_branch {
                self.visit_expr(rest);
            }
            return;
        }
        self.add_flat();
        self.nesting = self.nesting.saturating_add(1);
        self.visit_expr(else_branch);
        self.nesting = self.nesting.saturating_sub(1);
    }

    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        self.add_branch();
        self.add_structure();
        self.add_decision();
        self.visit_condition(&node.cond);
        self.nesting = self.nesting.saturating_add(1);
        self.visit_block(&node.body);
        self.nesting = self.nesting.saturating_sub(1);
    }

    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        self.add_branch();
        self.add_structure();
        self.add_decision();
        self.visit_expr(&node.expr);
        self.nesting = self.nesting.saturating_add(1);
        self.visit_block(&node.body);
        self.nesting = self.nesting.saturating_sub(1);
    }

    fn visit_expr_loop(&mut self, node: &'ast syn::ExprLoop) {
        self.add_branch();
        self.add_structure();
        self.nesting = self.nesting.saturating_add(1);
        self.visit_block(&node.body);
        self.nesting = self.nesting.saturating_sub(1);
    }

    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        let extra_arms = node.arms.len().saturating_sub(1);
        self.cyclomatic = self.cyclomatic.saturating_add(extra_arms);
        self.add_structure();
        self.add_decision();
        self.visit_expr(&node.expr);
        self.nesting = self.nesting.saturating_add(1);
        for arm in &node.arms {
            self.visit_arm(arm);
        }
        self.nesting = self.nesting.saturating_sub(1);
    }

    fn visit_local(&mut self, node: &'ast syn::Local) {
        let mut has_else = false;
        if let Some(init) = &node.init {
            has_else = init.diverge.is_some();
        }
        if has_else {
            self.add_branch();
            self.add_flat();
            self.add_decision();
        }
        visit::visit_local(self, node);
    }

    fn visit_expr_try(&mut self, node: &'ast syn::ExprTry) {
        self.add_branch();
        self.add_decision();
        visit::visit_expr_try(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        let logical = is_logical(&node.op);
        if logical {
            self.add_branch();
        }
        let starts_sequence = logical && !self.inside_logical;
        if starts_sequence {
            self.add_flat();
        }
        let own_decision = starts_sequence && !self.in_condition;
        if own_decision {
            self.add_decision();
        }
        let saved = self.inside_logical;
        self.inside_logical = logical;
        visit::visit_expr_binary(self, node);
        self.inside_logical = saved;
    }

    fn visit_expr_closure(&mut self, node: &'ast syn::ExprClosure) {
        self.nesting = self.nesting.saturating_add(1);
        let saved = self.in_condition;
        self.in_condition = false;
        visit::visit_expr_closure(self, node);
        self.in_condition = saved;
        self.nesting = self.nesting.saturating_sub(1);
    }
}
