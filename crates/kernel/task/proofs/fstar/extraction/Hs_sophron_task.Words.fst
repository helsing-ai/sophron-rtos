module Hs_sophron_task.Words
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// A buffer of task memory: a 32-bit address and a length in bytes.
type t_Span = {
  f_addr:u32;
  f_len:u16
}
