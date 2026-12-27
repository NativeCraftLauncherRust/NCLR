"""Compile and exercise the exact C routing predicates used by the iOS host."""
import os
import shlex
import subprocess
import tempfile
from pathlib import Path

repo = Path(__file__).resolve().parents[1]
source = r'''
#include <assert.h>
#include "NCLRPackRunner.h"
int main(void) {
    assert(!nclr_pack_selection_current(0, 0, true));
    for (uint32_t a = 0; a < 3; ++a) {
        uint32_t requested = (a << 30) | 24u;
        for (uint32_t b = 0; b < 3; ++b) {
            uint32_t current = (b << 30) | 24u;
            assert(nclr_pack_selection_current(requested, current, true) == (a == b));
            assert(!nclr_pack_selection_current(requested, current, false));
            assert(!nclr_pack_selection_current(requested, current - 1, true));
        }
    }
    assert(!nclr_pack_fallback("A", NULL, "builtin"));
    assert(!nclr_pack_fallback("B", "", "A"));
    const char *prior = nclr_pack_fallback("B", "A", NULL);
    assert(!strcmp(prior, "A"));
    prior = nclr_pack_fallback("C", "A", prior);
    assert(!strcmp(prior, "A"));
    assert(!nclr_pack_fallback("A", "A", prior));
    assert(!strcmp(nclr_pack_fallback("C", "C", prior), "A"));
    assert(!strcmp(nclr_pack_fallback("A", "C", prior), "C"));
    const char *digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    assert(nclr_pack_hash_valid(digest));
    assert(!nclr_pack_hash_valid(NULL));
    assert(!nclr_pack_hash_valid(""));
    assert(!nclr_pack_hash_valid("0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef"));
    assert(!nclr_pack_hash_valid("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde"));
    assert(!nclr_pack_hash_valid("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdefg"));
    for (unsigned mask = 0; mask < 64; ++mask) {
        bool allowed = nclr_pack_binding_allowed(!(mask & 1), !(mask & 2), !(mask & 4), !!(mask & 8),
            !(mask & 16), !!(mask & 32), false, false);
        assert(allowed == (mask == 0));
        assert(nclr_pack_binding_allowed(true, true, true, false, true, false, !!(mask & 1), !!(mask & 2)) == ((mask & 3) == 0));
    }
    for (unsigned abi = 1; abi <= 24; ++abi) {
        for (unsigned scope = 0; scope < 4; ++scope) {
            unsigned host = (scope << 30) | abi;
            assert(nclr_catalog_matches(host, 777) ==
                   ((scope == 2 && abi >= 12) || (scope == 1 && abi >= 19)));
            assert(nclr_catalog_matches(host, 779) == (scope == 0 && abi >= 12));
            assert(!nclr_catalog_matches(host, 778));
        }
    }
    assert(!nclr_shared_candidate(NULL));
    assert(!nclr_shared_candidate("runtime.nclr"));
    const char *baseline[] = {"runtime-v12.nclr", "runtime-v13.nclr",
        "runtime-v14.nclr", "runtime-v12.hmod", "runtime-v13.hmod"};
    for (unsigned i = 0; i < sizeof baseline / sizeof baseline[0]; ++i) {
        assert(nclr_pack_uses_baseline_runner(baseline[i]));
        assert(!nclr_pack_uses_version_runner(baseline[i]));
        assert(nclr_shared_candidate(baseline[i]) == (i < 3));
        for (int slot = 0; slot <= 1; slot++) {
            int wire = slot ? 779 : 777;
            assert(nclr_single_launch_allowed(baseline[i], true, slot, wire));
            assert(!nclr_single_launch_allowed(baseline[i], false, slot, wire));
            assert(!nclr_single_launch_allowed(baseline[i], true, !slot, wire));
            assert(!nclr_single_launch_allowed(baseline[i], true, slot, 778));
        }
    }
    assert(nclr_pack_uses_version_runner("runtime.nclr"));
    for (int abi = 2; abi <= 11; ++abi) {
        char name[32];
        __builtin_snprintf(name, sizeof name, "runtime-v%d.nclr", abi);
        assert(nclr_pack_uses_version_runner(name));
        assert(!nclr_shared_candidate(name));
        assert(!nclr_single_launch_allowed(name, true, 1, 779));
        assert(!nclr_pack_uses_baseline_runner(name));
    }
    const char *invalid[] = {0, "runtime-v1.nclr", "runtime-v02.nclr",
        "runtime-vx.nclr", "runtime-v15.hmod", "runtime-v15.nclr",
        "../runtime-v12.nclr", "runtime-v12.nclr.bak", "runtime-v.nclr"};
    for (unsigned i = 0; i < sizeof invalid / sizeof invalid[0]; ++i) {
        assert(!nclr_single_launch_allowed(invalid[i], true, 0, 777));
        assert(!nclr_pack_uses_baseline_runner(invalid[i]));
        assert(!nclr_pack_uses_version_runner(invalid[i]));
    }
    return 0;
}
'''
with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    (root / 'test.c').write_text(source, encoding='utf8')
    exe = root / 'test.exe'
    compiler = os.environ.get('CC', 'cc')
    try:
        subprocess.run(shlex.split(compiler) + ['-std=c11', '-Wall', '-Wextra', '-Werror',
                        '-I', str(repo / 'ios'), str(root / 'test.c'), '-o', str(exe)], check=True)
    except FileNotFoundError:
        # Keep portable source invariants useful on Windows machines without a C toolchain.
        header = (repo / 'ios/NCLRPackRunner.h').read_text(encoding='utf8')
        main = (repo / 'ios/main_l1.m').read_text(encoding='utf8')
        assert 'nclr_pack_uses_baseline_runner(packName)' in main
        assert 'nclr_pack_uses_version_runner(packName)' in main
        for name in ('runtime-v12.nclr', 'runtime-v13.nclr', 'runtime-v14.nclr',
                     'runtime-v12.hmod', 'runtime-v13.hmod', 'runtime.nclr'):
            assert name in header
        print('PASS iOS pack-runner source invariants (C compiler unavailable)')
    else:
        subprocess.run([str(exe)], check=True)
        print('PASS exact iOS pack-runner routing for ABI 1–14, legacy suffixes and invalid names')
