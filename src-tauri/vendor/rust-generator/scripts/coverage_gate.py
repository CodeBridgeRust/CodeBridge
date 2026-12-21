#!/usr/bin/env python3
"""Per-module coverage gate (ТЗ §20.25, task 7.5).

Parses an lcov trace (cargo-tarpaulin `--out Lcov`) and enforces a line-
coverage threshold for each gated module of the `rust-generator` crate:

    input/  ast/  mapping/  emitter/  diagnostics/

Exits non-zero when any gated module is below the threshold, so CI can use
this script as a blocking step. Files outside the gated modules (lib.rs,
config.rs, error.rs, util/) are reported for information only.

Usage:
    cargo tarpaulin -p rust-generator --out Lcov --output-dir target/coverage
    python3 scripts/coverage_gate.py target/coverage/lcov.info [--threshold 80]
"""

from __future__ import annotations

import argparse
import sys
from collections import defaultdict

SRC_ROOT = "crates/rust-generator/src/"
GATED_MODULES = ("input", "ast", "mapping", "emitter", "diagnostics")


def module_of(source_file: str) -> str:
    """Map an lcov `SF:` path to its gated module name (or ``other``)."""
    path = source_file.replace("\\", "/")
    idx = path.find(SRC_ROOT)
    if idx < 0:
        return "other"
    rest = path[idx + len(SRC_ROOT):]
    head = rest.split("/", 1)[0]
    if head in GATED_MODULES and rest.count("/") >= 1:
        return head
    # Files directly under src/ (lib.rs, config.rs, …) are not gated.
    return "other"


def parse_lcov(path: str) -> dict[str, list[int]]:
    """Return {module: [lines_found, lines_hit]} from an lcov trace."""
    stats: dict[str, list[int]] = defaultdict(lambda: [0, 0])
    found = hit = 0
    current: str | None = None
    with open(path, encoding="utf-8", errors="replace") as trace:
        for raw in trace:
            line = raw.strip()
            if line.startswith("SF:"):
                current = module_of(line[len("SF:"):])
                found = hit = 0
            elif line.startswith("LF:"):
                found = int(line[len("LF:"):])
            elif line.startswith("LH:"):
                hit = int(line[len("LH:"):])
            elif line == "end_of_record":
                if current is not None:
                    stats[current][0] += found
                    stats[current][1] += hit
                current = None
    return dict(stats)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lcov", help="path to lcov.info produced by tarpaulin")
    parser.add_argument(
        "--threshold",
        type=float,
        default=80.0,
        help="minimum line coverage per gated module, percent (default: 80)",
    )
    args = parser.parse_args()

    try:
        stats = parse_lcov(args.lcov)
    except OSError as exc:
        print(f"coverage_gate: cannot read {args.lcov}: {exc}", file=sys.stderr)
        return 2

    if not stats:
        print("coverage_gate: no records in lcov trace", file=sys.stderr)
        return 2

    failed = False
    print(f"{'module':<14}{'lines':>9}{'hit':>9}{'coverage':>10}  gate")
    print("-" * 48)
    total_found = total_hit = 0
    for module in (*GATED_MODULES, "other"):
        found, hit = stats.get(module, [0, 0])
        total_found += found
        total_hit += hit
        if found == 0:
            pct = 0.0
        else:
            pct = 100.0 * hit / found
        gated = module != "other"
        verdict = "—"
        if gated:
            ok = pct >= args.threshold
            verdict = "PASS" if ok else "FAIL"
            failed |= not ok
        print(f"{module:<14}{found:>9}{hit:>9}{pct:>9.2f}%  {verdict}")

    overall = 100.0 * total_hit / total_found if total_found else 0.0
    print("-" * 48)
    print(f"{'overall':<14}{total_found:>9}{total_hit:>9}{overall:>9.2f}%")

    if failed:
        print(
            f"\ncoverage_gate: FAILED — threshold {args.threshold:.2f}% not met",
            file=sys.stderr,
        )
        return 1
    print(f"\ncoverage_gate: OK — all gated modules ≥ {args.threshold:.2f}%")
    return 0


if __name__ == "__main__":
    sys.exit(main())
