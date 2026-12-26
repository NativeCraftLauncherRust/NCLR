#!/bin/bash
# Compute link inputs without invoking a compiler or touching the app directory.
nclr_engine_link() {
    local source="$1" name
    ENGINE_LINK=()
    case "${NCLR_SINGLE_CORE:-0}" in
        0)
            for name in _nclr_run_baseline_263 _nclr_run_baseline_263_selected \
                _nclr_run_baseline_263_verified _nclr_run_baseline_263_preflight \
                _nclr_run_baseline_263_catalog _nclr_run_baseline_263_abi; do
                ENGINE_LINK+=(-Xlinker -u -Xlinker "$name")
            done
            ;;
        1)
            if [[ -n "${NCLR_264_STATIC_LIB:-}" || "$source" != "$ROOT/ios/main_l1.m" ]]; then
                echo "Single core requires main_l1.m and no second archive" >&2
                return 1
            fi
            # RTLD_MAIN_ONLY must see all host services, including weak imports.
            ENGINE_LINK=(-Xlinker -export_dynamic -lc++ -lz)
            SINGLE_EXPORTS=()
            while IFS= read -r name; do
                SINGLE_EXPORTS+=("$name")
            done < <(sed -n 's/^            "\([a-zA-Z0-9_]*\)",$/_\1/p' "$source" |
                grep -E '^_(horizon_ios_|nclr_community_|nclr_direct_)' | sort -u)
            [[ ${#SINGLE_EXPORTS[@]} == 51 ]] || return 1
            SINGLE_EXPORTS+=(_nclr_run_baseline_264 _nclr_run_baseline_264_abi
                _nclr_run_baseline_264_selected _nclr_run_baseline_264_verified
                _nclr_run_baseline_264_catalog _nclr_run_baseline_264_resume
                _nclr_run_baseline_264_resume_status)
            for name in "${SINGLE_EXPORTS[@]}"; do
                ENGINE_LINK+=(-Xlinker -u -Xlinker "$name")
            done
            ;;
        *) echo "NCLR_SINGLE_CORE must be 0 or 1" >&2; return 1 ;;
    esac
}

nclr_verify_single_core() {
    local name
    for name in "${SINGLE_EXPORTS[@]}"; do
        grep -Fxq "$name" "$1" || { echo "Missing host export $name" >&2; return 1; }
    done
    if grep -Eq '^_nclr_run_baseline_263(_|$)' "$1"; then
        echo "Unexpected legacy core in single-core launcher" >&2
        return 1
    fi
}

nclr_verify_archive() {
    # Read the complete stream before grep so pipefail cannot hide nm errors.
    local listing status=0
    listing="$(mktemp)" || return 1
    cat > "$listing" || status=1
    nclr_verify_single_core "$listing" || status=1
    rm -f "$listing"
    return "$status"
}
