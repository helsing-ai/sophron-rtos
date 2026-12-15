module Hs_sophron_kernel.Period
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

include Hs_sophron_kernel.Bundle {t_PeriodState as t_PeriodState}

include Hs_sophron_kernel.Bundle {impl_2 as impl_2}

include Hs_sophron_kernel.Bundle {impl_3__from__period as impl_3}

include Hs_sophron_kernel.Bundle {impl_4__from__period as impl_4}

include Hs_sophron_kernel.Bundle {impl_5 as impl_5}

include Hs_sophron_kernel.Bundle {impl_6 as impl_6}

include Hs_sophron_kernel.Bundle {impl_7__from__period as impl_7}

include Hs_sophron_kernel.Bundle {impl__BOOT as impl_PeriodState__BOOT}

include Hs_sophron_kernel.Bundle {current_start as current_start}

include Hs_sophron_kernel.Bundle {is_period_start as is_period_start}

include Hs_sophron_kernel.Bundle {next_period as next_period}

include Hs_sophron_kernel.Bundle {impl_1__charge_period as impl_1__charge_period}

include Hs_sophron_kernel.Bundle {impl_1__set_period as impl_1__set_period}

include Hs_sophron_kernel.Bundle {impl_1__update_periods as impl_1__update_periods}

include Hs_sophron_kernel.Bundle {impl_1__period_budget_alarm as impl_1__period_budget_alarm}

include Hs_sophron_kernel.Bundle {impl_1__next_period_start as impl_1__next_period_start}
