module Hs_sophron_kernel.Spec
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

include Hs_sophron_kernel.Bundle {is_halted as is_halted}

include Hs_sophron_kernel.Bundle {is_safe as is_safe}

include Hs_sophron_kernel.Bundle {obeys_safe_state as obeys_safe_state}

include Hs_sophron_kernel.Bundle {task_at as task_at}

include Hs_sophron_kernel.Bundle {peer_of as peer_of}

include Hs_sophron_kernel.Bundle {task_of as task_of}

include Hs_sophron_kernel.Bundle {task_set as task_set}

include Hs_sophron_kernel.Bundle {keeps_peer as keeps_peer}

include Hs_sophron_kernel.Bundle {bit_after as bit_after}

include Hs_sophron_kernel.Bundle {bit_added as bit_added}

include Hs_sophron_kernel.Bundle {masks_cleared as masks_cleared}

include Hs_sophron_kernel.Bundle {queues_cleared as queues_cleared}

include Hs_sophron_kernel.Bundle {cleared as cleared}

include Hs_sophron_kernel.Bundle {v_RUNNABLE as v_RUNNABLE}

include Hs_sophron_kernel.Bundle {v_RECEIVING as v_RECEIVING}

include Hs_sophron_kernel.Bundle {v_STOPPED as v_STOPPED}

include Hs_sophron_kernel.Bundle {v_QUEUED as v_QUEUED}

include Hs_sophron_kernel.Bundle {v_SERVING as v_SERVING}

include Hs_sophron_kernel.Bundle {masks_placed as masks_placed}

include Hs_sophron_kernel.Bundle {queues_placed as queues_placed}

include Hs_sophron_kernel.Bundle {placed as placed}

include Hs_sophron_kernel.Bundle {mask_at as mask_at}

include Hs_sophron_kernel.Bundle {added as added}

include Hs_sophron_kernel.Bundle {picks_below as picks_below}

include Hs_sophron_kernel.Bundle {picks as picks}

include Hs_sophron_kernel.Bundle {one_of_two as one_of_two}

include Hs_sophron_kernel.Bundle {one_of_three as one_of_three}

include Hs_sophron_kernel.Bundle {one_of_four as one_of_four}

include Hs_sophron_kernel.Bundle {one_of_five as one_of_five}

include Hs_sophron_kernel.Bundle {waits_at_peer as waits_at_peer}

include Hs_sophron_kernel.Bundle {waits_on_peer as waits_on_peer}

include Hs_sophron_kernel.Bundle {running_ok as running_ok}

include Hs_sophron_kernel.Bundle {runs_runnable as runs_runnable}

include Hs_sophron_kernel.Bundle {holds as holds}

include Hs_sophron_kernel.Bundle {inv as inv}

include Hs_sophron_kernel.Bundle {same_state as same_state}

include Hs_sophron_kernel.Bundle {deliverable as deliverable}

include Hs_sophron_kernel.Bundle {deliverable_if as deliverable_if}

include Hs_sophron_kernel.Bundle {is_stopped as is_stopped}

include Hs_sophron_kernel.Bundle {others_stay_stopped as others_stay_stopped}

include Hs_sophron_kernel.Bundle {stays_stopped_if as stays_stopped_if}

include Hs_sophron_kernel.Bundle {stopped_if as stopped_if}

include Hs_sophron_kernel.Bundle {stop_moved as stop_moved}

include Hs_sophron_kernel.Bundle {running_without as running_without}

include Hs_sophron_kernel.Bundle {runs_if as runs_if}

include Hs_sophron_kernel.Bundle {accepted as accepted}

include Hs_sophron_kernel.Bundle {booted as booted}

include Hs_sophron_kernel.Bundle {keeps as keeps}
