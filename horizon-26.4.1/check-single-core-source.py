"""Verify the Horizon source tree before applying the single-core migration.

This deliberately refuses dirty or unpinned trees. Applying the migration to a
partially modified checkout would make the resulting engine impossible to
audit and would mix unrelated changes into the downloadable engine package.
"""
import argparse
import subprocess
from pathlib import Path

EXPECTED = "5204d24083fcde627ab5237ad89341a53ce6b62a"

def run(root, *args):
    return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("horizon", type=Path)
    args = parser.parse_args()
    root = args.horizon.resolve()
    if not (root / "Cargo.toml").is_file() or not (root / ".git").exists():
        raise SystemExit(f"not a Horizon checkout: {root}")
    head = run(root, "rev-parse", "HEAD")
    dirty = run(root, "status", "--porcelain")
    if head != EXPECTED:
        raise SystemExit(f"wrong Horizon revision: {head}, expected {EXPECTED}")
    if dirty:
        raise SystemExit("Horizon checkout is dirty. Use a clean worktree before migration.")
    print(f"clean Horizon source verified at {head}")

if __name__ == "__main__":
    main()
