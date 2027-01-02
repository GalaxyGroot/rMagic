// SPDX-License-Identifier: MIT
//! Magic VLSI's C core, compiled by `build.rs` from `vendor/magic`; raw FFI.
//!
//! This crate and the FFI layer of `rmg-driver` are the only places with `unsafe`
//! (docs/spec/08-code-rules.md). Everything here is single-threaded: Magic keeps its state
//! in C globals, so all calls must come from one thread (docs/spec/02-process-model.md).

use std::ffi::{c_char, c_int, CString};

extern "C" {
    /// rmagic's Tcl start-up (`csrc/rmg_tcl.c`): Tcl's main loop with Magic's `magic.tcl`
    /// as start-up script, like C Magic's `magicdnull`.
    #[cfg(feature = "tcl")]
    fn rmg_tcl_main(argc: c_int, argv: *mut *mut c_char) -> c_int;

    /// Magic's top level (`utils/main.c`): parses the command line, initializes every
    /// module, runs the command loop until `quit`, and returns.
    fn magicMain(argc: c_int, argv: *mut *mut c_char);
}

/// Error from [`run_main`].
#[derive(Debug)]
pub enum MainError {
    /// An argument contains a NUL byte and cannot be passed to C.
    NulInArgument(usize),
    /// Too many arguments for a C `int` argc.
    TooManyArguments,
    /// `run_main` was called in a Tcl build: Magic's Tcl wrapper needs the Tcl interpreter
    /// that `run_tcl_batch` creates (without it Magic dereferences a NULL `magicinterp`).
    NeedsTcl,
}

impl std::fmt::Display for MainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MainError::NulInArgument(i) => write!(f, "argument {i} contains a NUL byte"),
            MainError::TooManyArguments => write!(f, "too many arguments"),
            MainError::NeedsTcl => write!(
                f,
                "this Magic is built with Tcl (feature `tcl`): start it with run_tcl_batch"
            ),
        }
    }
}

impl std::error::Error for MainError {}

/// Convert `args` to a C `argc`/`argv` pair and call `f` with it.
fn with_argv<R>(
    args: &[String],
    f: impl FnOnce(c_int, *mut *mut c_char) -> R,
) -> Result<R, MainError> {
    let owned: Vec<CString> = args
        .iter()
        .enumerate()
        .map(|(i, a)| CString::new(a.as_bytes()).map_err(|_| MainError::NulInArgument(i)))
        .collect::<Result<_, _>>()?;
    let argc = c_int::try_from(owned.len()).map_err(|_| MainError::TooManyArguments)?;
    let mut argv: Vec<*mut c_char> = owned.iter().map(|s| s.as_ptr().cast_mut()).collect();
    argv.push(std::ptr::null_mut());
    let r = f(argc, argv.as_mut_ptr());
    drop(owned);
    Ok(r)
}

/// Run Magic under Tcl in batch mode, as C Magic's `magicdnull` does: Tcl's main loop with
/// `$CAD_ROOT/magic/tcl/magic.tcl` as start-up script. `args[0]` is the program name;
/// the rest is passed to `magic.tcl` (`-nowrapper` is added as C Magic's launcher does).
/// Returns only if Tcl's main loop returns (normally Tcl calls `exit`).
///
/// Must be called at most once per process, from the thread that makes every Magic call.
#[cfg(feature = "tcl")]
pub fn run_tcl_batch(args: &[String]) -> Result<(), MainError> {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push(args.first().cloned().unwrap_or_else(|| "rmagic".into()));
    full.push("-nowrapper".into());
    full.extend(args.iter().skip(1).cloned());
    with_argv(&full, |argc, argv| {
        // SAFETY: argc/argv follow C's main() contract (see `with_argv`); the strings live
        // until `with_argv` returns, and Tcl copies what it keeps (argv0, the `argv` var).
        unsafe { rmg_tcl_main(argc, argv) };
    })
}

/// Run Magic exactly as C Magic's `main()` does (`magic/magicTop.c`), with `args` as
/// `argv` (`args[0]` is the program name). Returns when Magic's command loop ends.
///
/// Must be called at most once per process, from the thread that will make every other
/// Magic call.
pub fn run_main(args: &[String]) -> Result<(), MainError> {
    if cfg!(feature = "tcl") {
        return Err(MainError::NeedsTcl);
    }
    with_argv(args, |argc, argv| {
        // SAFETY: argc/argv follow C's main() contract (see `with_argv`); the strings live
        // until `with_argv` returns. Magic may permute argv entries but does not write
        // through them or keep them after returning.
        unsafe { magicMain(argc, argv) };
    })
}

/// Embedded Magic under Tcl (feature `tcl`): create the interpreter once, then evaluate
/// scripts and service events from the same thread. Used by `rmg-core`.
#[cfg(feature = "tcl")]
pub mod tcl {
    use super::with_argv;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::sync::atomic::{AtomicBool, Ordering};

    extern "C" {
        fn rmg_tcl_create(
            argc: c_int,
            argv: *mut *mut c_char,
            prelude: *const c_char,
            err: *mut *const c_char,
        ) -> *mut c_void;
        fn rmg_tcl_eval(
            interp: *mut c_void,
            script: *const c_char,
            result: *mut *const c_char,
        ) -> c_int;
        fn rmg_command_number() -> c_int;
        fn rmg_set_command_number(n: c_int);
        fn rmg_tcl_do_events() -> c_int;
        fn rmg_tcl_do_events_until_request() -> c_int;
        fn rmg_tcl_count_request(delta: c_int);
    }

    static STARTED: AtomicBool = AtomicBool::new(false);

    /// Tcl return codes (`TCL_OK` ...).
    pub const TCL_OK: i32 = 0;
    /// `TCL_ERROR`.
    pub const TCL_ERROR: i32 = 1;

    /// The Magic/Tcl interpreter. Holds a raw pointer, so it is neither `Send` nor `Sync`:
    /// it stays on the thread that created it, as Magic's global state requires.
    pub struct Interp {
        raw: *mut c_void,
    }

    /// Copy a C string owned by Tcl (may be NULL).
    fn owned(p: *const c_char) -> String {
        if p.is_null() {
            return String::new();
        }
        // SAFETY: `p` is a NUL-terminated string owned by Tcl, valid until the next Tcl
        // call on this thread; it is copied before any further call.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }

    /// Create the interpreter and run Magic's start-up (`magic.tcl`) with `args` as the
    /// command line (`args[0]` = program name); `prelude`, if given, runs just before
    /// `magic.tcl` (e.g. to capture the start-up output). At most once per process: Magic
    /// cannot be initialized twice.
    pub fn create(args: &[String], prelude: Option<&str>) -> Result<Interp, String> {
        if STARTED.swap(true, Ordering::SeqCst) {
            return Err("Magic is already initialized in this process".into());
        }
        let mut err: *const c_char = std::ptr::null();
        let pre = match prelude.map(CString::new) {
            Some(Ok(c)) => Some(c),
            Some(Err(_)) => return Err("prelude contains a NUL byte".into()),
            None => None,
        };
        let pre_ptr = pre.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        let raw = with_argv(args, |argc, argv| {
            // SAFETY: argc/argv follow C's main() contract (see `with_argv`), `pre_ptr` is
            // NULL or a NUL-terminated string that outlives the call, `err` is a valid
            // out-pointer; Tcl copies the arguments into its `argv` variable.
            unsafe { rmg_tcl_create(argc, argv, pre_ptr, &mut err) }
        })
        .map_err(|e| e.to_string())?;
        if raw.is_null() {
            return Err(owned(err));
        }
        Ok(Interp { raw })
    }

    impl Interp {
        /// Evaluate `script` at global level: (Tcl code, interpreter result).
        pub fn eval(&self, script: &str) -> (i32, String) {
            let Ok(c) = CString::new(script) else {
                return (TCL_ERROR, "script contains a NUL byte".into());
            };
            let mut res: *const c_char = std::ptr::null();
            // SAFETY: `self.raw` is the live interpreter created on this thread (Interp is
            // !Send), `c` is NUL-terminated and outlives the call, `res` is an out-pointer.
            let code = unsafe { rmg_tcl_eval(self.raw, c.as_ptr(), &mut res) };
            (code, owned(res))
        }

        /// Run `f`, whose commands are not the user's: Magic's command number, by which
        /// `select` knows that it is repeated, stays as it was.
        pub fn uncounted<R>(&self, f: impl FnOnce() -> R) -> R {
            // SAFETY: reads an int of Magic's on its thread (Interp is !Send).
            let n = unsafe { rmg_command_number() };
            let r = f();
            // SAFETY: as above, a write.
            unsafe { rmg_set_command_number(n) };
            r
        }

        /// Service all pending Tcl events without waiting; returns how many ran.
        pub fn do_events(&self) -> usize {
            // SAFETY: called on the interpreter's thread (Interp is !Send).
            let n = unsafe { rmg_tcl_do_events() };
            usize::try_from(n).unwrap_or(0)
        }

        /// As [`Interp::do_events`], but return soon after a request is announced with
        /// [`request_sent`]: a background DRC stops, and goes on in the next call.
        pub fn do_events_until_request(&self) -> usize {
            // SAFETY: called on the interpreter's thread (Interp is !Send).
            let n = unsafe { rmg_tcl_do_events_until_request() };
            usize::try_from(n).unwrap_or(0)
        }
    }

    /// Announce a request to the interpreter's thread (from any thread, before sending it).
    pub fn request_sent() {
        // SAFETY: only changes an atomic counter.
        unsafe { rmg_tcl_count_request(1) }
    }

    /// The interpreter's thread took a request announced with [`request_sent`].
    pub fn request_taken() {
        // SAFETY: only changes an atomic counter.
        unsafe { rmg_tcl_count_request(-1) }
    }
}

/// rMagic's display driver "RMG" (`csrc/rmg_driver.c`, registered in Magic by
/// patches/0007). Magic calls one of 45 hooks for every drawing and window operation; the
/// C trampolines count the calls and forward them to the callbacks in a [`Vtable`]
/// registered with [`set_vtable`]. Types mirror Magic's exactly.
pub mod driver {
    use std::ffi::{c_char, c_int, c_void, CStr};

    /// Magic's `Rect` (`utils/geometry.h`): lower-left and upper-right corners.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct Rect {
        /// `r_ll.p_x`
        pub xbot: c_int,
        /// `r_ll.p_y`
        pub ybot: c_int,
        /// `r_ur.p_x`
        pub xtop: c_int,
        /// `r_ur.p_y`
        pub ytop: c_int,
    }

    /// Magic's `Point`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct Point {
        /// `p_x`
        pub x: c_int,
        /// `p_y`
        pub y: c_int,
    }

    /// Opaque `MagWindow *` (identified to Rust by its window id).
    pub type Win = *mut c_void;

    /// Callback table, same layout as `RmgVtable` in `csrc/rmg_driver.c`. Every entry is
    /// optional; a missing entry makes the hook a no-op (as Magic's NULL driver).
    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(missing_docs)]
    pub struct Vtable {
        pub init: Option<extern "C" fn() -> c_int>,
        pub close: Option<extern "C" fn()>,
        pub text_size: Option<extern "C" fn(*const c_char, c_int, *mut Rect) -> c_int>,
        pub lock: Option<extern "C" fn(Win, c_int, c_int)>,
        pub unlock: Option<extern "C" fn(Win, c_int)>,
        pub draw_glyph: Option<extern "C" fn(*mut c_void, *const Point)>,
        pub bit_blt: Option<extern "C" fn(*const Rect, *const Point)>,
        pub read_pixel: Option<extern "C" fn(Win, c_int, c_int, c_int) -> c_int>,
        pub flush: Option<extern "C" fn()>,
        pub set_cursor: Option<extern "C" fn(c_int)>,
        pub set_cmap: Option<extern "C" fn()>,
        pub create_window: Option<extern "C" fn(Win, c_int, *const c_char) -> c_int>,
        pub delete_window: Option<extern "C" fn(Win, c_int)>,
        pub configure_window: Option<extern "C" fn(Win, c_int)>,
        pub over_window: Option<extern "C" fn(Win, c_int)>,
        pub under_window: Option<extern "C" fn(Win, c_int)>,
        pub update_icon: Option<extern "C" fn(Win, c_int, *const c_char)>,
        pub event_pending: Option<extern "C" fn() -> c_int>,
        pub get_cursor_pos: Option<extern "C" fn(Win, c_int, *mut Point) -> c_int>,
        pub get_backing_store: Option<extern "C" fn(Win, c_int, *const Rect) -> c_int>,
        pub scroll_backing_store: Option<extern "C" fn(Win, c_int, *const Point) -> c_int>,
        pub put_backing_store: Option<extern "C" fn(Win, c_int, *const Rect)>,
        pub create_backing_store: Option<extern "C" fn(Win, c_int)>,
        pub free_backing_store: Option<extern "C" fn(Win, c_int)>,
        pub put_text: Option<extern "C" fn(*const c_char, *const Point, *const Rect)>,
        pub font_text:
            Option<extern "C" fn(*const c_char, c_int, c_int, c_int, *const Point, *const Rect)>,
        pub set_spattern: Option<extern "C" fn(*mut *mut c_int, c_int)>,
        pub draw_grid: Option<extern "C" fn(*const Rect, c_int, *const Rect) -> c_int>,
        pub draw_line: Option<extern "C" fn(c_int, c_int, c_int, c_int)>,
        pub set_wm_and_c: Option<extern "C" fn(c_int, c_int)>,
        pub fill_rect: Option<extern "C" fn(*const Rect)>,
        pub set_stipple: Option<extern "C" fn(c_int)>,
        pub set_line_style: Option<extern "C" fn(c_int)>,
        pub set_char_size: Option<extern "C" fn(c_int)>,
        pub fill_polygon: Option<extern "C" fn(*const Point, c_int)>,
        /// `GrScreenRect` size in pixels (0 = 1024x768).
        pub screen_w: c_int,
        /// see `screen_w`
        pub screen_h: c_int,
    }

    extern "C" {
        fn rmg_driver_set_vtable(v: *const Vtable);
        fn rmg_driver_hook_total() -> c_int;
        fn rmg_driver_hook_name(id: c_int) -> *const c_char;
        fn rmg_driver_hook_count(id: c_int) -> u64;
        fn rmg_driver_reset_counts();
        fn rmg_window_screen_area(w: Win, r: *mut Rect);
        fn rmg_window_all_area(w: Win, r: *mut Rect);
        fn rmg_get_color(idx: c_int, r: *mut c_int, g: *mut c_int, b: *mut c_int);
        fn rmg_glyph(g: *mut c_void, xsize: *mut c_int, ysize: *mut c_int) -> *const c_int;
        fn rmg_style(s: c_int, color: *mut c_int, mask: *mut c_int);
        fn rmg_cur_clip(r: *mut Rect);
        fn rmg_window_is_layout(w: Win) -> c_int;
        fn rmg_window_box(w: Win, r: *mut Rect) -> c_int;
        fn rmg_window_client(w: Win) -> *const c_char;
        fn rmg_window_obscured(w: Win) -> c_int;
        fn rmg_window_reframe(w: Win, x0: c_int, y0: c_int, x1: c_int, y1: c_int);
        fn rmg_wind_update();
        fn rmg_erase_color() -> c_int;
        fn rmg_drawing_labels() -> c_int;
        fn rmg_export_draw(
            w: Win,
            area: c_int,
            labels: c_int,
            grid: c_int,
            size: c_int,
            margin: c_int,
            wid: c_int,
            r#box: *mut Rect,
        ) -> c_int;
        fn rmg_input(
            w: Win,
            keywstate: c_int,
            x: c_int,
            y: c_int,
            imacro: *mut c_char,
            imacro_len: c_int,
        ) -> c_int;
        fn rmg_set_point(w: Win, x: c_int, y: c_int) -> c_int;
        fn rmg_has_macro(w: Win, keywstate: c_int) -> c_int;
        fn rmg_macro_name(keywstate: c_int, buf: *mut c_char, len: c_int) -> c_int;
        fn rmg_call_window_id(name: *const c_char) -> c_int;
        fn rmg_call_close();
        fn rmg_font_outlines(
            text: *const c_char,
            font: c_int,
            size: c_int,
            rotate: c_int,
            pos: *const Point,
            xy: *mut f64,
            max_points: c_int,
            counts: *mut c_int,
            chars: *mut c_int,
            max_contours: c_int,
        ) -> c_int;
        fn rmg_call_event_pending() -> c_int;
        fn rmg_call_read_pixel(w: Win, x: c_int, y: c_int) -> c_int;
        fn rmg_call_cursor_root_pos(w: Win, x: *mut c_int, y: *mut c_int) -> c_int;
        fn rmg_layer_visible(w: Win, name: *const c_char) -> c_int;
        fn rmg_layer_plane(
            name: *const c_char,
            out: *mut c_char,
            out_len: c_int,
            contact: *mut c_int,
        ) -> c_int;
        fn rmg_layers_used(
            w: Win,
            names: *const *const c_char,
            n: c_int,
            used: *mut std::ffi::c_uchar,
        ) -> c_int;
        fn rmg_layer_icon(name: *const c_char, size: c_int, disabled: c_int, wid: c_int) -> c_int;
    }

    /// What an input event did.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Input {
        /// no macro is bound to the key (Magic printed "Unknown macro")
        None,
        /// the macro ran
        Ran,
        /// an interactive macro: this text goes to the console's command line
        Interactive(String),
    }

    /// Draw a `size`×`size` icon of layer `name` (or `errors`, `labels`, `subcell`) in its
    /// display styles onto temporary off-screen window `wid`, as Magic's Tk layer images do.
    /// False for an unknown layer. Magic thread only.
    pub fn layer_icon(name: &str, size: i32, disabled: bool, wid: i32) -> bool {
        let Ok(c) = std::ffi::CString::new(name) else {
            return false;
        };
        // SAFETY: `c` is NUL-terminated and outlives the call; the C side only reads it and
        // draws through the driver hooks on this (the Magic) thread.
        unsafe { rmg_layer_icon(c.as_ptr(), size, c_int::from(disabled), wid) == 0 }
    }

    /// Deliver a key or button press to Magic as its Tk/Cairo driver does: look up the
    /// macro bound to `keywstate` ((modifiers << 16) | keysym or character) for the
    /// window's client, set the pointer to (x, y) (window pixels, y up) and run it.
    /// Returns true if a macro ran.
    ///
    /// # Safety
    /// As [`window_reframe`].
    pub unsafe fn input(w: Win, keywstate: i32, x: i32, y: i32) -> Input {
        let mut buf = [0 as c_char; 1024];
        // SAFETY: the caller guarantees `w` (the C side checks NULL/GR_LOCK_SCREEN) and
        // that this runs on the Magic thread; `buf` is writable for its length and the C
        // side NUL-terminates what it copies.
        let r = unsafe { rmg_input(w, keywstate, x, y, buf.as_mut_ptr(), buf.len() as c_int) };
        match r {
            0 => Input::None,
            2 => {
                // SAFETY: NUL-terminated by the C side (buf starts zeroed).
                let t = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) };
                Input::Interactive(t.to_string_lossy().into_owned())
            }
            _ => Input::Ran,
        }
    }

    /// A layer's home plane: (plane number, plane name, is a contact / via); None for an
    /// unknown name. Magic thread only.
    pub fn layer_plane(name: &str) -> Option<(i32, String, bool)> {
        let c = std::ffi::CString::new(name).ok()?;
        let mut buf = [0 as c_char; 64];
        let mut contact: c_int = 0;
        // SAFETY: `c` is NUL-terminated; `buf` is writable for its length and the C side
        // NUL-terminates; `contact` is a valid out-pointer; Magic thread (caller).
        let p = unsafe {
            rmg_layer_plane(
                c.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as c_int,
                &mut contact,
            )
        };
        if p < 0 {
            return None;
        }
        // SAFETY: NUL-terminated by the C side (buf starts zeroed).
        let plane = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        Some((p, plane, contact != 0))
    }

    /// Which of the layers `names` the cell in layout window `w` uses, with its subcells
    /// (`labels`, `subcell`: whether it has any). None if `w` is not a layout window or
    /// the search was interrupted.
    ///
    /// # Safety
    /// As [`window_reframe`].
    pub unsafe fn layers_used(w: Win, names: &[String]) -> Option<Vec<bool>> {
        let c: Vec<std::ffi::CString> = names
            .iter()
            .map(|n| std::ffi::CString::new(n.as_str()))
            .collect::<Result<_, _>>()
            .ok()?;
        let ptrs: Vec<*const c_char> = c.iter().map(|n| n.as_ptr()).collect();
        let n = c_int::try_from(ptrs.len()).ok()?;
        let mut used = vec![0u8; ptrs.len()];
        // SAFETY: the caller guarantees `w` and the Magic thread; `ptrs` holds `n`
        // NUL-terminated strings owned by `c`, and `used` has room for `n` bytes.
        let r = unsafe { rmg_layers_used(w, ptrs.as_ptr(), n, used.as_mut_ptr()) };
        (r == 0).then(|| used.into_iter().map(|u| u != 0).collect())
    }

    /// Whether layer `name` is visible in layout window `w` (`see` / `see no`); None if
    /// `w` is not a layout window or the name is unknown.
    ///
    /// # Safety
    /// As [`window_reframe`].
    pub unsafe fn layer_visible(w: Win, name: &str) -> Option<bool> {
        let c = std::ffi::CString::new(name).ok()?;
        // SAFETY: the caller guarantees `w` and the Magic thread; `c` is NUL-terminated.
        match unsafe { rmg_layer_visible(w, c.as_ptr()) } {
            1 => Some(true),
            0 => Some(false),
            _ => None,
        }
    }

    /// The outlines of a vector-font label as grFontText draws them (grtcairoFontText):
    /// contours as (character index, points in screen coordinates). Empty for labels under 5
    /// pixels. Magic thread only.
    ///
    /// # Safety
    /// `text` must be a NUL-terminated string and `pos` a valid point (as Magic passes to
    /// grFontText).
    pub unsafe fn font_outlines(
        text: *const c_char,
        font: i32,
        size: i32,
        rotate: i32,
        pos: *const Point,
    ) -> Vec<(i32, Vec<(f64, f64)>)> {
        const MAXP: usize = 1 << 16;
        const MAXC: usize = 1 << 13;
        let mut xy = vec![0f64; 2 * MAXP];
        let mut counts = vec![0 as c_int; MAXC];
        let mut chars = vec![0 as c_int; MAXC];
        // SAFETY: the caller guarantees `text` and `pos`; the buffers are writable for the
        // lengths passed and the C side checks them before every write.
        let n = unsafe {
            rmg_font_outlines(
                text,
                font,
                size,
                rotate,
                pos,
                xy.as_mut_ptr(),
                MAXP as c_int,
                counts.as_mut_ptr(),
                chars.as_mut_ptr(),
                MAXC as c_int,
            )
        };
        let mut out = Vec::new();
        let mut k = 0usize;
        for c in 0..usize::try_from(n).unwrap_or(0) {
            let m = usize::try_from(counts[c]).unwrap_or(0);
            let pts = (0..m)
                .map(|i| (xy[2 * (k + i)], xy[2 * (k + i) + 1]))
                .collect();
            k += m;
            out.push((chars[c], pts));
        }
        out
    }

    /// Tests: call Magic's GrWindowIdPtr / GrEventPendingPtr / GrReadPixelPtr /
    /// GrGetCursorRootPosPtr as Magic does. Magic thread only.
    pub mod hook_calls {
        use super::{c_char, c_int, Win};
        /// GrWindowIdPtr(name)
        pub fn window_id(name: &str) -> i32 {
            let Ok(c) = std::ffi::CString::new(name) else {
                return -1;
            };
            // SAFETY: NUL-terminated; the hook only reads it; Magic thread (caller).
            unsafe { super::rmg_call_window_id(c.as_ptr() as *const c_char) }
        }
        /// GrClosePtr() (as Magic at exit)
        pub fn close() {
            // SAFETY: no arguments; Magic thread (caller).
            unsafe { super::rmg_call_close() }
        }
        /// GrEventPendingPtr()
        pub fn event_pending() -> i32 {
            // SAFETY: no arguments; Magic thread (caller).
            unsafe { super::rmg_call_event_pending() }
        }
        /// GrReadPixelPtr(w, x, y)
        ///
        /// # Safety
        /// `w` a live MagWindow (as received by a hook), Magic thread.
        pub unsafe fn read_pixel(w: Win, x: i32, y: i32) -> i32 {
            // SAFETY: the caller guarantees `w`; the C side checks NULL / GR_LOCK_SCREEN.
            unsafe { super::rmg_call_read_pixel(w, x, y) }
        }
        /// GrGetCursorRootPosPtr(w)
        ///
        /// # Safety
        /// As [`read_pixel`].
        pub unsafe fn cursor_root_pos(w: Win) -> Option<(i32, i32)> {
            let (mut x, mut y): (c_int, c_int) = (0, 0);
            // SAFETY: valid out-pointers; the caller guarantees `w`.
            (unsafe { super::rmg_call_cursor_root_pos(w, &mut x, &mut y) } != 0).then_some((x, y))
        }
    }

    /// True if a macro is bound to `keywstate` in window `w`'s client.
    ///
    /// # Safety
    /// As [`window_reframe`].
    pub unsafe fn has_macro(w: Win, keywstate: i32) -> bool {
        // SAFETY: the caller guarantees `w` and the Magic thread; the C side checks NULL.
        unsafe { rmg_has_macro(w, keywstate) != 0 }
    }

    /// Magic's name for a key code (`MacroName`: "XK_a", "Control_XK_F1", "Button1", ...),
    /// as `macro list` shows it and `macro` accepts it. Magic thread only.
    pub fn macro_name(keywstate: i32) -> String {
        let mut buf = [0 as c_char; 64];
        // SAFETY: `buf` is writable for its length; the C side writes at most len - 1
        // bytes plus the NUL and only reads `keywstate`.
        let n = unsafe { rmg_macro_name(keywstate, buf.as_mut_ptr(), buf.len() as c_int) };
        if n <= 0 {
            return String::new();
        }
        // SAFETY: the C side NUL-terminated `buf`.
        unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }

    /// Set Magic's pointer to (x, y) in window `w`, as an input event does.
    ///
    /// # Safety
    /// As [`window_reframe`].
    pub unsafe fn set_point(w: Win, x: i32, y: i32) -> bool {
        // SAFETY: as `input`.
        unsafe { rmg_set_point(w, x, y) != 0 }
    }

    /// Reframe a window to the screen rectangle (Magic's inclusive coordinates) and
    /// redisplay, as Tk's configure handler does.
    ///
    /// # Safety
    /// `w` must be a live `MagWindow *` (as received by a driver hook) and the call must be
    /// made on the Magic thread.
    pub unsafe fn window_reframe(w: Win, r: Rect) {
        // SAFETY: the caller guarantees `w` and the thread; WindReframe copies `r`.
        unsafe { rmg_window_reframe(w, r.xbot, r.ybot, r.xtop, r.ytop) }
    }

    /// Draw part of layout window `w` through the hooks as off-screen window `wid`, leaving
    /// `w` as it is: `area` 0 the whole cell, 1 the view, 2 inside the box; `size` pixels
    /// on the longer side, `margin` pixels around it (neither for the view). Returns the box
    /// in the drawing's pixels (y up; empty if there is none), or -1 for a window without a
    /// layout, -2 without a box, -3 without anything to draw.
    ///
    /// # Safety
    /// As [`window_reframe`].
    pub unsafe fn export_draw(
        w: Win,
        area: i32,
        (labels, grid): (bool, bool),
        (size, margin): (i32, i32),
        wid: i32,
    ) -> Result<Rect, i32> {
        let mut b = Rect::default();
        // SAFETY: the caller guarantees `w` and the thread; `b` is a valid out-pointer.
        let r = unsafe {
            rmg_export_draw(
                w,
                area,
                c_int::from(labels),
                c_int::from(grid),
                size,
                margin,
                wid,
                &mut b,
            )
        };
        if r == 0 {
            Ok(b)
        } else {
            Err(r)
        }
    }

    /// The colour-map index of a window's background. Magic thread only.
    pub fn erase_color() -> i32 {
        // SAFETY: reads Magic's style table on the Magic thread.
        unsafe { rmg_erase_color() }
    }

    /// Whether Magic is drawing labels now. Magic thread only.
    pub fn drawing_labels() -> bool {
        // SAFETY: reads one of Magic's globals on the Magic thread.
        unsafe { rmg_drawing_labels() != 0 }
    }

    /// Run Magic's redisplay now. Magic thread only.
    pub fn wind_update() {
        // SAFETY: WindUpdate takes no arguments; callers run on the Magic thread (the
        // driver's public API is only reachable there through `Magic::run`).
        unsafe { rmg_wind_update() }
    }

    /// Colour-map index and write mask of display style `s` (Magic's `GrStyleTable`).
    pub fn style(s: i32) -> (i32, i32) {
        let (mut c, mut m) = (0, 0);
        // SAFETY: two valid out-pointers; `s` comes from a glyph Magic built from its own
        // style table, so it indexes GrStyleTable.
        unsafe { rmg_style(s, &mut c, &mut m) };
        (c, m)
    }

    /// The clip rectangle Magic set for the current drawing (`grCurClip`).
    pub fn cur_clip() -> Rect {
        let mut r = Rect::default();
        // SAFETY: `r` is a valid out-pointer.
        unsafe { rmg_cur_clip(&mut r) };
        r
    }

    /// Size and pixels (display-style index per pixel, row by row from the bottom) of a
    /// glyph Magic passed to `GrDrawGlyph`.
    ///
    /// # Safety
    /// `g` must be the `GrGlyph *` Magic passed to the current hook call.
    pub unsafe fn glyph(g: *mut c_void) -> (i32, i32, Vec<i32>) {
        let (mut xs, mut ys) = (0, 0);
        // SAFETY: the caller guarantees `g`; out-pointers are valid.
        let p = unsafe { rmg_glyph(g, &mut xs, &mut ys) };
        let n = usize::try_from(xs.max(0)).unwrap_or(0) * usize::try_from(ys.max(0)).unwrap_or(0);
        if p.is_null() || n == 0 {
            return (0, 0, Vec::new());
        }
        // SAFETY: a GrGlyph holds xsize*ysize pixels after its header (graphics/glyphs.h).
        (xs, ys, unsafe { std::slice::from_raw_parts(p, n) }.to_vec())
    }

    /// (is a layout window, is obscured) for a window passed to a hook.
    ///
    /// # Safety
    /// As [`window_screen_area`].
    pub unsafe fn window_kind(w: Win) -> (bool, bool) {
        // SAFETY: the caller guarantees `w` (the C side checks NULL).
        unsafe { (rmg_window_is_layout(w) != 0, rmg_window_obscured(w) != 0) }
    }

    /// Magic's box in a layout window's pixels (y up), if the window shows it.
    ///
    /// # Safety
    /// As [`window_reframe`].
    pub unsafe fn window_box(w: Win) -> Option<Rect> {
        let mut r = Rect::default();
        // SAFETY: the caller guarantees `w`; `r` is a valid out-pointer.
        (unsafe { rmg_window_box(w, &mut r) } != 0).then_some(r)
    }

    /// The window's Magic client name ("layout", "netlist", "color", ...).
    ///
    /// # Safety
    /// As [`window_reframe`].
    pub unsafe fn window_client(w: Win) -> String {
        // SAFETY: the caller guarantees `w`; the C side returns a static or client-owned
        // NUL-terminated string (never NULL).
        unsafe { std::ffi::CStr::from_ptr(rmg_window_client(w)) }
            .to_string_lossy()
            .into_owned()
    }

    /// Colour-map entry `idx` as (r, g, b), read with Magic's `GrGetColor`.
    pub fn get_color(idx: i32) -> (u8, u8, u8) {
        let (mut r, mut g, mut b) = (0, 0, 0);
        // SAFETY: three valid out-pointers; GrGetColor range-checks idx itself.
        unsafe { rmg_get_color(idx, &mut r, &mut g, &mut b) };
        let c = |v: c_int| u8::try_from(v.clamp(0, 255)).unwrap_or(0);
        (c(r), c(g), c(b))
    }

    /// The whole area of a Magic window (`w_allArea`), which Magic's drivers use for the
    /// window's pixel size and projection.
    ///
    /// # Safety
    /// As [`window_screen_area`].
    pub unsafe fn window_all_area(w: Win) -> Rect {
        let mut r = Rect::default();
        // SAFETY: the caller guarantees `w`; `r` is a valid out-pointer.
        unsafe { rmg_window_all_area(w, &mut r) };
        r
    }

    /// Register the callbacks. Call before Magic starts (and from the thread that will
    /// run Magic, or before that thread exists). `v` must live for the rest of the process.
    pub fn set_vtable(v: &'static Vtable) {
        // SAFETY: `v` is 'static, so the pointer stays valid for every later hook call;
        // the C side only stores it and reads it on the Magic thread.
        unsafe { rmg_driver_set_vtable(v) }
    }

    /// (hook name, call count) for all 45 hooks, in the order of the C table.
    pub fn hook_counts() -> Vec<(String, u64)> {
        // SAFETY: plain reads of the C counters and the static name table; ids are in range.
        let n = unsafe { rmg_driver_hook_total() };
        (0..n)
            .map(|i| {
                // SAFETY: `i` < total, so the name pointer is a static NUL-terminated string.
                let name = unsafe { CStr::from_ptr(rmg_driver_hook_name(i)) };
                // SAFETY: `i` < total.
                let count = unsafe { rmg_driver_hook_count(i) };
                (name.to_string_lossy().into_owned(), count)
            })
            .collect()
    }

    /// Zero all hook counters.
    pub fn reset_counts() {
        // SAFETY: only writes the C counter array.
        unsafe { rmg_driver_reset_counts() }
    }

    /// The screen area of a Magic window (pixels, as Magic keeps it).
    ///
    /// # Safety
    /// `w` must be NULL or a `MagWindow *` that Magic passed to a driver hook and that is
    /// still alive, and the call must be made on the Magic thread.
    pub unsafe fn window_screen_area(w: Win) -> Rect {
        let mut r = Rect::default();
        // SAFETY: the caller guarantees `w` (the C side also checks NULL); `r` is a valid
        // out-pointer for the duration of the call.
        unsafe { rmg_window_screen_area(w, &mut r) };
        r
    }
}

/// The design rule errors of a layout (rmg_driver.c). Magic thread only.
pub mod drc {
    use std::ffi::{c_char, c_int, c_long, c_void};
    type Callback = extern "C" fn(*mut c_void, *const c_char, c_int, c_int, c_int, c_int);
    extern "C" {
        fn rmg_drc_pieces(wid: c_int) -> c_long;
        fn rmg_drc_errors(wid: c_int, piece: c_long, cb: Callback, ud: *mut c_void) -> c_int;
    }

    /// An error: the rule, and the area (left, bottom, right, top) in internal units.
    pub type Error = (String, [i32; 4]);

    extern "C" fn collect(
        ud: *mut c_void,
        why: *const c_char,
        a: c_int,
        b: c_int,
        c: c_int,
        d: c_int,
    ) {
        let _ = std::panic::catch_unwind(|| {
            if why.is_null() {
                return;
            }
            // SAFETY: `ud` is the `&mut Vec<Error>` passed to rmg_drc_errors by `errors`,
            // alive for the call; `why` is a NUL-terminated string valid in this callback.
            let (v, why) = unsafe {
                (
                    &mut *(ud as *mut Vec<Error>),
                    std::ffi::CStr::from_ptr(why).to_string_lossy(),
                )
            };
            v.push((why.into_owned(), [a, b, c, d]));
        });
    }

    /// In how many pieces [`errors`] reads the cell in layout window `wid` (None: no such
    /// window). Each takes a short time.
    pub fn pieces(wid: i32) -> Option<usize> {
        // SAFETY: only reads Magic's window and cell records; Magic thread only.
        usize::try_from(unsafe { rmg_drc_pieces(wid) }).ok()
    }

    /// The design rule errors in piece `piece` of the cell in layout window `wid`, as
    /// `drc listall why` finds them (None: no such window). Changes neither the box nor the
    /// selection.
    pub fn errors(wid: i32, piece: usize) -> Option<Vec<Error>> {
        let piece = c_long::try_from(piece).ok()?;
        let mut v: Vec<Error> = Vec::new();
        // SAFETY: `collect` only pushes into `v`, which outlives the call.
        let n = unsafe { rmg_drc_errors(wid, piece, collect, (&mut v as *mut Vec<Error>).cast()) };
        (n >= 0).then_some(v)
    }
}

/// The geometry of rMagic's native 3D viewer (Magic's OpenGL wind3d client is not built):
/// CIF layers of the current output style, as Magic's `W3DCIFredisplay` generates them.
/// Magic thread only.
pub mod cif3d {
    use std::os::raw::{c_char, c_int, c_void};

    extern "C" {
        fn rmg_cif3d_style(
            name: *mut *const c_char,
            scale: *mut c_int,
            expander: *mut c_int,
        ) -> c_int;
        fn rmg_cif3d_layer_name(i: c_int) -> *const c_char;
        fn rmg_cif3d(
            use_box: c_int,
            cb: extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_int),
            ud: *mut c_void,
        ) -> c_int;
        fn rmg_cif3d_layer_types(
            i: c_int,
            temporary: *mut c_int,
            out: *mut c_int,
            max: c_int,
        ) -> c_int;
        fn rmg_cif3d_type(
            t: c_int,
            plane: *mut c_int,
            contact: *mut c_int,
            res: *mut c_int,
            max: c_int,
            nres: *mut c_int,
            r: *mut c_int,
            g: *mut c_int,
            b: *mut c_int,
        ) -> *const c_char;
        fn rmg_render_style_rgb(
            spec: *const c_char,
            r: *mut c_int,
            g: *mut c_int,
            b: *mut c_int,
        ) -> c_int;
    }

    /// The current CIF output style.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Style {
        /// style name (as in the tech file's cifoutput section)
        pub name: String,
        /// CIF units per Magic unit
        pub scale: i32,
        /// scale / expander = centimicrons per Magic unit
        pub expander: i32,
        /// layer names, by index
        pub layers: Vec<String>,
    }

    fn string(p: *const c_char) -> String {
        if p.is_null() {
            return String::new();
        }
        // SAFETY: Magic's style and layer names are NUL-terminated strings that live as
        // long as the style (read on the Magic thread, copied at once).
        unsafe { std::ffi::CStr::from_ptr(p) }
            .to_string_lossy()
            .into_owned()
    }

    /// The current CIF output style, if any.
    pub fn style() -> Option<Style> {
        let (mut name, mut scale, mut expander) = (std::ptr::null(), 0, 0);
        // SAFETY: out-pointers to locals for the duration of the call.
        let n = unsafe { rmg_cif3d_style(&mut name, &mut scale, &mut expander) };
        if n <= 0 {
            return None;
        }
        let layers = (0..n)
            // SAFETY: index within the style's layer count; returns a name or NULL.
            .map(|i| string(unsafe { rmg_cif3d_layer_name(i) }))
            .collect();
        Some(Style {
            name: string(name),
            scale,
            expander: expander.max(1),
            layers,
        })
    }

    /// What a CIF layer is made of.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct LayerInfo {
        /// layer name
        pub name: String,
        /// the Magic types it takes in, as indices of [`types`]
        pub types: Vec<usize>,
        /// a `templayer`: not in the output
        pub temporary: bool,
    }

    /// A Magic type (layer).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct TypeInfo {
        /// long name
        pub name: String,
        /// home plane
        pub plane: i32,
        /// contact or via
        pub contact: bool,
        /// the types a contact connects
        pub residues: Vec<usize>,
        /// display colour
        pub rgb: Option<[u8; 3]>,
    }

    /// The layers of the current CIF output style, by index.
    pub fn layer_infos() -> Vec<LayerInfo> {
        let n = style().map_or(0, |s| s.layers.len());
        let mut buf = [0 as c_int; 1024];
        (0..c_int::try_from(n).unwrap_or(0))
            .map(|i| {
                let mut temporary = 0;
                // SAFETY: out-pointers to locals; at most `buf.len()` types are written.
                let (name, got) = unsafe {
                    let got = rmg_cif3d_layer_types(
                        i,
                        &mut temporary,
                        buf.as_mut_ptr(),
                        buf.len() as c_int,
                    );
                    (string(rmg_cif3d_layer_name(i)), got)
                };
                LayerInfo {
                    name,
                    types: indices(&buf, got),
                    temporary: temporary != 0,
                }
            })
            .collect()
    }

    /// The Magic types, by index.
    pub fn types() -> Vec<TypeInfo> {
        let mut buf = [0 as c_int; 64];
        (0..)
            .map_while(|t| {
                let (mut plane, mut contact, mut nres) = (0, 0, 0);
                let (mut r, mut g, mut b) = (0, 0, 0);
                // SAFETY: out-pointers to locals; at most `buf.len()` types are written.
                let p = unsafe {
                    rmg_cif3d_type(
                        t,
                        &mut plane,
                        &mut contact,
                        buf.as_mut_ptr(),
                        buf.len() as c_int,
                        &mut nres,
                        &mut r,
                        &mut g,
                        &mut b,
                    )
                };
                (!p.is_null()).then(|| TypeInfo {
                    name: string(p),
                    plane,
                    contact: contact != 0,
                    residues: indices(&buf, nres),
                    rgb: (r >= 0).then(|| [byte(r), byte(g), byte(b)]),
                })
            })
            .collect()
    }

    fn indices(buf: &[c_int], n: c_int) -> Vec<usize> {
        let n = usize::try_from(n).unwrap_or(0).min(buf.len());
        buf[..n]
            .iter()
            .filter_map(|&t| usize::try_from(t).ok())
            .collect()
    }

    fn byte(v: c_int) -> u8 {
        u8::try_from(v.clamp(0, 255)).unwrap_or(0)
    }

    /// One CIF tile: layer index and rectangle in CIF units.
    pub type Tile = (usize, i32, i32, i32, i32);

    extern "C" fn collect(ud: *mut c_void, layer: c_int, a: c_int, b: c_int, c: c_int, d: c_int) {
        let _ = std::panic::catch_unwind(|| {
            // SAFETY: `ud` is the `&mut Vec<Tile>` passed to rmg_cif3d by `tiles`, alive for
            // the call; this callback runs only inside it, on the same thread.
            let v = unsafe { &mut *(ud as *mut Vec<Tile>) };
            v.push((usize::try_from(layer).unwrap_or(0), a, b, c, d));
        });
    }

    /// The CIF tiles of the edit window's root cell over the box (`use_box`, when the box
    /// is in that cell) or the whole cell; None when there is no cell or CIF style.
    pub fn tiles(use_box: bool) -> Option<Vec<Tile>> {
        let mut v: Vec<Tile> = Vec::new();
        // SAFETY: `collect` only pushes into `v`, which outlives the call.
        let n = unsafe {
            rmg_cif3d(
                c_int::from(use_box),
                collect,
                (&mut v as *mut Vec<Tile>).cast(),
            )
        };
        (n >= 0).then_some(v)
    }

    /// The colour of a display style as written in a `render` line (number or long name).
    pub fn render_style_rgb(spec: &str) -> Option<[u8; 3]> {
        let c = std::ffi::CString::new(spec).ok()?;
        let (mut r, mut g, mut b) = (0, 0, 0);
        // SAFETY: NUL-terminated string and out-pointers to locals for the call.
        let ok = unsafe { rmg_render_style_rgb(c.as_ptr(), &mut r, &mut g, &mut b) };
        (ok != 0).then(|| [byte(r), byte(g), byte(b)])
    }
}
