module Hs_sophron_kernel.Ipc
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

include Hs_sophron_kernel.Bundle {fits as fits}

include Hs_sophron_kernel.Bundle {impl__send as impl__send}

include Hs_sophron_kernel.Bundle {impl__deliver_request as impl__deliver_request}

include Hs_sophron_kernel.Bundle {impl__reply as impl__reply}

include Hs_sophron_kernel.Bundle {impl__release_clients as impl__release_clients}
