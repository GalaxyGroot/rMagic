/* SPDX-License-Identifier: MIT */
/* sys/resource.h stand-in for MinGW (rmg_win32.h): getrusage from the process clock;
 * resource limits are not supported (getrlimit fails, setrlimit does nothing). */
#ifndef RMG_SYS_RESOURCE_H
#define RMG_SYS_RESOURCE_H
#include "rmg_win32.h"
#define RUSAGE_SELF 0
#define RUSAGE_CHILDREN (-1)
struct rusage {
    struct timeval ru_utime;
    struct timeval ru_stime;
    long ru_maxrss;
    long ru_ixrss;
    long ru_idrss;
    long ru_isrss;
    long ru_minflt;
    long ru_majflt;
    long ru_nswap;
    long ru_inblock;
    long ru_oublock;
    long ru_msgsnd;
    long ru_msgrcv;
    long ru_nsignals;
    long ru_nvcsw;
    long ru_nivcsw;
};
int rmg_getrusage(int who, struct rusage *u);
#define getrusage rmg_getrusage
#define RLIMIT_NOFILE 7
typedef unsigned long long rlim_t;
#define RLIM_INFINITY (~(rlim_t)0)
struct rlimit {
    rlim_t rlim_cur;
    rlim_t rlim_max;
};
#define getrlimit(r, l) (-1)
#define setrlimit(r, l) (-1)
#endif
