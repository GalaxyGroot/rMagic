/* SPDX-License-Identifier: MIT */
/* sys/times.h stand-in for MinGW (rmg_win32.h): times() from the process clock. */
#ifndef RMG_SYS_TIMES_H
#define RMG_SYS_TIMES_H
#include "rmg_win32.h"
struct tms {
    clock_t tms_utime;
    clock_t tms_stime;
    clock_t tms_cutime;
    clock_t tms_cstime;
};
clock_t rmg_times(struct tms *t);
#define times rmg_times
#endif
