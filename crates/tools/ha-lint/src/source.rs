// @relation(SPH-PROC-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Checks one source file.

use crate::profile::Profile;
use crate::visitor::{Finding, RuleVisitor, UnsafeSite};
use syn::visit::Visit;

/// Checks the text of one source file, and gives each finding, permitted or not.
///
/// # Errors
///
/// Gives the parser error when the text is not a valid Rust file.
pub fn check_source(profile: Profile, source: &str) -> Result<Vec<Finding>, syn::Error> {
    let scanned = scan_source(profile, source);
    let Ok((findings, _)) = scanned else {
        return Err(scan_error(scanned));
    };
    Ok(findings)
}

/// Checks the text of one source file, and gives each finding and each `unsafe` site.
///
/// # Errors
///
/// Gives the parser error when the text is not a valid Rust file.
pub fn scan_source(
    profile: Profile,
    source: &str,
) -> Result<(Vec<Finding>, Vec<UnsafeSite>), syn::Error> {
    let parsed = syn::parse_file(source);
    let Ok(file) = parsed else {
        return Err(parse_error(parsed));
    };
    let mut visitor = RuleVisitor::new(profile, source);
    visitor.visit_file(&file);
    Ok(visitor.into_results())
}

fn scan_error<T>(result: Result<T, syn::Error>) -> syn::Error {
    let Err(error) = result else {
        return syn::Error::new(proc_macro2::Span::call_site(), "no error");
    };
    error
}

fn parse_error(result: Result<syn::File, syn::Error>) -> syn::Error {
    let Err(error) = result else {
        return syn::Error::new(proc_macro2::Span::call_site(), "no error");
    };
    error
}
