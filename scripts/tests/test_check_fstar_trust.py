# @relation(SPH-PROC-055, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the check of the F* models. Run them with
`python3 -m unittest discover -s scripts/tests`.
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from check_fstar_trust import find_defects, main, models  # noqa: E402

TOP = Path(__file__).resolve().parent.parent.parent


class CheckFstarTrustTests(unittest.TestCase):
    def test_a_derived_trait_instance_passes(self) -> None:
        text = "[@@ tcinstance]\nassume\nval impl_2': Core_models.Marker.t_Copy t_Band\n"
        self.assertEqual(find_defects(text), [])

    def test_a_derived_trait_instance_of_a_generic_type_passes(self) -> None:
        text = ("[@@ tcinstance]\nassume\n"
                "val impl_4': v_N: usize -> Core_models.Cmp.t_PartialEq (t_Kernel v_N) (t_Kernel v_N)\n")
        self.assertEqual(find_defects(text), [])

    def test_an_assumed_function_of_a_generic_type_fails(self) -> None:
        text = "assume\nval lemma_y: v_N: usize -> Lemma (v_N == v_N)\n"
        self.assertEqual(find_defects(text), ["1: assume"])

    def test_an_assumed_property_fails(self) -> None:
        text = "assume\nval lemma_x: x: u32 -> Lemma (x == x)\n"
        self.assertEqual(find_defects(text), ["1: assume"])

    def test_an_assumed_trait_that_is_not_derived_fails(self) -> None:
        text = "assume\nval impl_1': Core_models.Ops.Arith.t_Add t_Time t_Time\n"
        self.assertEqual(find_defects(text), ["1: assume"])

    def test_an_admit_fails(self) -> None:
        self.assertEqual(find_defects("let f () = admit ()\n"), ["1: let f () = admit ()"])
        self.assertEqual(find_defects("#push-options \"--admit_smt_queries true\"\n"),
                         ["1: #push-options \"--admit_smt_queries true\""])

    def test_an_assume_inside_a_proof_fails(self) -> None:
        self.assertEqual(find_defects("let g x = assume (x > 0); x\n"), ["1: let g x = assume (x > 0); x"])

    def test_a_word_that_holds_the_text_passes(self) -> None:
        self.assertEqual(find_defects("let assumed_count = 0\nlet admitted = 1\n"), [])

    def test_the_committed_models_assume_no_fact(self) -> None:
        self.assertTrue(models(TOP), "the repository holds F* models")
        self.assertEqual(main(["check_fstar_trust.py"]), 0)


if __name__ == "__main__":
    unittest.main()
