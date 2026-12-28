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
#include <string.h>
#include <sys/stat.h>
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

#if TCL_MAJOR_VERSION >= 9
/* Tcl 9 looks up a relative qualified variable name ($sky130::ruleset inside namespace
 * ::sky130) only relative to the current namespace (TIP 278); Tcl 8 then tried the global
 * one. Magic's toolkit and the PDKs' device generators are written for Tcl 8 and need the
 * second step, so a variable resolver adds it. Simple names (no "::") keep Tcl 9's rule:
 * `set x` in a namespace never touches a global x.
 *
 * Exported by the Tcl library but declared only in tclInt.h: */
typedef int (rmg_ResolveCmdProc)(Tcl_Interp *, const char *, Tcl_Namespace *, int,
                                 Tcl_Command *);
typedef int (rmg_ResolveVarProc)(Tcl_Interp *, const char *, Tcl_Namespace *, int,
                                 Tcl_Var *);
extern void Tcl_AddInterpResolvers(Tcl_Interp *, const char *, rmg_ResolveCmdProc *,
                                   rmg_ResolveVarProc *, void *compiledVarProc);
extern Tcl_Var Tcl_FindNamespaceVar(Tcl_Interp *, const char *, Tcl_Namespace *, int);

static int
rmg_resolve_var(Tcl_Interp *interp, const char *name, Tcl_Namespace *ns, int flags,
                Tcl_Var *var)
{
    Tcl_DString full;

    if ((flags & (TCL_GLOBAL_ONLY | TCL_NAMESPACE_ONLY)) || ns == NULL
        || ns->parentPtr == NULL            /* the global namespace itself */
        || (name[0] == ':' && name[1] == ':') || strstr(name, "::") == NULL)
        return TCL_CONTINUE;

    /* the names below start with "::", so the nested look-ups end at the test above */
    Tcl_DStringInit(&full);
    Tcl_DStringAppend(&full, ns->fullName, -1);
    Tcl_DStringAppend(&full, "::", 2);
    Tcl_DStringAppend(&full, name, -1);
    *var = Tcl_FindNamespaceVar(interp, Tcl_DStringValue(&full), NULL, TCL_GLOBAL_ONLY);
    if (*var == NULL) {
        Tcl_DStringSetLength(&full, 0);
        Tcl_DStringAppend(&full, "::", 2);
        Tcl_DStringAppend(&full, name, -1);
        *var = Tcl_FindNamespaceVar(interp, Tcl_DStringValue(&full), NULL, TCL_GLOBAL_ONLY);
    }
    Tcl_DStringFree(&full);
    /* in neither place: Tcl creates it or reports it, as usual */
    return *var != NULL ? TCL_OK : TCL_CONTINUE;
}

/* "~" as the home folder. Tcl 9 takes "~" in a file name literally (TIP 602); Tcl 8 and
 * Magic's own commands read it as the home folder, and so do the scripts people have. The
 * Tcl commands that take file names are wrapped: an argument "~" or "~/..." is replaced
 * before the original command runs. "~name" is left alone (it may be a file). */
enum { TILDE_ALL, TILDE_OPEN, TILDE_GLOB, TILDE_JOIN, TILDE_EXEC, TILDE_SOURCE };

struct rmg_wrapped {
    Tcl_ObjCmdProc *proc;               /* the original command */
    void *data;
    int kind;
};

static int
rmg_is_home(const char *s)
{
    if (s[0] != '~') return 0;
#ifdef _WIN32
    if (s[1] == '\\') return 1;
#endif
    return s[1] == '\0' || s[1] == '/';
}

/* `obj` with "~" replaced, or `obj` itself. `pattern`: for glob, the folder's own special
 * characters are quoted. */
static Tcl_Obj *
rmg_expand_home(Tcl_Interp *interp, Tcl_Obj *obj, int pattern)
{
    const char *s = Tcl_GetString(obj), *home, *h;
    Tcl_Obj *out;
    char c;

    if (!rmg_is_home(s)) return obj;
    home = Tcl_GetVar2(interp, "env", "HOME", TCL_GLOBAL_ONLY);
    if (home == NULL || home[0] == '\0') return obj;
    out = Tcl_NewObj();
    for (h = home; *h != '\0'; h++) {
        c = *h;
#ifdef _WIN32
        if (c == '\\') c = '/';
#endif
        if (c == '/' && h[1] == '\0' && s[1] != '\0') break;    /* no "//" */
        if (pattern && strchr("\\*?[]{}", c) != NULL) Tcl_AppendToObj(out, "\\", 1);
        Tcl_AppendToObj(out, &c, 1);
    }
    Tcl_AppendToObj(out, s + 1, -1);
    return out;
}

/* The encoding a script file needs: NULL (Tcl's own choice, UTF-8), or "iso8859-1" when
 * it is not valid UTF-8. Tcl 9 refuses such a file, Tcl 8 read it. */
static const char *
rmg_script_encoding(Tcl_Obj *path)
{
    const char *enc = NULL;
    Tcl_StatBuf *st = Tcl_AllocStatBuf();
    Tcl_Channel ch;
    Tcl_Obj *data;

    /* regular files only: reading a pipe would use it up */
    if (Tcl_FSStat(path, st) != 0 || (Tcl_GetModeFromStat(st) & S_IFMT) != S_IFREG) {
        Tcl_Free((char *)st);
        return NULL;
    }
    Tcl_Free((char *)st);
    ch = Tcl_FSOpenFileChannel(NULL, path, "rb", 0);
    if (ch == NULL) return NULL;
    data = Tcl_NewObj();
    Tcl_IncrRefCount(data);
    if (Tcl_ReadChars(ch, data, -1, 0) >= 0) {
        Tcl_Size len, bad;
        const char *bytes = (const char *)Tcl_GetByteArrayFromObj(data, &len);
        const char *end = bytes != NULL ? memchr(bytes, 0x1a, len) : NULL;
        Tcl_Encoding utf8 = Tcl_GetEncoding(NULL, "utf-8");
        Tcl_DString ds;

        if (end != NULL) len = end - bytes;     /* `source` stops at Ctrl-Z */
        if (bytes != NULL && utf8 != NULL) {
            if (Tcl_ExternalToUtfDStringEx(NULL, utf8, bytes, len,
                                           TCL_ENCODING_PROFILE_STRICT, &ds, &bad) != TCL_OK)
                enc = "iso8859-1";
            Tcl_DStringFree(&ds);
        }
        if (utf8 != NULL) Tcl_FreeEncoding(utf8);
    }
    Tcl_DecrRefCount(data);
    Tcl_Close(NULL, ch);
    return enc;
}

static int
rmg_file_command(void *data, Tcl_Interp *interp, int objc, Tcl_Obj *const objv[])
{
    struct rmg_wrapped *w = data;
    int i, n = 0, options = 1, code;
    Tcl_Obj **v = (Tcl_Obj **)Tcl_Alloc((objc + 2) * sizeof(Tcl_Obj *));

    v[n++] = objv[0];
    for (i = 1; i < objc; i++) {
        const char *s = Tcl_GetString(objv[i]);
        Tcl_Obj *o = objv[i];

        switch (w->kind) {
        case TILDE_OPEN:
            if (i == 1) o = rmg_expand_home(interp, o, 0);
            break;
        case TILDE_JOIN:                /* "~/x" is absolute: what is before it goes */
            if (rmg_is_home(s)) {
                while (n > 1) Tcl_DecrRefCount(v[--n]);
            }
            break;
        case TILDE_EXEC:                /* the program's name */
            if (options && s[0] != '-') {
                options = 0;
                o = rmg_expand_home(interp, o, 0);
            }
            break;
        case TILDE_GLOB:
            if (options && s[0] == '-') {
                if (s[1] == '-') options = 0;
                else if ((s[1] == 'd' || s[1] == 'p' || (s[1] == 't' && s[2] == 'y'))
                         && i + 1 < objc) {     /* -directory, -path, -types value */
                    Tcl_IncrRefCount(o);
                    v[n++] = o;
                    o = objv[++i];
                    if (s[1] != 't') o = rmg_expand_home(interp, o, 0);
                }
            } else {
                options = 0;
                o = rmg_expand_home(interp, o, 1);
            }
            break;
        default:
            o = rmg_expand_home(interp, o, 0);
        }
        Tcl_IncrRefCount(o);
        v[n++] = o;
    }
    if (w->kind == TILDE_SOURCE && n == 2) {
        const char *enc = rmg_script_encoding(v[1]);

        if (enc != NULL) {
            v[3] = v[1];
            v[1] = Tcl_NewStringObj("-encoding", -1);
            v[2] = Tcl_NewStringObj(enc, -1);
            Tcl_IncrRefCount(v[1]);
            Tcl_IncrRefCount(v[2]);
            n = 4;
        }
    }
    code = w->proc(w->data, interp, n, v);
    while (n > 1) Tcl_DecrRefCount(v[--n]);
    Tcl_Free((char *)v);
    return code;
}

static void
rmg_wrap_file_commands(Tcl_Interp *interp)
{
    static const struct { const char *name; int kind; } cmds[] = {
        {"::source", TILDE_SOURCE}, {"::cd", TILDE_ALL}, {"::open", TILDE_OPEN},
        {"::glob", TILDE_GLOB}, {"::exec", TILDE_EXEC},
        {"::tcl::file::atime", TILDE_ALL}, {"::tcl::file::attributes", TILDE_ALL},
        {"::tcl::file::copy", TILDE_ALL}, {"::tcl::file::delete", TILDE_ALL},
        {"::tcl::file::executable", TILDE_ALL}, {"::tcl::file::exists", TILDE_ALL},
        {"::tcl::file::isdirectory", TILDE_ALL}, {"::tcl::file::isfile", TILDE_ALL},
        {"::tcl::file::join", TILDE_JOIN}, {"::tcl::file::link", TILDE_ALL},
        {"::tcl::file::lstat", TILDE_OPEN}, {"::tcl::file::mtime", TILDE_ALL},
        {"::tcl::file::mkdir", TILDE_ALL}, {"::tcl::file::nativename", TILDE_ALL},
        {"::tcl::file::normalize", TILDE_ALL}, {"::tcl::file::owned", TILDE_ALL},
        {"::tcl::file::pathtype", TILDE_ALL}, {"::tcl::file::readable", TILDE_ALL},
        {"::tcl::file::readlink", TILDE_ALL}, {"::tcl::file::rename", TILDE_ALL},
        {"::tcl::file::size", TILDE_ALL}, {"::tcl::file::stat", TILDE_OPEN},
        {"::tcl::file::type", TILDE_ALL}, {"::tcl::file::writable", TILDE_ALL},
    };
    static struct rmg_wrapped wrapped[sizeof(cmds) / sizeof(cmds[0])];
    size_t i;

    for (i = 0; i < sizeof(cmds) / sizeof(cmds[0]); i++) {
        Tcl_CmdInfo info;

        if (!Tcl_GetCommandInfo(interp, cmds[i].name, &info) || info.objProc == NULL
            || info.objProc == rmg_file_command)
            continue;
        wrapped[i].proc = info.objProc;
        wrapped[i].data = info.objClientData;
        wrapped[i].kind = cmds[i].kind;
        info.objProc = rmg_file_command;
        info.objClientData = &wrapped[i];
        Tcl_SetCommandInfo(interp, cmds[i].name, &info);
    }
}
#endif

/* Tcl_EvalFile() for Magic's C code (.magicrc, scripts on the command line, a PDK's
 * start-up file; patches/0020): reads what `source` reads. */
int
rmg_eval_file(Tcl_Interp *interp, const char *path)
{
#if TCL_MAJOR_VERSION >= 9
    Tcl_Obj *obj = Tcl_NewStringObj(path, -1);
    int code;

    Tcl_IncrRefCount(obj);
    code = Tcl_FSEvalFileEx(interp, obj, rmg_script_encoding(obj));
    Tcl_DecrRefCount(obj);
    return code;
#else
    return Tcl_EvalFile(interp, path);
#endif
}

static int
rmg_AppInit(Tcl_Interp *interp)
{
    char rc[PATH_MAX];

    if (Tcl_Init(interp) == TCL_ERROR) return TCL_ERROR;
#if TCL_MAJOR_VERSION >= 9
    Tcl_AddInterpResolvers(interp, "rmagic", NULL, rmg_resolve_var, NULL);
    rmg_wrap_file_commands(interp);
#endif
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
