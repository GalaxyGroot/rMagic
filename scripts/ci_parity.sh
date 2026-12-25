#!/bin/sh
# SPDX-License-Identifier: MIT
# ci_parity.sh - parity on a CI machine (P7-5): build C Magic from vendor/magic, make the
# C reference on this machine, then compare rMagic with it (`cargo xtask parity`).
#
#   sh scripts/ci_parity.sh
#
# The committed reference (reference/expected/{notcl,tcl}, 260 MB of outputs) is not in the
# GitHub copy; C and rMagic run on the same machine instead, so the comparison does not
# depend on the machine. Needs Tcl 9 (TCL_PREFIX, default Homebrew tcl-tk@9) and python3.
# Results: target/ci-reference/{notcl,tcl,probes}, target/flows/rmagic-*, target/probes.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/.." && pwd)
cd "$ROOT"
REF="$ROOT/target/ci-reference"
sh "$HERE/build_c_magic.sh" notcl
sh "$HERE/build_c_magic.sh" tcl
python3 -I "$HERE/make_corpus.py" vendor/magic target/ci-cells.tsv
if ! cmp -s target/ci-cells.tsv reference/corpus/cells.tsv; then
  echo "!! corpus differs from reference/corpus/cells.tsv" >&2; diff target/ci-cells.tsv reference/corpus/cells.tsv >&2 || true; exit 1
fi
for v in notcl tcl; do
  python3 -I "$HERE/run_flows.py" "$v" "$REF/$v"
done
python3 -I "$HERE/run_probes.py" "$REF/probes"
RMG_EXPECTED="$REF" cargo xtask parity notcl
RMG_EXPECTED="$REF" cargo xtask parity tcl
echo "ci parity ok"
