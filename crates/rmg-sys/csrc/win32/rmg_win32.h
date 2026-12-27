/* SPDX-License-Identifier: MIT */
/* rmg_win32.h - rMagic's POSIX compatibility layer for building Magic with MinGW on
 * Windows (plan P7-1/P7-2). build.rs force-includes it (-include) in every Magic source
 * when the target is Windows, and puts this folder first on the include path so that the
 * Unix headers Magic includes (pwd.h, termios.h, sys/wait.h, ...) resolve to the small
 * stand-ins next to this file.
 *
 * Each missing function either maps to the Windows equivalent (mkdir, pipe, lstat,
 * mkstemp, random, bcopy, ...) or reports that it is not supported (fork, kill, waitpid,
 * getpwnam, tcgetattr, ...: -1 with errno ENOSYS, or NULL). Features that need them
 * (starting IRSIM, a pager, external programs, terminal raw mode, Unix signals) do not
 * work on Windows; rMagic's GUI does not use them. Implementations: rmg_posix.c.
 * Never included on macOS or Linux. */
#ifndef RMG_WIN32_H
#define RMG_WIN32_H
#ifdef _WIN32

/* the system headers first, so the macros below do not rename their declarations */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>
#include <errno.h>
#include <signal.h>
#include <fcntl.h>
#include <time.h>
#include <io.h>
#include <process.h>
#include <direct.h>
#include <malloc.h>
#include <sys/types.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- types (MinGW has none for users) */
typedef int uid_t;
typedef int gid_t;

/* ---- signals Windows does not have (numbers as on Linux; never raised) */
#ifndef SIGHUP
#define SIGHUP 1
#endif
#ifndef SIGQUIT
#define SIGQUIT 3
#endif
#ifndef SIGTRAP
#define SIGTRAP 5
#endif
#ifndef SIGKILL
#define SIGKILL 9
#endif
#ifndef SIGUSR1
#define SIGUSR1 30
#endif
#ifndef SIGUSR2
#define SIGUSR2 31
#endif
#ifndef SIGPIPE
#define SIGPIPE 13
#endif
#ifndef SIGALRM
#define SIGALRM 14
#endif
#ifndef SIGCHLD
#define SIGCHLD 17
#endif
#ifndef SIGCONT
#define SIGCONT 18
#endif
#ifndef SIGSTOP
#define SIGSTOP 19
#endif
#ifndef SIGTSTP
#define SIGTSTP 20
#endif
#ifndef SIGIO
#define SIGIO 23
#endif
#ifndef SIGWINCH
#define SIGWINCH 28
#endif

/* BSD signal interface (Magic's utils/signals.c uses sigvec on non-SYSV systems) */
#define sigvec rmg_sigvec /* the struct tag too: Magic's "struct sigvec" is this one */
struct sigvec {
    void (*sv_handler)(int);
    int sv_mask;
    int sv_flags;
};
int rmg_sigvec(int sig, struct sigvec *sv, struct sigvec *old);
int rmg_sigsetmask(int mask);
#define sigsetmask rmg_sigsetmask
int rmg_sigblock(int mask);
#define sigblock rmg_sigblock
int rmg_kill(int pid, int sig);
#define kill rmg_kill

/* interval timers (Magic's alarm for redisplay interrupts): not supported */
#ifndef ITIMER_REAL
#define ITIMER_REAL 0
struct itimerval {
    struct timeval it_interval;
    struct timeval it_value;
};
#endif
int rmg_setitimer(int which, const struct itimerval *v, struct itimerval *old);
#define setitimer rmg_setitimer

/* ---- processes: not supported (fork returns -1, errno ENOSYS) */
int rmg_fork(void);
#define fork rmg_fork
#define vfork rmg_fork
int rmg_waitpid(int pid, int *status, int options);
#define waitpid rmg_waitpid
int rmg_wait(int *status);
#define wait rmg_wait
#ifndef WNOHANG
#define WNOHANG 1
#endif
#define WIFEXITED(s) (((s) & 0x7f) == 0)
#define WEXITSTATUS(s) (((s) >> 8) & 0xff)
#define WIFSIGNALED(s) (((s) & 0x7f) != 0)
#define WTERMSIG(s) ((s) & 0x7f)
#define pipe(fds) _pipe(fds, 4096, _O_BINARY)

/* ---- users */
uid_t rmg_getuid(void);
#define getuid rmg_getuid
#define geteuid rmg_getuid
#define getgid rmg_getuid
#define getegid rmg_getuid

/* ---- files */
#define mkdir(p, m) _mkdir(p)
#define lstat stat
#define fsync _commit
int rmg_fchmod(int fd, int mode);
#define fchmod rmg_fchmod
#ifndef S_IFLNK
#define S_IFLNK 0xA000
#endif
#ifndef S_IFSOCK
#define S_IFSOCK 0xC000
#endif
#ifndef S_IFBLK
#define S_IFBLK 0x6000
#endif
#ifndef S_ISLNK
#define S_ISLNK(m) 0
#endif
#ifndef S_IRWXG
#define S_IRWXG 0
#endif
#ifndef S_IRGRP
#define S_IRGRP 0
#endif
#ifndef S_IWGRP
#define S_IWGRP 0
#endif
#ifndef S_IXGRP
#define S_IXGRP 0
#endif
#ifndef S_IRWXO
#define S_IRWXO 0
#endif
#ifndef S_IROTH
#define S_IROTH 0
#endif
#ifndef S_IWOTH
#define S_IWOTH 0
#endif
#ifndef S_IXOTH
#define S_IXOTH 0
#endif
int rmg_mkstemp(char *tmpl);
#define mkstemp rmg_mkstemp
char *rmg_ttyname(int fd);
#define ttyname rmg_ttyname
#ifndef MAXPATHLEN
#define MAXPATHLEN PATH_MAX
#endif

/* fcntl: F_GETFL/F_SETFL accepted and ignored; locks are not used (FILE_LOCKS is off) */
#ifndef F_GETFL
#define F_GETFL 3
#endif
#ifndef F_SETFL
#define F_SETFL 4
#endif
#ifndef F_GETLK
#define F_GETLK 5
#endif
#ifndef F_SETLK
#define F_SETLK 6
#endif
#ifndef F_RDLCK
#define F_RDLCK 0
#endif
#ifndef F_WRLCK
#define F_WRLCK 1
#endif
#ifndef F_UNLCK
#define F_UNLCK 2
#endif
struct flock {
    short l_type;
    short l_whence;
    long l_start;
    long l_len;
    int l_pid;
};
int rmg_fcntl(int fd, int cmd, ...);
#define fcntl rmg_fcntl
int rmg_ioctl(int fd, unsigned long req, ...);
#define ioctl rmg_ioctl
#ifndef FIOASYNC
#define FIOASYNC 0x5452
#endif
#ifndef FIONREAD
#define FIONREAD 0x541B
#endif

/* select() on file descriptors: Windows only has it for sockets. Reports "nothing ready". */
#ifndef FD_SETSIZE
#define FD_SETSIZE 64
#endif
typedef struct rmg_fd_set {
    unsigned char bits[(FD_SETSIZE + 7) / 8];
} rmg_fd_set;
#define fd_set rmg_fd_set
#undef FD_ZERO
#undef FD_SET
#undef FD_CLR
#undef FD_ISSET
#define FD_ZERO(s) memset((s), 0, sizeof(*(s)))
#define FD_SET(fd, s) ((s)->bits[(fd) / 8] |= (unsigned char)(1u << ((fd) % 8)))
#define FD_CLR(fd, s) ((s)->bits[(fd) / 8] &= (unsigned char)~(1u << ((fd) % 8)))
#define FD_ISSET(fd, s) (((s)->bits[(fd) / 8] >> ((fd) % 8)) & 1u)
int rmg_select(int n, rmg_fd_set *r, rmg_fd_set *w, rmg_fd_set *e, struct timeval *t);
#define select rmg_select

/* ---- BSD strings and random numbers */
#define index(s, c) strchr(s, c)
#define rindex(s, c) strrchr(s, c)
#define bcopy(src, dst, n) memmove(dst, src, n)
#define bzero(p, n) memset(p, 0, n)
#define bcmp(a, b, n) memcmp(a, b, n)
long rmg_random(void);
void rmg_srandom(unsigned int seed);
#define random rmg_random
#define srandom rmg_srandom

/* ---- files: folders with "/", as in Magic's cell paths; a file number that tells files
 * apart (MinGW's is always 0), by which Magic sees that two paths are the same cell */
char *rmg_getcwd(char *buf, int size);
#define getcwd(buf, size) rmg_getcwd((buf), (int)(size))
int rmg_stat(const char *path, struct stat *st);
#define stat(path, st) rmg_stat((path), (st))

/* ---- getenv: also sees variables set since the start by Rust (CAD_ROOT) */
char *rmg_getenv(const char *name);
#define getenv rmg_getenv

/* ---- rename: replaces an existing file, as on Unix (saving a cell depends on it) */
int rmg_rename(const char *from, const char *to);
#define rename rmg_rename

/* ---- sbrk(0): only utils/runstats.c uses it, for the memory size `*runstats` prints */
void *rmg_sbrk(long n);
#define sbrk rmg_sbrk

/* ---- sleep (seconds) */
unsigned int rmg_sleep(unsigned int s);
#define sleep rmg_sleep

#ifdef __cplusplus
}
#endif

#endif /* _WIN32 */
#endif /* RMG_WIN32_H */
