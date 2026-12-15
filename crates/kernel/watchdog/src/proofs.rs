// @relation(SPH-STK-047, SPH-SUP-020, SPH-SUP-022, SPH-SUP-023, SPH-SUP-024, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the window rules (HA-PANIC-EVIDENCE). Each harness gives a symbolic anchor
//! and status to each of the 32 task indexes, and a symbolic window or no window to some of them.
//! It states its property for one symbolic task.

use crate::{Anchor, Verdict, Watch, WatchWindow, Watching, check_in, tick};
use hs_sophron_task::{MAX_TASKS, TaskIndex, TaskStatus};

/// The task indexes that can have a window in the harnesses of `tick`. The rules decide each task
/// on its own, and `next_us` is the minimum over the tasks, so a few watched tasks show the rule for
/// each. A window for each of the 32 task indexes gives a proof of `tick` that does not finish in
/// 10 minutes. The other task indexes have no window, and `tick` still passes over each of them.
const WATCHED: usize = 3;

fn any_window() -> Option<WatchWindow> {
    let watched: bool = kani::any();
    if !watched {
        return None;
    }
    Some(WatchWindow {
        min_us: kani::any(),
        max_us: kani::any(),
    })
}

/// A watch in which each of the first `watched` task indexes can have a window.
fn any_watch(watched: usize) -> Watch {
    let mut windows = [None; MAX_TASKS];
    for slot in windows.iter_mut().take(watched) {
        *slot = any_window();
    }
    Watch {
        windows,
        safety: kani::any(),
        supervisor: TaskIndex(kani::any()),
        check_in_bit: kani::any(),
    }
}

fn any_anchor() -> Anchor {
    let anchored: bool = kani::any();
    let mut since_us = None;
    if anchored {
        since_us = Some(kani::any());
    }
    Anchor {
        generation: kani::any(),
        since_us,
    }
}

fn any_state() -> Watching {
    let mut anchors = [Anchor::NONE; MAX_TASKS];
    for slot in anchors.iter_mut() {
        *slot = any_anchor();
    }
    Watching {
        anchors,
        failed: kani::any(),
    }
}

fn any_statuses() -> [TaskStatus; MAX_TASKS] {
    let mut statuses = [TaskStatus {
        stopped: false,
        generation: 0,
    }; MAX_TASKS];
    for slot in statuses.iter_mut() {
        *slot = TaskStatus {
            stopped: kani::any(),
            generation: kani::any(),
        };
    }
    statuses
}

/// A task index inside the task table.
fn any_index() -> usize {
    let index: usize = kani::any();
    kani::assume(index < MAX_TASKS);
    index
}

fn is_safety(watch: &Watch, index: usize) -> bool {
    watch.safety & (1u32 << index) != 0
}

/// For every watch, state, task index, generation and time, `check_in` does not panic, and:
///
/// - a task index outside the task table is unwatched and changes nothing;
/// - a check-in is early exactly when the task has a window, the anchor holds the same generation
///   and a time, and the time is before the window opens;
/// - `failed` never clears, and it becomes true only for an early check-in of a safety task;
/// - an unwatched task changes nothing;
/// - the anchor of each other task stays the same.
///
/// (SPH-SUP-020, SPH-SUP-022, SPH-SUP-024)
/// @relation(SPH-STK-047, SPH-SUP-020, SPH-SUP-022, SPH-SUP-024, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(33)]
fn check_in_obeys_the_window_rule() {
    let watch = any_watch(MAX_TASKS);
    let state = any_state();
    let task = TaskIndex(kani::any());
    let generation: u16 = kani::any();
    let now_us: u64 = kani::any();
    let (next, verdict) = check_in(&watch, &state, task, generation, now_us);

    let index = usize::from(task.0);
    if index >= MAX_TASKS {
        assert_eq!(verdict, Verdict::Unwatched);
        assert_eq!(next, state);
        return;
    }
    let anchor = state.anchors[index];
    let Some(window) = watch.windows[index] else {
        assert_eq!(verdict, Verdict::Unwatched);
        assert_eq!(next, state);
        return;
    };
    let mut early = false;
    if let Some(since) = anchor.since_us {
        early = anchor.generation == generation && now_us < since.saturating_add(window.min_us);
    }
    assert_eq!(verdict == Verdict::Early, early);
    assert!(verdict != Verdict::Unwatched);
    assert!(!state.failed || next.failed);
    assert_eq!(
        next.failed,
        state.failed || (early && is_safety(&watch, index))
    );
    if early {
        assert_eq!(next.anchors[index].since_us, None);
    } else {
        assert_eq!(
            next.anchors[index],
            Anchor {
                generation,
                since_us: Some(now_us)
            }
        );
    }
    let other = any_index();
    if other != index {
        assert_eq!(next.anchors[other], state.anchors[other]);
    }
    kani::cover!(early, "a check-in is early");
}

/// For every watch with up to [`WATCHED`] watched tasks, every state, task statuses and time, `tick`
/// does not panic, and for each task:
///
/// - the late bit is set exactly when the task has a window, runs in the generation of its anchor,
///   and the window closed at or before the time;
/// - a stopped task is never late and has no window after the check;
/// - `failed` never clears, and it becomes true only when a safety task is late.
///
/// (SPH-SUP-020, SPH-SUP-022, SPH-SUP-023, SPH-SUP-024)
/// @relation(SPH-STK-047, SPH-SUP-020, SPH-SUP-022, SPH-SUP-023, SPH-SUP-024, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(33)]
fn tick_obeys_the_window_rule() {
    let watch = any_watch(WATCHED);
    let state = any_state();
    let statuses = any_statuses();
    let now_us: u64 = kani::any();
    let result = tick(&watch, &state, &statuses, now_us);

    assert!(!state.failed || result.state.failed);
    let late_safety = result.late & watch.safety != 0;
    assert_eq!(result.state.failed, state.failed || late_safety);

    let index = any_index();
    let bit = 1u32 << index;
    let late = result.late & bit != 0;
    let status = statuses[index];
    let anchor = state.anchors[index];
    let Some(window) = watch.windows[index] else {
        assert!(!late);
        assert_eq!(result.state.anchors[index], anchor);
        return;
    };
    if status.stopped {
        assert!(!late);
        assert_eq!(result.state.anchors[index].since_us, None);
        assert_eq!(result.state.anchors[index].generation, anchor.generation);
        return;
    }
    let mut closed = false;
    if let Some(since) = anchor.since_us {
        closed =
            anchor.generation == status.generation && now_us >= since.saturating_add(window.max_us);
    }
    assert_eq!(late, closed);
    kani::cover!(late, "a task is late");
}

/// Gives the time at which the window of a task closes after the check, or `None` when the task has
/// no open window after the check: it is unwatched, stopped or late.
fn close_after(
    watch: &Watch,
    state: &Watching,
    status: TaskStatus,
    index: usize,
    now_us: u64,
) -> Option<u64> {
    let Some(window) = watch.windows[index] else {
        return None;
    };
    if status.stopped {
        return None;
    }
    let anchor = state.anchors[index];
    let (true, Some(since)) = (anchor.generation == status.generation, anchor.since_us) else {
        return Some(now_us.saturating_add(window.max_us));
    };
    let closes = since.saturating_add(window.max_us);
    if now_us >= closes {
        return None;
    }
    Some(closes)
}

/// For every watch with up to [`WATCHED`] watched tasks, every state, task statuses and time, the
/// `next_us` of `tick` is the earliest time at which an open window closes, and `None` when no
/// window is open. A stopped task and a late task have no open window. The watchdog task thus wakes
/// before each window closes (SPH-SUP-022, SPH-SUP-023).
/// @relation(SPH-SUP-020, SPH-SUP-022, SPH-SUP-023, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(33)]
fn tick_gives_the_earliest_close() {
    let watch = any_watch(WATCHED);
    let state = any_state();
    let statuses = any_statuses();
    let now_us: u64 = kani::any();
    let result = tick(&watch, &state, &statuses, now_us);

    let mut earliest: Option<u64> = None;
    for index in 0..MAX_TASKS {
        let Some(closes) = close_after(&watch, &state, statuses[index], index, now_us) else {
            continue;
        };
        let mut next = closes;
        if let Some(first) = earliest {
            next = first.min(closes);
        }
        earliest = Some(next);
    }
    assert_eq!(result.next_us, earliest);
    kani::cover!(result.next_us.is_some(), "a window is open");
}
