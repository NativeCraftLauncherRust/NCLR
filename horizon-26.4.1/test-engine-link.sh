#!/bin/bash
# No compiler, SDK, native archive or application build is needed.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
source "$ROOT/ios/engine-link.sh"
source_path="$ROOT/ios/main_l1.m"
scratch="$(mktemp -d)"
trap 'rm -f "$scratch/symbols"; rmdir "$scratch"' EXIT
unset NCLR_264_STATIC_LIB
NCLR_SINGLE_CORE=0
nclr_engine_link "$source_path"
[[ ${#ENGINE_LINK[@]} == 24 && "${ENGINE_LINK[*]}" != *baseline_264* ]]
NCLR_SINGLE_CORE=1
nclr_engine_link "$source_path"
[[ ${#SINGLE_EXPORTS[@]} == 58 && "${ENGINE_LINK[*]}" != *baseline_263* ]]
printf '%s\n' "${SINGLE_EXPORTS[@]}" > "$scratch/symbols"
nclr_verify_single_core "$scratch/symbols"
nclr_verify_archive < "$scratch/symbols"
echo _nclr_run_baseline_263_verified >> "$scratch/symbols"
if nclr_verify_single_core "$scratch/symbols" 2>/dev/null; then exit 1; fi
printf '%s\n' "${SINGLE_EXPORTS[@]}" | grep -v _264_resume_status > "$scratch/symbols"
if nclr_verify_single_core "$scratch/symbols" 2>/dev/null; then exit 1; fi
if nclr_verify_archive < "$scratch/symbols" 2>/dev/null; then exit 1; fi
if NCLR_264_STATIC_LIB=second.a nclr_engine_link "$source_path" 2>/dev/null; then exit 1; fi
if nclr_engine_link "$ROOT/ios/main_engine.m" 2>/dev/null; then exit 1; fi
if NCLR_SINGLE_CORE=invalid nclr_engine_link "$source_path" 2>/dev/null; then exit 1; fi
echo 'PASS single-core link inputs, legacy inputs, missing export and mixed-core refusal'
