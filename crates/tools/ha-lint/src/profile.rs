// @relation(SPH-PROC-001, SPH-PROC-004, SPH-PROC-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The profiles of the standard, and their declaration in the crate manifest (HA-PROFILE).

use std::fmt;

/// The profile that a crate declares (HA-PROFILE, SPH-PROC-005).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    /// Code that goes into a safety-related executable.
    Safety,
    /// A tool whose result a safety argument uses.
    Tool,
    /// Code that goes into an executable but not into a safety function.
    Qm,
    /// Code that goes into no product executable, for example a host port or a demonstration.
    Baseline,
}

impl Profile {
    /// Gives the name of the profile.
    pub fn name(self) -> &'static str {
        if self == Profile::Safety {
            return "Safety";
        }
        if self == Profile::Tool {
            return "Tool";
        }
        if self == Profile::Qm {
            return "QM";
        }
        "Baseline"
    }

    /// Reads a profile name in any letter case, or gives `None` for a name that is not a profile.
    pub fn from_name(name: &str) -> Option<Profile> {
        let lower = name.to_ascii_lowercase();
        let profiles = [
            ("safety", Profile::Safety),
            ("tool", Profile::Tool),
            ("qm", Profile::Qm),
            ("baseline", Profile::Baseline),
        ];
        for (text, profile) in profiles {
            if lower == text {
                return Some(profile);
            }
        }
        None
    }

    /// Tells whether the source rules of the standard apply: the Safety and the Tool profiles.
    pub fn checks_sources(self) -> bool {
        let safety = self == Profile::Safety;
        let tool = self == Profile::Tool;
        safety || tool
    }
}

impl fmt::Display for Profile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// The declarations of `[package.metadata.helsing]` in a crate manifest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Declaration {
    /// The `profile` value, when it names a checked profile.
    pub profile: Option<Profile>,
    /// The `arithmetic` value, as written.
    pub arithmetic: Option<String>,
    /// The `unsafe_budget` value: the number of `unsafe` sites that the crate holds
    /// (HA-UNSAFE-BUDGET). `None` when the manifest gives no budget or a value that is not a count.
    pub unsafe_budget: Option<usize>,
    /// True when the manifest gives an `unsafe_budget` entry.
    pub has_unsafe_budget: bool,
}

/// Reads the declarations from the text of a `Cargo.toml`.
///
/// # Errors
///
/// Gives the parser message when the text is not TOML.
pub fn read_declaration(manifest: &str) -> Result<Declaration, String> {
    let parsed = manifest.parse::<toml::Table>();
    let Ok(table) = parsed else {
        return Err(describe(parsed));
    };
    let Some(helsing) = helsing_table(&table) else {
        return Ok(Declaration::default());
    };
    let mut declaration = Declaration::default();
    if let Some(toml::Value::String(name)) = helsing.get("profile") {
        declaration.profile = Profile::from_name(name);
    }
    if let Some(toml::Value::String(arithmetic)) = helsing.get("arithmetic") {
        declaration.arithmetic = Some(arithmetic.clone());
    }
    if let Some(budget) = helsing.get("unsafe_budget") {
        declaration.has_unsafe_budget = true;
        declaration.unsafe_budget = count_of(budget);
    }
    Ok(declaration)
}

fn count_of(value: &toml::Value) -> Option<usize> {
    let toml::Value::Integer(number) = value else {
        return None;
    };
    let Ok(count) = usize::try_from(*number) else {
        return None;
    };
    Some(count)
}

fn helsing_table(table: &toml::Table) -> Option<&toml::Table> {
    let Some(toml::Value::Table(package)) = table.get("package") else {
        return None;
    };
    let Some(toml::Value::Table(metadata)) = package.get("metadata") else {
        return None;
    };
    let Some(toml::Value::Table(helsing)) = metadata.get("helsing") else {
        return None;
    };
    Some(helsing)
}

fn describe(result: Result<toml::Table, toml::de::Error>) -> String {
    let Err(error) = result else {
        return String::from("no error");
    };
    error.to_string()
}
