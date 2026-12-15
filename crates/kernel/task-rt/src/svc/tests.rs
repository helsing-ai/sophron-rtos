// @relation(SPH-SHIM-015, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use hs_sophron_task::encode_return;

/// @relation(SPH-SHIM-015, scope=function, role=Verifies)
#[test]
fn the_result_words_of_the_kernel_give_their_result() {
    for result in [
        SyscallReturn::Done,
        SyscallReturn::Notified(0b101),
        SyscallReturn::ReceiverFailed,
        SyscallReturn::Now(u64::MAX),
    ] {
        assert_eq!(result_of(&encode_return(&result)), result);
    }
}

/// @relation(SPH-SHIM-015, scope=function, role=Verifies)
#[test]
fn result_words_that_decode_to_no_result_give_done() {
    assert_eq!(result_of(&[u32::MAX; 8]), SyscallReturn::Done);
}
