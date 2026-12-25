/* SPDX-License-Identifier: MIT */
/* vfont.h stand-in for MinGW: the vfont(5) file structures, as plot/plotInt.h declares
 * them for the other systems without this header. */
#ifndef RMG_VFONT_H
#define RMG_VFONT_H
struct header {
    short magic;
    unsigned short size;
    short maxx;
    short maxy;
    short xtend;
};
struct dispatch {
    unsigned short addr;
    short nbytes;
    char up, down, left, right;
    short width;
};
#endif
