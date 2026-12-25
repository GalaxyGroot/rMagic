/* SPDX-License-Identifier: MIT */
/* netinet/in.h stand-in for MinGW: byte order (Windows on x86-64 and ARM64 is little-endian). */
#ifndef RMG_BYTEORDER_H
#define RMG_BYTEORDER_H
#include "rmg_win32.h"
#include <stdint.h>
#define htons(x) ((uint16_t)__builtin_bswap16((uint16_t)(x)))
#define ntohs(x) ((uint16_t)__builtin_bswap16((uint16_t)(x)))
#define htonl(x) ((uint32_t)__builtin_bswap32((uint32_t)(x)))
#define ntohl(x) ((uint32_t)__builtin_bswap32((uint32_t)(x)))
#endif
