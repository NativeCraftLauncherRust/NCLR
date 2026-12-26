#ifndef NCLRSessionEnvironment_h
#define NCLRSessionEnvironment_h

#include <stdlib.h>
#include <stdbool.h>
#include <string.h>

// Main-thread only. Never retain or replay the one-shot login file.
static const char *const nclr_session_keys[] = {
    "HORIZON_PLAYER_NAME", "HORIZON_OFFLINE_SKIN", "HORIZON_OFFLINE_CAPE",
    "HORIZON_OFFLINE_SKIN_MODEL", "HORIZON_IOS_TOUCH_CONTROLLER",
    "HORIZON_HDR_OUTPUT", "HORIZON_IOS_FPS", "HORIZON_OLDER_SERVERS",
    "NCLR_GUEST_STACK_MIB", "NCLR_SHOW_TOUCH_CURSOR", "NCLR_SHARED_CUSTOM_CURSOR",
    "NCLR_VIRTUAL_CURSOR_PNG", "NCLR_VIRTUAL_CURSOR_POINTS",
    "NCLR_MENU_CURSOR_PNG", "NCLR_MENU_CURSOR_SIZE_POINTS",
    "NCLR_PHYSICAL_MIB", "NCLR_LIMIT_MIB"
};
enum { NCLRSessionKeyCount = sizeof nclr_session_keys / sizeof nclr_session_keys[0] };
typedef struct {
    char *values[NCLRSessionKeyCount];
    bool ready;
} NCLRSessionEnvironment;

static inline void nclr_session_dispose(NCLRSessionEnvironment *env) {
    for (size_t i = 0; i < NCLRSessionKeyCount; ++i) free(env->values[i]);
    *env = (NCLRSessionEnvironment){0};
}

static inline bool nclr_session_capture(NCLRSessionEnvironment *env) {
    NCLRSessionEnvironment copy = {0};
    for (size_t i = 0; i < NCLRSessionKeyCount; ++i) {
        const char *value = getenv(nclr_session_keys[i]);
        if (value && !(copy.values[i] = strdup(value))) {
            nclr_session_dispose(&copy);
            return false;
        }
    }
    copy.ready = true;
    nclr_session_dispose(env);
    *env = copy;
    return true;
}

static inline void nclr_session_detach(void) {
    unsetenv("HORIZON_SESSION_FILE");
    for (size_t i = 0; i < NCLRSessionKeyCount; ++i) unsetenv(nclr_session_keys[i]);
}

static inline bool nclr_session_restore(const NCLRSessionEnvironment *env) {
    if (!env->ready) return false;
    nclr_session_detach();
    for (size_t i = 0; i < NCLRSessionKeyCount; ++i) {
        if (env->values[i] && setenv(nclr_session_keys[i], env->values[i], 1)) {
            nclr_session_detach();
            return false;
        }
    }
    return true;
}
#endif
