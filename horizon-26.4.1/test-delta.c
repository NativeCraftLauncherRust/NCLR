#include "NCLRDelta.h"
#include <assert.h>
#include <stdlib.h>
#include <stdio.h>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif

static uint8_t *read_file(const char *path, size_t *length) {
    FILE *file = fopen(path, "rb");
    assert(file && fseek(file, 0, SEEK_END) == 0);
    long size = ftell(file);
    assert(size > 0 && size <= 64 * 1024 * 1024);
    rewind(file);
    *length = (size_t)size;
    uint8_t *buffer = malloc(*length + 1);
    assert(buffer && fread(buffer, 1, *length, file) == *length);
    fclose(file);
    return buffer;
}

int main(int argc, char **argv) {
    assert(argc == 4);
#ifdef _WIN32
    assert(_setmode(_fileno(stdout), _O_BINARY) != -1);
#endif
    size_t available, size;
    uint8_t *base = read_file(argv[1], &available);
    uint8_t *patch = read_file(argv[2], &size);
    size_t target = strtoul(argv[3], NULL, 10);
    assert(target > size && target <= 64 * 1024 * 1024);
    uint8_t *out = malloc(target + 2);
    assert(out);
    out[0] = out[target + 1] = 42;
    patch[size] = 0;
    assert(!nclr_delta_decode(patch, size + 1, base, available, out + 1, target));
    assert(!nclr_delta_decode(patch, size - 1, base, available, out + 1, target));
    assert(!nclr_delta_decode(patch, size, base, 1, out + 1, target));
    assert(nclr_delta_decode(patch, size, base, available, out + 1, target));
    assert(fwrite(out + 1, 1, target, stdout) == target);
    for (int op = 0; op < 3; ++op) {
        patch[4] = (uint8_t)op;
        memset(patch + 5, 255, 4);
        assert(!nclr_delta_decode(patch, size, base, available, out + 1, target));
    }
    assert(out[0] == 42 && out[target + 1] == 42);
    free(out);
    free(patch);
    free(base);
    return 0;
}
