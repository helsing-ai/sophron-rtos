// @relation(SPH-PROC-002, SPH-PROC-003, SPH-PROC-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The syntax visitor that finds rule violations in one source file.

use crate::profile::Profile;
use crate::rules::{self, Rule};
use proc_macro2::{Delimiter, Group, Punct, Spacing, Span, TokenStream, TokenTree};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, BinOp, Expr, Meta, MetaList, Token};

/// The maximum number of conditions in one decision (HA-MAX-CONDITIONS).
const MAX_CONDITIONS: usize = 4;

/// The comment prefix that permits one site. The full form is `// HA-ALLOW(<rule>): <argument>`.
const ALLOWANCE_PREFIX: &str = "HA-ALLOW(";

/// The macros of the `assert` family (HA-NO-ASSERT).
const ASSERT_MACROS: [&str; 6] = [
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
];

/// The derive macros of `core`, the only derive macros that `Safety` code may use
/// (HA-NO-PROC-MACRO).
const CORE_DERIVES: [&str; 9] = [
    "Clone",
    "Copy",
    "Debug",
    "Default",
    "Eq",
    "Hash",
    "Ord",
    "PartialEq",
    "PartialOrd",
];

/// The attributes that the compiler reads itself. Each other single-name attribute is a
/// procedural macro (HA-NO-PROC-MACRO). The list is the "Built-in attributes index" of the Rust
/// Reference, without `proc_macro`, `proc_macro_attribute` and `proc_macro_derive`: these define a
/// procedural macro. It adds `unsafe`, which wraps an attribute such as `#[unsafe(no_mangle)]`.
const BUILTIN_ATTRIBUTES: [&str; 51] = [
    "allow",
    "automatically_derived",
    "cfg",
    "cfg_attr",
    "cold",
    "collapse_debuginfo",
    "crate_name",
    "crate_type",
    "debugger_visualizer",
    "default",
    "deny",
    "deprecated",
    "derive",
    "doc",
    "expect",
    "export_name",
    "feature",
    "forbid",
    "global_allocator",
    "ignore",
    "inline",
    "instruction_set",
    "link",
    "link_name",
    "link_ordinal",
    "link_section",
    "macro_export",
    "macro_use",
    "must_use",
    "naked",
    "no_builtins",
    "no_implicit_prelude",
    "no_link",
    "no_main",
    "no_mangle",
    "no_std",
    "non_exhaustive",
    "optimize",
    "panic_handler",
    "path",
    "recursion_limit",
    "repr",
    "should_panic",
    "target_feature",
    "test",
    "track_caller",
    "type_length_limit",
    "unsafe",
    "used",
    "warn",
    "windows_subsystem",
];

/// The tool namespaces of attributes that the compiler and its tools read, for example
/// `#[rustfmt::skip]` or `#[rustfmt::skip::macros(..)]`. They are not procedural macros
/// (HA-NO-PROC-MACRO).
const TOOL_NAMESPACES: [&str; 3] = ["clippy", "diagnostic", "rustfmt"];

/// The keywords that an operand follows. An identifier token that is not one of them ends an
/// operand, so a `?` after it is the try operator and a `|` after it is an operator.
const KEYWORDS_BEFORE_OPERAND: [&str; 20] = [
    "async", "box", "break", "dyn", "else", "for", "if", "impl", "in", "let", "match", "move",
    "mut", "ref", "return", "static", "unsafe", "where", "while", "yield",
];

/// The methods of `Option`, `Result`, `Iterator` and slices that make a decision with the closure
/// that they take, or that decide whether to call it (HA-NO-HIDDEN-DECISION). Without types, a
/// name stands for each method with that name, so `map` covers `Option::map` and also
/// `Iterator::map`. A `*_by_key` method is not in the list: its key function makes no decision,
/// and the comparison of the keys is the same as in the method without a function.
const DECIDING_METHODS: [&str; 45] = [
    "all",
    "and_then",
    "any",
    "binary_search_by",
    "chunk_by",
    "dedup_by",
    "filter",
    "filter_map",
    "find",
    "find_map",
    "get_or_insert_with",
    "inspect",
    "inspect_err",
    "is_err_and",
    "is_none_or",
    "is_ok_and",
    "is_some_and",
    "is_sorted_by",
    "map",
    "map_err",
    "map_or",
    "map_or_else",
    "map_while",
    "max_by",
    "min_by",
    "ok_or_else",
    "or_else",
    "partition",
    "partition_point",
    "position",
    "retain",
    "retain_mut",
    "rfind",
    "rposition",
    "skip_while",
    "sort_by",
    "sort_unstable_by",
    "take_if",
    "take_while",
    "then",
    "try_fold",
    "try_for_each",
    "unwrap_or_default",
    "unwrap_or_else",
    "zip_with",
];

/// One finding of the visitor: the rule, the line it is on, and whether a comment permits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The rule that the code breaks.
    pub rule: Rule,
    /// The 1-based line of the code.
    pub line: usize,
    /// True when the line before holds `// HA-ALLOW(<rule>): <argument>`.
    pub allowed: bool,
}

/// The comment that justifies an `unsafe` site (HA-UNSAFE-BUDGET).
const SAFETY_COMMENT: &str = "// SAFETY:";

/// One `unsafe` site: an `unsafe` block, function, implementation, trait or extern block, or an
/// `#[unsafe(...)]` attribute (HA-UNSAFE-BUDGET).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnsafeSite {
    /// The 1-based line of the site.
    pub line: usize,
    /// True when a `// SAFETY:` comment is above the site, with only attributes between.
    pub justified: bool,
}

/// Walks one file and records each finding.
pub struct RuleVisitor<'source> {
    profile: Profile,
    lines: Vec<&'source str>,
    inside_decision: bool,
    /// True inside code that only a verification build compiles: `cfg(test)`, `cfg(kani)` or
    /// `cfg(hax)`. That code goes into no vehicle, so HA-NO-PROC-MACRO and HA-MACRO-EXPANSION do
    /// not apply to it. The visit of each node kind that can hold an attribute restores the flag,
    /// so a verification `cfg` covers only its own node.
    verification_only: bool,
    /// True while the visitor checks the body or the arguments of a macro (HA-MACRO-EXPANSION).
    scanning_macro: bool,
    findings: Vec<Finding>,
    unsafe_sites: Vec<UnsafeSite>,
}

impl<'source> RuleVisitor<'source> {
    /// Creates a visitor for one file of a crate with the given profile.
    pub fn new(profile: Profile, source: &'source str) -> Self {
        RuleVisitor {
            profile,
            lines: source.lines().collect(),
            inside_decision: false,
            verification_only: false,
            scanning_macro: false,
            findings: Vec::new(),
            unsafe_sites: Vec::new(),
        }
    }

    /// Gives the findings and the `unsafe` sites, in the order of the source.
    pub fn into_results(self) -> (Vec<Finding>, Vec<UnsafeSite>) {
        (self.findings, self.unsafe_sites)
    }

    /// Records an `unsafe` site at `span`.
    fn record_unsafe(&mut self, span: Span) {
        let line = span.start().line;
        let justified = self.has_safety_comment(line);
        self.unsafe_sites.push(UnsafeSite { line, justified });
    }

    /// Tells whether a `// SAFETY:` comment is above `line`. Attribute lines may come between, and
    /// the comment may continue on more `//` lines.
    fn has_safety_comment(&self, line: usize) -> bool {
        let mut index = line.saturating_sub(1);
        // HA-ALLOW(HA-BOUNDED-LOOP): each iteration moves one line up; the loop ends at line 1.
        while index > 0 {
            index = index.saturating_sub(1);
            let Some(text) = self.lines.get(index) else {
                return false;
            };
            let trimmed = text.trim_start();
            if trimmed.starts_with(SAFETY_COMMENT) {
                return true;
            }
            let is_attribute = trimmed.starts_with("#[");
            let is_comment = trimmed.starts_with("//");
            if !(is_attribute || is_comment) {
                return false;
            }
        }
        false
    }

    fn record(&mut self, rule: Rule, span: Span) {
        // The macro rules do not apply to verification code, which goes into no vehicle. The
        // token scan still runs there, so that an `unsafe` in a macro counts against the budget
        // as a direct `unsafe` does (HA-UNSAFE-BUDGET).
        let in_macro_scan = self.scanning_macro;
        let is_macro_rule = in_macro_scan || rule.id == rules::NO_PROC_MACRO.id;
        if self.verification_only && is_macro_rule {
            return;
        }
        let line = span.start().line;
        let allowed = self.has_allowance(rule, line);
        self.findings.push(Finding {
            rule,
            line,
            allowed,
        });
    }

    /// Tells whether the line before `line` permits `rule` with an argument.
    fn has_allowance(&self, rule: Rule, line: usize) -> bool {
        let Some(previous_index) = line.checked_sub(2) else {
            return false;
        };
        let Some(previous) = self.lines.get(previous_index) else {
            return false;
        };
        let Some(start) = previous.find(ALLOWANCE_PREFIX) else {
            return false;
        };
        let Some(rest) = previous.get(start.saturating_add(ALLOWANCE_PREFIX.len())..) else {
            return false;
        };
        let Some(after_rule) = rest.strip_prefix(rule.id) else {
            return false;
        };
        let Some(argument) = after_rule.strip_prefix("):") else {
            return false;
        };
        !argument.trim().is_empty()
    }

    /// Sets the verification flag when one of the attributes of the node that the visit enters is a
    /// verification `cfg`. A `cfg` applies to the whole node wherever it is among the attributes.
    /// The visit of the node restores the flag after it.
    fn enter_node(&mut self, attributes: &[Attribute]) {
        if has_attribute(attributes, is_verification_only_cfg) {
            self.verification_only = true;
        }
    }

    /// Records the rules that a call of the macro `name` breaks: HA-NO-MATCHES-MACRO and
    /// HA-NO-ASSERT.
    fn record_macro_name(&mut self, name: &str, span: Span) {
        if name == "matches" {
            self.record(rules::NO_MATCHES_MACRO, span);
        }
        let is_safety = self.profile == Profile::Safety;
        let is_assert = ASSERT_MACROS.contains(&name);
        if is_safety && is_assert {
            self.record(rules::NO_ASSERT, span);
        }
    }

    /// Applies the rules to the arguments of a macro call (HA-MACRO-EXPANSION). Arguments that
    /// parse as expressions get the full check. Other arguments get the token check.
    fn check_macro_arguments(&mut self, node: &syn::Macro) {
        let parsed = node.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated);
        let Ok(arguments) = parsed else {
            self.scan_tokens(node.tokens.clone());
            return;
        };
        for argument in &arguments {
            self.visit_expr(argument);
        }
    }

    /// Applies the rules to the tokens of a macro body, or of macro arguments that are not
    /// expressions (HA-MACRO-EXPANSION). Without a parse, the check finds a construct by its
    /// keyword or its operator. It does not find a construct that a metavariable completes.
    fn scan_tokens(&mut self, tokens: TokenStream) {
        let mut before: Option<TokenTree> = None;
        let mut previous: Option<TokenTree> = None;
        // True between the `|` that starts the parameter list of a closure and the `|` that ends
        // it. The ending `|` can follow any token, for example the `>` of `|x: Foo<u8>|`, so the
        // position rule of `starts_closure` does not apply to it.
        let mut in_parameters = false;
        for token in tokens {
            if let TokenTree::Group(group) = &token {
                self.scan_group(group, previous.as_ref(), before.as_ref());
            }
            if let TokenTree::Ident(ident) = &token {
                self.scan_keyword(ident);
            }
            if let TokenTree::Punct(punct) = &token {
                self.scan_operator(punct, previous.as_ref(), before.as_ref());
                in_parameters = self.scan_bar(punct, previous.as_ref(), in_parameters);
            }
            before = previous;
            previous = Some(token);
        }
    }

    /// Records HA-NO-CLOSURE in `Safety` code for a `|` that starts a closure, and gives whether
    /// a parameter list of a closure is open after this token.
    fn scan_bar(
        &mut self,
        punct: &Punct,
        previous: Option<&TokenTree>,
        in_parameters: bool,
    ) -> bool {
        if punct.as_char() != '|' {
            return in_parameters;
        }
        if in_parameters {
            return false;
        }
        if !starts_closure(previous) {
            return false;
        }
        if self.profile == Profile::Safety {
            self.record(rules::NO_CLOSURE, punct.span());
        }
        true
    }

    /// Applies the token check to a group, and HA-NO-PROC-MACRO to it when it is the body of an
    /// attribute. `previous` and `before` are the two tokens before the group.
    fn scan_group(
        &mut self,
        group: &Group,
        previous: Option<&TokenTree>,
        before: Option<&TokenTree>,
    ) {
        if is_attribute_body(group, previous, before) {
            self.scan_attribute(group);
        }
        self.scan_tokens(group.stream());
    }

    /// Applies HA-NO-PROC-MACRO to the body of an attribute in macro tokens, `#[...]` or `#![...]`.
    /// A body that a metavariable completes, for example `#[$meta]`, does not parse and gives no
    /// finding: the check of the call site finds the attribute that the call gives. The visit of a
    /// macro does not scan the tokens of verification code, so this check does not apply to it.
    fn scan_attribute(&mut self, group: &Group) {
        if self.profile != Profile::Safety {
            return;
        }
        let Ok(meta) = syn::parse2::<Meta>(group.stream()) else {
            return;
        };
        self.check_meta(&meta, group.span());
    }

    /// Records the rule that a keyword token breaks.
    fn scan_keyword(&mut self, ident: &proc_macro2::Ident) {
        let span = ident.span();
        if ident == "match" {
            self.record(rules::NO_MATCH, span);
        }
        let is_async = ident == "async";
        let is_await = ident == "await";
        if is_async || is_await {
            self.record(rules::NO_ASYNC, span);
        }
        if ident == "unsafe" {
            self.record_unsafe(span);
        }
        let is_safety = self.profile == Profile::Safety;
        if !is_safety {
            return;
        }
        if ident == "dyn" {
            self.record(rules::NO_DYN, span);
        }
        let is_loop = ident == "loop";
        let is_while = ident == "while";
        if is_loop || is_while {
            self.record(rules::BOUNDED_LOOP, span);
        }
    }

    /// Records the rule that an operator token breaks: the try operator `?` and a macro call with
    /// `!`. A `!` that is joint to the next token is the first character of `!=`, not a macro call.
    fn scan_operator(
        &mut self,
        punct: &Punct,
        previous: Option<&TokenTree>,
        before: Option<&TokenTree>,
    ) {
        let span = punct.span();
        let character = punct.as_char();
        let is_question = character == '?';
        let after_operand = is_operand(previous);
        let is_try = is_question && after_operand && !is_repetition(previous, before);
        if is_try {
            self.record(rules::NO_TRY, span);
        }
        let is_macro_bang = character == '!' && punct.spacing() == Spacing::Alone;
        if is_macro_bang && let Some(TokenTree::Ident(name)) = previous {
            self.record_macro_name(&name.to_string(), name.span());
        }
    }

    /// Records each procedural macro that an attribute names (HA-NO-PROC-MACRO): a derive macro
    /// that is not in `core`, or an attribute macro.
    fn check_proc_macro(&mut self, attribute: &Attribute) {
        self.check_meta(&attribute.meta, attribute.pound_token.span);
    }

    /// Records each procedural macro that the body of one attribute names (HA-NO-PROC-MACRO).
    /// `span` locates an attribute macro.
    fn check_meta(&mut self, meta: &Meta, span: Span) {
        let path = meta.path();
        let is_derive = path.is_ident("derive");
        let is_cfg_attr = path.is_ident("cfg_attr");
        if let Meta::List(list) = meta
            && is_derive
        {
            let derives =
                list.parse_args_with(Punctuated::<syn::Path, Token![,]>::parse_terminated);
            self.check_derives(derives);
            return;
        }
        if let Meta::List(list) = meta
            && is_cfg_attr
        {
            self.check_cfg_attr(list);
            return;
        }
        if !is_builtin_attribute(path) {
            self.record(rules::NO_PROC_MACRO, span);
        }
    }

    /// Records each derive macro that is not in `core` (HA-NO-PROC-MACRO).
    fn check_derives(&mut self, derives: syn::Result<Punctuated<syn::Path, Token![,]>>) {
        let Ok(derives) = derives else {
            return;
        };
        for derive in &derives {
            if !is_core_derive(derive) {
                self.record(rules::NO_PROC_MACRO, syn::spanned::Spanned::span(derive));
            }
        }
    }

    /// Checks the attributes of a `cfg_attr`, unless its condition is a verification build
    /// (HA-NO-PROC-MACRO). A nested `cfg_attr` gets the same check.
    fn check_cfg_attr(&mut self, list: &MetaList) {
        let parsed = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated);
        let Ok(metas) = parsed else {
            return;
        };
        let mut metas = metas.into_iter();
        let Some(condition) = metas.next() else {
            return;
        };
        if is_verification_condition(condition.path()) {
            return;
        }
        for meta in metas {
            let span = syn::spanned::Spanned::span(meta.path());
            self.check_meta(&meta, span);
        }
    }

    /// Records each callable argument of a deciding method: a closure that makes no decision
    /// itself, and a last argument that is a path to a function or to a variable. Each deciding
    /// method takes its callable as the last argument. A closure that makes a decision, and each closure
    /// in Safety code, is recorded where it is visited, so that it gives one finding.
    fn record_callables(&mut self, args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>) {
        let is_safety = self.profile == Profile::Safety;
        for arg in args {
            let Expr::Closure(closure) = arg else {
                continue;
            };
            let plain = !has_decision(&closure.body);
            if plain && !is_safety {
                self.record(rules::NO_HIDDEN_DECISION, closure.or1_token.span);
            }
        }
        let Some(Expr::Path(last)) = args.last() else {
            return;
        };
        if is_function_path(last) {
            self.record(rules::NO_HIDDEN_DECISION, syn::spanned::Spanned::span(last));
        }
    }
}

/// Tells whether a `?` token is the repetition operator of a macro matcher, `$( ... )?`.
fn is_repetition(previous: Option<&TokenTree>, before: Option<&TokenTree>) -> bool {
    let Some(TokenTree::Group(group)) = previous else {
        return false;
    };
    let Some(TokenTree::Punct(dollar)) = before else {
        return false;
    };
    let parenthesised = group.delimiter() == Delimiter::Parenthesis;
    parenthesised && dollar.as_char() == '$'
}

/// Gives the attributes of an item. A kind that `syn` adds later has none here, so its verification `cfg` covers only the attributes after it.
fn item_attributes(node: &syn::Item) -> &[Attribute] {
    if let syn::Item::Const(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Enum(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::ExternCrate(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Fn(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::ForeignMod(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Impl(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Macro(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Mod(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Static(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Struct(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Trait(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::TraitAlias(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Type(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Union(inner) = node {
        return &inner.attrs;
    }
    if let syn::Item::Use(inner) = node {
        return &inner.attrs;
    }
    &[]
}

/// Gives the attributes of an item of an implementation. A kind that `syn` adds later has none here, so its verification `cfg` covers only the attributes after it.
fn impl_item_attributes(node: &syn::ImplItem) -> &[Attribute] {
    if let syn::ImplItem::Const(inner) = node {
        return &inner.attrs;
    }
    if let syn::ImplItem::Fn(inner) = node {
        return &inner.attrs;
    }
    if let syn::ImplItem::Type(inner) = node {
        return &inner.attrs;
    }
    if let syn::ImplItem::Macro(inner) = node {
        return &inner.attrs;
    }
    &[]
}

/// Gives the attributes of an item of a trait. A kind that `syn` adds later has none here, so its verification `cfg` covers only the attributes after it.
fn trait_item_attributes(node: &syn::TraitItem) -> &[Attribute] {
    if let syn::TraitItem::Const(inner) = node {
        return &inner.attrs;
    }
    if let syn::TraitItem::Fn(inner) = node {
        return &inner.attrs;
    }
    if let syn::TraitItem::Type(inner) = node {
        return &inner.attrs;
    }
    if let syn::TraitItem::Macro(inner) = node {
        return &inner.attrs;
    }
    &[]
}

/// Gives the attributes of an item of an extern block. A kind that `syn` adds later has none here, so its verification `cfg` covers only the attributes after it.
fn foreign_item_attributes(node: &syn::ForeignItem) -> &[Attribute] {
    if let syn::ForeignItem::Fn(inner) = node {
        return &inner.attrs;
    }
    if let syn::ForeignItem::Static(inner) = node {
        return &inner.attrs;
    }
    if let syn::ForeignItem::Type(inner) = node {
        return &inner.attrs;
    }
    if let syn::ForeignItem::Macro(inner) = node {
        return &inner.attrs;
    }
    &[]
}

/// Gives the attributes of a function parameter. A kind that `syn` adds later has none here, so its verification `cfg` covers only the attributes after it.
fn fn_arg_attributes(node: &syn::FnArg) -> &[Attribute] {
    if let syn::FnArg::Receiver(inner) = node {
        return &inner.attrs;
    }
    if let syn::FnArg::Typed(inner) = node {
        return &inner.attrs;
    }
    &[]
}

/// Gives the attributes of a generic parameter. A kind that `syn` adds later has none here, so its verification `cfg` covers only the attributes after it.
fn generic_param_attributes(node: &syn::GenericParam) -> &[Attribute] {
    if let syn::GenericParam::Lifetime(inner) = node {
        return &inner.attrs;
    }
    if let syn::GenericParam::Type(inner) = node {
        return &inner.attrs;
    }
    if let syn::GenericParam::Const(inner) = node {
        return &inner.attrs;
    }
    &[]
}

/// Gives the attributes of a statement. An expression statement gives its attributes through the
/// visit of the expression.
fn stmt_attributes(node: &syn::Stmt) -> &[Attribute] {
    if let syn::Stmt::Local(inner) = node {
        return &inner.attrs;
    }
    if let syn::Stmt::Macro(inner) = node {
        return &inner.attrs;
    }
    &[]
}

/// Gives the attributes of an expression. The common kinds that carry a `cfg` are here; another
/// kind gives none, so its verification `cfg` covers only the attributes after it.
fn expr_attributes(node: &Expr) -> &[Attribute] {
    if let Expr::Block(inner) = node {
        return &inner.attrs;
    }
    if let Expr::Call(inner) = node {
        return &inner.attrs;
    }
    if let Expr::Closure(inner) = node {
        return &inner.attrs;
    }
    if let Expr::ForLoop(inner) = node {
        return &inner.attrs;
    }
    if let Expr::If(inner) = node {
        return &inner.attrs;
    }
    if let Expr::Loop(inner) = node {
        return &inner.attrs;
    }
    if let Expr::Macro(inner) = node {
        return &inner.attrs;
    }
    if let Expr::MethodCall(inner) = node {
        return &inner.attrs;
    }
    if let Expr::Path(inner) = node {
        return &inner.attrs;
    }
    if let Expr::Unsafe(inner) = node {
        return &inner.attrs;
    }
    if let Expr::While(inner) = node {
        return &inner.attrs;
    }
    &[]
}

/// Tells whether a token ends an operand: an identifier that is not in
/// [`KEYWORDS_BEFORE_OPERAND`], a literal, or a group.
fn is_operand(token: Option<&TokenTree>) -> bool {
    let Some(token) = token else {
        return false;
    };
    if let TokenTree::Ident(ident) = token {
        return !KEYWORDS_BEFORE_OPERAND.contains(&ident.to_string().as_str());
    }
    if let TokenTree::Punct(_) = token {
        return false;
    }
    true
}

/// Gives the token as a `|` punctuation, or nothing.
fn as_bar(token: Option<&TokenTree>) -> Option<&Punct> {
    let Some(TokenTree::Punct(punct)) = token else {
        return None;
    };
    if punct.as_char() != '|' {
        return None;
    }
    Some(punct)
}

/// Tells whether a `|` token that is not the end of a parameter list starts a closure. A closure
/// starts where an operand is expected: at the start of a group, or after a punctuation or a
/// keyword. After an operand, or after the try operator `?`, a `|` is an operator or a pattern
/// alternative. After a `|` that is joint to this one, this `|` is the second character of the
/// logical or `||`. After the operator `|`, or after the end of a parameter list, an operand is
/// expected, so a `|` starts a closure. The caller handles the `|` that ends a parameter list,
/// which includes the second character of a `||` that starts a closure.
fn starts_closure(previous: Option<&TokenTree>) -> bool {
    if let Some(previous_bar) = as_bar(previous) {
        return previous_bar.spacing() == Spacing::Alone;
    }
    let after_try = is_punct(previous, '?');
    !is_operand(previous) && !after_try
}

/// Tells whether a bracket group in macro tokens is the body of an attribute: it follows `#`,
/// or the `!` of `#!`.
fn is_attribute_body(
    group: &Group,
    previous: Option<&TokenTree>,
    before: Option<&TokenTree>,
) -> bool {
    if group.delimiter() != Delimiter::Bracket {
        return false;
    }
    if is_punct(previous, '#') {
        return true;
    }
    is_punct(previous, '!') && is_punct(before, '#')
}

/// Tells whether a token is the punctuation `character`.
fn is_punct(token: Option<&TokenTree>, character: char) -> bool {
    let Some(TokenTree::Punct(punct)) = token else {
        return false;
    };
    punct.as_char() == character
}

/// Tells whether a derive path names a derive macro of `core` (HA-NO-PROC-MACRO).
fn is_core_derive(path: &syn::Path) -> bool {
    let Some(ident) = path.get_ident() else {
        return false;
    };
    CORE_DERIVES.contains(&ident.to_string().as_str())
}

/// Tells whether an attribute path names an attribute that the compiler or one of its tools
/// reads, not a procedural macro (HA-NO-PROC-MACRO).
fn is_builtin_attribute(path: &syn::Path) -> bool {
    if let Some(ident) = path.get_ident() {
        return BUILTIN_ATTRIBUTES.contains(&ident.to_string().as_str());
    }
    let Some(first) = path.segments.first() else {
        return false;
    };
    let namespaced = path.segments.len() >= 2;
    namespaced && TOOL_NAMESPACES.contains(&first.ident.to_string().as_str())
}

/// Tells whether a `cfg` condition is a verification build: `test`, `kani` or `hax`.
fn is_verification_condition(path: &syn::Path) -> bool {
    let Some(ident) = path.get_ident() else {
        return false;
    };
    let is_test = ident == "test";
    let is_kani = ident == "kani";
    let is_hax = ident == "hax";
    is_test || is_kani || is_hax
}

/// Tells whether an attribute is `#[cfg(test)]`, `#[cfg(kani)]` or `#[cfg(hax)]`.
fn is_verification_only_cfg(attribute: &Attribute) -> bool {
    if !attribute.path().is_ident("cfg") {
        return false;
    }
    let Ok(argument) = attribute.parse_args::<syn::Path>() else {
        return false;
    };
    is_verification_condition(&argument)
}

/// Tells whether a method name is in [`DECIDING_METHODS`].
fn is_deciding_method(name: &str) -> bool {
    DECIDING_METHODS.contains(&name)
}

/// Tells whether an expression holds a decision: `if`, `match`, `&&`, `||`, `?`, `loop` or
/// `while`. A nested closure is a separate closure and is not part of the search.
fn has_decision(expr: &Expr) -> bool {
    let mut finder = DecisionFinder { found: false };
    finder.visit_expr(expr);
    finder.found
}

/// Finds a decision in an expression.
struct DecisionFinder {
    found: bool,
}

impl<'ast> Visit<'ast> for DecisionFinder {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        if self.found {
            return;
        }
        if let Expr::Closure(_) = expr {
            return;
        }
        if is_decision(expr) {
            self.found = true;
            return;
        }
        visit::visit_expr(self, expr);
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        let mut has_else = false;
        if let Some(init) = &local.init {
            has_else = init.diverge.is_some();
        }
        if has_else {
            self.found = true;
            return;
        }
        visit::visit_local(self, local);
    }
}

/// Tells whether one expression node is a decision.
fn is_decision(expr: &Expr) -> bool {
    if let Expr::Binary(binary) = expr {
        return is_logical(&binary.op);
    }
    let branching = is_branching(expr);
    let looping = is_looping(expr);
    branching || looping
}

fn is_branching(expr: &Expr) -> bool {
    if let Expr::If(_) = expr {
        return true;
    }
    if let Expr::Match(_) = expr {
        return true;
    }
    if let Expr::Try(_) = expr {
        return true;
    }
    false
}

fn is_looping(expr: &Expr) -> bool {
    if let Expr::Loop(_) = expr {
        return true;
    }
    if let Expr::While(_) = expr {
        return true;
    }
    false
}

/// Tells whether an attribute is `#[path = ...]`.
fn is_path_attribute(attribute: &Attribute) -> bool {
    attribute.path().is_ident("path")
}

/// Tells whether a module name is `tests` or `proofs` (HA-SEPARATE-TESTS).
fn is_verification_name(ident: &syn::Ident) -> bool {
    let is_tests = ident == "tests";
    let is_proofs = ident == "proofs";
    is_tests || is_proofs
}

/// Tells whether a binary operator is `&&` or `||`.
fn is_logical(op: &BinOp) -> bool {
    if let BinOp::And(_) = op {
        return true;
    }
    if let BinOp::Or(_) = op {
        return true;
    }
    false
}

/// Tells whether an expression continues a decision: a logical operator or parentheses.
fn continues_decision(expr: &Expr) -> bool {
    if let Expr::Binary(binary) = expr {
        return is_logical(&binary.op);
    }
    if let Expr::Paren(_) = expr {
        return true;
    }
    false
}

/// Counts the conditions of the decision that starts at this expression.
fn count_conditions(expr: &Expr) -> usize {
    if let Expr::Binary(binary) = expr {
        if is_logical(&binary.op) {
            let left = count_conditions(&binary.left);
            let right = count_conditions(&binary.right);
            return left.saturating_add(right);
        }
    }
    if let Expr::Paren(paren) = expr {
        return count_conditions(&paren.expr);
    }
    1
}

/// Tells whether one of the attributes is `#[cfg(test)]` or `#[cfg(kani)]`.
pub fn has_verification_cfg(attributes: &[Attribute]) -> bool {
    has_attribute(attributes, is_verification_cfg)
}

/// Tells whether one of the attributes satisfies `test`. A plain loop, because HA-NO-HIDDEN-DECISION
/// forbids giving the test to `Iterator::any`.
fn has_attribute(attributes: &[Attribute], test: fn(&Attribute) -> bool) -> bool {
    for attribute in attributes {
        if test(attribute) {
            return true;
        }
    }
    false
}

/// Tells whether an attribute is `#[cfg(test)]` or `#[cfg(kani)]`.
fn is_verification_cfg(attribute: &Attribute) -> bool {
    if !attribute.path().is_ident("cfg") {
        return false;
    }
    let Ok(argument) = attribute.parse_args::<syn::Ident>() else {
        return false;
    };
    let is_test = argument == "test";
    let is_kani = argument == "kani";
    is_test || is_kani
}

/// Tells whether an attribute marks a test or a proof harness.
fn is_test_attribute(attribute: &Attribute) -> bool {
    let path = attribute.path();
    let Some(last) = path.segments.last() else {
        return false;
    };
    let is_test = last.ident == "test";
    let is_proof = last.ident == "proof";
    is_test || is_proof
}

impl<'ast> Visit<'ast> for RuleVisitor<'_> {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        let saved_verification = self.verification_only;
        self.enter_node(expr_attributes(expr));
        let saved = self.inside_decision;
        if !continues_decision(expr) {
            self.inside_decision = false;
        }
        visit::visit_expr(self, expr);
        self.inside_decision = saved;
        self.verification_only = saved_verification;
    }

    fn visit_expr_binary(&mut self, binary: &'ast syn::ExprBinary) {
        let logical = is_logical(&binary.op);
        let starts_decision = logical && !self.inside_decision;
        if starts_decision {
            let conditions = count_conditions(&Expr::Binary(binary.clone()));
            if conditions > MAX_CONDITIONS {
                self.record(
                    rules::MAX_CONDITIONS,
                    syn::spanned::Spanned::span(&binary.op),
                );
            }
        }
        let saved = self.inside_decision;
        self.inside_decision = logical;
        visit::visit_expr_binary(self, binary);
        self.inside_decision = saved;
    }

    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        self.record(rules::NO_MATCH, node.match_token.span);
        visit::visit_expr_match(self, node);
    }

    fn visit_expr_try(&mut self, node: &'ast syn::ExprTry) {
        self.record(rules::NO_TRY, node.question_token.span);
        visit::visit_expr_try(self, node);
    }

    fn visit_expr_closure(&mut self, node: &'ast syn::ExprClosure) {
        let is_safety = self.profile == Profile::Safety;
        if is_safety {
            self.record(rules::NO_CLOSURE, node.or1_token.span);
        }
        let hidden_decision = has_decision(&node.body);
        if hidden_decision && !is_safety {
            self.record(rules::NO_HIDDEN_DECISION, node.or1_token.span);
        }
        if let Some(token) = node.asyncness {
            self.record(rules::NO_ASYNC, token.span);
        }
        visit::visit_expr_closure(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let method = node.method.to_string();
        if is_deciding_method(&method) {
            self.record_callables(&node.args);
        }
        visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Expr::Path(path) = node.func.as_ref()
            && let Some(last) = path.path.segments.last()
            && is_deciding_method(&last.ident.to_string())
        {
            self.record_callables(&node.args);
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_async(&mut self, node: &'ast syn::ExprAsync) {
        self.record(rules::NO_ASYNC, node.async_token.span);
        visit::visit_expr_async(self, node);
    }

    fn visit_expr_await(&mut self, node: &'ast syn::ExprAwait) {
        self.record(rules::NO_ASYNC, node.await_token.span);
        visit::visit_expr_await(self, node);
    }

    fn visit_signature(&mut self, node: &'ast syn::Signature) {
        if let Some(token) = node.asyncness {
            self.record(rules::NO_ASYNC, token.span);
        }
        if let Some(token) = node.unsafety {
            self.record_unsafe(token.span);
        }
        visit::visit_signature(self, node);
    }

    fn visit_type_trait_object(&mut self, node: &'ast syn::TypeTraitObject) {
        let is_safety = self.profile == Profile::Safety;
        if is_safety {
            let mut span = Span::call_site();
            if let Some(token) = node.dyn_token {
                span = token.span;
            }
            self.record(rules::NO_DYN, span);
        }
        visit::visit_type_trait_object(self, node);
    }

    fn visit_expr_loop(&mut self, node: &'ast syn::ExprLoop) {
        let is_safety = self.profile == Profile::Safety;
        if is_safety {
            self.record(rules::BOUNDED_LOOP, node.loop_token.span);
        }
        visit::visit_expr_loop(self, node);
    }

    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        let is_safety = self.profile == Profile::Safety;
        if is_safety {
            self.record(rules::BOUNDED_LOOP, node.while_token.span);
        }
        visit::visit_expr_while(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let Some(last) = node.path.segments.last() else {
            return;
        };
        let name = last.ident.to_string();
        self.record_macro_name(&name, last.ident.span());
        let saved = self.scanning_macro;
        self.scanning_macro = true;
        if name == "macro_rules" {
            self.scan_tokens(node.tokens.clone());
        } else {
            self.check_macro_arguments(node);
        }
        self.scanning_macro = saved;
        visit::visit_macro(self, node);
    }

    fn visit_item(&mut self, node: &'ast syn::Item) {
        let saved = self.verification_only;
        self.enter_node(item_attributes(node));
        visit::visit_item(self, node);
        self.verification_only = saved;
    }

    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        let saved = self.verification_only;
        self.enter_node(impl_item_attributes(node));
        visit::visit_impl_item(self, node);
        self.verification_only = saved;
    }

    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        let saved = self.verification_only;
        self.enter_node(trait_item_attributes(node));
        visit::visit_trait_item(self, node);
        self.verification_only = saved;
    }

    fn visit_foreign_item(&mut self, node: &'ast syn::ForeignItem) {
        let saved = self.verification_only;
        self.enter_node(foreign_item_attributes(node));
        visit::visit_foreign_item(self, node);
        self.verification_only = saved;
    }

    fn visit_field(&mut self, node: &'ast syn::Field) {
        let saved = self.verification_only;
        self.enter_node(&node.attrs);
        visit::visit_field(self, node);
        self.verification_only = saved;
    }

    fn visit_variant(&mut self, node: &'ast syn::Variant) {
        let saved = self.verification_only;
        self.enter_node(&node.attrs);
        visit::visit_variant(self, node);
        self.verification_only = saved;
    }

    fn visit_stmt(&mut self, node: &'ast syn::Stmt) {
        let saved = self.verification_only;
        self.enter_node(stmt_attributes(node));
        visit::visit_stmt(self, node);
        self.verification_only = saved;
    }

    fn visit_arm(&mut self, node: &'ast syn::Arm) {
        let saved = self.verification_only;
        self.enter_node(&node.attrs);
        visit::visit_arm(self, node);
        self.verification_only = saved;
    }

    fn visit_bare_fn_arg(&mut self, node: &'ast syn::BareFnArg) {
        let saved = self.verification_only;
        self.enter_node(&node.attrs);
        visit::visit_bare_fn_arg(self, node);
        self.verification_only = saved;
    }

    fn visit_bare_variadic(&mut self, node: &'ast syn::BareVariadic) {
        let saved = self.verification_only;
        self.enter_node(&node.attrs);
        visit::visit_bare_variadic(self, node);
        self.verification_only = saved;
    }

    fn visit_field_pat(&mut self, node: &'ast syn::FieldPat) {
        let saved = self.verification_only;
        self.enter_node(&node.attrs);
        visit::visit_field_pat(self, node);
        self.verification_only = saved;
    }

    fn visit_field_value(&mut self, node: &'ast syn::FieldValue) {
        let saved = self.verification_only;
        self.enter_node(&node.attrs);
        visit::visit_field_value(self, node);
        self.verification_only = saved;
    }

    fn visit_fn_arg(&mut self, node: &'ast syn::FnArg) {
        let saved = self.verification_only;
        self.enter_node(fn_arg_attributes(node));
        visit::visit_fn_arg(self, node);
        self.verification_only = saved;
    }

    fn visit_generic_param(&mut self, node: &'ast syn::GenericParam) {
        let saved = self.verification_only;
        self.enter_node(generic_param_attributes(node));
        visit::visit_generic_param(self, node);
        self.verification_only = saved;
    }

    fn visit_pat(&mut self, node: &'ast syn::Pat) {
        let saved = self.verification_only;
        visit::visit_pat(self, node);
        self.verification_only = saved;
    }

    fn visit_variadic(&mut self, node: &'ast syn::Variadic) {
        let saved = self.verification_only;
        self.enter_node(&node.attrs);
        visit::visit_variadic(self, node);
        self.verification_only = saved;
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        let has_verification_cfg = has_verification_cfg(&node.attrs);
        let is_inline = node.content.is_some();
        let has_path = has_attribute(&node.attrs, is_path_attribute);
        let verification_name = is_verification_name(&node.ident);
        let misplaced = has_path || !verification_name;
        if has_verification_cfg && (is_inline || misplaced) {
            self.record(rules::SEPARATE_TESTS, node.mod_token.span);
            return;
        }
        visit::visit_item_mod(self, node);
    }

    fn visit_expr_unsafe(&mut self, node: &'ast syn::ExprUnsafe) {
        self.record_unsafe(node.unsafe_token.span);
        visit::visit_expr_unsafe(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        if let Some(token) = node.unsafety {
            self.record_unsafe(token.span);
        }
        visit::visit_item_impl(self, node);
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        if let Some(token) = node.unsafety {
            self.record_unsafe(token.span);
        }
        visit::visit_item_trait(self, node);
    }

    fn visit_item_foreign_mod(&mut self, node: &'ast syn::ItemForeignMod) {
        if let Some(token) = node.unsafety {
            self.record_unsafe(token.span);
        }
        visit::visit_item_foreign_mod(self, node);
    }

    fn visit_attribute(&mut self, node: &'ast Attribute) {
        let is_unsafe_attribute = node.path().is_ident("unsafe");
        if is_unsafe_attribute {
            self.record_unsafe(node.pound_token.span);
        }
        // A node that holds attributes sets the flag from all of them before the visit reaches
        // them (`enter_node`), so the place of the verification `cfg` among them does not matter.
        // This line covers the node kinds that have no such visit, for example a pattern.
        if is_verification_only_cfg(node) {
            self.verification_only = true;
        }
        let is_safety = self.profile == Profile::Safety;
        if is_safety && !self.verification_only {
            self.check_proc_macro(node);
        }
        visit::visit_attribute(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        let is_test = has_attribute(&node.attrs, is_test_attribute);
        if is_test {
            self.record(rules::SEPARATE_TESTS, node.sig.fn_token.span);
            return;
        }
        visit::visit_item_fn(self, node);
    }
}

/// Tells whether a path can name a function or a variable that holds a closure. Without types,
/// the name decides: a constant has an `UPPER_CASE` name, and each other path can be callable.
fn is_function_path(path: &syn::ExprPath) -> bool {
    let Some(last) = path.path.segments.last() else {
        return false;
    };
    let name = last.ident.to_string();
    let mut has_lower = false;
    for character in name.chars() {
        has_lower = has_lower || character.is_lowercase();
    }
    has_lower
}
