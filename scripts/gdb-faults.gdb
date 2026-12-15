# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# gdb commands for `just gdb-faults` (SPH-DBG-040, SPH-DBG-041). The recipe loads the symbols,
# connects to the debug proxy, and sets `$sophron_fault_task` to the address of the function where
# the kernel core records a task fault.
#
# The breakpoint is the first instruction of the function where the kernel core records a task fault.
# There, by the procedure call standard of Arm, r1 holds the task index and r2 the kind of fault. The
# release images keep line tables and function names but no variable information, so the commands
# read the registers. Then they select the thread of the faulting task, which the debug proxy gives
# from the context that the trap entry saved, show its name, and show where the task was. A task
# that returns from its entry function ends with the panic system call, so a `panic` of `hello`
# after its lines is its normal end, and the supervisor restarts it.
set confirm off
set pagination off
set print thread-events off
hbreak *$sophron_fault_task
commands 1
  silent
  set $sophron_task = $r1 & 0xff
  set $sophron_kind = $r2 & 0xff
  printf "\n=== task fault: task %d, kind %d", $sophron_task, $sophron_kind
  if $sophron_kind == 0
    printf " (memory access)"
  end
  if $sophron_kind == 1
    printf " (illegal instruction)"
  end
  if $sophron_kind == 2
    printf " (panic)"
  end
  if $sophron_kind == 3
    printf " (budget overrun)"
  end
  if $sophron_kind == 4
    printf " (system call violation)"
  end
  printf "\n"
  eval "thread %d", $sophron_task + 2
  info thread
  bt 6
  printf "=== `continue` goes to the next fault; `thread 1` is the kernel.\n"
end
