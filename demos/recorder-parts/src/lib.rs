// @relation(DEMO-REC-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Recorder application logic: the naming and the selection of the recording sessions on a volume
//! (DEMO-REC-001), and the buffer between the producers and the medium (DEMO-REC-003).
//!
//! Nothing here allocates or depends on a runtime. The module [`session`] holds pure decisions over file
//! names, and the module [`ring`] holds the byte buffer. The crate does not touch the filesystem. The
//! recorder task walks the directory, writes the files and calls this crate for each decision.
//!
//! # Use
//!
//! - Use [`session::Scan`] to find the next session number. Feed it each name of the recordings
//!   directory with [`session::Scan::observe`]. [`session::Scan::next_session`] gives one past the
//!   highest number, and [`session::Scan::oldest`] names the recording that reclaiming deletes first
//!   (DEMO-REC-002, DEMO-REC-004).
//! - Use [`session::format_name`] and [`session::parse_name`] to convert between a session number and
//!   its file name.
//! - Use [`ring::Ring`] between the producers and the drain task (DEMO-REC-003). A push is
//!   all-or-nothing and never waits. A record that does not fit is refused whole and counted.
//!
//! # Example
//!
//! Choose the next session from the names on a card, then buffer a record.
//!
//! ```rust
//! use hs_sophron_recorder::ring::Ring;
//! use hs_sophron_recorder::session::{NAME_LEN, Scan, format_name};
//!
//! let mut scan = Scan::new();
//! for name in ["00000001.mcap", "00000007.mcap", "notes.txt"] {
//!     scan.observe(name);
//! }
//! assert_eq!(scan.sessions(), 2);
//! assert_eq!(scan.strangers(), 1);
//! assert_eq!(scan.oldest(), Some(1));
//!
//! let mut buffer = [0u8; NAME_LEN];
//! assert_eq!(format_name(scan.next_session(), &mut buffer), "00000008.mcap");
//!
//! // A record is a prefix and a payload. A record that does not fit is refused whole.
//! let mut ring: Ring<16> = Ring::new();
//! assert!(ring.push(&[b"head", b"payload"]));
//! assert!(!ring.push(&[&[0u8; 8]]));
//! assert_eq!(ring.dropped(), (1, 8));
//! let mut out = [0u8; 16];
//! assert_eq!(ring.read(&mut out), 11);
//! assert_eq!(out.get(..11), Some(&b"headpayload"[..]));
//! ```
//!
//! For the recorder task, see `demos/recorder`.
//!
//! # Requirements
//!
//! DEMO-REC-001, DEMO-REC-002, DEMO-REC-003 and DEMO-REC-004.

#![cfg_attr(not(test), no_std)]
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
// Tests are allowed to panic — that is how they report. [lints] has no
// per-target granularity, so the exemption lives here.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

pub mod ring;
pub mod session;
