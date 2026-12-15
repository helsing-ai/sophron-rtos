module Hs_sophron_kernel.Control
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

include Hs_sophron_kernel.Bundle {impl__syscall as impl__syscall}

include Hs_sophron_kernel.Bundle {impl__control_call as impl__control_call}

include Hs_sophron_kernel.Bundle {impl__complete as impl__complete}

include Hs_sophron_kernel.Bundle {impl__complete_receive as impl__complete_receive}

include Hs_sophron_kernel.Bundle {impl__recv as impl__recv}

include Hs_sophron_kernel.Bundle {impl__post_call as impl__post_call}

include Hs_sophron_kernel.Bundle {impl__post as impl__post}

include Hs_sophron_kernel.Bundle {impl__set_timer as impl__set_timer}

include Hs_sophron_kernel.Bundle {impl__expire_timers as impl__expire_timers}

include Hs_sophron_kernel.Bundle {impl__expire_timer as impl__expire_timer}

include Hs_sophron_kernel.Bundle {impl__next_timer as impl__next_timer}

include Hs_sophron_kernel.Bundle {impl__interrupt as impl__interrupt}

include Hs_sophron_kernel.Bundle {impl__unmask_irq as impl__unmask_irq}

include Hs_sophron_kernel.Bundle {impl__mask_owned_irqs as impl__mask_owned_irqs}
