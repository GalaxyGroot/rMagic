/*
 * rmg_keysym.h -- the subset of Xlib that utils/macros.c uses, for rMagic's
 * display driver (RMG_DRIVER, no X11). Keysym values are X11's (X11/keysymdef.h);
 * the name table and the two lookup functions are in rMagic's
 * crates/rmg-sys/csrc/rmg_driver.c.
 */
#ifndef _MAGIC_RMG_KEYSYM_H
#define _MAGIC_RMG_KEYSYM_H

typedef unsigned long KeySym;
typedef void Display;
#define NoSymbol	0L

#define ShiftMask	(1 << 0)
#define LockMask	(1 << 1)
#define ControlMask	(1 << 2)
#define Mod1Mask	(1 << 3)

#define XK_BackSpace	0xff08
#define XK_Home		0xff50
#define XK_Left		0xff51
#define XK_Up		0xff52
#define XK_Right	0xff53
#define XK_Down		0xff54
#define XK_End		0xff57
#define XK_Delete	0xffff

extern KeySym XStringToKeysym(const char *name);
extern char *XKeysymToString(KeySym ks);

/* MacroName() only uses grXdpy to check that a display is open */
#define grXdpy rmg_grXdpy
extern Display *rmg_grXdpy;

#endif /* _MAGIC_RMG_KEYSYM_H */
