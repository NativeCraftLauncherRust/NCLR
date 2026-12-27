#ifndef NCLR_TEST_DELTA_H
#define NCLR_TEST_DELTA_H
#include "../ios/NCLRDelta.h"
#ifdef _WIN32
bool test_sha256(const uint8_t *bytes, size_t size, uint8_t *out);
#endif
#endif
