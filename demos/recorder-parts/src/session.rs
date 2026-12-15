// @relation(DEMO-REC-004, DEMO-REC-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Session naming and selection (DEMO-REC-004, DEMO-REC-002).
//!
//! The recorder has no battery-backed clock, so every boot starts at the same
//! firmware time and a name derived from the clock would collide on every flight.
//! The names already on the card are the only ordering that survives a power
//! cycle, so the next session is derived from them.
//!
//! Pure decisions over names, with no filesystem in sight: the recorder walks the
//! directory and feeds each name through here. That keeps the rules that decide
//! which recording is lost — which is what reclaiming does — testable without a
//! card.
//!

/// Digits in a session number, zero-padded. Eight matches the convention
/// operators already read from flight logs, and exhausting it would take longer
/// than the hardware will last.
pub const DIGITS: usize = 8;

/// Extension marking a file as a recording.
pub const EXT: &str = ".mcap";

/// Length of a session filename, `NNNNNNNN.mcap`.
pub const NAME_LEN: usize = DIGITS + EXT.len();

/// Highest session number expressible in [`DIGITS`] digits.
pub const MAX_SESSION: u32 = 99_999_999;

/// Render a session number as its filename, into a caller-supplied buffer.
///
/// Zero-padded so the lexical order of the names matches their numeric order,
/// which is what makes a directory listing on a laptop read in flight order.
pub fn format_name(session: u32, buf: &mut [u8; NAME_LEN]) -> &str {
    let mut n = session.min(MAX_SESSION);
    for i in (0..DIGITS).rev() {
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    buf[DIGITS..].copy_from_slice(EXT.as_bytes());
    // SAFETY-free: every byte written above is ASCII.
    core::str::from_utf8(buf).unwrap_or(EXT)
}

/// Recover the session number from a filename, or `None` if the name is not one
/// of ours.
///
/// Anything that does not match exactly is not a session: a card is a filesystem
/// and someone will eventually drop a file on it, and a stray name must not be
/// able to shift the numbering or be chosen for deletion.
// The slice index is checked against is_char_boundary immediately above.
#[allow(clippy::string_slice)]
pub fn parse_name(name: &str) -> Option<u32> {
    let bytes = name.as_bytes();
    if bytes.len() != NAME_LEN || !name.is_char_boundary(DIGITS) {
        return None;
    }
    if !name[DIGITS..].eq_ignore_ascii_case(EXT) {
        return None;
    }
    let mut value: u32 = 0;
    for &b in &bytes[..DIGITS] {
        let digit = b.checked_sub(b'0').filter(|d| *d < 10)?;
        value = value * 10 + digit as u32;
    }
    Some(value)
}

/// What a walk of the recordings directory found.
///
/// Accumulated one name at a time so the caller can reuse a single name buffer
/// across the walk — there is no allocator, and a directory of a thousand
/// sessions is not going to be held in RAM.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scan {
    highest: Option<u32>,
    lowest: Option<u32>,
    sessions: u32,
    strangers: u32,
}

impl Scan {
    /// Make a scan that has seen no name.
    pub const fn new() -> Self {
        Self {
            highest: None,
            lowest: None,
            sessions: 0,
            strangers: 0,
        }
    }

    /// Fold one directory entry in.
    pub fn observe(&mut self, name: &str) {
        let Some(n) = parse_name(name) else {
            self.strangers = self.strangers.saturating_add(1);
            return;
        };
        self.sessions = self.sessions.saturating_add(1);
        self.highest = Some(self.highest.map_or(n, |h| h.max(n)));
        self.lowest = Some(self.lowest.map_or(n, |l| l.min(n)));
    }

    /// The number to open next: one past the highest already present.
    ///
    /// One past the highest, not the lowest free — a gap means a recording was
    /// pulled or reclaimed, and reusing its number would produce two files that
    /// have been called the same thing. The point of the numbering is that a
    /// later session is never confused with an earlier one (DEMO-REC-004).
    pub fn next_session(&self) -> u32 {
        match self.highest {
            Some(h) if h >= MAX_SESSION => MAX_SESSION,
            Some(h) => h + 1,
            None => 1,
        }
    }

    /// The oldest recording present, which is the one reclaiming takes first
    /// (DEMO-REC-002), or `None` on an empty card.
    pub fn oldest(&self) -> Option<u32> {
        self.lowest
    }

    /// The newest recording present.
    pub fn newest(&self) -> Option<u32> {
        self.highest
    }

    /// Recordings found.
    pub fn sessions(&self) -> u32 {
        self.sessions
    }

    /// Files found that are not recordings. Recorded in the session provenance:
    /// they occupy space the recorder cannot reclaim, so a card that fills sooner
    /// than its size suggests has an explanation.
    pub fn strangers(&self) -> u32 {
        self.strangers
    }

    /// Whether the numbering has reached the end of what the name can express.
    ///
    /// Not a condition anyone will meet — it takes a hundred million sessions —
    /// but it is the one case where a new session would reuse a name, so it is
    /// named rather than left to be discovered.
    pub fn exhausted(&self) -> bool {
        self.highest.is_some_and(|h| h >= MAX_SESSION)
    }
}

#[cfg(test)]
mod tests;
