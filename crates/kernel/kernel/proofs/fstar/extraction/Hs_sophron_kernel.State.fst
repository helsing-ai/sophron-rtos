module Hs_sophron_kernel.State
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

include Hs_sophron_kernel.Bundle {t_Timer as t_Timer}

include Hs_sophron_kernel.Bundle {impl_3 as impl_3}

include Hs_sophron_kernel.Bundle {impl_4__from__state as impl_4}

include Hs_sophron_kernel.Bundle {impl_5__from__state as impl_5}

include Hs_sophron_kernel.Bundle {impl_6__from__state as impl_6}

include Hs_sophron_kernel.Bundle {impl_7 as impl_7}

include Hs_sophron_kernel.Bundle {impl_8 as impl_8}

include Hs_sophron_kernel.Bundle {t_Outgoing as t_Outgoing}

include Hs_sophron_kernel.Bundle {impl_9 as impl_9}

include Hs_sophron_kernel.Bundle {impl_10 as impl_10}

include Hs_sophron_kernel.Bundle {impl_11 as impl_11}

include Hs_sophron_kernel.Bundle {impl_12 as impl_12}

include Hs_sophron_kernel.Bundle {impl_13 as impl_13}

include Hs_sophron_kernel.Bundle {impl_14 as impl_14}

include Hs_sophron_kernel.Bundle {impl__NONE as impl_Outgoing__NONE}

include Hs_sophron_kernel.Bundle {t_Waits as t_Waits}

include Hs_sophron_kernel.Bundle {impl_15 as impl_15}

include Hs_sophron_kernel.Bundle {impl_16 as impl_16}

include Hs_sophron_kernel.Bundle {impl_17 as impl_17}

include Hs_sophron_kernel.Bundle {impl_18 as impl_18}

include Hs_sophron_kernel.Bundle {impl_19 as impl_19}

include Hs_sophron_kernel.Bundle {impl_20 as impl_20}

include Hs_sophron_kernel.Bundle {impl_1__boot as impl_1__boot}

include Hs_sophron_kernel.Bundle {impl_1__clear as impl_1__clear}

include Hs_sophron_kernel.Bundle {impl_1__add as impl_1__add}

include Hs_sophron_kernel.Bundle {impl_1__queued_to as impl_1__queued_to}

include Hs_sophron_kernel.Bundle {impl_1__served_by as impl_1__served_by}

include Hs_sophron_kernel.Bundle {t_TaskState as t_TaskState}

include Hs_sophron_kernel.Bundle {impl_21 as impl_21}

include Hs_sophron_kernel.Bundle {impl_22 as impl_22}

include Hs_sophron_kernel.Bundle {impl_23 as impl_23}

include Hs_sophron_kernel.Bundle {impl_24 as impl_24}

include Hs_sophron_kernel.Bundle {impl_25 as impl_25}

include Hs_sophron_kernel.Bundle {impl_26 as impl_26}

include Hs_sophron_kernel.Bundle {impl_2__BOOT as impl_TaskState__BOOT}

include Hs_sophron_kernel.Bundle {impl_2__ready as impl_TaskState__ready}

include Hs_sophron_kernel.Bundle {impl_2__without_pending as impl_TaskState__without_pending}
