/* SPDX-License-Identifier: MIT */
/* rmg_posix.c - implementations for rmg_win32.h (Windows/MinGW builds only): the POSIX
 * functions Magic calls that Windows lacks. Mapped to Windows where it has an equivalent,
 * otherwise "not supported" (-1 with errno ENOSYS, or NULL). */
#ifdef _WIN32
/* windows.h before rmg_win32.h, whose macros would rename its declarations */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <psapi.h> /* PROCESS_MEMORY_COUNTERS */
#include <stdarg.h>
#include "rmg_win32.h"
#include "pwd.h"
#include "termios.h"
#include "sys/times.h"
#include "sys/resource.h"

static int rmg_nosys(void) { errno = ENOSYS; return -1; }

/* signals: only those Windows has go to signal(); the others are accepted and ignored */
int rmg_sigvec(int sig, struct sigvec *sv, struct sigvec *old)
{
    if (old != NULL) memset(old, 0, sizeof *old);
    if (sv == NULL) return 0;
    switch (sig) {
    case SIGINT: case SIGILL: case SIGFPE: case SIGSEGV: case SIGTERM: case SIGABRT:
        signal(sig, sv->sv_handler);
        break;
    default:
        break;
    }
    return 0;
}
int rmg_sigsetmask(int mask) { (void)mask; return 0; }
int rmg_sigblock(int mask) { (void)mask; return 0; }
int rmg_kill(int pid, int sig)
{
    /* Magic signals itself (stop/continue) or a child it started; neither exists here */
    (void)pid; (void)sig;
    return rmg_nosys();
}
int rmg_setitimer(int which, const struct itimerval *v, struct itimerval *old)
{
    (void)which; (void)v;
    if (old != NULL) memset(old, 0, sizeof *old);
    return 0;
}

/* processes */
int rmg_fork(void) { return rmg_nosys(); }
int rmg_wait(int *status) { return rmg_waitpid(-1, status, 0); }
int rmg_waitpid(int pid, int *status, int options)
{
    (void)pid; (void)options;
    if (status != NULL) *status = 0;
    errno = ECHILD;
    return -1;
}

/* users */
uid_t rmg_getuid(void) { return 0; }
struct passwd *rmg_getpwnam(const char *name) { (void)name; return NULL; }

/* files */
int rmg_fchmod(int fd, int mode) { (void)fd; (void)mode; return 0; }
char *rmg_ttyname(int fd) { (void)fd; return NULL; }
int rmg_mkstemp(char *tmpl)
{
    if (_mktemp_s(tmpl, strlen(tmpl) + 1) != 0) return -1;
    return _open(tmpl, _O_CREAT | _O_EXCL | _O_RDWR | _O_BINARY, _S_IREAD | _S_IWRITE);
}
int rmg_fcntl(int fd, int cmd, ...)
{
    (void)fd;
    switch (cmd) {
    case F_GETFL: return 0;
    case F_SETFL: return 0;
    default: return rmg_nosys();
    }
}
int rmg_ioctl(int fd, unsigned long req, ...)
{
    (void)fd; (void)req;
    return rmg_nosys();
}
int rmg_select(int n, rmg_fd_set *r, rmg_fd_set *w, rmg_fd_set *e, struct timeval *t)
{
    /* nothing is ever ready (Magic polls its input this way; rMagic's GUI feeds Magic
     * through Tcl instead); honour the timeout as a sleep, as select would */
    (void)n;
    if (r) FD_ZERO(r);
    if (w) FD_ZERO(w);
    if (e) FD_ZERO(e);
    if (t != NULL && (t->tv_sec > 0 || t->tv_usec > 0))
        Sleep((DWORD)(t->tv_sec * 1000 + t->tv_usec / 1000));
    return 0;
}

/* terminal: no modes on Windows' console here */
int rmg_tcgetattr(int fd, struct termios *t)
{
    (void)fd;
    if (t != NULL) memset(t, 0, sizeof *t);
    return rmg_nosys();
}
int rmg_tcsetattr(int fd, int act, const struct termios *t)
{
    (void)fd; (void)act; (void)t;
    return rmg_nosys();
}

/* time */
clock_t rmg_times(struct tms *t)
{
    clock_t c = clock();
    if (t != NULL) {
        t->tms_utime = c;
        t->tms_stime = 0;
        t->tms_cutime = 0;
        t->tms_cstime = 0;
    }
    return c;
}
int rmg_getrusage(int who, struct rusage *u)
{
    FILETIME create, exit_t, kernel, user;
    ULARGE_INTEGER k, us;
    (void)who;
    if (u == NULL) return -1;
    memset(u, 0, sizeof *u);
    if (!GetProcessTimes(GetCurrentProcess(), &create, &exit_t, &kernel, &user)) return -1;
    k.LowPart = kernel.dwLowDateTime; k.HighPart = kernel.dwHighDateTime;
    us.LowPart = user.dwLowDateTime; us.HighPart = user.dwHighDateTime;
    /* 100 ns units */
    u->ru_utime.tv_sec = (long)(us.QuadPart / 10000000ULL);
    u->ru_utime.tv_usec = (long)((us.QuadPart % 10000000ULL) / 10);
    u->ru_stime.tv_sec = (long)(k.QuadPart / 10000000ULL);
    u->ru_stime.tv_usec = (long)((k.QuadPart % 10000000ULL) / 10);
    return 0;
}
/* The C runtime copies the environment when the program starts; Rust's set_var changes
 * only Windows' own. Bring the variable up to date in the copy, then read it there. */
#undef getcwd
char *rmg_getcwd(char *buf, int size)
{
    char *p, *r = _getcwd(buf, size);
    for (p = r; p != NULL && *p != '\0'; p++)
        if (*p == '\\') *p = '/';
    return r;
}

#undef stat
int rmg_stat(const char *path, struct stat *st)
{
    int r = stat(path, st);
    HANDLE h;
    BY_HANDLE_FILE_INFORMATION i;
    if (r != 0) return r;
    h = CreateFileA(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL,
                    OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) return r;
    if (GetFileInformationByHandle(h, &i)) {
        /* st_ino has 16 bits: mix the whole number into it */
        unsigned long long n = ((unsigned long long)i.nFileIndexHigh << 32 | i.nFileIndexLow) ^
                               ((unsigned long long)i.dwVolumeSerialNumber << 13);
        st->st_ino = (unsigned short)((n * 0x9E3779B97F4A7C15ULL) >> 48);
    }
    CloseHandle(h);
    return r;
}

#undef getenv
static char *rmg_getenv1(const char *name)
{
    DWORD n = GetEnvironmentVariableA(name, NULL, 0);
    char *v = n > 0 ? malloc(n) : NULL;
    if (v != NULL) {
        const char *old = getenv(name);
        if (GetEnvironmentVariableA(name, v, n) < n && (old == NULL || strcmp(old, v) != 0))
            _putenv_s(name, v);
        free(v);
    }
    return getenv(name);
}

/* HOME: Windows sets only USERPROFILE. With "/", as getcwd() gives the current folder (Magic
 * compares the two, and would read .magicrc twice). */
char *rmg_getenv(const char *name)
{
    static char home[1024];
    char *v = rmg_getenv1(name), *p;

    if (strcmp(name, "HOME") != 0) return v;
    if (v == NULL || *v == '\0') v = rmg_getenv1("USERPROFILE");
    if (v == NULL || strlen(v) >= sizeof(home)) return v;
    strcpy(home, v);
    for (p = home; *p != '\0'; p++) if (*p == '\\') *p = '/';
    return home;
}

/* Open every file in binary mode, as on Unix, also with a plain "r" or "w": otherwise a
 * newline byte in a GDS file becomes two bytes, and a cell's size differs from what Magic
 * counted ("I/O error in writing file"). Runs before main. */
__attribute__((constructor)) static void rmg_binary_files(void) { _fmode = _O_BINARY; }

int rmg_rename(const char *from, const char *to)
{
    if (MoveFileExA(from, to, MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED)) return 0;
    errno = GetLastError() == ERROR_FILE_NOT_FOUND ? ENOENT : EACCES;
    return -1;
}

/* Magic prints sbrk(0) - &end as its memory size (`end` is a variable of its own in
 * utils/runstats.c): make that difference the process's committed memory */
extern int end;
void *rmg_sbrk(long n)
{
    PROCESS_MEMORY_COUNTERS m;
    (void)n;
    memset(&m, 0, sizeof m);
    m.cb = sizeof m;
    if (!K32GetProcessMemoryInfo(GetCurrentProcess(), &m, sizeof m)) m.PagefileUsage = 0;
    return (char *)&end + m.PagefileUsage;
}
unsigned int rmg_sleep(unsigned int s) { Sleep(s * 1000); return 0; }

/* random numbers: a 31-bit generator like random() (Magic seeds it for repeatable
 * output, e.g. "random seed" in a PDK's .magicrc) */
static unsigned long long rmg_rand_state = 1;
void rmg_srandom(unsigned int seed) { rmg_rand_state = seed ? seed : 1; }
long rmg_random(void)
{
    rmg_rand_state = rmg_rand_state * 6364136223846793005ULL + 1442695040888963407ULL;
    return (long)((rmg_rand_state >> 33) & 0x7fffffff);
}
#endif /* _WIN32 */
