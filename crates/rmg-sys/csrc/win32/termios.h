/* SPDX-License-Identifier: MIT */
/* termios.h stand-in for MinGW (rmg_win32.h): no terminal modes; tcgetattr fails (-1)
 * and leaves the structure zeroed, tcsetattr does nothing. */
#ifndef RMG_TERMIOS_H
#define RMG_TERMIOS_H
#include "rmg_win32.h"
typedef unsigned char cc_t;
typedef unsigned int tcflag_t;
#define NCCS 32
struct termios {
    tcflag_t c_iflag;
    tcflag_t c_oflag;
    tcflag_t c_cflag;
    tcflag_t c_lflag;
    cc_t c_cc[NCCS];
};
#define VINTR 0
#define VQUIT 1
#define VERASE 2
#define VKILL 3
#define VEOF 4
#define VTIME 5
#define VMIN 6
#define VEOL 11
#define ISIG 0x01
#define ICANON 0x02
#define ECHO 0x08
#define TCSANOW 0
#define TCSADRAIN 1
#define TCSAFLUSH 2
int rmg_tcgetattr(int fd, struct termios *t);
int rmg_tcsetattr(int fd, int act, const struct termios *t);
#define tcgetattr rmg_tcgetattr
#define tcsetattr rmg_tcsetattr
#endif
