#ifndef NCLRPackRunner_h
#define NCLRPackRunner_h

#include <stdbool.h>
#include <stdint.h>
#include <string.h>

// A downloaded pack can adopt a legacy native instance only when every
// ownership and compatibility condition is true. Hash is SHA-256 lowercase.
static inline bool nclr_pack_hash_valid(const char *hash) {
    if (!hash || strlen(hash) != 64) return false;
    for (size_t i = 0; i < 64; ++i) {
        char c = hash[i];
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
    }
    return true;
}

static inline bool nclr_pack_binding_allowed(bool listed, bool owned, bool native_loader,
    bool java_profile, bool same_game, bool has_runtime_hash, bool binding_exists,
    bool binding_symlink) {
    return listed && owned && native_loader && !java_profile && same_game &&
        !has_runtime_hash && !binding_exists && !binding_symlink;
}

// Only a successful launch establishes a fallback. Never promote a pending selection.
static inline const char *nclr_pack_fallback(const char *target, const char *ready, const char *prior) {
    if (!target || !*target || !ready || !*ready) return NULL;
    if (strcmp(target, ready)) return ready;
    return prior && *prior && strcmp(prior, target) ? prior : NULL;
}

// Keep this decision independent of Foundation so the same production routing
// rules can be exercised by portable tests.
static inline bool nclr_pack_uses_baseline_runner(const char *name) {
    return name && (!strcmp(name, "runtime-v12.nclr") ||
                    !strcmp(name, "runtime-v13.nclr") ||
                    !strcmp(name, "runtime-v14.nclr") ||
                    !strcmp(name, "runtime-v12.hmod") ||
                    !strcmp(name, "runtime-v13.hmod"));
}

static inline bool nclr_single_launch_allowed(const char *name, bool bound, int slot, int32_t wire) {
    return bound && nclr_pack_uses_baseline_runner(name) &&
        ((slot == 0 && wire == 777) || (slot == 1 && wire == 779));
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

// Include the scope bits. Equal runtime revisions can target different saves.
static inline bool nclr_pack_selection_current(uint32_t requested, uint32_t current, bool same_instance) {
    return requested != 0 && requested == current && same_instance;
}

static inline bool nclr_catalog_matches(uint32_t host, int32_t wire) {
    uint32_t abi = host & 0x3fffffffu;
    if (abi < 12) return false;
    switch (host >> 30) {
        case 0: return wire == 779;
        case 1: return abi >= 19 && wire == 777;
        case 2: return wire == 777;
        default: return false;
    }
}

static inline bool nclr_shared_candidate(const char *name) {
    return nclr_pack_uses_baseline_runner(name) && strstr(name, ".nclr") != NULL;
}

#endif
