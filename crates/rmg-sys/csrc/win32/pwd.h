/* SPDX-License-Identifier: MIT */
/* pwd.h stand-in for MinGW (rmg_win32.h): no user database on Windows. */
#ifndef RMG_PWD_H
#define RMG_PWD_H
#include "rmg_win32.h"
struct passwd {
    char *pw_name;
    char *pw_passwd;
    uid_t pw_uid;
    gid_t pw_gid;
    char *pw_gecos;
    char *pw_dir;
    char *pw_shell;
};
struct passwd *rmg_getpwnam(const char *name);
#define getpwnam rmg_getpwnam
#define getpwuid(u) ((struct passwd *)NULL)
#endif
