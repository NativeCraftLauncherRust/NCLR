#ifndef NCLRDelta_h
#define NCLRDelta_h
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

// Buffers are disjoint and sized by the caller. The signed hashes are
// checked in Swift before decoding and again on the complete output.
static inline bool nclr_delta_decode(const uint8_t *patch, size_t count,
                                     const uint8_t *base, size_t available,
                                     uint8_t *output, size_t target) {
    const size_t limit = 64u * 1024u * 1024u;
    if (!patch || !base || !output || count < 9 || count >= target ||
        !available || available > limit || target > limit) return false;
    size_t block;
    if (!memcmp(patch, "NCD1", 4)) block = 65536;
    else if (!memcmp(patch, "NCD2", 4) && available <= 65536 && target <= 65536) block = 128;
    else return false;
    size_t cursor = 4, written = 0;
    while (written < target) {
        if (count - cursor < 5) return false;
        const uint8_t *header = patch + cursor;
        cursor += 5;
        const size_t n = ((uint32_t)header[1] << 24) | ((uint32_t)header[2] << 16) |
                         ((uint32_t)header[3] << 8) | header[4];
        const size_t length = target - written < block ? target - written : block;
        if (header[0] == 1) {
            if (length != block || n >= available / block) return false;
            memcpy(output + written, base + n * block, block);
        } else if (header[0] == 0) {
            if (n != length || n > count - cursor) return false;
            memcpy(output + written, patch + cursor, n);
            cursor += n;
        } else return false;
        written += length;
    }
    return cursor == count;
}
#endif
