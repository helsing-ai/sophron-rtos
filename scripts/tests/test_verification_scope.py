# @relation(SPH-PROC-073, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the verification scope generator. Each test gives it a small tree of crates, proofs and
fuzz targets. Run them with `python3 -m unittest discover -s scripts/tests`.
"""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from verification_scope import (TABLES, Crate, Harness, Scope, Target, device_of, lead,  # noqa: E402
                                read_contracts, read_crates, read_device_modules, read_harnesses, read_proved,
                                read_targets, render)

PROOFS = """\
use super::*;

/// For every word, `next` gives an even word.
///
/// The bound is one word.
/// @relation(SPH-X-001, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn next_is_even() {}

/// For every state, a read gives:
///
/// - `Empty` when the ring is empty;
/// - `Value` else.
#[kani::proof_for_contract(crate::Ring::<3>::read)]
#[kani::stub_verified(crate::Ring::<3>::seq)]
fn read_obeys_its_contract() {}

#[kani::proof]
pub(crate) fn no_doc() {}
"""

CONTRACTS = """\
#[cfg_attr(hax, hax_lib::ensures(|result| result % 2 == 0))]
pub fn next(word: u32) -> u32 {
    word & !1
}

impl<const N: usize> Ring<N> {
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Ring<N>, |_| keeps(self, &future(self))))]
    pub(crate) fn push(&mut self) {}

    pub fn len(&self) -> usize {
        N
    }
}
"""

PROVE_FSTAR = """\
add() {
  crate_dirs+=("$1")
}
add crates/kernel/ring \\
  '-** +hs_ring::seq::**' \\
  'Hs_ring.Seq.fst Hs_ring.fst'
add crates/kernel/plain \\
  '-** +hs_plain::**' \\
  ''
"""

FUZZ_MANIFEST = """\
[package]
name = "fuzz"

[dependencies]
arbitrary = "1"
hs-ring = { path = "../crates/kernel/ring" }
hs-cores = { path = "../crates/lib/cores" }
renamed = { path = "../crates/lib/usb", package = "hs-usb" }

[[bin]]
name = "ring_reads"
path = "fuzz_targets/ring_reads.rs"

[[bin]]
name = "core_frames"
path = "fuzz_targets/core_frames.rs"
"""

RING_TARGET = """\
// @relation(SPH-X-001, scope=file, role=Verifies)
//! Fuzzes the ring reader with arbitrary
//! words.
//!
//! The target checks that no read panics.
#![no_main]
use hs_ring::{Ring, Word};
use renamed::bus::Bus;
"""

CORE_TARGET = """\
//! Fuzzes the frame parser.
#![no_main]
use cores::imu::Parser;
use cores::can::node;
use cores::can::Reassembler;
"""


def write(root: Path, files: dict[str, str]) -> None:
    for name, text in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")


def harness(name: str, module: list[str]) -> Harness:
    return Harness(name, "proofs.rs", module, None, f"The property of {name}.")


def scope() -> Scope:
    """A kernel crate with every method, a library of device cores, and a driver with no method."""
    kernel = Crate("hs-ring", "crates/kernel/ring", "hs_ring", "kernel", "safety", True, True,
                   [harness("next_is_even", ["seq", "proofs"])], {"Hs_ring.Seq": ["next", "Ring::push"]})
    cores = Crate("hs-cores", "crates/lib/cores", "cores", "library", "qm", False, True,
                  [harness("imu_reads", ["imu", "proofs"]), harness("can_frames", ["can", "proofs"])], {},
                  {"imu": ["imu"], "can": ["can"], "node": ["can", "node"], "xts": ["xts"]},
                  {"imu": "TDK ICM-45686", "can": "DroneCAN", "node": "The node side", "xts": "Sector encryption"})
    driver = Crate("hs-uart", "crates/drivers/arm/uart", "hs_uart", "driver", "qm", False, False)
    targets = [
        Target("ring_reads", "Fuzzes the ring.", {"hs-ring": [["Ring"]]}),
        Target("core_frames", "Fuzzes the frames.", {"hs-cores": [["can", "node"]]}),
    ]
    return Scope([kernel, cores, driver], targets, {"crates/kernel/ring": ["Hs_ring.Seq", "Hs_ring"]})


def page(*names: str) -> str:
    return "\n".join(f"Text\n<!-- verification-scope: {name} -->\nold row\n<!-- end verification-scope -->"
                     for name in names)


class ReadSource(unittest.TestCase):
    def test_a_harness_gives_its_name_file_bound_and_property(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, {"src/lib.rs": "mod ring;\n", "src/ring/proofs.rs": PROOFS})
            found = read_harnesses(root)
        self.assertEqual(found[0], Harness("next_is_even", "ring/proofs.rs", ["ring", "proofs"], 5,
                                           "For every word, `next` gives an even word."))

    def test_a_property_that_ends_with_a_colon_takes_its_list(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, {"src/proofs.rs": PROOFS})
            found = read_harnesses(root)
        self.assertEqual(found[1].name, "read_obeys_its_contract")
        self.assertIsNone(found[1].unwind)
        self.assertEqual(found[1].property,
                         "For every state, a read gives: `Empty` when the ring is empty; `Value` else.")

    def test_a_harness_with_no_doc_comment_has_no_property(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, {"src/proofs.rs": PROOFS})
            found = read_harnesses(root)
        self.assertEqual((found[2].name, found[2].property), ("no_doc", ""))

    def test_the_lead_of_a_comment_is_its_first_paragraph(self) -> None:
        self.assertEqual(lead(["One.", "Two."]), "One.")
        self.assertEqual(lead([]), "")

    def test_each_function_with_an_ensures_contract_is_named_by_its_f_star_module(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, {"src/lib.rs": "pub mod seq;\n", "src/seq.rs": CONTRACTS})
            found = read_contracts(root, "hs_ring")
        self.assertEqual(found, {"Hs_ring.Seq": ["next", "Ring::push"]})

    def test_the_proved_modules_come_from_the_list_of_the_proof_script(self) -> None:
        self.assertEqual(read_proved(PROVE_FSTAR),
                         {"crates/kernel/ring": ["Hs_ring.Seq", "Hs_ring"], "crates/kernel/plain": []})

    def test_an_entry_of_the_proof_script_in_another_form_is_refused(self) -> None:
        with self.assertRaises(ValueError):
            read_proved(PROVE_FSTAR.replace("  'Hs_ring.Seq.fst Hs_ring.fst'", "  Hs_ring.Seq.fst"))

    def test_the_module_of_a_device_core_is_the_module_that_its_feature_gates(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, {
                "src/lib.rs": '#[cfg(feature = "imu")]\npub mod imu;\n#[cfg(feature = "can")]\npub mod can;\n',
                "src/can.rs": 'pub mod messages;\n#[cfg(feature = "node")]\npub mod node;\n',
            })
            found = read_device_modules(root, ["can", "imu", "node"])
        self.assertEqual(found, {"imu": ["imu"], "can": ["can"], "node": ["can", "node"]})

    def test_a_device_core_whose_feature_gates_no_module_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, {"src/lib.rs": '#[cfg(feature = "imu")]\npub mod imu;\n'})
            with self.assertRaises(ValueError):
                read_device_modules(root, ["imu", "baro"])

    def test_the_longest_module_of_a_device_core_holds_a_path(self) -> None:
        modules = {"can": ["can"], "node": ["can", "node"]}
        self.assertEqual(device_of(modules, ["can", "node", "proofs"]), "node")
        self.assertEqual(device_of(modules, ["can", "messages", "proofs"]), "can")
        self.assertIsNone(device_of(modules, ["sensor"]))

    def test_a_fuzz_target_names_the_libraries_that_it_uses_and_its_description(self) -> None:
        libraries = {"hs-ring": "hs_ring", "hs-cores": "cores", "hs-usb": "hs_usb"}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, {"Cargo.toml": FUZZ_MANIFEST, "fuzz_targets/ring_reads.rs": RING_TARGET,
                         "fuzz_targets/core_frames.rs": CORE_TARGET})
            found = read_targets(root, libraries)
        self.assertEqual([target.name for target in found], ["ring_reads", "core_frames"])
        self.assertEqual(found[0].description, "Fuzzes the ring reader with arbitrary words.")
        self.assertEqual(sorted(found[0].uses), ["hs-ring", "hs-usb"])
        self.assertEqual(found[1].uses, {"hs-cores": [["imu", "Parser"], ["can", "node"], ["can", "Reassembler"]]})

    def test_the_crates_are_in_the_order_of_their_layers_with_their_facts(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, {
                "crates/lib/cores/src/lib.rs": '#[cfg(feature = "imu")]\npub mod imu;\n',
                "crates/lib/cores/src/imu.rs": "#[cfg(test)]\nmod tests;\n",
                "crates/lib/cores/src/imu/tests.rs": "#[test]\nfn reads() {}\n",
                "crates/kernel/ring/src/lib.rs": "pub fn next() {}\n",
                "crates/kernel/ring/tests/next.rs": "#[test]\nfn next() {}\n",
                "demos/basic/src/main.rs": "fn main() {}\n",
            })

            def package(name: str, path: str, helsing: dict, library: str | None = None) -> dict:
                return {"name": name, "manifest_path": str(root / path / "Cargo.toml"),
                        "targets": [{"name": library or name.replace("-", "_"), "kind": ["lib"]}],
                        "metadata": {"helsing": helsing}}

            metadata = {"packages": [
                package("hs-cores", "crates/lib/cores",
                        {"layer": "library", "profile": "qm", "support": {"imu": 2},
                         "devices": {"imu": {"class": "sensor", "part": "TDK ICM-45686"}}}, "cores"),
                package("hs-ring", "crates/kernel/ring", {"layer": "kernel", "profile": "safety", "mcdc": True}),
                package("hs-demo", "demos/basic", {"layer": "demonstration", "profile": "baseline"}),
            ]}
            crates = read_crates(root, metadata)
        self.assertEqual([crate.path for crate in crates], ["crates/kernel/ring", "crates/lib/cores"])
        ring, cores = crates
        self.assertTrue(ring.mcdc and ring.tests)
        self.assertEqual((cores.library, cores.mcdc, cores.tests), ("cores", False, True))
        self.assertEqual((cores.devices, cores.device_parts), ({"imu": ["imu"]}, {"imu": "TDK ICM-45686"}))

    def test_a_crate_of_an_unknown_layer_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write(root, {"crates/odd/src/lib.rs": ""})
            metadata = {"packages": [{"name": "odd", "manifest_path": str(root / "crates/odd/Cargo.toml"),
                                      "targets": [], "metadata": {"helsing": {"layer": "odd"}}}]}
            with self.assertRaises(ValueError):
                read_crates(root, metadata)


class Render(unittest.TestCase):
    def test_the_summary_gives_the_methods_of_each_crate(self) -> None:
        rendered = render(page(*TABLES), scope()).split("\n")
        self.assertIn("| `kernel/ring` | Kernel | safety | 1 | 2 | 1 | ✓ |", rendered)
        self.assertIn("| `lib/cores` | Library | qm | 2 | — | 1 | — |", rendered)
        self.assertIn("| `drivers/arm/uart` | Driver | qm | — | — | — | — |", rendered)

    def test_the_tests_line_names_each_crate_with_no_host_test(self) -> None:
        rendered = render(page(*TABLES), scope())
        self.assertIn("Each crate below `crates/` has host tests, except these crates: `drivers/arm/uart`.", rendered)

    def test_each_harness_is_in_the_section_of_its_crate(self) -> None:
        rendered = render(page(*TABLES), scope()).split("\n")
        self.assertIn("### `kernel/ring`", rendered)
        self.assertIn("| `next_is_even` | `proofs.rs` | — | The property of next_is_even. |", rendered)
        self.assertNotIn("### `drivers/arm/uart`", rendered)

    def test_each_proved_module_names_its_functions_with_a_contract(self) -> None:
        rendered = render(page(*TABLES), scope()).split("\n")
        self.assertIn("| `kernel/ring` | `Hs_ring.Seq` | `next`, `Ring::push` |", rendered)
        self.assertIn("| `kernel/ring` | `Hs_ring` | — |", rendered)

    def test_each_fuzz_target_names_the_crates_that_it_uses(self) -> None:
        rendered = render(page(*TABLES), scope()).split("\n")
        self.assertIn("| `ring_reads` | Fuzzes the ring. | `kernel/ring` |", rendered)

    def test_the_mcdc_list_holds_each_measured_crate(self) -> None:
        rendered = render(page("mcdc", *TABLES[:5], *TABLES[6:]), scope())
        self.assertIn("<!-- verification-scope: mcdc -->\n- `kernel/ring`\n<!-- end verification-scope -->", rendered)

    def test_a_harness_or_a_target_covers_the_device_core_of_its_module(self) -> None:
        rendered = render(page(*TABLES), scope()).split("\n")
        self.assertIn("| `can` | `lib/cores` | DroneCAN | 1 | — |", rendered)
        self.assertIn("| `node` | `lib/cores` | The node side | — | `core_frames` |", rendered)

    def test_the_gaps_name_each_crate_and_device_core_with_no_method(self) -> None:
        rendered = render(page(*TABLES), scope())
        gaps = rendered.split("<!-- verification-scope: gaps -->\n", 1)[1].split("\n<!-- end", 1)[0].split("\n")
        self.assertEqual(gaps[2:], ["| `drivers/arm/uart` | Driver | qm |",
                                    "| `xts` of `lib/cores` | Device core | qm |"])

    def test_a_rendered_page_renders_to_itself(self) -> None:
        rendered = render(page(*TABLES), scope())
        self.assertEqual(render(rendered, scope()), rendered)

    def test_a_page_that_lacks_a_table_is_refused(self) -> None:
        with self.assertRaises(ValueError):
            render(page("summary"), scope())

    def test_a_table_without_an_end_marker_is_refused(self) -> None:
        with self.assertRaises(ValueError):
            render(page(*TABLES) + "\n<!-- verification-scope: summary -->\nrow", scope())


if __name__ == "__main__":
    unittest.main()
