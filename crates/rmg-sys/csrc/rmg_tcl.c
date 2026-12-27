/* SPDX-License-Identifier: MIT
 *
 * rmg_tcl.c - start Magic under Tcl from rmagic, like Magic's tcltk/magicdnull.c.
 *
 * Magic and its Tcl wrapper (tcltk/tclmagic.c) are linked statically into rmagic, so
 * Tclmagic is registered as a static package and `load .../tclmagic.<ext>` (what
 * magic.tcl does) is redirected to it. Everything else is magicdnull.c: Tcl_Main with
 * magic.tcl as the startup ("rc") file and batch_mode set.
 */
#include <stdatomic.h>
#include <stdint.h>
#include <tcl.h>
#include "tcltk/tcldir.h"

extern int Tclmagic_Init(Tcl_Interp *interp);
extern int Tclmagic_SafeInit(Tcl_Interp *interp);

/* from drc/drc.h, which needs most of Magic's headers */
enum { DRC_NOT_RUNNING, DRC_IN_PROGRESS, DRC_BREAK_PENDING };
extern unsigned char DRCStatus;
extern void DRCBreak(void);
extern void DRCContinuous(void);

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

/* Background DRC and waiting requests. DRCContinuous() checks a piece of the layout, then
 * services Tcl events, and stops when one of them called DRCBreak(). rMagic's requests are
 * not Tcl events, so an event source stands in for them: while a request waits, it queues
 * an event that breaks the check. The check goes on after the request. */
static atomic_int rmg_requests;     /* sent and not yet taken by the Magic thread */
static int rmg_may_break = 0;       /* in rmg_tcl_do_events_until_request() */
static int rmg_drc_broken = 0;      /* a check was stopped: go on with it */

void
rmg_tcl_count_request(int delta)
{
    atomic_fetch_add(&rmg_requests, delta);
}

static int
rmg_break_event(Tcl_Event *event, int flags)
{
    (void) event;
    (void) flags;
    DRCBreak();
    if (DRCStatus == DRC_BREAK_PENDING) rmg_drc_broken = 1;
    return 1;
}

static void
rmg_break_check(void *data, int flags)
{
    Tcl_Event *event;

    (void) data;
    (void) flags;
    if (!rmg_may_break || atomic_load(&rmg_requests) <= 0 || DRCStatus != DRC_IN_PROGRESS)
        return;
    event = (Tcl_Event *) Tcl_Alloc(sizeof(Tcl_Event));
    event->proc = rmg_break_event;
    Tcl_QueueEvent(event, TCL_QUEUE_HEAD);
}

static void
rmg_break_setup(void *data, int flags)
{
    (void) data;
    (void) flags;
}

static void
rmg_drc_resume(void *data)
{
    (void) data;
    DRCContinuous();
}

/* Go on with a check that a request stopped. */
static void
rmg_drc_requeue(void)
{
    if (rmg_drc_broken) {
        rmg_drc_broken = 0;
        Tcl_DoWhenIdle(rmg_drc_resume, NULL);
    }
}

/* ::rmg::undo_mark: the current place in Magic's undo list. ::rmg::undo_after MARK: 1 if
 * commands were recorded after that place and are not undone, so that `undo` leads back to
 * it (Escape puts back what the pick tool took out of the layout). From utils/undo.c: */
extern void *undoLogCur;
extern void *undoGetBack(void *event);

static int
rmg_undo_mark(void *data, Tcl_Interp *interp, int objc, Tcl_Obj *const objv[])
{
    (void) data;
    if (objc != 1) { Tcl_WrongNumArgs(interp, 1, objv, ""); return TCL_ERROR; }
    Tcl_SetObjResult(interp, Tcl_NewWideIntObj((Tcl_WideInt) (intptr_t) undoLogCur));
    return TCL_OK;
}

static int
rmg_undo_after(void *data, Tcl_Interp *interp, int objc, Tcl_Obj *const objv[])
{
    Tcl_WideInt mark;
    void *e = undoLogCur;

    (void) data;
    if (objc != 2) { Tcl_WrongNumArgs(interp, 1, objv, "mark"); return TCL_ERROR; }
    if (Tcl_GetWideIntFromObj(interp, objv[1], &mark) != TCL_OK) return TCL_ERROR;
    /* the mark is only compared: its event may be gone */
    if ((Tcl_WideInt) (intptr_t) e == mark) {
        Tcl_SetObjResult(interp, Tcl_NewWideIntObj(0));
        return TCL_OK;
    }
    while (e != NULL && (Tcl_WideInt) (intptr_t) e != mark) e = undoGetBack(e);
    Tcl_SetObjResult(interp, Tcl_NewWideIntObj((Tcl_WideInt) (intptr_t) e == mark));
    return TCL_OK;
}

/* ::rmg::gds_write CELL FILE: write a cell as GDS. ::rmg::read_tree CELL: read all its
 * subcells, 0 for an unknown cell. From rmg_driver.c: */
extern int rmg_gds_write(const char *cell, const char *file);
extern int rmg_read_tree(const char *cell);

static int
rmg_gds_write_cmd(void *data, Tcl_Interp *interp, int objc, Tcl_Obj *const objv[])
{
    static const char *const why[] = {
        "", "there is no such cell", "the file can't be opened for writing",
        "writing failed"
    };
    int r;

    (void) data;
    if (objc != 3) { Tcl_WrongNumArgs(interp, 1, objv, "cell file"); return TCL_ERROR; }
    r = rmg_gds_write(Tcl_GetString(objv[1]), Tcl_GetString(objv[2]));
    Tcl_SetObjResult(interp, Tcl_NewStringObj(why[r], -1));
    return r == 0 ? TCL_OK : TCL_ERROR;
}

static int
rmg_read_tree_cmd(void *data, Tcl_Interp *interp, int objc, Tcl_Obj *const objv[])
{
    (void) data;
    if (objc != 2) { Tcl_WrongNumArgs(interp, 1, objv, "cell"); return TCL_ERROR; }
    Tcl_SetObjResult(interp, Tcl_NewWideIntObj(rmg_read_tree(Tcl_GetString(objv[1]))));
    return TCL_OK;
}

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
    Tcl_CreateEventSource(rmg_break_setup, rmg_break_check, NULL);
    Tcl_CreateObjCommand(interp, "::rmg::undo_mark", rmg_undo_mark, NULL, NULL);
    Tcl_CreateObjCommand(interp, "::rmg::undo_after", rmg_undo_after, NULL, NULL);
    Tcl_CreateObjCommand(interp, "::rmg::gds_write", rmg_gds_write_cmd, NULL, NULL);
    Tcl_CreateObjCommand(interp, "::rmg::read_tree", rmg_read_tree_cmd, NULL, NULL);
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

/* Magic numbers the commands, and `select` grows the selection only when it comes right
 * after another `select`: commands the user did not give are taken out of the count. */
extern int TxCommandNumber;
int rmg_command_number(void) { return TxCommandNumber; }
void rmg_set_command_number(int n) { TxCommandNumber = n; }

/* Service every pending Tcl event (timers, file events, idle callbacks) without
 * waiting. Returns how many were serviced. */
int
rmg_tcl_do_events(void)
{
    int n = 0;
    rmg_drc_requeue();
    while (n < 100000 && Tcl_DoOneEvent(TCL_ALL_EVENTS | TCL_DONT_WAIT)) n++;
    return n;
}

/* Service pending Tcl events, but return soon after a request arrives: at least one event
 * is serviced, and a background DRC gets on by at least one piece. */
int
rmg_tcl_do_events_until_request(void)
{
    int n = 0;

    rmg_drc_requeue();
    rmg_may_break = 1;
    while (n < 100000 && Tcl_DoOneEvent(TCL_ALL_EVENTS | TCL_DONT_WAIT)) {
        n++;
        if (atomic_load(&rmg_requests) > 0) break;
    }
    rmg_may_break = 0;
    return n;
}
