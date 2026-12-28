/*
 * tclmagic.h --
 *
 *	Header file for including Tcl/Tk stuff.  Note that this must be
 *	included prior to all the other magic include files; otherwise
 *	the definition for "ClientData" is in conflict.
 */

#ifndef _MAGIC__TCLTK__TCLMAGIC_H
#define _MAGIC__TCLTK__TCLMAGIC_H

#ifdef MAGIC_WRAPPER

#include <tcl.h>
#ifndef MAGIC_NO_TK
#include <tk.h>
#endif

/* rMagic: startup files and scripts that are not UTF-8 (csrc/rmg_tcl.c) */
#ifdef RMG_DRIVER
extern int rmg_eval_file(Tcl_Interp *interp, const char *path);
#undef Tcl_EvalFile
#define Tcl_EvalFile rmg_eval_file
#endif

/* Externally-defined global variables */

extern Tcl_Interp *magicinterp;
extern Tcl_Interp *consoleinterp;

/* Forward declaration of procedures */

extern char *Tcl_escape();
extern int  TagVerify();

/* C99 compat */
extern int  Tcl_printf();
extern void MakeWindowCommand();

extern const char *Tclmagic_InitStubsVersion;

extern void TclmagicRegisterCommands(Tcl_Interp *interp);
extern void TxCancelCommand(void);

#ifndef MAGIC_NO_TK
extern Tk_RestrictAction RestrictInputProc(ClientData, XEvent *);
#endif

#endif	/* MAGIC_WRAPPER */
#endif /* _MAGIC__TCLTK__TCLMAGIC_H */
