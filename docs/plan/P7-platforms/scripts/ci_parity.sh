#!/bin/sh
# SPDX-License-Identifier: MIT
# ci_parity.sh - parity on a CI machine (P7-5): build C Magic from vendor/magic, make the
# C reference on this machine, then compare rMagic with it (`cargo xtask parity`).
#
#   sh docs/plan/P7-platforms/scripts/ci_parity.sh
#
# The committed reference (reference/expected/{notcl,tcl}, 260 MB of outputs) is not in the
# GitHub copy; C and rMagic run on the same machine instead, so the comparison does not
# depend on the machine. Needs Tcl 9 (TCL_PREFIX, default Homebrew tcl-tk@9) and python3.
# Results: target/ci-reference/{notcl,tcl,probes}, target/flows/rmagic-*, target/probes.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../../.." && pwd)
cd "$ROOT"
P0="$ROOT/docs/plan/P0-setup/scripts"
REF="$ROOT/target/ci-reference"
sh "$P0/build_c_magic.sh" notcl
sh "$P0/build_c_magic.sh" tcl
python3 -I "$P0/make_corpus.py" vendor/magic target/ci-cells.tsv
if ! cmp -s target/ci-cells.tsv reference/corpus/cells.tsv; then
  echo "!! corpus differs from reference/corpus/cells.tsv" >&2; diff target/ci-cells.tsv reference/corpus/cells.tsv >&2 || true; exit 1
fi
for v in notcl tcl; do
  python3 -I "$P0/run_flows.py" "$v" "$REF/$v"
done
python3 -I "$ROOT/docs/plan/P3-commands/scripts/run_probes.py" "$REF/probes"
RMG_EXPECTED="$REF" cargo xtask parity notcl
RMG_EXPECTED="$REF" cargo xtask parity tcl
echo "ci parity ok"
