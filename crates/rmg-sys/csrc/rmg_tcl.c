/* SPDX-License-Identifier: MIT
 *
 * rmg_tcl.c - start Magic under Tcl from rmagic, like Magic's tcltk/magicdnull.c.
 *
 * Magic and its Tcl wrapper (tcltk/tclmagic.c) are linked statically into rmagic, so
 * Tclmagic is registered as a static package and `load .../tclmagic.<ext>` (what
 * magic.tcl does) is redirected to it. Everything else is magicdnull.c: Tcl_Main with
 * magic.tcl as the startup ("rc") file and batch_mode set.
 */
#include <tcl.h>
#include "tcltk/tcldir.h"

extern int Tclmagic_Init(Tcl_Interp *interp);
extern int Tclmagic_SafeInit(Tcl_Interp *interp);

/* magic.tcl loads [file join $MAGIC_TCL_DIR tclmagic[info sharedlibextension]]; that
 * file does not exist for rmagic, so any load of "tclmagic*" loads the static package. */
static const char rmg_load_redirect[] =
    "namespace eval ::rmg {}\n"
    "rename load ::rmg::tcl_load\n"
    "proc load {args} {\n"
    "    if {[string match tclmagic* [file tail [lindex $args end]]]} {\n"
    "        return [::rmg::tcl_load {} Tclmagic]\n"
    "    }\n"
    "    return [::rmg::tcl_load {*}$args]\n"
    "}\n";

static int
rmg_AppInit(Tcl_Interp *interp)
{
    char rc[PATH_MAX];

    if (Tcl_Init(interp) == TCL_ERROR) return TCL_ERROR;
    Tcl_StaticPackage(NULL, "Tclmagic", Tclmagic_Init, Tclmagic_SafeInit);
    if (Tcl_Eval(interp, rmg_load_redirect) != TCL_OK) return TCL_ERROR;
    if (MagicTclDir(rc, sizeof(rc), "magic.tcl") >= sizeof(rc)) return TCL_ERROR;
    Tcl_SetVar(interp, "tcl_rcFileName", rc, TCL_GLOBAL_ONLY);
    Tcl_SetVar(interp, "batch_mode", "true", TCL_GLOBAL_ONLY);
    return TCL_OK;
}

/* Run Tcl's main loop (returns only through Tcl's exit). */
int
rmg_tcl_main(int argc, char **argv)
{
    Tcl_FindExecutable(argv[0]);
    Tcl_Main(argc, argv, rmg_AppInit);
    return 0;
}

/* ---- embedded mode (rmg-core): no Tcl_Main, the caller drives everything ---- */

/* Create the interpreter, set argv/argc/argv0 like Tcl_Main does, run rmg_AppInit and
 * then `prelude` (if not NULL), then magic.tcl (Magic's start-up). Returns the interpreter, or NULL with *err set to a
 * message (static or Tcl-owned; valid until the next call). */
Tcl_Interp *
rmg_tcl_create(int argc, char **argv, const char *prelude, const char **err)
{
    Tcl_Interp *interp;
    Tcl_Obj *list;
    int i;
    const char *rc;

    *err = NULL;
    Tcl_FindExecutable(argv[0]);
    interp = Tcl_CreateInterp();
    if (interp == NULL) { *err = "Tcl_CreateInterp failed"; return NULL; }
    list = Tcl_NewListObj(0, NULL);
    for (i = 1; i < argc; i++)
        Tcl_ListObjAppendElement(NULL, list, Tcl_NewStringObj(argv[i], -1));
    Tcl_SetVar2Ex(interp, "argv", NULL, list, TCL_GLOBAL_ONLY);
    Tcl_SetVar2Ex(interp, "argc", NULL, Tcl_NewWideIntObj(argc - 1), TCL_GLOBAL_ONLY);
    Tcl_SetVar2Ex(interp, "argv0", NULL, Tcl_NewStringObj(argv[0], -1), TCL_GLOBAL_ONLY);
    Tcl_SetVar2Ex(interp, "tcl_interactive", NULL, Tcl_NewWideIntObj(0), TCL_GLOBAL_ONLY);
    if (rmg_AppInit(interp) != TCL_OK) { *err = Tcl_GetStringResult(interp); return NULL; }
    /* optional script before Magic's start-up (rMagic's output capture, so the banner and
     * the technology messages are captured too) */
    if (prelude != NULL && Tcl_EvalEx(interp, prelude, -1, TCL_EVAL_GLOBAL) != TCL_OK) {
        *err = Tcl_GetStringResult(interp);
        return NULL;
    }
    rc = Tcl_GetVar(interp, "tcl_rcFileName", TCL_GLOBAL_ONLY);
    if (rc == NULL || Tcl_EvalFile(interp, rc) != TCL_OK) {
        *err = Tcl_GetStringResult(interp);
        return NULL;
    }
    return interp;
}

/* Evaluate a script at global level. Returns the Tcl code; *result is the interpreter
 * result (Tcl-owned, valid until the next evaluation). */
int
rmg_tcl_eval(Tcl_Interp *interp, const char *script, const char **result)
{
    int code = Tcl_EvalEx(interp, script, -1, TCL_EVAL_GLOBAL);
    *result = Tcl_GetStringResult(interp);
    return code;
}

/* Service every pending Tcl event (timers, file events, idle callbacks) without
 * waiting. Returns how many were serviced. */
int
rmg_tcl_do_events(void)
{
    int n = 0;
    while (n < 100000 && Tcl_DoOneEvent(TCL_ALL_EVENTS | TCL_DONT_WAIT)) n++;
    return n;
}
