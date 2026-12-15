module Hs_sophron_kernel.Fault
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

include Hs_sophron_kernel.Bundle {impl__fault_task as impl__fault_task}

include Hs_sophron_kernel.Bundle {impl__stop_task as impl__stop_task}

include Hs_sophron_kernel.Bundle {impl__stop_move as impl__stop_move}

include Hs_sophron_kernel.Bundle {impl__privileged_call as impl__privileged_call}

include Hs_sophron_kernel.Bundle {impl__granted as impl__granted}

include Hs_sophron_kernel.Bundle {impl__report_fault as impl__report_fault}

include Hs_sophron_kernel.Bundle {impl__task_state as impl__task_state}

include Hs_sophron_kernel.Bundle {impl__self_test as impl__self_test}

include Hs_sophron_kernel.Bundle {impl__supervisor_call as impl__supervisor_call}

include Hs_sophron_kernel.Bundle {impl__restart as impl__restart}

include Hs_sophron_kernel.Bundle {impl__fault_part as impl__fault_part}

include Hs_sophron_kernel.Bundle {impl__stopped_fault as impl__stopped_fault}

include Hs_sophron_kernel.Bundle {without as without}
