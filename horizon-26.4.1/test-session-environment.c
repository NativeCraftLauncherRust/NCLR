#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <stdlib.h>
#ifdef _WIN32
static int setenv(const char *key, const char *val, int overwrite) {
    return !overwrite && getenv(key) ? 0 : _putenv_s(key, val);
}
static int unsetenv(const char *key) { return _putenv_s(key, ""); }
#define strdup _strdup
#endif
#include "NCLRSessionEnvironment.h"

int main(void) {
    NCLRSessionEnvironment slots[2] = {0};
    assert(!nclr_session_restore(&slots[0]));
    for (int slot = 0; slot < 2; ++slot) {
        nclr_session_detach();
        for (int i = 0; i < NCLRSessionKeyCount; ++i) {
            if ((i % 3) != slot) assert(!setenv(nclr_session_keys[i], slot ? "264" : "263", 1));
        }
        assert(!setenv("HORIZON_SESSION_FILE", "one-shot", 1));
        assert(nclr_session_capture(&slots[slot]));
    }
    for (int pass = 0; pass < 100; ++pass) {
        int slot = pass % 2;
        assert(!setenv("HORIZON_SESSION_FILE", "wrong-session", 1));
        assert(!setenv("HORIZON_HOME", slot ? "home264" : "home263", 1));
        assert(nclr_session_restore(&slots[slot]));
        assert(!getenv("HORIZON_SESSION_FILE"));
        assert(!strcmp(getenv("HORIZON_HOME"), slot ? "home264" : "home263"));
        for (int i = 0; i < NCLRSessionKeyCount; ++i) {
            const char *actual = getenv(nclr_session_keys[i]);
            if (i % 3 == slot) assert(!actual);
            else assert(actual && !strcmp(actual, slot ? "264" : "263"));
        }
        nclr_session_detach();
        for (int i = 0; i < NCLRSessionKeyCount; ++i) assert(!getenv(nclr_session_keys[i]));
    }
    for (int i = 0; i < 2; ++i) {
        nclr_session_dispose(&slots[i]);
        assert(!nclr_session_restore(&slots[i]));
    }
    return 0;
}
