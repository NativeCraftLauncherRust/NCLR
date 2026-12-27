// Test-only Windows SHA-256 adapter. iOS and macOS use CryptoKit.
#include <windows.h>
#include <bcrypt.h>
#include "test-swift-delta.h"

bool test_sha256(const uint8_t *bytes, size_t size, uint8_t *out) {
    BCRYPT_ALG_HANDLE provider = NULL;
    if (size > ULONG_MAX || BCryptOpenAlgorithmProvider(
            &provider, BCRYPT_SHA256_ALGORITHM, NULL, 0) < 0) return false;
    BCRYPT_HASH_HANDLE hash = NULL;
    NTSTATUS result = BCryptCreateHash(provider, &hash, NULL, 0, NULL, 0, 0);
    if (result >= 0) {
        result = BCryptHashData(hash, (PUCHAR)bytes, (ULONG)size, 0);
        if (result >= 0) result = BCryptFinishHash(hash, out, 32, 0);
        BCryptDestroyHash(hash);
    }
    BCryptCloseAlgorithmProvider(provider, 0);
    return result >= 0;
}
