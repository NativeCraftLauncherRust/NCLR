#include <stdint.h>
#include <stddef.h>

typedef void (*Progress)(int, int);
typedef int32_t (*Glass)(const uint8_t *, size_t);
typedef int32_t (*Panel)(const uint8_t *, size_t, const uint8_t *, size_t);
static Progress progress;
static Glass glass;
static Panel panel;

// Installed once by the launcher before it exposes the second engine.
__attribute__((visibility("default")))
int nclr_bind_host(Progress p, Glass g, Panel m) {
    if (!p || !g || !m || progress) return 0;
    progress = p;
    glass = g;
    panel = m;
    return 1;
}

void NCLRAssemblyProgress(int done, int total) {
    if (progress) progress(done, total);
}

int32_t nclr_glass_frame(const uint8_t *bytes, size_t len) {
    return glass ? glass(bytes, len) : 0;
}

int32_t nclr_present_mod_panel(const uint8_t *id, size_t count, const uint8_t *bytes, size_t len) {
    return panel ? panel(id, count, bytes, len) : 0;
}
