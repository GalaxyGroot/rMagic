/* SPDX-License-Identifier: MIT
 *
 * rmg_driver.c - rMagic's display driver "RMG" (docs/spec/05-graphics-driver.md).
 *
 * Magic draws only through the hook pointers in graphics/grMain.c (GrFillRectPtr, ...).
 * rmgSetDisplay() (registered by patches/0007) points every hook at a trampoline here.
 * Each trampoline counts its calls (hook coverage, docs/audit/04-graphics-hooks.md) and
 * forwards to the Rust driver through a table of typed callbacks that Rust registers with
 * rmg_driver_set_vtable() before Magic starts. Magic's K&R prototypes stay on this side;
 * Rust sees plain types (Rect = 4 ints, Point = 2 ints, windows as opaque pointers plus
 * an id). With no table registered every hook does nothing, like the NULL driver.
 */
/* clang (macOS) refuses calls of undeclared functions, and gcc cuts the pointers they return:
 * make gcc refuse them too, although Magic's own code needs it to be lenient (build.rs) */
#pragma GCC diagnostic error "-Wimplicit-function-declaration"

#include <stdio.h>
#include <stdlib.h>
#include <math.h>
#include <string.h>

#include "utils/magic.h"
#include "utils/geometry.h"
#include "utils/hash.h"
#include "utils/signals.h"
#include "windows/windows.h"
#include "graphics/graphics.h"
#include "graphics/graphicsInt.h"
#include "graphics/glyphs.h"
#include "textio/textio.h"
#include "dbwind/dbwind.h"

/* no header of Magic declares it (dbwind/DBWdisplay.c) */
extern void DBWredisplay(MagWindow *w, Rect *rootArea, Rect *clipArea);

/* GR_LOCK_SCREEN ((MagWindow *) -1) locks the whole screen, not a window */
#define IS_WIN(w) ((w) != NULL && (w) != (void *)GR_LOCK_SCREEN)

/* ---- hook ids (order = names below; also used by Rust) ---- */
enum {
    H_INIT, H_CLOSE, H_TEXTSIZE, H_LOCK, H_UNLOCK, H_DRAWGLYPH, H_BITBLT, H_READPIXEL,
    H_FLUSH, H_ENABLETABLET, H_DISABLETABLET, H_SETCURSOR, H_SETCMAP, H_CREATEWINDOW,
    H_DELETEWINDOW, H_DAMAGED, H_UPDATEICON, H_EVENTPENDING, H_CONFIGUREWINDOW,
    H_OVERWINDOW, H_UNDERWINDOW, H_WINDOWID, H_WINDOWNAME, H_GETCURSORPOS,
    H_GETCURSORROOTPOS, H_GETBACKINGSTORE, H_SCROLLBACKINGSTORE, H_PUTBACKINGSTORE,
    H_CREATEBACKINGSTORE, H_FREEBACKINGSTORE, H_STOP, H_RESUME, H_PUTTEXT, H_FONTTEXT,
    H_SETSPATTERN, H_DEFINECURSOR, H_FREECURSOR, H_DRAWGRID, H_DRAWLINE, H_SETWMANDC,
    H_FILLRECT, H_SETSTIPPLE, H_SETLINESTYLE, H_SETCHARSIZE, H_FILLPOLYGON,
    H_COUNT
};

const char *const rmg_hook_names[H_COUNT] = {
    "GrInitPtr", "GrClosePtr", "GrTextSizePtr", "GrLockPtr", "GrUnlockPtr",
    "GrDrawGlyphPtr", "GrBitBltPtr", "GrReadPixelPtr", "GrFlushPtr", "GrEnableTabletPtr",
    "GrDisableTabletPtr", "GrSetCursorPtr", "GrSetCMapPtr", "GrCreateWindowPtr",
    "GrDeleteWindowPtr", "GrDamagedPtr", "GrUpdateIconPtr", "GrEventPendingPtr",
    "GrConfigureWindowPtr", "GrOverWindowPtr", "GrUnderWindowPtr", "GrWindowIdPtr",
    "GrWindowNamePtr", "GrGetCursorPosPtr", "GrGetCursorRootPosPtr",
    "GrGetBackingStorePtr", "GrScrollBackingStorePtr", "GrPutBackingStorePtr",
    "GrCreateBackingStorePtr", "GrFreeBackingStorePtr", "GrStopPtr", "GrResumePtr",
    "grPutTextPtr", "grFontTextPtr", "grSetSPatternPtr", "grDefineCursorPtr",
    "grFreeCursorPtr", "grDrawGridPtr", "grDrawLinePtr", "grSetWMandCPtr",
    "grFillRectPtr", "grSetStipplePtr", "grSetLineStylePtr", "grSetCharSizePtr",
    "grFillPolygonPtr",
};

static unsigned long long rmg_counts[H_COUNT];

int rmg_driver_hook_total(void) { return H_COUNT; }
const char *rmg_driver_hook_name(int id) { return (id >= 0 && id < H_COUNT) ? rmg_hook_names[id] : ""; }
unsigned long long rmg_driver_hook_count(int id) { return (id >= 0 && id < H_COUNT) ? rmg_counts[id] : 0; }
void rmg_driver_reset_counts(void) { memset(rmg_counts, 0, sizeof rmg_counts); }

/* ---- the table Rust fills in (all entries optional) ---- */
typedef struct {
    int (*init)(void);
    void (*close)(void);
    int (*text_size)(const char *text, int size, Rect *r);
    void (*lock)(void *w, int wid, int flag);
    void (*unlock)(void *w, int wid);
    void (*draw_glyph)(void *glyph, const Point *p);
    void (*bit_blt)(const Rect *r, const Point *p);
    int (*read_pixel)(void *w, int wid, int x, int y);
    void (*flush)(void);
    void (*set_cursor)(int n);
    void (*set_cmap)(void);
    int (*create_window)(void *w, int wid, const char *name);
    void (*delete_window)(void *w, int wid);
    void (*configure_window)(void *w, int wid);
    void (*over_window)(void *w, int wid);
    void (*under_window)(void *w, int wid);
    void (*update_icon)(void *w, int wid, const char *text);
    int (*event_pending)(void);
    int (*get_cursor_pos)(void *w, int wid, Point *p);
    int (*get_backing_store)(void *w, int wid, const Rect *area);
    int (*scroll_backing_store)(void *w, int wid, const Point *shift);
    void (*put_backing_store)(void *w, int wid, const Rect *area);
    void (*create_backing_store)(void *w, int wid);
    void (*free_backing_store)(void *w, int wid);
    void (*put_text)(const char *text, const Point *pos, const Rect *clip);
    void (*font_text)(const char *text, int font, int size, int rotate, const Point *pos, const Rect *clip);
    void (*set_spattern)(int **table, int n);
    int (*draw_grid)(const Rect *prect, int outline, const Rect *clip);
    void (*draw_line)(int x1, int y1, int x2, int y2);
    void (*set_wm_and_c)(int mask, int color);
    void (*fill_rect)(const Rect *r);
    void (*set_stipple)(int n);
    void (*set_line_style)(int style);
    void (*set_char_size)(int size);
    void (*fill_polygon)(const Point *pts, int n);
    int screen_w, screen_h;	/* GrScreenRect size; 0 = 1024x768 */
} RmgVtable;

static const RmgVtable *V = NULL;

void rmg_driver_set_vtable(const RmgVtable *v) { V = v; }

/* window helpers for Rust: id and screen area of a MagWindow */
int rmg_window_id(void *w) { return IS_WIN(w) ? ((MagWindow *)w)->w_wid : -1; }
void rmg_window_screen_area(void *w, Rect *r) { if (IS_WIN(w) && r) *r = ((MagWindow *)w)->w_screenArea; }
void rmg_window_all_area(void *w, Rect *r) { if (IS_WIN(w) && r) *r = ((MagWindow *)w)->w_allArea; }

/* Magic's hook pointers are K&R `void (*)()` etc.: cast each trampoline to the hook's type */
#define SET(ptr, fn) ((ptr) = (__typeof__(ptr))(fn))
#define WID(w) (IS_WIN(w) ? ((MagWindow *)(w))->w_wid : -1)
#define HIT(id) (rmg_counts[id]++)

/* ---- trampolines (signatures as in Magic's Cairo driver, graphics/grTCairo*.c) ---- */
static void rmg_display_open(void);	/* below, with the keysym table */
static bool t_init(void) { HIT(H_INIT); return (V && V->init) ? (V->init() != 0) : TRUE; }
static void t_close(void) { HIT(H_CLOSE); if (V && V->close) V->close(); }
static int t_text_size(char *text, int size, Rect *r)
{ HIT(H_TEXTSIZE); if (V && V->text_size) return V->text_size(text, size, r);
  if (r) { r->r_xbot = r->r_ybot = 0; r->r_xtop = (int)strlen(text) * 8; r->r_ytop = 13; } return 0; }
static void t_lock(MagWindow *w, bool flag) { HIT(H_LOCK); grSimpleLock(w, flag); if (V && V->lock) V->lock(w, WID(w), flag); }
static void t_unlock(MagWindow *w) { HIT(H_UNLOCK); if (V && V->unlock) V->unlock(w, WID(w)); grSimpleUnlock(w); }
static void t_draw_glyph(GrGlyph *gl, Point *p) { HIT(H_DRAWGLYPH); if (V && V->draw_glyph) V->draw_glyph(gl, p); }
static void t_bit_blt(Rect *r, Point *p) { HIT(H_BITBLT); if (V && V->bit_blt) V->bit_blt(r, p); }
static int t_read_pixel(MagWindow *w, int x, int y) { HIT(H_READPIXEL); return (V && V->read_pixel) ? V->read_pixel(w, WID(w), x, y) : 0; }
static void t_flush(void) { HIT(H_FLUSH); if (V && V->flush) V->flush(); }
static void t_enable_tablet(void) { HIT(H_ENABLETABLET); }
static void t_disable_tablet(void) { HIT(H_DISABLETABLET); }
static void t_set_cursor(int n) { HIT(H_SETCURSOR); if (V && V->set_cursor) V->set_cursor(n); }
static void t_set_cmap(void) { HIT(H_SETCMAP); if (V && V->set_cmap) V->set_cmap(); }
static bool t_create_window(MagWindow *w, char *name)
{
    HIT(H_CREATEWINDOW);
    /* each window keeps its own redraw areas (as every X/Tk/Cairo driver does): windows
     * share one screen space here, and with one shared redraw plane an area handled by the
     * window on top was never redrawn in the window below (black areas) */
    WindSeparateRedisplay(w);
    return (V && V->create_window) ? (V->create_window(w, WID(w), name) != 0) : TRUE;
}
static void t_delete_window(MagWindow *w) { HIT(H_DELETEWINDOW); if (V && V->delete_window) V->delete_window(w, WID(w)); }
static void t_damaged(void) { HIT(H_DAMAGED); }
static void t_update_icon(MagWindow *w, char *text) { HIT(H_UPDATEICON); if (V && V->update_icon) V->update_icon(w, WID(w), text); }
static bool t_event_pending(void) { HIT(H_EVENTPENDING); return (V && V->event_pending) ? (V->event_pending() != 0) : FALSE; }
static void t_configure_window(MagWindow *w) { HIT(H_CONFIGUREWINDOW); if (V && V->configure_window) V->configure_window(w, WID(w)); }
static void t_over_window(MagWindow *w) { HIT(H_OVERWINDOW); if (V && V->over_window) V->over_window(w, WID(w)); }
static void t_under_window(MagWindow *w) { HIT(H_UNDERWINDOW); if (V && V->under_window) V->under_window(w, WID(w)); }
/* GrTCairoWindowId: the window id of a window name. rMagic's window names are the ids
 * ("0", "1", ...): the id if such a window exists, else 0 (as Cairo for an unknown name). */
static int t_window_id(char *name)
{
    MagWindow *mw;
    HIT(H_WINDOWID);
    if (name == NULL || !StrIsInt(name)) return 0;
    mw = WindSearchWid(atoi(name));
    return (mw != NULL) ? mw->w_wid : 0;
}
static char *t_window_name(MagWindow *w) { static char buf[32]; HIT(H_WINDOWNAME); snprintf(buf, sizeof buf, "%d", WID(w)); return buf; }
static bool t_get_cursor_pos(MagWindow *w, Point *p) { HIT(H_GETCURSORPOS); return (V && V->get_cursor_pos) ? (V->get_cursor_pos(w, WID(w), p) != 0) : FALSE; }
/* grtcairoGetCursorRootPos: the pointer in screen coordinates = its position in the window
 * plus the window's frame origin (the window to use: `w`, else the locked one). */
static bool t_get_cursor_root_pos(MagWindow *w, Point *p)
{
    HIT(H_GETCURSORROOTPOS);
    if (!IS_WIN(w)) w = grLockedWindow;
    if (!IS_WIN(w) || p == NULL || !(V && V->get_cursor_pos)) return FALSE;
    if (V->get_cursor_pos(w, WID(w), p) == 0) return FALSE;
    p->p_x += w->w_frameArea.r_xbot;
    p->p_y += w->w_frameArea.r_ybot;
    return TRUE;
}
static bool t_get_backing_store(MagWindow *w, Rect *a) { HIT(H_GETBACKINGSTORE); return (V && V->get_backing_store) ? (V->get_backing_store(w, WID(w), a) != 0) : FALSE; }
static bool t_scroll_backing_store(MagWindow *w, Point *s) { HIT(H_SCROLLBACKINGSTORE); return (V && V->scroll_backing_store) ? (V->scroll_backing_store(w, WID(w), s) != 0) : FALSE; }
static void t_put_backing_store(MagWindow *w, Rect *a) { HIT(H_PUTBACKINGSTORE); if (V && V->put_backing_store) V->put_backing_store(w, WID(w), a); }
/* Magic decides whether a window has a backing store from w->w_backingStore (the Cairo
 * driver stores its Pixmap there): set it while the Rust side holds a store. Same
 * conditions as grtcairoCreateBackingStore: layout windows only. */
static void t_create_backing_store(MagWindow *w)
{
    HIT(H_CREATEBACKINGSTORE);
    if (!IS_WIN(w) || w->w_client != DBWclientID) return;
    if (V && V->create_backing_store)
    {
	V->create_backing_store(w, WID(w));
	w->w_backingStore = (ClientData)w;	/* any non-NULL marker */
    }
}
static void t_free_backing_store(MagWindow *w)
{
    HIT(H_FREEBACKINGSTORE);
    if (!IS_WIN(w)) return;
    if (V && V->free_backing_store) V->free_backing_store(w, WID(w));
    w->w_backingStore = (ClientData)NULL;
}
static void t_stop(void) { HIT(H_STOP); }
static void t_resume(void) { HIT(H_RESUME); }
static void t_put_text(char *text, Point *pos, Rect *clip, LinkedRect *obscure) { HIT(H_PUTTEXT); if (V && V->put_text) V->put_text(text, pos, clip); }
static void t_font_text(char *text, int font, int size, int rotate, Point *pos, Rect *clip, LinkedRect *obscure)
{ HIT(H_FONTTEXT); if (V && V->font_text) V->font_text(text, font, size, rotate, pos, clip); }
static void t_set_spattern(int **table, int n) { HIT(H_SETSPATTERN); if (V && V->set_spattern) V->set_spattern(table, n); }
static void t_define_cursor(GrGlyphs *g) { HIT(H_DEFINECURSOR); }
static void t_free_cursor(GrGlyphs *g) { HIT(H_FREECURSOR); }
static bool t_draw_grid(Rect *prect, int outline, Rect *clip) { HIT(H_DRAWGRID); return (V && V->draw_grid) ? (V->draw_grid(prect, outline, clip) != 0) : FALSE; }
static void t_draw_line(int x1, int y1, int x2, int y2) { HIT(H_DRAWLINE); if (V && V->draw_line) V->draw_line(x1, y1, x2, y2); }
static void t_set_wm_and_c(int mask, int c) { HIT(H_SETWMANDC); if (V && V->set_wm_and_c) V->set_wm_and_c(mask, c); }
static void t_fill_rect(Rect *r) { HIT(H_FILLRECT); if (V && V->fill_rect) V->fill_rect(r); }
static void t_set_stipple(int n) { HIT(H_SETSTIPPLE); if (V && V->set_stipple) V->set_stipple(n); }
static void t_set_line_style(int s) { HIT(H_SETLINESTYLE); if (V && V->set_line_style) V->set_line_style(s); }
static void t_set_char_size(int s) { HIT(H_SETCHARSIZE); if (V && V->set_char_size) V->set_char_size(s); }
static void t_fill_polygon(Point *tp, int np) { HIT(H_FILLPOLYGON); if (V && V->fill_polygon) V->fill_polygon(tp, np); }

/* ---- registration: called by GrSetDisplay for display type "RMG" (patches/0007) ---- */
bool
rmgSetDisplay(char *dispType, char *outFileName, char *mouseFileName)
{
    TxPrintf("Using rMagic graphics driver.\n");

    SET(GrInitPtr, t_init);              SET(GrClosePtr, t_close);
    SET(GrTextSizePtr, t_text_size);     SET(GrLockPtr, t_lock);            SET(GrUnlockPtr, t_unlock);
    SET(GrDrawGlyphPtr, t_draw_glyph);   SET(GrBitBltPtr, t_bit_blt);       SET(GrReadPixelPtr, t_read_pixel);
    SET(GrFlushPtr, t_flush);            SET(GrEnableTabletPtr, t_enable_tablet);
    SET(GrDisableTabletPtr, t_disable_tablet);                          SET(GrSetCursorPtr, t_set_cursor);
    SET(GrSetCMapPtr, t_set_cmap);       SET(GrCreateWindowPtr, t_create_window);
    SET(GrDeleteWindowPtr, t_delete_window);                            SET(GrDamagedPtr, t_damaged);
    SET(GrUpdateIconPtr, t_update_icon); SET(GrEventPendingPtr, t_event_pending);
    SET(GrConfigureWindowPtr, t_configure_window);
    SET(GrOverWindowPtr, t_over_window); SET(GrUnderWindowPtr, t_under_window);
    SET(GrWindowIdPtr, t_window_id);     SET(GrWindowNamePtr, t_window_name);
    SET(GrGetCursorPosPtr, t_get_cursor_pos);                           SET(GrGetCursorRootPosPtr, t_get_cursor_root_pos);
    SET(GrGetBackingStorePtr, t_get_backing_store);                     SET(GrScrollBackingStorePtr, t_scroll_backing_store);
    SET(GrPutBackingStorePtr, t_put_backing_store);                     SET(GrCreateBackingStorePtr, t_create_backing_store);
    SET(GrFreeBackingStorePtr, t_free_backing_store);
    SET(GrStopPtr, t_stop);              SET(GrResumePtr, t_resume);

    SET(grPutTextPtr, t_put_text);       SET(grFontTextPtr, t_font_text);   SET(grSetSPatternPtr, t_set_spattern);
    SET(grDefineCursorPtr, t_define_cursor);                            SET(grFreeCursorPtr, t_free_cursor);
    SET(grDrawGridPtr, t_draw_grid);     SET(grDrawLinePtr, t_draw_line);   SET(grSetWMandCPtr, t_set_wm_and_c);
    SET(grFillRectPtr, t_fill_rect);     SET(grSetStipplePtr, t_set_stipple);
    SET(grSetLineStylePtr, t_set_line_style);                           SET(grSetCharSizePtr, t_set_char_size);
    SET(grFillPolygonPtr, t_fill_polygon);

    /* Same style and colour-map files as Magic's Cairo driver (mos.OpenGL.dstyle/.cmap),
     * 24-bit colour, so rMagic's colours match the C raster reference. */
    grCMapType = "OpenGL";
    grDStyleType = "OpenGL";
    grNumBitPlanes = 24;
    grBitPlaneMask = 0xFFFFFF;

    GrScreenRect.r_xbot = GrScreenRect.r_ybot = 0;
    GrScreenRect.r_xtop = ((V && V->screen_w > 0) ? V->screen_w : 1024) - 1;
    GrScreenRect.r_ytop = ((V && V->screen_h > 0) ? V->screen_h : 768) - 1;

    /* Every Magic window is its own native window (as with Tk/Cairo, grTCairo1.c): Magic
     * must not clip windows against each other (WIND_MAGIC_WINDOWS overlaps them in one
     * screen; a netlist window "over" a layout window blacked out part of it). */
    WindPackageType = WIND_X_WINDOWS;

    /* Redisplay runs (unlike NULL's DISPLAY_SUSPEND): Magic draws through the hooks. */
    GrDisplayStatus = DISPLAY_IDLE;
    rmg_display_open();	/* grXdpy, as the Tk/Cairo drivers' init sets it */
    return TRUE;
}

/* colour-map entry (as Magic's drivers read it with GrGetColor) */
void rmg_get_color(int idx, int *r, int *g, int *b) { GrGetColor(idx, r, g, b); }

/* ---- helpers for glyphs, styles, clipping and backing store (P4-3) ---- */
#include "dbwind/dbwind.h"

/* glyph size and pixel array (GrGlyph, graphics/glyphs.h) */
const int *rmg_glyph(void *g, int *xsize, int *ysize)
{
    GrGlyph *gl = (GrGlyph *)g;
    if (gl == NULL) { *xsize = *ysize = 0; return NULL; }
    *xsize = gl->gr_xsize; *ysize = gl->gr_ysize;
    return gl->gr_pixels;
}
/* colour-map index and write mask of display style `s` (GrStyleTable) */
void rmg_style(int s, int *color, int *mask)
{
    *color = GrStyleTable[s].color;
    *mask = GrStyleTable[s].mask;
}
/* the current clip rectangle (grCurClip) */
void rmg_cur_clip(Rect *r) { *r = grCurClip; }
/* 1 if the window belongs to the layout client (the only one with backing store) */
/* the window's client name ("layout", "netlist", "color", ...) */
const char *rmg_window_client(void *w)
{
    char *n = IS_WIN(w) ? WindGetClientName(((MagWindow *)w)->w_client) : NULL;
    return n ? n : "";
}
int rmg_window_is_layout(void *w) { return (IS_WIN(w) && ((MagWindow *)w)->w_client == DBWclientID) ? 1 : 0; }
/* The box in a layout window's pixels (y up; sides out of view lie just outside it).
 * 0 if the window shows no box. */
int rmg_window_box(void *w, Rect *r)
{
    MagWindow *mw = (MagWindow *)w;
    CellDef *def;
    Rect area;
    if (!rmg_window_is_layout(w) || !r || !mw->w_surfaceID) return 0;
    if (!ToolGetBox(&def, &area) || ((CellUse *)mw->w_surfaceID)->cu_def != def) return 0;
    WindSurfaceToScreen(mw, &area, r);
    return 1;
}
/* 1 if the window is obscured (Magic then drops its backing store) */
int rmg_window_obscured(void *w) { return (IS_WIN(w) && (((MagWindow *)w)->w_flags & WIND_OBSCURED)) ? 1 : 0; }

/* ---- GUI support (P5) ---- */
/* Resize/move a window to the screen rectangle (x0,y0)-(x1,y1) (Magic's inclusive
 * coordinates, as Tk's configure handler does with WindReframe) and redisplay. */
void rmg_window_reframe(void *w, int x0, int y0, int x1, int y1)
{
    Rect r;
    MagWindow *mw = (MagWindow *)w;
    if (!IS_WIN(w)) return;
    bool need_resize;
    r.r_xbot = x0; r.r_ybot = y0; r.r_xtop = x1; r.r_ytop = y1;
    /* grTk1.c ConfigureNotify: reframe, and give a resized window a new backing store
     * (the old one has the old size: highlights restored from it came back black) */
    need_resize = (r.r_xbot != mw->w_screenArea.r_xbot || r.r_xtop != mw->w_screenArea.r_xtop
		   || r.r_ybot != mw->w_screenArea.r_ybot || r.r_ytop != mw->w_screenArea.r_ytop);
    /* Magic clips all drawing to GrScreenRect (the screen it was told about at start-up);
     * a window maximized on a large / Retina display can be bigger: grow the screen so the
     * whole window is drawn (it was black outside the old screen) */
    if (r.r_xtop > GrScreenRect.r_xtop) GrScreenRect.r_xtop = r.r_xtop;
    if (r.r_ytop > GrScreenRect.r_ytop) GrScreenRect.r_ytop = r.r_ytop;
    WindReframe(mw, &r, FALSE, FALSE);
    if (need_resize && mw->w_backingStore != (ClientData)NULL && GrCreateBackingStorePtr != NULL)
	(*GrCreateBackingStorePtr)(mw);
    WindAreaChanged(mw, (Rect *)NULL);	/* redraw everything, as after expose */
    WindUpdate();
}
/* Run Magic's redisplay now (normally done after each command). */
void rmg_wind_update(void) { WindUpdate(); }

/* ---- keysym names without X11 (utils/rmg_keysym.h, patches/0008) ---- */
#include "utils/malloc.h"
#include "utils/macros.h"
#include "utils/rmg_keysym.h"

typedef struct { const char *name; unsigned long ks; } RmgKeysym;
static const RmgKeysym rmg_keysyms[] = {
    {"Pointer_Button1", 0xfee9}, {"Pointer_Button2", 0xfeea}, {"Pointer_Button3", 0xfeeb},
    {"Pointer_Button4", 0xfeec}, {"Pointer_Button5", 0xfeed},
    {"BackSpace", 0xff08}, {"Tab", 0xff09}, {"Return", 0xff0d}, {"Escape", 0xff1b},
    {"Delete", 0xffff}, {"Home", 0xff50}, {"Left", 0xff51}, {"Up", 0xff52},
    {"Right", 0xff53}, {"Down", 0xff54}, {"Prior", 0xff55}, {"Page_Up", 0xff55},
    {"Next", 0xff56}, {"Page_Down", 0xff56}, {"End", 0xff57}, {"Insert", 0xff63},
    {"KP_Enter", 0xff8d}, {"KP_Multiply", 0xffaa}, {"KP_Add", 0xffab},
    {"KP_Subtract", 0xffad}, {"KP_Decimal", 0xffae}, {"KP_Divide", 0xffaf},
    {"KP_0", 0xffb0}, {"KP_1", 0xffb1}, {"KP_2", 0xffb2}, {"KP_3", 0xffb3},
    {"KP_4", 0xffb4}, {"KP_5", 0xffb5}, {"KP_6", 0xffb6}, {"KP_7", 0xffb7},
    {"KP_8", 0xffb8}, {"KP_9", 0xffb9},
    {"F1", 0xffbe}, {"F2", 0xffbf}, {"F3", 0xffc0}, {"F4", 0xffc1}, {"F5", 0xffc2},
    {"F6", 0xffc3}, {"F7", 0xffc4}, {"F8", 0xffc5}, {"F9", 0xffc6}, {"F10", 0xffc7},
    {"F11", 0xffc8}, {"F12", 0xffc9},
    {"space", 0x20}, {"exclam", 0x21}, {"quotedbl", 0x22}, {"numbersign", 0x23},
    {"dollar", 0x24}, {"percent", 0x25}, {"ampersand", 0x26}, {"apostrophe", 0x27},
    {"parenleft", 0x28}, {"parenright", 0x29}, {"asterisk", 0x2a}, {"plus", 0x2b},
    {"comma", 0x2c}, {"minus", 0x2d}, {"period", 0x2e}, {"slash", 0x2f},
    {"colon", 0x3a}, {"semicolon", 0x3b}, {"less", 0x3c}, {"equal", 0x3d},
    {"greater", 0x3e}, {"question", 0x3f}, {"at", 0x40}, {"bracketleft", 0x5b},
    {"backslash", 0x5c}, {"bracketright", 0x5d}, {"asciicircum", 0x5e},
    {"underscore", 0x5f}, {"grave", 0x60}, {"braceleft", 0x7b}, {"bar", 0x7c},
    {"braceright", 0x7d}, {"asciitilde", 0x7e},
    {NULL, 0}
};

static char rmg_one_char[96][2];
/* grXdpy is non-NULL only while a display is open (set by rmgSetDisplay), as
 * with X11: with -dnull, MacroName prints plain characters ('m'), with a display
 * keysym names ('XK_m'), exactly as C Magic. */
Display *rmg_grXdpy = NULL;
static void rmg_display_open(void) { rmg_grXdpy = (Display *)&rmg_grXdpy; }

KeySym
XStringToKeysym(const char *name)
{
    const RmgKeysym *k;
    if (name == NULL) return NoSymbol;
    /* single letters and digits are their ASCII value, as in X11 */
    if (name[0] != '\0' && name[1] == '\0' && name[0] > ' ' && name[0] < 0x7f)
	return (KeySym)(unsigned char)name[0];
    for (k = rmg_keysyms; k->name; k++)
	if (!strcmp(k->name, name)) return k->ks;
    return NoSymbol;
}

char *
XKeysymToString(KeySym ks)
{
    const RmgKeysym *k;
    for (k = rmg_keysyms; k->name; k++)
	if (k->ks == ks) return (char *)k->name;
    if (ks > ' ' && ks < 0x7f)
    {
	char *s = rmg_one_char[ks - ' '];
	s[0] = (char)ks; s[1] = '\0';
	return s;
    }
    return NULL;
}

/* ---- input from the GUI (P5-2): as grTCairo1.c's key/button handler ---- */
/* `keywstate` = (modifiers << 16) | keysym-or-character, as the Cairo driver builds
 * it; (x, y) in the window's pixels with y up (grXtransY already applied).
 * Returns 1 if a macro ran, 0 if none is bound. */
/* Replace every "%W" in `s` (malloc'ed by Magic) with the window name, as grTk1.c does
 * with MacroSubstitute(macroDef, "%W", Tk_PathName(wind)). Magic's MacroSubstitute only
 * substitutes when the replacement is longer than "%W" (Tk paths always are); rMagic's
 * window names are the window ids ("0", "1", ...), so substitute here. */
static char *
rmg_subst_window(char *s, int wid)
{
    char name[16], *out, *p, *q;
    int n = 0;
    snprintf(name, sizeof name, "%d", wid);
    for (p = s; (p = strstr(p, "%W")) != NULL; p += 2) n++;
    if (n == 0) return s;
    out = (char *)mallocMagic(strlen(s) + n * strlen(name) + 1);
    for (p = s, q = out; *p; )
    {
	if (p[0] == '%' && p[1] == 'W') { strcpy(q, name); q += strlen(name); p += 2; }
	else *q++ = *p++;
    }
    *q = '\0';
    freeMagic(s);
    return out;
}

int
rmg_input(void *w, int keywstate, int x, int y, char *imacro, int imacro_len)
{
    MagWindow *mw = (MagWindow *)w;
    bool iMacro;
    char *macroDef;

    if (!IS_WIN(w)) return 0;
    macroDef = MacroRetrieve(mw->w_client, keywstate, &iMacro);
    if (macroDef == NULL)
    {
	char *vis = MacroName(keywstate);
	TxError("Unknown macro or short command: '%s'\n", vis);
	freeMagic(vis);
	return 0;
    }
    macroDef = rmg_subst_window(macroDef, mw->w_wid);
    if (iMacro)
    {
	/* grTk1.c: an interactive macro fills the console's command line (a leading ':'
	 * only selects the command prompt) and the keys go to the console; the console
	 * runs the line with the point set to this window (rmg_set_point). */
	const char *text = (*macroDef == ':') ? macroDef + 1 : macroDef;
	if (imacro != NULL && imacro_len > 0)
	{
	    strncpy(imacro, text, imacro_len - 1);
	    imacro[imacro_len - 1] = '\0';
	}
	TxSetPoint(x, y, mw->w_wid);
	freeMagic(macroDef);
	return 2;
    }
    else
    {
	TxSetPoint(x, y, mw->w_wid);
	TxParseString(macroDef);
    }
    freeMagic(macroDef);
    WindUpdate();
    return 1;
}

/* Magic's name for the key code `keywstate` (MacroName: "XK_a", "Control_XK_F1",
 * "Shift_Button1", ...), as `macro list` shows it and `macro` accepts it; written into
 * `buf` (NUL-terminated, truncated to `len`). Returns the name's length. */
int
rmg_macro_name(int keywstate, char *buf, int len)
{
    char *vis = MacroName(keywstate);
    int n;
    if (vis == NULL) return 0;
    n = (int)strlen(vis);
    if (buf != NULL && len > 0)
    {
	strncpy(buf, vis, len - 1);
	buf[len - 1] = '\0';
    }
    freeMagic(vis);
    return n;
}

/* 1 if a macro is bound to `keywstate` in window `w`'s client (MacroRetrieve). */
int
rmg_has_macro(void *w, int keywstate)
{
    bool iMacro;
    char *def;
    if (!IS_WIN(w)) return 0;
    def = MacroRetrieve(((MagWindow *)w)->w_client, keywstate, &iMacro);
    if (def == NULL) return 0;
    freeMagic(def);
    return 1;
}

/* Set Magic's pointer (window and position) as an input event would, so that a command
 * typed at the console after an interactive macro acts on that window. */
int
rmg_set_point(void *w, int x, int y)
{
    if (!IS_WIN(w)) return 0;
    TxSetPoint(x, y, ((MagWindow *)w)->w_wid);
    return 1;
}

/* ---- layer icons for the palette (P5-4): grTkCommon.c ImgLayerConfigureInstance
 * without Tk: draw a size x size swatch of a layer in its display styles onto a
 * temporary off-screen window `wid` (the Rust side then takes and drops its pixels). ---- */
#include "database/database.h"
#include "utils/styles.h"
#include "dbwind/dbwtech.h"
extern int grCurFill, grCurOutline;

static void rmg_icon_box(Rect *rect)	/* grDrawOffScreenBox */
{
    (*grDrawLinePtr)(rect->r_xbot, rect->r_ytop - 1, rect->r_xtop - 1, rect->r_ytop - 1);
    (*grDrawLinePtr)(rect->r_xbot, rect->r_ybot, rect->r_xtop - 1, rect->r_ybot);
    (*grDrawLinePtr)(rect->r_xbot, rect->r_ybot, rect->r_xbot, rect->r_ytop - 1);
    (*grDrawLinePtr)(rect->r_xtop - 1, rect->r_ybot, rect->r_xtop - 1, rect->r_ytop - 1);
}

/* Returns 0 on success, -1 for an unknown layer. `disabled` draws the pale styles and
 * the lock glyph (as "image create layer ... -disabled true -icon 23"). */
int
rmg_layer_icon(const char *name, int size, int disabled, int wid)
{
    MagWindow tmpmw;
    TileType layer;
    int i, special = 0, saveStyle;
    Rect r;

    if (!strcmp(name, "none")) layer = TT_SPACE;
    else if (!strcmp(name, "errors")) layer = TT_ERROR_P;
    else if (!strcmp(name, "labels")) { layer = TT_SPACE; special = 1; }
    else if (!strcmp(name, "subcell")) { layer = TT_SPACE; special = 2; }
    else layer = DBTechNameType((char *)name);
    if (layer < 0) return -1;

    r.r_xbot = r.r_ybot = 0;
    r.r_xtop = size; r.r_ytop = size;
    memset(&tmpmw, 0, sizeof tmpmw);
    tmpmw.w_flags = WIND_OFFSCREEN;
    tmpmw.w_wid = wid;
    tmpmw.w_allArea = r;
    tmpmw.w_screenArea = r;
    tmpmw.w_clipAgainst = NULL;

    GrLock(&tmpmw, FALSE);
    saveStyle = grCurDStyle;
    GrSetStuff(STYLE_ERASEALL);
    grInformDriver();
    (*grFillRectPtr)(&r);
    for (i = 0; i < DBWNumStyles; i++)
    {
	if (TTMaskHasType(DBWStyleToTypes(i), layer))
	{
	    GrSetStuff(i + TECHBEGINSTYLES + (disabled ? DBWNumStyles : 0));
	    grInformDriver();
	    if ((grCurFill == GR_STSOLID) || (grCurFill == GR_STSTIPPLE))
		(*grFillRectPtr)(&r);
	    if (grCurOutline != 0)
		rmg_icon_box(&r);
	    if (grCurFill == GR_STCROSS)
	    {
		(*grDrawLinePtr)(r.r_xbot, r.r_ybot, r.r_xtop - 1, r.r_ytop - 1);
		(*grDrawLinePtr)(r.r_xbot, r.r_ytop - 1, r.r_xtop - 1, r.r_ybot);
	    }
	}
    }
    if (special == 1) { GrSetStuff(STYLE_LABEL); grInformDriver(); rmg_icon_box(&r); }
    if (special == 2) { GrSetStuff(STYLE_BBOX); grInformDriver(); rmg_icon_box(&r); }
    if (disabled) { GrSetStuff(STYLE_BLACK); grInformDriver(); GrDrawGlyphNum(23, 0, 0); }
    GrSetStuff(saveStyle);
    grInformDriver();
    GrUnlock(&tmpmw);
    return 0;
}

/* The home plane of a layer (Magic's DBPlane / DBPlaneLongName) for grouping the layer
 * panel by plane: copies the plane's name into `out`, sets *contact if the type is a
 * contact or via (it lives on the plane of its lower layer). Returns the plane number, or
 * -1 for an unknown name. */
int
rmg_layer_plane(const char *name, char *out, int out_len, int *contact)
{
    TileType t = DBTechNameType((char *)name);
    int p;
    if (t < 0 || t >= DBNumTypes) return -1;
    p = DBPlane(t);
    if (out != NULL && out_len > 0)
    {
	strncpy(out, DBPlaneLongName(p) ? DBPlaneLongName(p) : "", out_len - 1);
	out[out_len - 1] = '\0';
    }
    if (contact != NULL) *contact = DBIsContact(t) ? 1 : 0;
    return p;
}

/* Whether layer `name` is visible in layout window `w` (the state `see` / `see no` set:
 * DBWclientRec dbw_visibleLayers, with DBW_SEELABELS / DBW_SEECELLS for labels and
 * subcells). 1 visible, 0 hidden, -1 not a layout window or unknown name. */
int
rmg_layer_visible(void *w, const char *name)
{
    MagWindow *mw = (MagWindow *)w;
    DBWclientRec *crec;
    TileType t;
    if (!IS_WIN(w) || mw->w_client != DBWclientID) return -1;
    crec = (DBWclientRec *)mw->w_clientData;
    if (crec == NULL) return -1;
    if (!strcmp(name, "labels")) return (crec->dbw_flags & DBW_SEELABELS) ? 1 : 0;
    if (!strcmp(name, "subcell")) return (crec->dbw_flags & DBW_SEECELLS) ? 1 : 0;
    t = (!strcmp(name, "errors")) ? TT_ERROR_P : DBTechNameType((char *)name);
    if (t < 0 || t >= DBNumTypes) return -1;
    return TTMaskHasType(&crec->dbw_visibleLayers, t) ? 1 : 0;
}

/* ---- the layers a layout uses (Layer Manager) ---- */
typedef struct {
    TileTypeBitMask todo;	/* tile types not found yet */
    TileTypeBitMask found;
    int labels, cells;
    HashTable seen;		/* cells already searched */
} rmgUsed;

static int
rmgUsedTile(Tile *tile, TileType dinfo, ClientData cd)
{
    rmgUsed *u = (rmgUsed *)cd;
    TileType t = TiGetTypeExact(tile);
    if (IsSplit(tile))
	t = (dinfo & TT_SIDE) ? SplitRightType(tile) : SplitLeftType(tile);
    TTMaskSetType(&u->found, t);
    TTMaskClearType(&u->todo, t);	/* the search skips its other tiles */
    return 0;
}

static void rmgUsedCell(CellDef *def, rmgUsed *u);

static int
rmgUsedChild(CellUse *use, ClientData cd)
{
    ((rmgUsed *)cd)->cells = 1;
    rmgUsedCell(use->cu_def, (rmgUsed *)cd);
    return 0;
}

static void
rmgUsedCell(CellDef *def, rmgUsed *u)
{
    HashEntry *he = HashFind(&u->seen, (char *)def);
    int p;
    if (HashGetValue(he) != NULL) return;
    HashSetValue(he, (ClientData)def);
    if ((def->cd_flags & CDAVAILABLE) == 0)
    {
	/* not read from disk yet; don't ask again for a missing file */
	if (def->cd_flags & CDNOTFOUND) return;
	if (!DBCellRead(def, TRUE, TRUE, NULL)) return;
    }
    if (def->cd_labels != NULL) u->labels = 1;
    for (p = PL_TECHDEPBASE; p < DBNumPlanes; p++)
	(void) DBSrPaintArea((Tile *)NULL, def->cd_planes[p], &TiPlaneRect, &u->todo,
		rmgUsedTile, (ClientData)u);
    (void) DBCellEnum(def, rmgUsedChild, (ClientData)u);
}

/* For each of the `n` layer `names`, set used[i] to 1 if the cell in layout window `w` or a
 * cell below it has such paint ("labels", "subcell": has any), else 0. Returns 0, or -1 if
 * `w` shows no layout or the search was interrupted. */
int
rmg_layers_used(void *w, const char *const *names, int n, unsigned char *used)
{
    MagWindow *mw = (MagWindow *)w;
    CellUse *use;
    TileTypeBitMask stacked;
    rmgUsed u;
    TileType t;
    int i;

    if (!rmg_window_is_layout(w)) return -1;
    use = (CellUse *)mw->w_surfaceID;
    if (use == NULL || use->cu_def == NULL) return -1;
    u.todo = DBAllButSpaceAndDRCBits;
    TTMaskZero(&u.found);
    u.labels = u.cells = 0;
    HashInit(&u.seen, 64, HT_WORDKEYS);
    rmgUsedCell(use->cu_def, &u);
    HashKill(&u.seen);
    if (SigInterruptPending) return -1;
    /* stacked contacts have types of their own: count the contacts they stand for */
    stacked = u.found;
    for (t = DBNumUserLayers; t < DBNumTypes; t++)
	if (TTMaskHasType(&stacked, t)) TTMaskSetMask(&u.found, DBResidueMask(t));
    for (i = 0; i < n; i++)
    {
	if (!strcmp(names[i], "labels")) used[i] = u.labels;
	else if (!strcmp(names[i], "subcell")) used[i] = u.cells;
	else if (!strcmp(names[i], "errors")) used[i] = 0;
	else
	{
	    t = DBTechNameType((char *)names[i]);
	    used[i] = t >= TT_TECHDEPBASE && t < DBNumTypes && TTMaskHasType(&u.found, t);
	}
    }
    return 0;
}

/* ---- calls through Magic's hook pointers, for the driver tests (as Magic calls them) ---- */
int rmg_call_window_id(const char *name) { return GrWindowIdPtr ? (*GrWindowIdPtr)((char *)name) : -1; }
int rmg_call_event_pending(void) { return GrEventPendingPtr ? ((*GrEventPendingPtr)() ? 1 : 0) : -1; }
int rmg_call_read_pixel(void *w, int x, int y) { return (GrReadPixelPtr && IS_WIN(w)) ? (*GrReadPixelPtr)((MagWindow *)w, x, y) : -1; }
int rmg_call_cursor_root_pos(void *w, int *x, int *y)
{
    Point p;
    if (!GrGetCursorRootPosPtr || !IS_WIN(w)) return 0;
    if (!(*GrGetCursorRootPosPtr)((MagWindow *)w, &p)) return 0;
    *x = p.p_x; *y = p.p_y;
    return 1;
}
void rmg_call_close(void) { if (GrClosePtr) (*GrClosePtr)(); }

/* ---- vector-font labels (grFontText), as grtcairoFontText / grtcairoDrawCharacter ---- */
#include "database/fonts.h"

/* The outlines of `text` in font `font` at `size` pixels, rotated `rotate` degrees
 * (counter-clockwise, Magic's y-up screen) about `pos`: Cairo's transform translate(pos),
 * rotate, scale(size / font height), translate(0, -baseline), then each character at the
 * running offset. Writes the points (x, y pairs, screen coordinates) to `xy`, and per contour
 * its point count and character index. Returns the number of contours (0 when the label is
 * smaller than 5 pixels, as Cairo skips those). */
int
rmg_font_outlines(const char *text, int font, int size, int rotate, const Point *pos,
		  double *xy, int max_points, int *counts, int *chars, int max_contours)
{
    const char *tp;
    Rect *cbbox;
    FontChar *clist, *cc;
    Point *coffset;
    double fsize, ca, sa, ox = 0.0, oy = 0.0;
    int baseline = 0, nc = 0, np = 0, ci = 0, i;

    if (size < 5 || text == NULL || pos == NULL) return 0;
    if (font < 0 || font >= DBNumFonts || DBFontList[font] == NULL) return 0;
    cbbox = &DBFontList[font]->mf_extents;
    if (cbbox->r_ytop <= 0) return 0;
    fsize = (double)size / (double)cbbox->r_ytop;
    ca = cos((double)rotate * M_PI / 180.0);
    sa = sin((double)rotate * M_PI / 180.0);
    for (tp = text; *tp != '\0'; tp++)
    {
	if (DBFontChar(font, *tp, NULL, NULL, &cbbox) >= 0 && cbbox->r_ybot < baseline)
	    baseline = cbbox->r_ybot;
    }
    for (tp = text; *tp != '\0'; tp++, ci++)
    {
	if (DBFontChar(font, *tp, &clist, &coffset, NULL) < 0) continue;
	for (cc = clist; cc != NULL; cc = cc->fc_next)
	{
	    if (nc >= max_contours || np + cc->fc_numpoints > max_points) return nc;
	    for (i = 0; i < cc->fc_numpoints; i++)
	    {
		double qx = (double)cc->fc_points[i].p_x + ox;
		double qy = (double)cc->fc_points[i].p_y + oy - (double)baseline;
		xy[2 * np] = (double)pos->p_x + fsize * (qx * ca - qy * sa);
		xy[2 * np + 1] = (double)pos->p_y + fsize * (qx * sa + qy * ca);
		np++;
	    }
	    counts[nc] = cc->fc_numpoints;
	    chars[nc] = ci;
	    nc++;
	}
	ox += (double)coffset->p_x;
	oy += (double)coffset->p_y;
    }
    return nc;
}


/* ---- 3D viewer (rMagic's native replacement of the OpenGL wind3d client) -----------------
 * The geometry as Magic's W3DCIFredisplay builds it: the cell flattened into the CIF
 * component cell, CIFGen of the current CIF output style over the area, then every solid
 * tile of every CIF layer. Coordinates are CIF units (cs_scaleFactor per Magic unit;
 * cs_scaleFactor / cs_expander = centimicrons). */
#include "utils/main.h"
#include "utils/undo.h"
#include "cif/CIFint.h"
#include "cif/cif.h"

typedef void (*rmg_cif3d_cb)(void *ud, int layer, int llx, int lly, int urx, int ury);
static rmg_cif3d_cb rmgCif3dCb;
static void *rmgCif3dUd;
static int rmgCif3dLayer;

static int
rmgCif3dTile(Tile *tile, TileType dinfo, ClientData cd)
{
    Rect r;
    (void)dinfo; (void)cd;
    TiToRect(tile, &r);
    (*rmgCif3dCb)(rmgCif3dUd, rmgCif3dLayer, r.r_xbot, r.r_ybot, r.r_xtop, r.r_ytop);
    return 0;
}

/* Number of CIF layers of the current output style (0: none) and its name / scale. */
int rmg_cif3d_style(const char **name, int *scale, int *expander)
{
    if (CIFCurStyle == NULL) return 0;
    *name = CIFCurStyle->cs_name;
    *scale = CIFCurStyle->cs_scaleFactor;
    *expander = CIFCurStyle->cs_expander;
    return CIFCurStyle->cs_nLayers;
}

const char *rmg_cif3d_layer_name(int i)
{
    if (CIFCurStyle == NULL || i < 0 || i >= CIFCurStyle->cs_nLayers) return NULL;
    return CIFCurStyle->cs_layers[i]->cl_name;
}

/* Generate the CIF layers of the edit window's root cell over the box (use_box and a box
 * in that cell) or the whole cell, and report each solid tile. Returns the number of CIF
 * layers, -1 when there is no cell or no CIF style. */
int rmg_cif3d(int use_box, rmg_cif3d_cb cb, void *ud)
{
    CellDef *cellDef = NULL, *boxDef = NULL;
    SearchContext scx;
    Rect clipRect, box;
    int i;

    if (CIFCurStyle == NULL || EditRootDef == NULL) return -1;
    cellDef = EditRootDef;
    clipRect = cellDef->cd_bbox;
    if (use_box && ToolGetBox(&boxDef, &box) && boxDef == cellDef) clipRect = box;
    if (GEO_RECTNULL(&clipRect)) return CIFCurStyle->cs_nLayers;
    GEO_EXPAND(&clipRect, CIFCurStyle->cs_radius, &scx.scx_area);

    CIFErrorDef = cellDef;
    CIFInitCells();
    UndoDisable();
    CIFDummyUse->cu_def = cellDef;
    scx.scx_use = CIFDummyUse;
    scx.scx_trans = GeoIdentityTransform;
    (void) DBTreeSrTiles(&scx, &DBAllButSpaceAndDRCBits, 0,
        cifHierCopyFunc, (ClientData) CIFComponentDef);
    CIFGen(CIFComponentDef, cellDef, &clipRect, CIFPlanes, &DBAllTypeBits, TRUE,
        TRUE, FALSE, (ClientData)NULL);
    DBCellClearDef(CIFComponentDef);

    rmgCif3dCb = cb;
    rmgCif3dUd = ud;
    for (i = 0; i < CIFCurStyle->cs_nLayers; i++)
    {
        rmgCif3dLayer = i;
        DBSrPaintArea((Tile *) NULL, CIFPlanes[i], &TiPlaneRect, &CIFSolidBits,
            rmgCif3dTile, (ClientData) NULL);
    }
    UndoEnable();
    return CIFCurStyle->cs_nLayers;
}

/* What a CIF layer is made of: the Magic types it takes in with "or", also through other
 * (temporary) layers. */
static void rmgCif3dCollect(int i, int depth, TileTypeBitMask *types)
{
    CIFOp *op;
    int j;

    for (op = CIFCurStyle->cs_layers[i]->cl_ops; op != NULL; op = op->co_next)
    {
	if (op->co_opcode != CIFOP_OR) continue;
	TTMaskSetMask(types, &op->co_paintMask);
	if (depth < 8)
	    for (j = 0; j < CIFCurStyle->cs_nLayers; j++)
		if (j != i && TTMaskHasType(&op->co_cifMask, j))
		    rmgCif3dCollect(j, depth + 1, types);
    }
}

/* Puts at most `max` types into `out` and returns how many; *temporary: a templayer. */
int rmg_cif3d_layer_types(int i, int *temporary, int *out, int max)
{
    TileTypeBitMask types;
    int t, n = 0;

    if (CIFCurStyle == NULL || i < 0 || i >= CIFCurStyle->cs_nLayers) return 0;
    *temporary = (CIFCurStyle->cs_layers[i]->cl_flags & CIF_TEMP) ? 1 : 0;
    TTMaskZero(&types);
    rmgCif3dCollect(i, 0, &types);
    for (t = TT_TECHDEPBASE; t < DBNumUserLayers && n < max; t++)
	if (TTMaskHasType(&types, t)) out[n++] = t;
    return n;
}

/* Type `t`: its name (NULL: no such type), plane, whether it is a contact, the types a
 * contact connects (at most `max`, their number in *nres) and its colour (*r < 0: none). */
const char *rmg_cif3d_type(int t, int *plane, int *contact, int *res, int max, int *nres,
	int *r, int *g, int *b)
{
    TileType s;
    int i;

    *nres = 0;
    *r = -1;
    *plane = -1;
    *contact = 0;
    if (t < 0 || t >= DBNumUserLayers) return NULL;
    if (t < TT_TECHDEPBASE) return "";
    *plane = DBPlane(t);
    if (DBIsContact(t))
    {
	TileTypeBitMask *mask = DBResidueMask(t);
	*contact = 1;
	for (s = TT_TECHDEPBASE; s < DBNumUserLayers && *nres < max; s++)
	    if (s != t && TTMaskHasType(mask, s)) res[(*nres)++] = s;
    }
    /* the first style that fills the layer, solid before stippled */
    for (i = 0; i < 2 * DBWNumStyles && *r < 0; i++)
    {
	int style = i % DBWNumStyles;
	int fill = GrStyleTable[style + TECHBEGINSTYLES].fill;
	if (fill == (i < DBWNumStyles ? GR_STSOLID : GR_STSTIPPLE)
		&& TTMaskHasType(DBWStyleToTypes(style), t))
	    GrGetColor(GrStyleTable[style + TECHBEGINSTYLES].color, r, g, b);
    }
    return DBTypeLongNameTbl[t];
}

/* The colour of a display style given as in a tech `render` line (number or long name);
 * 0 when unknown. */
int rmg_render_style_rgb(const char *spec, int *r, int *g, int *b)
{
    int style = DBWTechParseStyle((char *)spec);
    if (style < 0) return 0;
    style += TECHBEGINSTYLES;
    if (style >= DBWNumStyles + TECHBEGINSTYLES) return 0;
    GrGetColor(GrStyleTable[style].color, r, g, b);
    return 1;
}

/* ---- the DRC error list (Options > DRC Manager) -------------------------------------------
 * As `drc listall why` (DRCWhyAll, drcListallError) over the window's whole cell, but without
 * the box, the selection, the console or the units: the list is read again after each check,
 * which must not disturb the user's work. */
#include "drc/drc.h"

typedef void (*rmg_drc_cb)(void *ud, const char *why, int llx, int lly, int urx, int ury);
static rmg_drc_cb rmgDrcCb;
static void *rmgDrcUd;
static int rmgDrcFound;
extern char *drcSubstitute(DRCCookie *cptr);

static void rmgDrcError(CellDef *def, Rect *rect, DRCCookie *cptr, SearchContext *scx);

static int
rmgDrcCell(SearchContext *scx, ClientData cd)
{
    (void)cd;
    (void) DRCInteractionCheck(scx->scx_use->cu_def, &scx->scx_area, &scx->scx_area,
        rmgDrcError, (ClientData)scx);
    return 0;
}

static void
rmgDrcError(CellDef *def, Rect *rect, DRCCookie *cptr, SearchContext *scx)
{
    int before = rmgDrcFound;
    Rect r;

    (void)def;
    if (!GEO_OVERLAP(&scx->scx_area, rect)) return;
    if (cptr->drcc_tag == DRC_IN_SUBCELL_TAG)
    {
        /* "error in a subcell": the errors themselves */
        SearchContext sub;
        sub.scx_area = *rect;
        sub.scx_use = scx->scx_use;
        sub.scx_x = scx->scx_use->cu_xlo;
        sub.scx_y = scx->scx_use->cu_ylo;
        sub.scx_trans = scx->scx_trans;
        DBTreeSrCells(&sub, 0, rmgDrcCell, (ClientData)NULL);
    }
    if (before != rmgDrcFound) return;
    rmgDrcFound++;
    GeoTransRect(&scx->scx_trans, rect, &r);
    (*rmgDrcCb)(rmgDrcUd, drcSubstitute(cptr), r.r_xbot, r.r_ybot, r.r_xtop, r.r_ytop);
}

/* The cell in window `wid` for the error list; NULL if there is no such layout window or no
 * DRC style. */
static CellUse *
rmgDrcUse(int wid)
{
    MagWindow *w = WindSearchWid(wid);
    CellUse *use;

    if (w == NULL || !rmg_window_is_layout(w) || DRCCurStyle == NULL) return NULL;
    use = (CellUse *)w->w_surfaceID;
    return (use == NULL || use->cu_def == NULL) ? NULL : use;
}

/* The squares the error list is read in, from column and row (*x, *y), `*nx` by `*ny` of them.
 * They are those DRCInteractionCheck divides an area into, which begin half a step before
 * the multiples of DRCStepSize: others would cut errors in two that `drc listall` shows as
 * one. */
static void
rmgDrcSquares(CellDef *def, long *x, long *y, long *nx, long *ny)
{
    long s = DRCStepSize;
    Rect *b = &def->cd_bbox;
    long half = s / 2;
#define RMG_FLOOR(v) ((v) + half >= 0 ? ((v) + half) / s : -((-(long)(v) - half + s - 1) / s))
    *x = RMG_FLOOR(b->r_xbot);
    *y = RMG_FLOOR(b->r_ybot);
    *nx = RMG_FLOOR(b->r_xtop - 1) - *x + 1;
    *ny = RMG_FLOOR(b->r_ytop - 1) - *y + 1;
#undef RMG_FLOOR
    if (*nx < 1) *nx = 1;
    if (*ny < 1) *ny = 1;
}

/* The number of pieces rmg_drc_errors reads the cell in window `wid` in, or -1 (rmgDrcUse). */
long rmg_drc_pieces(int wid)
{
    CellUse *use = rmgDrcUse(wid);
    long x, y, nx, ny;

    if (use == NULL) return -1;
    rmgDrcSquares(use->cu_def, &x, &y, &nx, &ny);
    return nx * ny;
}

/* Report every error in piece `piece` of the cell in window `wid`, in internal units; their
 * number, or -1 (rmgDrcUse). */
int rmg_drc_errors(int wid, long piece, rmg_drc_cb cb, void *ud)
{
    CellUse *use = rmgDrcUse(wid);
    SearchContext scx;
    Rect square;
    long x, y, nx, ny, s = DRCStepSize;
    int units = DBWUnits;

    if (use == NULL) return -1;
    rmgDrcSquares(use->cu_def, &x, &y, &nx, &ny);
    if (piece < 0 || piece >= nx * ny) return 0;
    x += piece % nx;
    y += piece / nx;
    square.r_xbot = (int)(x * s - s / 2);
    square.r_ybot = (int)(y * s - s / 2);
    square.r_xtop = (int)(square.r_xbot + s);
    square.r_ytop = (int)(square.r_ybot + s);
    rmgDrcCb = cb;
    rmgDrcUd = ud;
    rmgDrcFound = 0;
    DBWUnits = DBW_UNITS_DEFAULT;       /* values in the rules' texts: microns, with "um" */
    UndoDisable();
    scx.scx_use = use;
    scx.scx_x = use->cu_xlo;
    scx.scx_y = use->cu_ylo;
    scx.scx_area = use->cu_def->cd_bbox;
    GeoClip(&scx.scx_area, &square);
    scx.scx_trans = GeoIdentityTransform;
    if (!GEO_RECTNULL(&scx.scx_area)) (void) rmgDrcCell(&scx, (ClientData)NULL);
    UndoEnable();
    DBWUnits = units;
    return rmgDrcFound;
}

/* ---- File > Export: a layout drawn off screen ---- */
/* Draw a part of layout window `w` as its own off-screen window `wid` through the driver
 * hooks (as rmg_layer_icon): the user's window keeps its view, flags and pixels, as only
 * copies of its records are used.
 *   area    0 the whole cell, 1 the window's view, 2 inside the box
 *   labels, grid   show them (whatever the window shows)
 *   size    pixels of the longer side of the area (not for the view: the window's own)
 *   margin  pixels around the area, for labels that stick out
 *   box     the box in the drawing's pixels (y up); its corners are 0 if there is none
 * Returns 0, -1 not a layout window, -2 no box in this layout, -3 nothing to draw. */
int
rmg_export_draw(void *w, int area, int labels, int grid, int size, int margin, int wid, Rect *box)
{
    /* static: Magic's redisplay code keeps pointers to them after it returns */
    static MagWindow xw;
    static DBWclientRec xc;
    MagWindow *mw = (MagWindow *)w;
    CellDef *def, *boxDef = NULL;
    Rect a, boxArea, screen, all;
    int saveStyle;
    unsigned char saveStatus;

    memset(box, 0, sizeof *box);
    if (!rmg_window_is_layout(w) || mw->w_surfaceID == NULL || mw->w_clientData == NULL)
	return -1;
    def = ((CellUse *)mw->w_surfaceID)->cu_def;
    if (!ToolGetBox(&boxDef, &boxArea)) boxDef = NULL;

    xw = *mw;
    xc = *(DBWclientRec *)mw->w_clientData;
    xw.w_wid = wid;
    xw.w_flags = 0;
    xw.w_clientData = (ClientData)&xc;
    xw.w_clipAgainst = NULL;
    xw.w_redrawAreas = NULL;
    xw.w_backingStore = NULL;
    xw.w_nextWindow = xw.w_prevWindow = NULL;
    if (labels) xc.dbw_flags |= DBW_SEELABELS; else xc.dbw_flags &= ~DBW_SEELABELS;
    if (grid) xc.dbw_flags |= DBW_GRID; else xc.dbw_flags &= ~DBW_GRID;
    xc.dbw_watchPlane = -1;
    xc.dbw_scale = -1;		/* DBWredisplay chooses the label size again */

    all.r_xbot = all.r_ybot = 0;
    if (area == 1)
    {
	/* the same view, without the window's borders */
	all.r_xtop = mw->w_screenArea.r_xtop - mw->w_screenArea.r_xbot;
	all.r_ytop = mw->w_screenArea.r_ytop - mw->w_screenArea.r_ybot;
	xw.w_origin.p_x -= mw->w_screenArea.r_xbot * SUBPIXEL;
	xw.w_origin.p_y -= mw->w_screenArea.r_ybot * SUBPIXEL;
    }
    else
    {
	dlong width, height, longer, scale, before;
	if (area == 2)
	{
	    if (boxDef != def) return -2;
	    a = boxArea;
	    margin = 0;
	}
	else
	{
	    a = def->cd_bbox;
	    if (def->cd_extended.r_xtop > def->cd_extended.r_xbot
		    && def->cd_extended.r_ytop > def->cd_extended.r_ybot)
		(void) GeoInclude(&def->cd_extended, &a);
	}
	width = (dlong)a.r_xtop - a.r_xbot;
	height = (dlong)a.r_ytop - a.r_ybot;
	if (width <= 0 || height <= 0) return area == 2 ? -2 : -3;
	longer = MAX(width, height);
	/* w_scale: 1/SUBPIXEL pixels per unit; a tiny cell is not blown up without end */
	scale = (dlong)size * SUBPIXEL / longer;
	if (scale > 100 * (dlong)SUBPIXEL) scale = 100 * (dlong)SUBPIXEL;
	if (scale < 1) scale = 1;
	all.r_xtop = (int)((width * scale + SUBPIXEL - 1) >> SUBPIXELBITS) + 2 * margin;
	all.r_ytop = (int)((height * scale + SUBPIXEL - 1) >> SUBPIXELBITS) + 2 * margin;
	/* the surface starts a little outside the drawing, as in WindMove */
	before = (dlong)margin * SUBPIXEL / scale + 1;
	xw.w_scale = (int)scale;
	xw.w_origin.p_x = xw.w_origin.p_y = (int)((dlong)margin * SUBPIXEL - before * scale);
	xw.w_surfaceArea.r_xbot = a.r_xbot - (int)before;
	xw.w_surfaceArea.r_ybot = a.r_ybot - (int)before;
	xw.w_surfaceArea.r_xtop = a.r_xtop + (int)before + 1;
	xw.w_surfaceArea.r_ytop = a.r_ytop + (int)before + 1;
    }
    if (all.r_xtop < 1 || all.r_ytop < 1) return -3;
    xw.w_frameArea = xw.w_allArea = xw.w_screenArea = all;

    /* Magic clips to the screen: make it large enough while drawing. The highlight areas
     * DBWredisplay notes go to a plane of their own. */
    screen = GrScreenRect;
    GeoInclude(&all, &GrScreenRect);
    saveStyle = grCurDStyle;
    saveStatus = GrDisplayStatus;
    GrDisplayStatus = DISPLAY_IDLE;	/* not suspended, not interrupted */
    xc.dbw_hlRedraw = DBNewPlane((ClientData)TT_SPACE);
    UndoDisable();
    DBWredisplay(&xw, &xw.w_surfaceArea, &xw.w_screenArea);
    UndoEnable();
    DBFreePaintPlane(xc.dbw_hlRedraw);
    TiFreePlane(xc.dbw_hlRedraw);
    xc.dbw_hlRedraw = NULL;
    GrDisplayStatus = saveStatus;
    GrSetStuff(saveStyle);
    GrScreenRect = screen;

    if (boxDef == def) WindSurfaceToScreen(&xw, &boxArea, box);
    return 0;
}

/* The colour Magic erases a window with (its background). */
int
rmg_erase_color(void)
{
    int color = 0, mask = 0;
    rmg_style(STYLE_ERASEALL, &color, &mask);
    return color;
}

/* Whether Magic is drawing labels now (their text, boxes and crosses). */
int rmg_drawing_labels(void) { return grCurDStyle == STYLE_LABEL || grCurDStyle == STYLE_LABEL_PALE; }

/* ---- File > Write GDS (rmg_tcl.c: ::rmg::gds_write, ::rmg::read_tree) ---- */
#include "utils/utils.h"
#include "utils/magic_zlib.h"
#include "calma/calma.h"

/* Write cell `cell`, whatever the windows show, to exactly `file` (`gds write` takes the
 * window's cell and may add an extension), with the settings of the `gds` command. Returns
 * 0, 1 for an unknown cell, 2 if the file can't be opened, 3 if writing failed. */
int
rmg_gds_write(const char *cell, const char *file)
{
    CellDef *def = DBCellLookDef((char *)cell);
    FILETYPE f;
    char mode[16];
    bool good;

    if (def == NULL) return 1;
#ifdef HAVE_ZLIB
    if (CalmaCompression > 0) snprintf(mode, sizeof mode, "w%d", CalmaCompression);
    else strcpy(mode, "wT");
#else
    strcpy(mode, "w");
#endif
    f = PaZOpen((char *)file, mode, "", ".", (char *)NULL, (char **)NULL);
    if (f == (FILETYPE)NULL) return 2;
    good = CalmaWrite(def, f);
    if (FCLOSE(f) != 0) good = FALSE;
    return good ? 0 : 3;
}

/* Read all subcells of `cell` that are not read yet, as writing does. 0 if there is no such
 * cell. */
int
rmg_read_tree(const char *cell)
{
    CellUse dummy;
    CellDef *def = DBCellLookDef((char *)cell);
    if (def == NULL) return 0;
    memset(&dummy, 0, sizeof dummy);
    dummy.cu_def = def;
    (void) DBCellReadArea(&dummy, &def->cd_bbox, FALSE);
    DBFixMismatch();
    return 1;
}
