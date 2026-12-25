#ifndef NCLRPackRunner_h
#define NCLRPackRunner_h

#include <stdbool.h>
#include <string.h>

// Keep this decision independent of Foundation so the same production routing
// rules can be exercised by portable tests.
static inline bool nclr_pack_uses_baseline_runner(const char *name) {
    return name && (!strcmp(name, "runtime-v12.nclr") ||
                    !strcmp(name, "runtime-v13.nclr") ||
                    !strcmp(name, "runtime-v14.nclr") ||
                    !strcmp(name, "runtime-v12.hmod") ||
                    !strcmp(name, "runtime-v13.hmod"));
}

static inline bool nclr_pack_uses_version_runner(const char *name) {
    if (!name) return false;
    if (!strcmp(name, "runtime.nclr")) return true;
    static const char *names[] = {
        "runtime-v2.nclr", "runtime-v3.nclr", "runtime-v4.nclr",
        "runtime-v5.nclr", "runtime-v6.nclr", "runtime-v7.nclr",
        "runtime-v8.nclr", "runtime-v9.nclr", "runtime-v10.nclr",
        "runtime-v11.nclr"
    };
    for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); ++i) {
        if (!strcmp(name, names[i])) return true;
    }
    return false;
}

#endif
